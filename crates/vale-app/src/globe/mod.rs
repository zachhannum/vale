//! The globe workspace: the layers of the world on a globe that you rotate,
//! and the raster layer that you paint.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

use eframe::egui::{Pos2, Rect};
use eframe::egui_wgpu::wgpu;
use vale_store::{ImageId, LayerId, LonLat, RasterId, Smoothing, Uuid};
use vale_terrain::{
    AbyssalStroke, Bands, BasinLine, BasinSpec, ChannelMap, ChannelWindow, Elevation, ErodeBrush,
    ErodeStep, FACES, Heightmap, HotspotLine, IslandLine, Land, LandStroke, LinePlan, MarginPlan,
    MarginStroke, Mode, ParticleSettings, PenPlace, PlateauStroke, Pyramid, Rain, RangeLine, Ridge,
    RidgeLine, RockMap, RockSet, ScarpStroke, SeamountStroke, Stamp, Strata, StrataRock, TexelRect,
    Trench, TrenchLine, Window,
};

pub mod area;
pub mod basin;
pub mod brush;
pub mod combine;
#[cfg(test)]
mod detail_tests;
mod draw;
pub mod erode;
pub mod export;
pub mod export_plane;
mod features;
pub mod fit;
pub mod folds;
mod frames;
mod held;
mod history;
pub mod image;
pub mod import;
mod input;
pub mod island;
pub mod islands;
mod jobs;
mod layer;
pub mod level_fit;
pub mod line;
pub mod mask;
pub mod merge;
pub mod mountains;
mod paint;
mod particle_gpu;
pub mod polygon;
mod rasters;
pub mod region;
pub mod reshape;
pub mod rivers;
pub mod rock_tiles;
pub mod section;
pub mod select;
mod shaders;
pub mod shapes;
pub mod snap;
pub mod split;
mod stamps;
pub mod stats;
pub mod stops;
pub mod stroke_group;
pub mod stroke_test;
pub mod sweep;
pub mod symbol;
mod sync;
pub mod thumbnail;
mod tick;
mod uplift_outline;
pub mod vector;
pub mod vertex;
pub mod vtiles;
pub mod zoom_test;

pub use vale_globe::frame::{FrameDraw, FrameItem, FramePlace, Look, MAX_RUNS, RasterLook};
pub use vale_globe::{compile, detail, edge_cache, edges, flat, gpu, math, nav, preview, view};
pub use vale_shell::backdrop;

use crate::extent::GpuExtent;
use crate::pen::Pen;
use basin::Basiner;
use brush::{AreaPaint, Backlog, BrushSettings, STAMP_SPACING, Sample, Stroke};
use combine::PolygonMode;
pub use detail::DetailRequest;
pub use draw::{AreaPreview, MaskedPass, Paint, PictureLayer, RasterMask, StackItem, TrenchAxis};
use erode::Eroder;
use export::ExportResult;
use flat::FlatView;
use folds::Folder;
use gpu::{Event, LayerKey, LineOp, Link, MapKey, MapKind, Op, SeaOp, Uploads};
use import::{ImportResult, Job};
use island::{Painter, ReliefArea, TiltWork};
use islands::Islander;
use layer::Layer;
pub use layer::{reduce_map, reduce_tile};
use line::LineSettings;
use math::{V3, angle, cross, dot, length, normalize};
use mountains::Step as MountainStep;
use nav::Nav;
pub use paint::FRAME_TARGET;
use preview::Preview;
use rivers::Rivers;
pub use shaders::CompileCard;
use snap::{Run, SnapSettings, Targets, Tracer};
use stats::Stats;
use stops::StopTargets;
use stroke_test::StrokeTest;
use view::GlobeView;
use zoom_test::ZoomTest;

/// What the canvas gives for the passes of one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Canvas {
    /// The color of the canvas where the globe is not.
    pub background: eframe::egui::Color32,
    pub pixels_per_point: f32,
}

/// Texels on one edge of a cube face. The GPU texture holds six full faces.
pub const FACE_SIZE: usize = 1024;

/// The face size of the app in a window.
pub const WINDOW_FACE_SIZE: usize = 8192;

/// The elevation of a new height layer, in meters.
pub const START_ELEVATION: f64 = -2500.0;

/// The level of a new height layer with this range: `START_ELEVATION`,
/// clamped into the range.
pub fn start_level(range: Elevation) -> u16 {
    range.level(START_ELEVATION)
}

/// The largest face size of the reduced copy of a raster layer at first.
pub const DISPLAY_CAP: u32 = 2048;
/// The smallest of the largest face sizes of a reduced copy.
const DISPLAY_CAP_MIN: u32 = 512;
/// A part of the heightmap of a raster layer that comes from the project
/// file while the world opens.
#[derive(Clone, Debug, PartialEq)]
pub enum LoadBlock {
    /// One tile of a whole heightmap with a face of `DISPLAY_CAP` or less.
    Tile {
        face: usize,
        column: usize,
        row: usize,
        pixels: Vec<u16>,
    },
    /// The compressed rock cells of one tile of such a heightmap.
    Rock {
        face: usize,
        column: usize,
        row: usize,
        blob: Arc<[u8]>,
    },
    /// A rectangle of the reduced heightmap of a larger layer.
    Rect {
        face: usize,
        rect: TexelRect,
        data: Vec<u16>,
    },
}

/// The memory of the GPU for the reduced copies of all raster layers, in
/// bytes.
pub const DISPLAY_BUDGET: u64 = 256 << 20;

/// The key of a heightmap that the GPU does not hold.
const NO_MAP: MapKey = MapKey {
    layer: LayerKey::Solo,
    generation: u64::MAX,
    kind: MapKind::Full,
    face_size: 0,
};

/// The most time of one frame of the UI for the tiles of the detail maps
/// from the main memory.
const DETAIL_TIME: std::time::Duration = std::time::Duration::from_millis(6);

/// The rate of an erode step of one second, for a strength of one meter.
const ERODE_RATE: f64 = 0.01;

/// The limits of the time that one erode step stands for, in seconds. A step
/// of a slow worker stands for the time from the step before it, so the
/// ground goes down at the same speed.
const ERODE_SECONDS: std::ops::RangeInclusive<f64> = 1.0 / 60.0..=0.25;

/// The time that one erode step stands for in the sync mode, in seconds.
const ERODE_SYNC_SECONDS: f64 = 1.0 / 30.0;

/// The time that a second of an erode stroke with particles stands for, in
/// million years for a strength of one meter.
const PARTICLE_RATE: f64 = 0.004;

/// The time of one step with particles, in million years.
const PARTICLE_STEP_MYR: f64 = 0.1;

/// The most steps with particles that wait for a slow worker, and the most of
/// them that are left after the pen goes up.
const PARTICLE_OWED: f64 = 40.0;
const PARTICLE_OWED_END: f64 = 10.0;

/// The time after the pen goes up in which steps with particles can start, in
/// seconds. A slow worker drops the steps that are left.
const PARTICLE_END_SECONDS: f64 = 1.0;

/// The number of cells that the steps of one request work on, so that the
/// ground changes several times in a second.
const PARTICLE_REQUEST_CELLS: usize = 400_000;

/// The rate of the erode steps of one uplift stamp, for an erosion setting
/// of 1 and a brush radius of 16 cells.
const UPLIFT_ERODE_RATE: f64 = 6.0;

/// An uplift stroke makes one weather stamp for this number of its stamps.
const UPLIFT_WEATHER_EVERY: usize = 4;

/// A held stroke follows the settings after they hold still for this
/// time, so a slider drag does not start a redraw in each frame.
const HOLD_SETTLE: std::time::Duration = std::time::Duration::from_millis(250);

/// The default of `Globe::finish_show`.
const FINISH_SHOW: std::time::Duration = std::time::Duration::from_millis(500);

/// The work of a stroke after the pen goes up, or after a held stroke is
/// applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Finish {
    /// The line goes to the GPU, with the share of its points that went.
    Drawing(f32),
    /// A worker erodes the ground of the stroke.
    Eroding,
    /// The stamps, the steps, or the texels of the stroke are on the way.
    Finishing,
}

/// The plans of a line that go to the GPU in one frame hold at most this
/// number of texels of ground, after the first plan. A large ridge at a
/// large face size has many plans, and each plan holds megabytes.
const LINE_TEXELS_PER_FRAME: usize = 1 << 19;

/// An ocean ridge plan or a trench plan goes to the GPU in the parts of
/// `LinePlan::pieces`, with at most this number of texels in each. Thus the
/// GPU work of one frame is small, and the frames of the UI do not wait for
/// a large plan.
const RIDGE_PIECE_TEXELS: usize = 1 << 19;

/// An import puts at most about this number of texels into the heightmap
/// in one frame.
const IMPORT_TEXELS_PER_FRAME: usize = 1 << 22;

/// The rows of a face of `n` texels that an import puts into the heightmap
/// in one frame: whole rows of tiles, one row of tiles at least.
fn import_rows(n: usize, tile: usize) -> usize {
    let rows = IMPORT_TEXELS_PER_FRAME / n.max(1);
    (rows / tile * tile).max(tile)
}

/// A stroke that starts closer to the line of a held ocean ridge than this
/// many radii of the ridge draws a fracture zone of it.
const FRACTURE_REACH: f64 = 1.5;
/// The shortest time between two builds of a held area while the pen
/// paints.
const AREA_GAP: std::time::Duration = std::time::Duration::from_millis(150);

/// True if the brush mode paints a held area that the worker of `area`
/// builds: Mountains, Island, Compress, or Tilt.
fn builds_area(mode: Mode) -> bool {
    matches!(
        mode,
        Mode::Mountains | Mode::Island | Mode::Compress | Mode::Tilt
    )
}

/// The settings of the area of `mode` with this brush.
fn relief_area(
    brush: &BrushSettings,
    mode: Mode,
    rings: Vec<Vec<V3>>,
    anchor: V3,
    km: f64,
    seed: u32,
) -> ReliefArea {
    match mode {
        Mode::Island => ReliefArea::Island(brush.island_area(rings, anchor, km, seed)),
        Mode::Compress => ReliefArea::Compress(brush.compress_area(rings, anchor, km)),
        Mode::Tilt => ReliefArea::Tilt(TiltWork {
            area: brush.tilt_area(rings, anchor, km, seed),
            water: None,
        }),
        _ => ReliefArea::Mountains(brush.mountains_area(rings, anchor, km, seed).into()),
    }
}

/// A stroke of the line tool, the polygon tool, or the Polygon brush.
pub struct LineStroke {
    pub screen: Vec<Pos2>,
    /// The samples on the unit sphere.
    pub dirs: Vec<V3>,
    /// The pen pressure of each sample, from 0 to 1.
    pub pressure: Vec<f32>,
    /// The points in one radian at the start of the stroke.
    pub scale: f64,
    /// The pen left the world, and the stroke takes no more samples.
    off: bool,
    /// Snaps and traces the stroke while the pen is down.
    tracer: Option<Tracer>,
    /// The parts of the stroke after the pen comes up.
    pub runs: Vec<Run>,
    /// The feature that the stroke reshapes.
    pub reshape: Option<Uuid>,
    /// How the stroke of the polygon tool changes the layer.
    pub mode: PolygonMode,
    /// The stroke splits features.
    pub split: bool,
    /// The stroke is a stroke of the Polygon brush.
    pub sweep: bool,
}

/// A point that the point tool placed.
#[derive(Clone, Copy, Debug)]
pub struct PlacedPoint {
    /// The position on the unit sphere.
    pub dir: V3,
    /// The stored position of the vertex that the point snapped to.
    pub exact: Option<LonLat>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Tool {
    #[default]
    /// Moves and zooms the view.
    Pan,
    Brush,
    Line,
    Polygon,
    /// Paints polygon area with a round brush.
    PolygonBrush,
    Point,
    /// Measures a path on the world. It works with any layer selected.
    Measure,
    /// Draws and moves the line of the cross section of the rock layers.
    Section,
    /// Selects, moves, and deletes features of any visible vector layer.
    Select,
    /// Splits lines and polygons of the selected layer along a stroke.
    Split,
    /// Moves, adds, deletes, and smooths the vertices of a line or a polygon
    /// of the selected layer.
    Vertex,
}

/// The way that the world workspace shows the world.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum WorldView {
    #[default]
    Globe,
    /// The whole world as a flat map.
    Flat,
}

/// A finger that can start a stroke on a device with no pen.
pub struct FingerPress {
    pub id: u64,
    /// The time when the finger came down, in seconds.
    pub start: f64,
    /// The places that the finger touched, from the first.
    pub path: Vec<Pos2>,
}

/// The pen or the mouse button that paints. The canvas sets it.
#[derive(Default)]
pub struct BrushInput {
    /// The touch of the pen that is down. On a device with no pen, it is
    /// the finger that paints.
    pub pen: Option<u64>,
    /// The finger that can still become a stroke or a gesture of the view.
    pub finger: Option<FingerPress>,
    /// The primary mouse button paints.
    pub mouse: bool,
    /// The last position of the pen.
    pub pos: Option<Pos2>,
    /// The pen or the button that is down picks the flatten level, and it
    /// does not paint.
    pub picking: bool,
}

#[derive(Clone, Copy)]
enum Input {
    Down,
    /// A sample, and the time of the frame that read it.
    Sample(Sample, Instant),
    Up,
}

/// The pen of an erode stroke. The stroke makes steps, and it makes no
/// stamps.
#[derive(Default)]
struct Eroding {
    /// The places of the pen after the last step.
    brushes: Vec<ErodeBrush>,
    /// The last place of the pen, or `None` off the world. A pen that holds
    /// still makes steps there.
    held: Option<ErodeBrush>,
    /// The time of the last request for a step.
    stepped: Option<Instant>,
    /// The stroke asked for its first step.
    begun: bool,
    /// The stroke asked for its fine pass.
    refined: bool,
    /// The time that the step at the worker stands for, in seconds.
    seconds: f64,
    /// The steps with particles that the stroke still needs, and the time of
    /// the last count.
    owed: f64,
    counted: Option<Instant>,
    /// The time of the first count after the pen went up.
    lifted: Option<Instant>,
    /// The step that goes to the GPU in parts.
    playing: Option<Playing>,
    /// The window of the brush. `None`: the stroke works on the cells of the
    /// view.
    window: Option<Window>,
}

impl Eroding {
    /// Adds the steps with particles for the time since the last count. The
    /// time that the worker needs for a step counts too, so a short stroke
    /// keeps its strength on a slow device.
    fn count(&mut self, now: Instant, strength_m: f64, ended: bool) {
        let last = self.counted.replace(now).unwrap_or(now);
        if ended {
            let lifted = *self.lifted.get_or_insert(now);
            let seconds = now.saturating_duration_since(lifted).as_secs_f64();
            self.owed = if seconds < PARTICLE_END_SECONDS {
                self.owed.min(PARTICLE_OWED_END)
            } else {
                0.0
            };
            return;
        }
        let seconds = now.saturating_duration_since(last).as_secs_f64();
        let myr = seconds * PARTICLE_RATE * strength_m.max(1.0);
        self.owed = (self.owed + myr / PARTICLE_STEP_MYR).min(PARTICLE_OWED);
    }
}

/// An erode step that goes to the GPU over several frames, so that the ground
/// does not jump.
struct Playing {
    step: Arc<ErodeStep>,
    /// The time of the first part.
    start: Instant,
    /// The number of parts that went, and of all parts.
    sent: usize,
    count: usize,
}

impl Playing {
    /// The parts that are due at `now`, as one step. With `all`, the parts
    /// that did not go yet.
    fn take(&mut self, now: Instant, all: bool) -> Option<Arc<ErodeStep>> {
        let seconds = now.saturating_duration_since(self.start).as_secs_f64();
        let due = 1 + (seconds / ERODE_PART_SECONDS).round() as usize;
        let end = if all { self.count } else { due.min(self.count) };
        let parts = self.sent..end;
        if parts.is_empty() {
            return None;
        }
        self.sent = end;
        if parts == (0..self.count) {
            return Some(self.step.clone());
        }
        Some(Arc::new(self.step.part(parts, self.count)))
    }
}

/// The time of one part of an erode step that goes to the GPU in parts, in
/// seconds.
const ERODE_PART_SECONDS: f64 = 1.0 / 60.0;

/// The largest number of parts of an erode step.
const ERODE_PARTS: usize = 12;

impl Eroding {
    /// Adds the place of one pen sample. A sample near the place before it
    /// adds no place.
    fn sample(&mut self, brush: &BrushSettings, sample: Sample) {
        self.held = sample.dir.map(|center| ErodeBrush {
            center,
            radius: sample.radius,
            hardness: brush.hardness,
            flow: sample.flow * brush.flow,
        });
        let Some(new) = self.held else {
            return;
        };
        let far = |last: &ErodeBrush| angle(last.center, new.center) >= new.radius * STAMP_SPACING;
        if self.brushes.last().is_none_or(far) {
            self.brushes.push(new);
        }
    }
}

/// The erosion of an uplift stroke. The stamps of the stroke raise the
/// ground. Each step erodes the ground under the stamps after the step
/// before it.
#[derive(Default)]
struct Uplifting {
    /// The stamps after the last request for a step.
    stamps: Vec<Stamp>,
    /// The stamps of the step that is in work.
    asked: Vec<Stamp>,
    /// The window of the cells of the stroke, after its first request.
    window: Option<Window>,
    /// `Some`: the particles erode the stroke.
    rising: Option<RisingUplift>,
}

/// An uplift stroke with particles. The stamps and the steps on the GPU are a
/// preview, because their order follows the speed of the worker. At the end,
/// the ground of the worker takes their place.
#[derive(Default)]
struct RisingUplift {
    begun: bool,
    /// The worker has all the stamps.
    all_asked: bool,
    /// The ground of the worker, and the parts of it that the GPU does not
    /// have yet.
    ground: Option<(Heightmap, Vec<(usize, TexelRect)>)>,
    /// The GPU has the ground of the worker.
    done: bool,
}

/// The rock of an uplift or a range stroke on rock layers. The erosion worker
/// raises it with the ground, and gives the rock after the stroke.
struct Layering {
    /// The rock from before the stroke, until the worker has it.
    strata: Option<Strata>,
    /// The stroke lays layers.
    lays: bool,
    /// The stamps of an uplift stroke with no erosion.
    stamps: Vec<Stamp>,
}

/// The line of an ocean ridge, range, hotspot track, or trench stroke.
enum BrushLine {
    Ridge(RidgeLine),
    Range(RangeLine),
    Hotspot(HotspotLine),
    Trench(TrenchLine),
}

impl BrushLine {
    fn len(&self) -> usize {
        match self {
            BrushLine::Ridge(line) => line.len(),
            BrushLine::Range(line) => line.len(),
            BrushLine::Hotspot(line) => line.len(),
            BrushLine::Trench(line) => line.len(),
        }
    }

    /// The plan for the points from `from` on, and the number of points
    /// that the plans cover after it.
    fn plan(&self, from: usize) -> (LineOp, usize) {
        match self {
            BrushLine::Ridge(line) => {
                let plan = line.plan(from);
                let end = plan.end;
                (LineOp::Ridge(Box::new(plan)), end)
            }
            BrushLine::Range(line) => {
                let plan = line.plan(from);
                let end = plan.end;
                (LineOp::Range(Box::new(plan)), end)
            }
            BrushLine::Hotspot(line) => {
                let plan = line.plan(from);
                let end = plan.end;
                (LineOp::Hotspot(Box::new(plan)), end)
            }
            BrushLine::Trench(line) => {
                let plan = line.plan(from);
                let end = plan.end;
                (LineOp::Trench(Box::new(plan)), end)
            }
        }
    }
}

/// The line of an ocean ridge, range, hotspot track, or trench stroke. The
/// stamps of the stroke are the points of the line, and they do not go to
/// the GPU.
struct Ridging {
    line: BrushLine,
    /// The place and the flow of each point of the line.
    points: Vec<(V3, f64)>,
    /// The number of points of the line that the plans cover.
    sent: usize,
    /// The pieces of the last plan that wait for the GPU.
    pieces: VecDeque<LineOp>,
    /// `Some`: the stroke is a range stroke with erosion.
    range: Option<Ranging>,
    /// `Some`: the stroke is a hotspot track stroke or a trench stroke.
    volcanoes: Option<VolcanoErosion>,
    /// `Some`: the pen draws a fracture zone of the held ocean ridge. The
    /// places of the stroke so far.
    guide: Option<Vec<V3>>,
}

impl Ridging {
    /// True if each plan of the line and each piece went to the GPU.
    fn all_sent(&self) -> bool {
        self.sent == self.line.len() && self.pieces.is_empty()
    }

    /// True if each plan went to the GPU, and the erosion of the volcanoes
    /// after them.
    fn finished(&self) -> bool {
        self.all_sent() && self.volcanoes.is_none_or(|v| v.done)
    }

    fn extend(&mut self, stamps: &[Stamp]) {
        for stamp in stamps {
            if let Some(guide) = &mut self.guide {
                guide.push(stamp.center);
                continue;
            }
            self.points.push((stamp.center, stamp.flow));
            match &mut self.line {
                BrushLine::Ridge(line) => line.push(stamp.center, stamp.flow),
                BrushLine::Range(line) => line.push(stamp.center, stamp.flow),
                BrushLine::Hotspot(line) => line.push(stamp.center, stamp.flow),
                BrushLine::Trench(line) => line.push(stamp.center, stamp.flow),
            }
        }
    }

    /// The angle from a direction to the line, in radians.
    fn distance(&self, p: V3) -> f64 {
        let mut best = f64::INFINITY;
        for (k, &(a, _)) in self.points.iter().enumerate() {
            best = best.min(angle(p, a));
            let Some(&(b, _)) = self.points.get(k + 1) else {
                continue;
            };
            let n = cross(a, b);
            if length(n) < 1e-12 {
                continue;
            }
            let n = normalize(n);
            // Between the planes through the ends, the nearest place is on
            // the great circle.
            if dot(p, cross(n, a)) >= 0.0 && dot(p, cross(n, b)) <= 0.0 {
                best = best.min(dot(p, n).clamp(-1.0, 1.0).asin().abs());
            }
        }
        best
    }

    /// Resends each plan of the line.
    fn resend(&mut self) {
        self.sent = 0;
        self.pieces.clear();
    }
}

/// The erosion of the volcanoes of a hotspot track or of the arc of a
/// trench. After the last plan of the line went to the GPU, and after a held
/// trench is applied, the worker erodes the volcanoes one time, and the step
/// goes to the GPU.
#[derive(Clone, Copy)]
struct VolcanoErosion {
    /// The erosion setting and the branching setting at the start of the
    /// stroke.
    amount: f64,
    branching: f64,
    /// The line went to the worker.
    asked: bool,
    /// The step went to the GPU, or the line has no step.
    done: bool,
}

impl VolcanoErosion {
    fn new(brush: &BrushSettings) -> VolcanoErosion {
        VolcanoErosion {
            amount: brush.erosion.clamp(0.0, 1.0),
            branching: brush.branching,
            asked: false,
            done: false,
        }
    }
}

/// The line of an ocean ridge, range, hotspot track, or trench stroke with
/// a brush of this radius, in radians, on a world of `km` kilometers with a
/// heightmap of face size `n`. Other modes have no line.
fn line_of(brush: &BrushSettings, km: f64, seed: u32, n: usize, radius: f64) -> Option<Ridging> {
    let (line, range, volcanoes) = match brush.mode {
        Mode::OceanRidge => {
            let spec = brush.ridge_spec(radius, km, seed);
            (
                BrushLine::Ridge(RidgeLine::new(spec, n, brush.elevation)),
                None,
                None,
            )
        }
        Mode::Range => {
            let spec = brush.range_spec(radius, km, seed);
            let range = (brush.erosion > 0.0).then(|| Ranging {
                particles: brush.range_particles,
                ..Ranging::default()
            });
            (BrushLine::Range(RangeLine::new(spec, n)), range, None)
        }
        Mode::Hotspot => {
            let spec = brush.hotspot_spec(radius, km, seed);
            let erosion = VolcanoErosion::new(brush);
            (
                BrushLine::Hotspot(HotspotLine::new(spec, n)),
                None,
                Some(erosion),
            )
        }
        Mode::Trench => {
            let spec = brush.trench_spec(km, seed);
            (
                BrushLine::Trench(TrenchLine::new(spec, n, brush.elevation)),
                None,
                Some(VolcanoErosion::new(brush)),
            )
        }
        _ => return None,
    };
    Some(Ridging {
        line,
        points: Vec::new(),
        sent: 0,
        pieces: VecDeque::new(),
        range,
        volcanoes,
        guide: None,
    })
}

/// The erosion of a range stroke. The worker computes the steps while the
/// pen paints, and the steps go to the GPU after the last plan of the
/// line, because a plan puts back the ground from before the stroke.
#[derive(Default)]
struct Ranging {
    /// The distance along the line that the requests cover, in radians.
    lifted: f64,
    /// The steps that arrived. A step on the cells of the step before it
    /// adds its drops to that step.
    held: Vec<Arc<ErodeStep>>,
    /// The window of the cells of the stroke, after its first request.
    window: Option<Window>,
    /// The held steps went to the GPU.
    done: bool,
    /// The particles erode the stroke.
    particles: bool,
    /// The worker has the stroke with particles, and its whole line.
    begun: bool,
    all_asked: bool,
}

/// A stroke that paints the band of an area. The band joins the area from
/// before the stroke, or leaves it. A thread makes the band and the area
/// while the pen paints, so the outline follows the pen.
struct AreaStroke {
    /// The place and the pressure of each point of the stroke.
    points: Vec<(V3, f64)>,
    /// The band of the first `shown` points.
    band: area::Rings,
    /// The brush radius, in radians.
    radius: f64,
    subtract: bool,
    /// The area before the stroke.
    before: area::Rings,
    /// The first place that the area got paint. `None` until the first
    /// point of a new area.
    anchor: Option<V3>,
    /// The area with the band.
    area: area::Rings,
    /// The number of points of the last request of a band, and of the band
    /// and the area that arrived.
    asked: usize,
    shown: usize,
    /// The number of points of the area of the last build, and the time
    /// of the build.
    built: usize,
    built_at: Option<Instant>,
    outliner: area::Outliner,
}

impl AreaStroke {
    fn new(subtract: bool) -> AreaStroke {
        AreaStroke {
            points: Vec::new(),
            band: Vec::new(),
            radius: 0.0,
            subtract,
            before: Vec::new(),
            anchor: None,
            area: Vec::new(),
            asked: 0,
            shown: 0,
            built: 0,
            built_at: None,
            outliner: area::Outliner::default(),
        }
    }

    /// Starts the next stroke on the area.
    fn next_stroke(&mut self, subtract: bool) {
        let area = self.area.clone();
        self.reset(area);
        self.subtract = subtract;
    }

    /// Sets the area, with no stroke on it.
    fn reset(&mut self, area: area::Rings) {
        self.outliner.cancel();
        self.before = area.clone();
        self.area = area;
        self.points.clear();
        self.band.clear();
        (self.asked, self.shown, self.built, self.built_at) = (0, 0, 0, None);
    }

    fn extend(&mut self, stamps: &[Stamp]) {
        for stamp in stamps {
            self.anchor.get_or_insert(stamp.center);
            self.points.push((stamp.center, stamp.flow));
        }
    }

    /// True if points came after the last request of a band.
    fn fresh(&self) -> bool {
        self.points.len() > self.asked
    }

    /// True if the band and the area hold each point.
    fn current(&self) -> bool {
        !self.fresh() && !self.outliner.pending()
    }

    /// True if the area changed after the last build.
    fn changed(&self) -> bool {
        self.shown > self.built
    }

    /// Takes the band and the area that arrived, and asks for the band of
    /// the new points when no request is out. With `sync`, the band of the
    /// new points is ready now.
    fn outline(&mut self, sync: bool) {
        if let Some((band, area)) = self.outliner.poll() {
            (self.band, self.area, self.shown) = (band, area, self.asked);
        }
        if self.outliner.pending() || !self.fresh() {
            return;
        }
        let Some(anchor) = self.anchor else {
            return;
        };
        self.asked = self.points.len();
        let outline = area::Outline {
            points: self.points.clone(),
            radius: self.radius,
            before: self.before.clone(),
            subtract: self.subtract,
            anchor,
        };
        self.outliner.request(outline, sync);
        if let Some((band, area)) = self.outliner.poll() {
            (self.band, self.area, self.shown) = (band, area, self.asked);
        }
    }

    /// Makes the band and the area of each point now.
    fn finish(&mut self) {
        if self.current() {
            return;
        }
        self.outliner.cancel();
        self.asked = self.shown;
        self.outline(true);
    }

    /// Notes that the area went to a build.
    fn built(&mut self, now: Instant) {
        (self.built, self.built_at) = (self.shown, Some(now));
    }
}

/// The held area of the Mountains, Island, Compress, or Tilt mode. While the pen
/// paints, the area with the band of the stroke so far goes to the worker,
/// and the texels of each build go to the GPU. Each later stroke changes the
/// same area, until it is applied or discarded. An applied island erodes.
struct Mountaining {
    /// `Mode::Mountains`, `Mode::Island`, `Mode::Compress`, or `Mode::Tilt`.
    mode: Mode,
    paint: AreaStroke,
    /// The last area of the stroke went to the worker.
    last: bool,
    /// The texels of the last area went to the GPU.
    done: bool,
    /// The settings changed, and the whole area waits for a build.
    rebuild: bool,
    /// The area after each stroke, and the areas of the strokes that an
    /// undo took back.
    history: Vec<area::Rings>,
    redo: Vec<area::Rings>,
    /// The settings of the last request of an island.
    settings: Option<vale_terrain::IslandArea>,
    /// The erosion of an applied island went to the worker, and its texels
    /// went to the GPU.
    eroding: bool,
    eroded: bool,
    /// The last build of a tilt changed only the rock.
    rock_only: bool,
}

impl Mountaining {
    fn new(mode: Mode, subtract: bool) -> Mountaining {
        Mountaining {
            mode,
            paint: AreaStroke::new(subtract),
            last: false,
            done: false,
            rebuild: false,
            history: Vec::new(),
            redo: Vec::new(),
            settings: None,
            eroding: false,
            eroded: false,
            rock_only: false,
        }
    }

    /// The area of the brush, as the worker gets it.
    fn area(
        &mut self,
        brush: &BrushSettings,
        rings: Vec<Vec<V3>>,
        anchor: V3,
        km: f64,
        seed: u32,
    ) -> ReliefArea {
        let area = relief_area(brush, self.mode, rings, anchor, km, seed);
        if let ReliefArea::Island(island) = &area {
            self.settings = Some(island.clone());
        }
        area
    }

    /// True while the area waits for its last build, or an applied island
    /// waits for its erosion.
    fn working(&self) -> bool {
        !self.done || (self.mode == Mode::Island && !self.eroded)
    }

    /// Starts the next stroke on the area.
    fn next_stroke(&mut self, subtract: bool) {
        self.paint.next_stroke(subtract);
        (self.last, self.done) = (false, false);
    }

    /// Asks the worker for the build that waits: the whole area with new
    /// settings, or the last build of the stroke before. The builds of the
    /// next stroke then wait behind it, and the pen does not wait.
    fn flush(
        &mut self,
        worker: &mut Painter,
        brush: &BrushSettings,
        world: (f64, u32),
        ground: impl FnOnce() -> Heightmap,
        now: Instant,
    ) {
        let mut steps = Vec::new();
        if !self.last {
            self.paint.finish();
            self.last = true;
            if !self.paint.points.is_empty() {
                self.paint.built(now);
                self.history.push(self.paint.area.clone());
                self.redo.clear();
                steps.push(MountainStep::Last);
            }
        }
        if self.rebuild {
            self.rebuild = false;
            steps.push(MountainStep::Fresh);
        }
        if steps.is_empty() {
            return;
        }
        if !worker.begun() {
            worker.begin(ground());
        }
        let (km, seed) = world;
        let anchor = self.paint.anchor.filter(|_| !self.paint.area.is_empty());
        for step in steps {
            match anchor {
                Some(anchor) => {
                    let rings = area::ring_dirs(&self.paint.area);
                    let area = self.area(brush, rings, anchor, km, seed);
                    worker.request(Some(area), step);
                }
                // An area with no paint left puts back the ground.
                None if step == MountainStep::Last => worker.request(None, step),
                None => {}
            }
        }
    }
}

/// The area of a held basin and its number of rivers after one stroke.
#[derive(Clone)]
struct BasinStep {
    area: area::Rings,
    rivers: usize,
}

/// A basin: its area, its rivers, and the stroke that paints the area or
/// draws a river. At the end of each stroke of a held basin, the worker
/// makes the basin again, and its texels go to the GPU.
struct Basining {
    paint: AreaStroke,
    /// The stroke draws a river.
    river: bool,
    /// The points of the river of the stroke.
    drawing: Vec<V3>,
    /// The rivers, with the rivers that an undo took back.
    rivers: Vec<Vec<V3>>,
    /// The basin after each stroke, and the strokes that an undo took back.
    history: Vec<BasinStep>,
    redo: Vec<BasinStep>,
    spec: BasinSpec,
    /// The basin waits for its request to the worker.
    stale: bool,
    /// The texels of the last request went to the GPU, or no request is out.
    done: bool,
}

impl Basining {
    fn new(paint: AreaPaint, spec: BasinSpec) -> Basining {
        Basining {
            paint: AreaStroke::new(paint == AreaPaint::Subtract),
            river: paint == AreaPaint::River,
            drawing: Vec::new(),
            rivers: Vec::new(),
            history: Vec::new(),
            redo: Vec::new(),
            spec,
            stale: false,
            done: true,
        }
    }

    /// Starts the next stroke on the basin.
    fn next_stroke(&mut self, paint: AreaPaint) {
        self.paint.next_stroke(paint == AreaPaint::Subtract);
        self.river = paint == AreaPaint::River;
        self.drawing.clear();
    }

    fn extend(&mut self, stamps: &[Stamp]) {
        if self.river {
            self.drawing.extend(stamps.iter().map(|s| s.center));
        } else {
            self.paint.extend(stamps);
        }
    }

    /// The number of rivers of the basin.
    fn river_count(&self) -> usize {
        self.history.last().map_or(0, |s| s.rivers)
    }

    /// Ends the stroke. Returns true if it changed the basin. A river needs
    /// two points.
    fn end_stroke(&mut self) -> bool {
        let mut rivers = self.river_count();
        if self.river {
            // A tap gives two stamps at one place.
            self.drawing.dedup();
            if self.drawing.len() < 2 {
                self.drawing.clear();
                return false;
            }
            self.rivers.truncate(rivers);
            self.rivers.push(std::mem::take(&mut self.drawing));
            rivers += 1;
        } else {
            if self.paint.points.is_empty() {
                return false;
            }
            self.paint.finish();
        }
        self.rivers.truncate(rivers);
        self.redo.clear();
        let area = self.paint.area.clone();
        self.history.push(BasinStep { area, rivers });
        self.stale = true;
        true
    }

    /// Takes back the last stroke, or paints the stroke that the last undo
    /// took back again.
    fn step(&mut self, undo: bool) {
        let moved = if undo {
            self.history.pop().map(|s| self.redo.push(s))
        } else {
            self.redo.pop().map(|s| self.history.push(s))
        };
        if moved.is_some() {
            let area = self.history.last().map(|s| s.area.clone());
            self.paint.reset(area.unwrap_or_default());
            self.stale = true;
        }
    }

    /// True if the texels follow the area, the rivers, and the settings.
    fn idle(&self) -> bool {
        self.done && !self.stale
    }

    /// The line of the area and the rivers.
    fn line(&self, face_size: usize) -> BasinLine {
        let rings = area::ring_dirs(&self.paint.area);
        let mut line = BasinLine::new(self.spec, &rings, face_size);
        for river in &self.rivers[..self.river_count()] {
            line.begin_river();
            for &dir in river {
                line.push(dir);
            }
        }
        line
    }
}

/// The line of an island chain stroke. After the pen goes up, the worker
/// lays and erodes the chain, and its texels go to the GPU. While the pen
/// draws, the early worker does a part of that work.
struct Islanding {
    line: IslandLine,
    /// The place of each point of the line.
    points: Vec<V3>,
    /// The erosion setting and the branching setting at the start of the
    /// stroke.
    amount: f64,
    branching: f64,
    /// The length of the line that went to the early worker, in radians.
    early: f64,
    /// The line went to the worker.
    asked: bool,
    /// The texels of the laid chain went to the GPU.
    laid: bool,
    /// The texels of the chain went to the GPU, or the line has none.
    done: bool,
}

impl Islanding {
    fn new(brush: &BrushSettings, km: f64, seed: u32, n: usize, radius: f64) -> Islanding {
        Islanding {
            line: IslandLine::new(brush.islands_spec(radius, km, seed), n),
            points: Vec::new(),
            amount: brush.erosion.clamp(0.0, 1.0),
            branching: brush.branching,
            early: 0.0,
            asked: false,
            laid: false,
            done: false,
        }
    }

    fn extend(&mut self, stamps: &[Stamp]) {
        for stamp in stamps {
            self.points.push(stamp.center);
            self.line.push(stamp.center, stamp.flow);
        }
    }
}

/// The brush of a sea floor stroke.
enum SeaBrush {
    /// A seamounts, a plateau, or a land stroke, which grows in steps.
    Steps(Box<Steps>),
    Abyssal(AbyssalStroke),
    Margin(MarginStroke),
    Scarp(ScarpStroke),
}

/// A seamounts, abyssal hills, margin, plateau, scarp, or land stroke. Its
/// stamps make plans of their own, and they do not go to the backlog.
struct SeaStroke {
    brush: SeaBrush,
    /// The plans that wait for the GPU, each with the time of its pen
    /// sample, or of the request of its step.
    plans: VecDeque<(SeaOp, Instant)>,
    /// `Some`: the stroke is a margin stroke with erosion.
    erosion: Option<MarginErosion>,
}

/// The erosion of a margin stroke. After the last plan of the stroke went
/// to the GPU, the worker erodes the margin of all the plans one time, and
/// the step goes to the GPU before the readback.
#[derive(Default)]
struct MarginErosion {
    /// Each plan of the stroke that changes texels.
    plans: Vec<MarginPlan>,
    /// The plans went to the worker.
    asked: bool,
    /// The step went to the GPU, or the stroke has no step.
    done: bool,
}

impl SeaStroke {
    /// The stroke of a sea floor mode of `brush`, or `None` for another
    /// mode. `km` is the radius of the world and `n` the face size.
    fn of(brush: &BrushSettings, km: f64, seed: u32, n: usize) -> Option<SeaStroke> {
        let erosion = brush.erosion;
        let brush = match brush.mode {
            Mode::Seamounts => {
                let stroke = SeamountStroke::new(brush.seamount_spec(km, seed), n);
                Steps::of("seamounts", stroke, |stroke, map, places, seconds| {
                    let plans = stroke.step(map, places, seconds).into_iter();
                    plans.map(|p| SeaOp::Seamounts(Box::new(p))).collect()
                })
            }
            Mode::AbyssalHills => {
                let spec = brush.abyssal_spec(km, seed);
                SeaBrush::Abyssal(AbyssalStroke::new(spec, n, brush.elevation))
            }
            Mode::Margin => SeaBrush::Margin(MarginStroke::new(brush.margin_spec(km, seed), n)),
            Mode::Plateau => {
                let stroke = PlateauStroke::new(brush.plateau_spec(km, seed), n);
                Steps::of("plateau", stroke, |stroke, map, places, seconds| {
                    let plans = stroke.step(map, places, seconds).into_iter();
                    plans.map(|p| SeaOp::Plateau(Box::new(p))).collect()
                })
            }
            Mode::Land => {
                let settings = brush.land(km, seed);
                Steps::of("land", None, move |stroke, map, places, _| {
                    // The first place gives the radius of the stroke.
                    let stroke = stroke.get_or_insert_with(|| {
                        let radius = places[0].radius;
                        let land = Land { radius, ..settings };
                        LandStroke::new(land, map.face_size(), map.elevation())
                    });
                    let plans = stroke.step(map, places).into_iter();
                    plans.map(|p| SeaOp::Land(Box::new(p))).collect()
                })
            }
            Mode::Scarp => SeaBrush::Scarp(ScarpStroke::new(
                brush.scarp_spec(km, seed),
                n,
                brush.elevation,
            )),
            _ => return None,
        };
        let eroding = matches!(brush, SeaBrush::Margin(_)) && erosion > 0.0;
        Some(SeaStroke {
            brush,
            plans: VecDeque::new(),
            erosion: eroding.then(MarginErosion::default),
        })
    }

    /// Adds the plan of each stamp. `map` holds the ground from before the
    /// stroke.
    fn extend(&mut self, map: &Heightmap, stamps: &[Stamp], time: Instant) {
        for s in stamps {
            let (center, radius, hardness, flow) = (s.center, s.radius, s.hardness, s.flow);
            let joined = s.motion != [0.0; 3];
            let plan = match &mut self.brush {
                SeaBrush::Steps(steps) => {
                    steps.places.push(PenPlace {
                        center,
                        radius,
                        hardness,
                        flow,
                        joined,
                    });
                    None
                }
                SeaBrush::Abyssal(stroke) => {
                    stroke.push(PenPlace {
                        center,
                        radius,
                        hardness,
                        flow,
                        joined,
                    });
                    None
                }
                SeaBrush::Scarp(stroke) => {
                    let plan = stroke.stamp(map, center, radius, hardness, flow);
                    (!plan.is_empty()).then(|| SeaOp::Scarp(Box::new(plan)))
                }
                SeaBrush::Margin(stroke) => {
                    // The field of a margin builds on a worker thread, so
                    // the stamp can come back later from `poll`.
                    let plans = stroke.stamp_later(map, center, radius, hardness, flow);
                    self.push_margin(plans, time);
                    None
                }
            };
            self.plans.extend(plan.map(|plan| (plan, time)));
        }
    }

    /// Makes the plans of an abyssal hills stroke for all the points since
    /// the last step, when each plan of the last step went to the GPU. With
    /// a slow GPU, a step takes more points, so the plans do not queue.
    fn lay_line(&mut self, time: Instant) {
        if let SeaBrush::Abyssal(stroke) = &mut self.brush
            && self.plans.is_empty()
            && stroke.is_waiting()
        {
            let plans = tracing::info_span!("sea.line").in_scope(|| stroke.plans());
            let plans = plans.into_iter().map(|p| SeaOp::Abyssal(Box::new(p)));
            self.plans.extend(plans.map(|op| (op, time)));
        }
    }

    /// Sets the place of the pen of a stroke that grows in steps. A pen that
    /// holds still grows the ground there, but not in the Land mode.
    fn hold(&mut self, brush: &BrushSettings, sample: Sample) {
        if let SeaBrush::Steps(steps) = &mut self.brush
            && brush.mode != Mode::Land
        {
            steps.held = sample.dir.map(|center| PenPlace {
                center,
                radius: sample.radius,
                hardness: brush.hardness,
                flow: sample.flow * brush.flow,
                joined: false,
            });
        }
    }

    /// Takes the plans of the step that the worker made. With
    /// `wait`, waits for them.
    fn take_step(&mut self, wait: bool) {
        let SeaBrush::Steps(steps) = &mut self.brush else {
            return;
        };
        let Some(worker) = &mut steps.worker else {
            return;
        };
        if let Some((plans, time)) = worker.poll(wait) {
            self.plans.extend(plans.into_iter().map(|op| (op, time)));
        }
    }

    /// Asks the worker for the next step of the stroke, when the worker is idle
    /// and each plan of the last step went to the GPU. The step takes the
    /// places of the pen after the last step. While the pen is down, a pen
    /// that holds still makes a step at its place. `map` holds the ground
    /// from before the stroke. With `sync`, each step stands for
    /// `STEP_SYNC_SECONDS`. Returns the places and the seconds of the
    /// step.
    fn ask_step(
        &mut self,
        map: &Heightmap,
        now: Instant,
        ended: bool,
        sync: bool,
    ) -> Option<(Vec<PenPlace>, f64)> {
        let SeaBrush::Steps(steps) = &mut self.brush else {
            return None;
        };
        let busy = steps.worker.as_ref().is_some_and(|w| w.pending());
        if busy || !self.plans.is_empty() {
            return None;
        }
        let mut places = std::mem::take(&mut steps.places);
        if places.is_empty() && !ended {
            places.extend(steps.held);
        }
        if places.is_empty() {
            return None;
        }
        let seconds = match steps.stepped {
            Some(last) if !sync => {
                let seconds = now.saturating_duration_since(last).as_secs_f64();
                seconds.clamp(*STEP_SECONDS.start(), *STEP_SECONDS.end())
            }
            _ => STEP_SYNC_SECONDS,
        };
        steps.stepped = Some(now);
        let worker = steps.worker.get_or_insert_with(|| {
            let make = steps.make.take().expect("the stroke of the worker");
            StepWorker::new(steps.name, make, map.snapshot())
        });
        tracing::info!(
            mode = steps.name,
            places = places.len(),
            seconds,
            ended,
            "sea.step"
        );
        worker.request(places.clone(), seconds, now);
        Some((places, seconds))
    }

    /// Adds the plans of the margin stamps whose fields are ready.
    fn poll(&mut self, time: Instant) {
        if let SeaBrush::Margin(stroke) = &mut self.brush {
            let plans = stroke.poll();
            self.push_margin(plans, time);
        }
    }

    fn push_margin(&mut self, plans: Vec<MarginPlan>, time: Instant) {
        let plans = plans.into_iter().filter(|plan| !plan.is_empty());
        let erosion = &mut self.erosion;
        self.plans.extend(plans.map(|plan| {
            if let Some(erosion) = erosion {
                erosion.plans.push(plan.clone());
            }
            (SeaOp::Margin(Box::new(plan)), time)
        }));
    }

    /// Whether a stamp waits for its plan, or pen places wait for their
    /// step.
    fn waiting(&self) -> bool {
        match &self.brush {
            SeaBrush::Margin(stroke) => stroke.is_waiting(),
            SeaBrush::Abyssal(stroke) => stroke.is_waiting(),
            SeaBrush::Steps(s) => {
                !s.places.is_empty() || s.worker.as_ref().is_some_and(StepWorker::pending)
            }
            _ => false,
        }
    }
}

/// The limits of the time that one step of a sea floor stroke stands for, in
/// seconds.
/// A step of a slow worker stands for the time from the step before it, so
/// the ground grows at the same speed.
const STEP_SECONDS: std::ops::RangeInclusive<f64> = ERODE_SECONDS;

/// The time that one step stands for in the sync mode, in seconds.
const STEP_SYNC_SECONDS: f64 = ERODE_SYNC_SECONDS;

/// Makes the plans of one step of a stroke from the ground before the stroke,
/// the pen places since the last step, and the seconds of the step.
type StepFn = Box<dyn FnMut(&Heightmap, &[PenPlace], f64) -> Vec<SeaOp> + Send>;

/// A stroke that grows in steps while the pen is down. Its first step moves
/// `make` to a worker.
struct Steps {
    /// The name of the mode, for the trace.
    name: &'static str,
    make: Option<StepFn>,
    worker: Option<StepWorker>,
    /// The places of the pen after the last step.
    places: Vec<PenPlace>,
    /// The last place of the pen, or `None` off the world.
    held: Option<PenPlace>,
    /// The time of the last request for a step.
    stepped: Option<Instant>,
}

impl Steps {
    /// The brush of `stroke`, with `step` as the function of one step.
    fn of<S: Send + 'static>(
        name: &'static str,
        mut stroke: S,
        mut step: impl FnMut(&mut S, &Heightmap, &[PenPlace], f64) -> Vec<SeaOp> + Send + 'static,
    ) -> SeaBrush {
        SeaBrush::Steps(Box::new(Steps {
            name,
            make: Some(Box::new(move |map, places, seconds| {
                step(&mut stroke, map, places, seconds)
            })),
            worker: None,
            places: Vec::new(),
            held: None,
            stepped: None,
        }))
    }
}

/// A thread that makes the plans of the steps of a stroke, one step at a
/// time.
struct StepWorker {
    steps: mpsc::Sender<(Vec<PenPlace>, f64)>,
    plans: mpsc::Receiver<Vec<SeaOp>>,
    /// The time of the request of the step at the worker.
    asked: Option<Instant>,
}

impl StepWorker {
    /// Starts the worker of a stroke on `map`, the ground from before the
    /// stroke.
    fn new(name: &'static str, mut make: StepFn, map: Heightmap) -> Self {
        let (steps, steps_in) = mpsc::channel::<(Vec<PenPlace>, f64)>();
        let (plans_out, plans) = mpsc::channel();
        std::thread::spawn(move || {
            for (places, seconds) in steps_in {
                let span = tracing::info_span!(
                    "sea.plan",
                    mode = name,
                    places = places.len(),
                    plans = tracing::field::Empty,
                    texels = tracing::field::Empty
                );
                let plans = span.in_scope(|| {
                    let plans = make(&map, &places, seconds);
                    let texels: u64 = plans.iter().map(|p| rect_texels(p.rects())).sum();
                    span.record("plans", plans.len());
                    span.record("texels", texels);
                    plans
                });
                if plans_out.send(plans).is_err() {
                    break;
                }
            }
        });
        StepWorker {
            steps,
            plans,
            asked: None,
        }
    }

    /// Asks for one step. The worker must be idle.
    fn request(&mut self, places: Vec<PenPlace>, seconds: f64, time: Instant) {
        debug_assert!(self.asked.is_none(), "one step at a time");
        self.steps
            .send((places, seconds))
            .expect("the worker of the steps");
        self.asked = Some(time);
    }

    /// The plans of the step at the worker, with the time of its request,
    /// if they are ready. With `wait`, waits for them.
    fn poll(&mut self, wait: bool) -> Option<(Vec<SeaOp>, Instant)> {
        let time = self.asked?;
        let plans = if wait {
            self.plans.recv().expect("the worker of the steps")
        } else {
            self.plans.try_recv().ok()?
        };
        self.asked = None;
        Some((plans, time))
    }

    /// True while a step is at the worker.
    fn pending(&self) -> bool {
        self.asked.is_some()
    }
}

/// The number of texels in the rectangles of a plan.
fn rect_texels(rects: &[Option<TexelRect>; FACES]) -> u64 {
    let rects = rects.iter().flatten();
    rects.map(|r| ((r.x1 - r.x0) * (r.y1 - r.y0)) as u64).sum()
}

/// The state of a folds stroke.
#[derive(Default)]
struct Folding {
    /// The last texels went to the GPU.
    done: bool,
    /// The rock after the stroke. The heightmap gets it at the end of the
    /// stroke. `None`: the rock layers are off.
    rock: Option<RockMap>,
}

/// The stroke that the GPU works on.
struct Active {
    id: u64,
    stroke: Stroke,
    /// The texels of each face that the stamps can change.
    touched: [Option<TexelRect>; FACES],
    /// The time of the last sample.
    sampled: Option<Instant>,
    /// `Some`: the stroke is an erode stroke.
    erode: Option<Eroding>,
    /// `Some`: the stroke is an uplift stroke with erosion.
    uplift: Option<Uplifting>,
    /// `Some`: the stroke is an uplift or a range stroke on rock layers.
    layering: Option<Layering>,
    /// `Some`: the stroke is an ocean ridge, range, hotspot track, or trench
    /// stroke.
    ridge: Option<Ridging>,
    /// `Some`: the stroke paints the area of a basin or draws a river.
    basin: Option<Basining>,
    /// `Some`: the stroke is an island chain stroke.
    island: Option<Islanding>,
    /// `Some`: the stroke is a folds stroke.
    folds: Option<Folding>,
    /// `Some`: the stroke paints a held area of the Mountains mode.
    mountains: Option<Mountaining>,
    /// `Some`: the stroke is a seamounts, abyssal hills, margin, plateau, or
    /// scarp stroke.
    sea: Option<SeaStroke>,
    /// `Some`: the stroke is an ocean ridge stroke, a trench stroke, a
    /// basin, or a Mountains area. Its texels wait for `apply_held`.
    held: Option<Held>,
    /// The pen is up. Stamps of the stroke can still wait in the backlog.
    ended: bool,
    /// The number of rectangles that the GPU has not given back. `None`: the
    /// stroke did not ask for its texels yet.
    reading: Option<usize>,
    /// The time of the first frame with the pen up and no held stroke.
    finishing: Option<Instant>,
    /// The stamps follow the rivers of the start of the stroke, so new
    /// rivers wait for the end of the stroke before they go to the GPU.
    keeps_rivers: bool,
    /// The stroke is a Coastline stroke. At its end, the land that it took
    /// below sea level away from the old water goes back to sea level.
    fills_holes: bool,
}

/// An ocean ridge, a trench, a basin, or the area of the Mountains mode that shows on
/// the GPU. After the pen goes up, it follows the settings of the brush
/// until it is applied or discarded.
struct Held {
    mode: Mode,
    /// The size and the size lock of the brush that gave `radius`.
    size: (f32, Option<f64>),
    /// The radius of an ocean ridge or a trench, in radians.
    radius: f64,
    /// The flow of the brush while the pen drew the line, and the flow of
    /// the texels on the GPU. The flow scales the height of an ocean ridge
    /// and the depth of a trench.
    drawn_flow: f64,
    flow: f64,
    /// The settings of the texels on the GPU.
    spec: HeldSpec,
    /// The settings of the brush and the flow, and the time that they
    /// last changed. The texels follow them after `HOLD_SETTLE`.
    wanted: (HeldSpec, f64),
    changed: Instant,
    /// `apply_held` asked for the end. The stroke ends when the texels
    /// follow the settings.
    apply: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum HeldSpec {
    Ridge(Ridge),
    Basin(BasinSpec),
    Trench(Trench),
    /// The height, the plateau, the basins, the valleys, the variance, the
    /// divide, and the rock influence of the Mountains mode, its particles, and the seed.
    Mountains([f64; 7], Option<ParticleSettings>, u32),
    /// The height and the follow setting of the Island mode, and the seed.
    Island([f64; 2], u32),
    /// The target, the curve, and the feather of the Compress mode.
    Compress([f64; 3]),
    /// The angle, the direction, the height, and the erosion of the Tilt
    /// mode, and the seed.
    Tilt([f64; 4], Option<ParticleSettings>, u32),
}

impl HeldSpec {
    /// The settings of the held area of the Mountains mode with this brush,
    /// on a world of `km` kilometers with this seed.
    fn mountains(brush: &BrushSettings, km: f64, seed: u32) -> HeldSpec {
        let a = brush.mountains_area(Vec::new(), [0.0, 0.0, 1.0], km, seed);
        HeldSpec::Mountains(
            [
                a.height_m,
                a.plateau,
                a.basins,
                a.valleys,
                a.variance,
                a.divide,
                a.rock.map_or(0.0, |rock| rock.flood),
            ],
            a.water.map(|water| water.settings),
            seed,
        )
    }

    /// The settings of the held area of the Island mode.
    fn island(area: &vale_terrain::IslandArea) -> HeldSpec {
        HeldSpec::Island([area.height_m, area.follow], area.seed)
    }

    /// The settings of the held area of `mode` with this brush.
    fn area(mode: Mode, brush: &BrushSettings, km: f64, seed: u32) -> HeldSpec {
        match mode {
            Mode::Island => {
                HeldSpec::island(&brush.island_area(Vec::new(), [0.0, 0.0, 1.0], km, seed))
            }
            Mode::Compress => {
                let a = brush.compress_area(Vec::new(), [0.0, 0.0, 1.0], km);
                HeldSpec::Compress([a.target_m, a.curve, a.feather_km])
            }
            Mode::Tilt => {
                let a = brush.tilt_area(Vec::new(), [0.0, 0.0, 1.0], km, seed);
                HeldSpec::Tilt(
                    [a.angle, a.direction, a.height_m, a.erosion],
                    a.particles,
                    seed,
                )
            }
            _ => HeldSpec::mountains(brush, km, seed),
        }
    }

    /// The radius of the line, in radians. A basin has no radius.
    fn radius(&self) -> Option<f64> {
        match self {
            HeldSpec::Ridge(spec) => Some(spec.radius),
            HeldSpec::Trench(spec) => Some(spec.radius),
            HeldSpec::Basin(_)
            | HeldSpec::Mountains(..)
            | HeldSpec::Island(..)
            | HeldSpec::Compress(..)
            | HeldSpec::Tilt(..) => None,
        }
    }
}

/// The parts of `plan` from `LinePlan::pieces`, with `RIDGE_PIECE_TEXELS`
/// texels at most, each as a plan of its own. `line` gives the line of a
/// plan. With `complete`, each plan of the line comes from the line with all
/// its points.
fn line_pieces<P: Clone + std::ops::Deref<Target = LinePlan>>(
    plan: &P,
    line: fn(&mut P) -> &mut LinePlan,
    complete: bool,
) -> impl Iterator<Item = Box<P>> + '_ {
    let parts = plan.pieces(RIDGE_PIECE_TEXELS, complete).into_iter();
    parts.map(move |part| {
        let mut piece = plan.clone();
        *line(&mut piece) = part;
        Box::new(piece)
    })
}

/// Sends the ground of `map` to the GPU in each rectangle of `touched`, and
/// empties `touched`. While a stroke runs, `map` holds the ground from
/// before the stroke.
fn restore(map: &Heightmap, link: &Link, tag: MapKey, touched: &mut [Option<TexelRect>; FACES]) {
    for (face, rect) in touched.iter_mut().enumerate() {
        let Some(rect) = rect.take() else { continue };
        let mut data = Vec::new();
        map.read_rect(face, rect, &mut data);
        let face = face as u32;
        link.push(tag, Op::Upload { face, rect, data });
    }
}

pub struct Globe {
    /// The heightmap that the brush paints. During a stroke, the GPU
    /// texture is ahead of it. The texels come back when the stroke ends.
    pub map: Heightmap,
    /// The raster layer of `map`. `None`: the brush paints no raster layer,
    /// and `map` is an empty heightmap that the project does not hold.
    raster: Option<RasterId>,
    /// The values of `map` are heights in meters, so it has a sea and
    /// rivers.
    height: bool,
    /// The raster layers of the world.
    layers: Vec<Layer>,
    /// The image layers of the world.
    images: Vec<image::ImageLayer>,
    /// The visible layers in draw order, from the bottom. `None`: the globe
    /// draws `map` as one layer.
    stack: Option<Vec<StackItem>>,
    /// The vector layers with a raster mask.
    raster_masks: Vec<(LayerId, RasterMask)>,
    /// The vector layers with a markers mask whose point layer is visible.
    marker_masks: Vec<LayerId>,
    /// The vector layers that draw from tiles.
    vector_tiles: Vec<LayerId>,
    /// The GPU has the tiles of the rock overlay.
    rock_tiles: bool,
    /// The extent of a map. The globe shades the ground outside it.
    pub extent: Option<GpuExtent>,
    /// The raster layers of the masks of the map frames.
    frame_mask_rasters: Vec<RasterId>,
    /// The raster layers and the image layers that the map frames draw.
    map_rasters: (Vec<RasterId>, Vec<ImageId>),
    /// The raster layer that the brush paints after the stroke or the
    /// import that runs.
    pending: Option<Option<RasterId>>,
    /// The brush paints no raster layer while the app shows another
    /// workspace. This is the layer that the brush paints after `wake`.
    resting: Option<Option<RasterId>>,
    /// The count of the heightmaps that the GPU got.
    generations: u64,
    /// The full heightmap of `map` on the GPU. `None`: the GPU holds none.
    full: Option<MapKey>,
    /// The GPU got each texel of `map` one time after `full` changed.
    full_loaded: bool,
    /// The largest face size of a reduced copy.
    display_cap: u32,
    /// The memory of the GPU for the reduced copies, in bytes.
    pub display_budget: u64,
    /// The count of the sets of reduced copies before this one.
    epoch: u64,
    /// The app wants the brush to paint `map`.
    paint_wanted: bool,
    /// The GPU has the channel map of the layer that the brush paints, for
    /// the picture.
    channels_sent: bool,
    /// The stroke test that starts after the brush has its raster layer.
    test_wanted: Option<stroke_test::Kind>,
    /// The face size of the empty heightmap, and of a raster layer that the
    /// app makes with no choice of the user.
    new_face_size: usize,
    /// The largest face size that the device can show.
    max_face_size: usize,
    pub view: GlobeView,
    pub flat: FlatView,
    /// The view that the canvas shows.
    pub world_view: WorldView,
    pub nav: Nav,
    /// The canvas in screen points. Set by the canvas each frame.
    pub rect: Rect,
    /// The format of the render target. `None`: no wgpu renderer draws the UI.
    pub format: Option<wgpu::TextureFormat>,
    pub tool: Tool,
    /// The brush can paint `map`. It is false while the brush waits for
    /// another raster layer.
    pub paintable: bool,
    pub preview: Preview,
    pub brush: BrushSettings,
    pub line: LineSettings,
    /// The line tool can draw: the selected layer is a visible line layer.
    pub lineable: bool,
    /// The height layer that the terrain fit of the line tool follows: the
    /// first height layer that the globe holds.
    pub fit_layer: Option<RasterId>,
    /// The polygon tool can draw: the selected layer is a visible polygon
    /// layer.
    pub fillable: bool,
    /// The point tool can place: the selected layer is a visible point
    /// layer.
    pub pointable: bool,
    /// The selected vector layer that the line tool, the polygon tool, or
    /// the point tool edits.
    pub draw_layer: Option<LayerId>,
    /// The snap settings of the tools that edit vector layers.
    pub snap: SnapSettings,
    /// The snap targets of the visible vector layers.
    vectors: Option<Arc<Targets>>,
    /// The snap targets of the color stops of the raster layers that the
    /// globe draws, while the line tool or the polygon tool is the tool.
    stops: Vec<(StopKey, Arc<StopTargets>)>,
    /// The snap targets of the vector layers and of the color stops.
    targets: Option<Arc<Targets>>,
    /// The stroke of the line or polygon tool while the pen is down.
    line_stroke: Option<LineStroke>,
    /// The last stroke of the line or polygon tool, for the layer.
    line_done: Option<LineStroke>,
    /// The position of the pen of the point tool while it is down. It is
    /// `None` while the pen is off the world.
    point_press: Option<Option<V3>>,
    /// The last point that the point tool placed, for the layer.
    point_done: Option<PlacedPoint>,
    /// The press of the Measure tool that can be a tap.
    pub measure_press: crate::measure::TapPress,
    /// The press of the Select tool.
    pub select_press: select::SelectPress,
    /// The state of the Vertex tool.
    pub vertex: vertex::VertexTool,
    pub section: section::Section,
    /// A box drag makes a map from a region. The press of the Select tool
    /// reads the drag.
    pub region: bool,
    /// The last tap of the Measure tool: its screen position and the place
    /// under it.
    measure_tap: Option<(Pos2, V3)>,
    /// The radius of the world, in kilometers. Set by the canvas each frame.
    pub world_km: f64,
    /// The seed of the world. Set by the canvas each frame.
    pub world_seed: u32,
    /// The wind and the rain shadow of the world. Set by the canvas each
    /// frame.
    pub world_rain: Rain,
    /// The layers of the folds mode. Set by the canvas each frame.
    pub folds_rock: RockSet,
    /// What the uplift and range modes do to the rock. Set by the canvas each
    /// frame.
    pub strata_rock: StrataRock,
    pub input: BrushInput,
    pub pen: Pen,
    /// The next press on the globe picks the flatten level.
    pub pick_level: bool,
    pub stats: Stats,
    /// The brush debug panel is open.
    pub debug: bool,
    /// The cards of the iPad layout are glass. If not, they have a plain
    /// fill.
    pub glass: bool,
    /// The text of the last stroke test.
    pub test_report: Option<String>,
    /// The text of the last zoom test.
    pub zoom_report: Option<String>,
    /// The changed texels that wait for the full heightmap on the GPU.
    pub uploads: Uploads,
    link: Link,
    events: mpsc::Receiver<Event>,
    /// A command buffer failed on the GPU. The brush no longer runs.
    gpu_failed: bool,
    /// Pen input that waits for the stroke before it.
    inputs: VecDeque<Input>,
    /// The pen went down while the stroke before it finished or before the
    /// shaders were ready, and the samples until the pen goes up do nothing.
    refused: bool,
    /// The last press with a brush whose shaders were not ready.
    attempt: Option<shaders::Attempt>,
    /// The mode and the time of a press that found no room for the types of
    /// the rock set.
    rock_full: Option<(Mode, Instant)>,
    /// The card of the shaders shows after this time.
    pub compile_show: std::time::Duration,
    /// The work of a stroke after the pen goes up shows after this time, so
    /// a short wait for the texels shows nothing.
    pub finish_show: std::time::Duration,
    stroke: Option<Active>,
    backlog: Backlog,
    strokes: u64,
    test: Option<StrokeTest>,
    zoom_test: Option<ZoomTest>,
    rivers: Rivers,
    eroder: Eroder,
    /// The id of the last stroke that grew in steps, and the places and the
    /// seconds of each of its steps.
    pen_steps: (u64, Vec<(Vec<PenPlace>, f64)>),
    basiner: Basiner,
    /// The worker of the island chain brush.
    islander: Islander,
    /// The worker of the Mountains brush and of the Island brush.
    mountaineer: Painter,
    /// The worker of the folds brush.
    folder: Folder,
    /// The elevation range of `map` that the brush and the rivers follow.
    range: Elevation,
    /// The newest channel map that went to the GPU.
    channels: Option<Arc<ChannelMap>>,
    /// The window of small rivers that the view asks for.
    chosen: Option<Window>,
    /// The newest window of small rivers that went to the GPU.
    window: Option<Arc<ChannelWindow>>,
    /// The import that runs.
    import: Option<Job>,
    /// The raster layer of the import.
    import_target: Option<RasterId>,
    /// The result of the last import, until the UI takes it.
    import_result: Option<ImportResult>,
    /// The import that runs opens a fit at its end.
    import_fit: bool,
    /// The fit that is open: the raster layer, which holds the levels of the
    /// image in an open stroke, and its bands from before the fit.
    fitting: Option<(RasterId, Bands)>,
    /// The fit of the layer under fit for the shader.
    fit_uniform: Option<level_fit::FitUniform>,
    /// The export that runs.
    export: Option<export::Job>,
    /// The result of the last export, until the UI takes it.
    export_result: Option<ExportResult>,
    edits: u64,
    memory_undo: bool,
    /// The smooth levels on the CPU of the heightmaps on the GPU that the
    /// globe draws, made when `shown_field` asks for them. A change of a
    /// heightmap removes them.
    fields: Mutex<Vec<(MapKey, Arc<Pyramid>)>>,
    /// The detail maps of the raster layers in the map frames and in the
    /// view.
    details: detail::Details,
    /// The grid of the view, for the place of the view that made it.
    view_grid: Option<(ViewPlace, Arc<detail::Grid>)>,
}

/// The place of the view on the screen, for the grid of the view.
#[derive(Clone, Copy, PartialEq)]
struct ViewPlace {
    world_view: WorldView,
    globe: GlobeView,
    flat_center: vale_sphere::Point,
    flat_zoom: f64,
    spec: vale_sphere::ProjectionSpec,
    rect: Rect,
    pixels_per_point: f32,
}

/// What the snap targets of the color stops of a raster layer come from.
#[derive(Clone, Debug, PartialEq)]
struct StopKey {
    id: RasterId,
    key: MapKey,
    edits: u64,
    levels: Vec<f64>,
    smoothing: Smoothing,
    sea: Option<(f64, f64)>,
}

impl Default for Globe {
    fn default() -> Globe {
        Globe::with_face_size(FACE_SIZE)
    }
}

impl Globe {
    pub fn with_face_size(face_size: usize) -> Globe {
        let (link, events) = Link::new();
        let map = Heightmap::new(face_size, start_level(Elevation::default()));
        let mut globe = Globe {
            rivers: Rivers::new(&map, false),
            eroder: Eroder::new(false),
            pen_steps: (0, Vec::new()),
            basiner: Basiner::new(false),
            islander: Islander::new(false),
            mountaineer: Painter::new(false),
            folder: Folder::new(false),
            range: Elevation::default(),
            channels: None,
            chosen: None,
            window: None,
            map,
            raster: None,
            height: true,
            layers: Vec::new(),
            images: Vec::new(),
            stack: None,
            raster_masks: Vec::new(),
            marker_masks: Vec::new(),
            vector_tiles: Vec::new(),
            rock_tiles: false,
            extent: None,
            frame_mask_rasters: Vec::new(),
            map_rasters: (Vec::new(), Vec::new()),
            pending: None,
            resting: None,
            generations: 0,
            full: None,
            full_loaded: false,
            display_cap: DISPLAY_CAP,
            display_budget: DISPLAY_BUDGET,
            epoch: 0,
            paint_wanted: true,
            line: LineSettings::default(),
            lineable: false,
            fit_layer: None,
            fillable: false,
            pointable: false,
            draw_layer: None,
            snap: SnapSettings::default(),
            vectors: None,
            stops: Vec::new(),
            targets: None,
            line_stroke: None,
            line_done: None,
            point_press: None,
            point_done: None,
            measure_press: Default::default(),
            select_press: Default::default(),
            vertex: Default::default(),
            section: Default::default(),
            region: false,
            measure_tap: None,
            channels_sent: false,
            test_wanted: None,
            new_face_size: face_size,
            max_face_size: usize::MAX,
            view: GlobeView::centered(15.0, 25.0),
            flat: FlatView::default(),
            world_view: WorldView::default(),
            // An Android phone can have a stylus, and only a stylus has a force.
            nav: Nav::new(cfg!(target_os = "ios") && crate::projects::phone()),
            rect: Rect::ZERO,
            format: None,
            tool: Tool::default(),
            paintable: true,
            preview: Preview::default(),
            brush: BrushSettings::default(),
            world_km: 6371.0,
            world_seed: 0,
            world_rain: Rain::default(),
            folds_rock: RockSet::default(),
            strata_rock: StrataRock::default(),
            input: BrushInput::default(),
            pen: Pen::default(),
            pick_level: false,
            stats: Stats::new(face_size as u32),
            debug: false,
            glass: true,
            test_report: None,
            zoom_report: None,
            uploads: Uploads::default(),
            link,
            events,
            gpu_failed: false,
            inputs: VecDeque::new(),
            refused: false,
            attempt: None,
            rock_full: None,
            compile_show: shaders::COMPILE_SHOW,
            finish_show: FINISH_SHOW,
            stroke: None,
            backlog: Backlog::default(),
            strokes: 0,
            test: None,
            zoom_test: None,
            import: None,
            import_target: None,
            import_result: None,
            import_fit: false,
            fitting: None,
            fit_uniform: None,
            export: None,
            export_result: None,
            edits: 0,
            memory_undo: true,
            fields: Mutex::default(),
            details: detail::Details::default(),
            view_grid: None,
        };
        globe.begin_full();
        globe
    }

    /// Replaces the heightmap on the globe with an empty one of this face
    /// size. The band limits and the ramp stay. A raster layer that the app
    /// makes with no choice of the user also gets this face size. Call this
    /// while the globe shows no raster layer.
    pub fn set_face_size(&mut self, face_size: usize) {
        self.new_face_size = face_size;
        let bands = std::mem::take(&mut self.map.bands);
        let range = Elevation {
            min: bands.min(),
            max: bands.max(),
        };
        let level = match range.is_valid() && self.height {
            true => start_level(range),
            false => self.map.base(),
        };
        let mut map = Heightmap::new(self.new_face_size, level);
        map.bands = bands;
        self.set_map(map);
    }

    /// The face size of `set_face_size`.
    pub fn new_face_size(&self) -> usize {
        self.new_face_size
    }

    /// The largest face size that the device can show.
    pub fn max_face_size(&self) -> usize {
        self.max_face_size
    }
}

#[cfg(test)]
mod tests;
