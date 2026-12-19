//! The globe workspace: the layers of the world on a globe that you rotate,
//! and the raster layer that you paint.

use std::collections::VecDeque;
use std::f64::consts::{FRAC_PI_2, PI};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, mpsc};
use std::time::Instant;

use eframe::egui::{Pos2, Rect, Vec2};
use eframe::egui_wgpu::{self, wgpu};
use vale_store::{
    BlendMode, Hillshade, ImageId, LayerId, LonLat, RasterDisplay, RasterId, Smoothing, Uuid,
};
use vale_terrain::{
    AbyssalStroke, Bands, BasinLine, BasinSpec, ChannelMap, ChannelWindow, Elevation, ErodeBrush,
    ErodeStep, FACES, Heightmap, HotspotLine, IslandLine, LinePlan, MarginPlan, MarginStroke, Mode,
    PlateauStroke, Pyramid, Rain, RangeLine, Ridge, RidgeLine, ScarpStroke, SeamountStroke, Stamp,
    TexelRect, Trench, TrenchLine, TrenchSide, Window, WindowHeights, hotspot_windows,
    margin_window, max_level, reduced_cap, reduced_face_size, trench_window,
};

pub mod area;
pub mod basin;
pub mod brush;
pub mod combine;
#[cfg(test)]
mod detail_tests;
pub mod erode;
pub mod export;
pub mod fit;
pub mod image;
pub mod import;
pub mod island;
pub mod islands;
pub mod level_fit;
pub mod line;
pub mod mask;
pub mod merge;
pub mod mountains;
pub mod polygon;
pub mod region;
pub mod reshape;
pub mod rivers;
pub mod select;
pub mod shapes;
pub mod snap;
pub mod split;
pub mod stats;
pub mod stops;
pub mod stroke_group;
pub mod stroke_test;
pub mod sweep;
pub mod symbol;
pub mod thumbnail;
pub mod vector;
pub mod vertex;
pub mod vtiles;
pub mod zoom_test;

pub use vale_globe::frame::{FrameDraw, FrameItem, FramePlace, Look, MAX_RUNS, RasterLook};
pub use vale_globe::{compile, detail, edges, flat, gpu, math, nav, preview, view};
pub use vale_shell::backdrop;

use crate::extent::GpuExtent;
use crate::pen::Pen;
use basin::Basiner;
use brush::{
    AreaPaint, Backlog, BrushSettings, FRAME_PASSES, FRAME_TEXELS, STAMP_SPACING, Sample, Stroke,
    plan_texels, set_world,
};
use combine::PolygonMode;
pub use detail::DetailRequest;
use erode::{Eroder, Ground, Lift, brush_window, erode_window, near_side, range_window};
use export::{ExportError, ExportResult, RasterExport};
use flat::FlatView;
use gpu::{
    Capture, Captured, Changes, Draw, Event, Frame, GlobeCallback, Group, ImageKey, Job as GpuJob,
    LayerKey, LineOp, Link, MapKey, MapKind, Op, Pass, SeaOp, TargetId, Uniforms, Uploads,
    VectorShapes,
};
use import::{ImportResult, Job, Source, Step};
use island::{Painter, ReliefArea};
use islands::{ChainErosion, Islander};
use line::LineSettings;
use math::{V3, angle, cross, dot, length, normalize};
use mountains::Step as MountainStep;
use nav::Nav;
use preview::{Preview, band_uniforms, line_uniforms};
use rivers::{Rivers, choose_window};
use snap::{Highlight, Run, SnapSettings, Targets, Tracer};
use stats::Stats;
use stops::{Lod, StopTargets, coast_of, sea_of};
use stroke_test::StrokeTest;
use view::{Camera, GlobeView};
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

/// The rate of the erode steps of one uplift stamp, for an erosion setting
/// of 1 and a brush radius of 16 cells.
const UPLIFT_ERODE_RATE: f64 = 12.0;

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
/// builds: Mountains, Island, or Compress.
fn builds_area(mode: Mode) -> bool {
    matches!(mode, Mode::Mountains | Mode::Island | Mode::Compress)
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
        _ => ReliefArea::Mountains(brush.mountains_area(rings, anchor, km, seed)),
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
    /// The window of the brush. `None`: the stroke works on the cells of the
    /// view.
    window: Option<Window>,
}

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
            let range = (brush.erosion > 0.0).then(Ranging::default);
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
            let spec = brush.trench_spec(radius, km, seed);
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

/// The held area of the Mountains, Island, or Compress mode. While the pen
/// paints, the area with the band of the stroke so far goes to the worker,
/// and the texels of each build go to the GPU. Each later stroke changes the
/// same area, until it is applied or discarded. An applied island erodes.
struct Mountaining {
    /// `Mode::Mountains`, `Mode::Island`, or `Mode::Compress`.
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
/// lays and erodes the chain, and its texels go to the GPU.
struct Islanding {
    line: IslandLine,
    /// The place of each point of the line.
    points: Vec<V3>,
    /// The erosion setting and the branching setting at the start of the
    /// stroke.
    amount: f64,
    branching: f64,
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
    Seamounts(SeamountStroke),
    Abyssal(AbyssalStroke),
    Margin(MarginStroke),
    Plateau(PlateauStroke),
    Scarp(ScarpStroke),
}

/// A seamounts, abyssal hills, margin, plateau, or scarp stroke. Its stamps
/// make plans of their own, and they do not go to the backlog.
struct SeaStroke {
    brush: SeaBrush,
    /// The plans that wait for the GPU, each with the time of its pen
    /// sample.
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
                SeaBrush::Seamounts(SeamountStroke::new(brush.seamount_spec(km, seed), n))
            }
            Mode::AbyssalHills => {
                let spec = brush.abyssal_spec(km, seed);
                SeaBrush::Abyssal(AbyssalStroke::new(spec, n, brush.elevation))
            }
            Mode::Margin => SeaBrush::Margin(MarginStroke::new(brush.margin_spec(km, seed), n)),
            Mode::Plateau => SeaBrush::Plateau(PlateauStroke::new(brush.plateau_spec(km, seed), n)),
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
            let plan = match &mut self.brush {
                SeaBrush::Seamounts(stroke) => {
                    let plan = stroke.stamp(map, center, radius, hardness, flow);
                    (!plan.is_empty()).then(|| SeaOp::Seamounts(Box::new(plan)))
                }
                SeaBrush::Abyssal(stroke) => {
                    let plan = stroke.stamp(center, radius, hardness, flow);
                    (!plan.is_empty()).then(|| SeaOp::Abyssal(Box::new(plan)))
                }
                SeaBrush::Plateau(stroke) => {
                    let plan = stroke.stamp(map, center, radius, hardness, flow);
                    (!plan.is_empty()).then(|| SeaOp::Plateau(Box::new(plan)))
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

    /// Whether a stamp waits for its plan.
    fn waiting(&self) -> bool {
        matches!(&self.brush, SeaBrush::Margin(stroke) if stroke.is_waiting())
    }
}

/// The number of texels in the rectangles of a plan.
fn rect_texels(rects: &[Option<TexelRect>; FACES]) -> u64 {
    let rects = rects.iter().flatten();
    rects.map(|r| ((r.x1 - r.x0) * (r.y1 - r.y0)) as u64).sum()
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
    /// `Some`: the stroke is an ocean ridge, range, hotspot track, or trench
    /// stroke.
    ridge: Option<Ridging>,
    /// `Some`: the stroke paints the area of a basin or draws a river.
    basin: Option<Basining>,
    /// `Some`: the stroke is an island chain stroke.
    island: Option<Islanding>,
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
    /// The height, the plateau, the basins, the valleys, and the variance of
    /// the Mountains mode, and the seed.
    Mountains([f64; 5], u32),
    /// The height and the follow setting of the Island mode, and the seed.
    Island([f64; 2], u32),
    /// The target, the curve, and the feather of the Compress mode.
    Compress([f64; 3]),
}

impl HeldSpec {
    /// The settings of the held area of the Mountains mode with this brush,
    /// on a world of `km` kilometers with this seed.
    fn mountains(brush: &BrushSettings, km: f64, seed: u32) -> HeldSpec {
        let a = brush.mountains_area(Vec::new(), [0.0, 0.0, 1.0], km, seed);
        HeldSpec::Mountains(
            [a.height_m, a.plateau, a.basins, a.valleys, a.variance],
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
            | HeldSpec::Compress(..) => None,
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

/// The distance between two teeth of the axis of a trench, and the width
/// and the height of a tooth, in screen points.
const TOOTH_SPACING: f32 = 28.0;
const TOOTH_WIDTH: f32 = 11.0;
const TOOTH_HEIGHT: f32 = 8.0;

/// The held area of an area mode in screen points, the band of an Add
/// stroke while the pen is down, and the rivers of a basin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaPreview {
    /// The rings of the area. Each ring closes.
    pub outline: Vec<Vec<Pos2>>,
    /// The rings of the band of an Add stroke. Each ring closes.
    pub band: Vec<Vec<Pos2>>,
    /// The rivers of a basin, with the river that the pen draws.
    pub rivers: Vec<Vec<Pos2>>,
}

/// The axis of a trench in screen points: its outline, and its teeth.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrenchAxis {
    /// The line with each tooth in it: along the line to the start of the
    /// base of a tooth, out to its tip, back to the end of its base, and on
    /// along the line. One stroke draws the line and the teeth.
    pub outline: Vec<Pos2>,
    /// Each tooth: the start and the end of its base, and its tip.
    pub teeth: Vec<[Pos2; 3]>,
}

/// The axis of a trench along a line in screen points, with the teeth on
/// its left side seen along the line, or on its right side. The base of a
/// tooth is the chord of the line between two places `TOOTH_WIDTH` apart
/// along it, and the tip is square to the middle of that chord.
fn toothed(line: &[Pos2], left: bool) -> TrenchAxis {
    // The distance along the line at each point.
    let mut along = Vec::with_capacity(line.len());
    let mut total = 0.0;
    for (i, &p) in line.iter().enumerate() {
        if i > 0 {
            total += line[i - 1].distance(p);
        }
        along.push(total);
    }
    let at = |d: f32| {
        let i = along.partition_point(|&a| a <= d).clamp(1, line.len() - 1);
        let (a, b) = (line[i - 1], line[i]);
        let length = along[i] - along[i - 1];
        let t = if length > 1e-3 {
            (d - along[i - 1]) / length
        } else {
            0.0
        };
        a + (b - a) * t.clamp(0.0, 1.0)
    };
    let half = TOOTH_WIDTH / 2.0;
    let mut axis = TrenchAxis::default();
    let mut next = TOOTH_SPACING / 2.0;
    let mut point = 0;
    while point < line.len() {
        if line.len() > 1 && next + half <= total && along[point] > next - half {
            let (start, end) = (at(next - half), at(next + half));
            let chord = end - start;
            let d = chord / chord.length().max(1e-3);
            // The y axis of the screen points down, so the left side of a
            // direction is a turn against the clock.
            let side = if left {
                Vec2::new(d.y, -d.x)
            } else {
                Vec2::new(-d.y, d.x)
            };
            let tip = start + chord * 0.5 + side * TOOTH_HEIGHT;
            axis.outline.extend([start, tip, end]);
            axis.teeth.push([start, end, tip]);
            // The points under the base of the tooth leave the outline.
            while point < line.len() && along[point] < next + half {
                point += 1;
            }
            next += TOOTH_SPACING;
            continue;
        }
        axis.outline.push(line[point]);
        point += 1;
    }
    axis
}

fn union(a: Option<TexelRect>, b: TexelRect) -> TexelRect {
    match a {
        Some(a) => TexelRect {
            x0: a.x0.min(b.x0),
            y0: a.y0.min(b.y0),
            x1: a.x1.max(b.x1),
            y1: a.y1.max(b.y1),
        },
        None => b,
    }
}

/// One visible layer of the world, for the draw order of the globe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StackItem {
    /// A raster layer, how much it hides the layers below it, from 0 to 1,
    /// how it colors its values, how it smooths them by the scale, and
    /// whether it shows its rivers and the lines of its stops.
    Raster {
        id: RasterId,
        opacity: f32,
        display: RasterDisplay,
        smoothing: Smoothing,
        /// The hillshade. It is off for a layer that is not a height layer.
        hillshade: Hillshade,
        rivers: bool,
        lines: bool,
        /// How the layer mixes with the layers below it.
        blend: BlendMode,
    },
    /// An image layer, how much it hides the layers below it, from 0 to 1,
    /// on top of the alpha of each pixel, and how it mixes with them.
    Image {
        id: ImageId,
        opacity: f32,
        blend: BlendMode,
    },
    Vector(LayerId),
}

/// One visible layer of the picture of the globe.
pub enum PictureLayer<'a> {
    /// The heightmap and the opacity of a raster layer.
    Raster(&'a Heightmap, f32),
    Vector(LayerId),
}

/// One thing that the canvas paints for the globe, from the bottom.
pub enum Paint {
    /// A pass of the GPU.
    Callback(GlobeCallback),
    /// The shapes of a vector layer.
    Vector(LayerId),
    /// A vector layer with a raster mask or a markers mask: its fills and
    /// its strokes go through the GPU, which cuts them to the pixels inside
    /// the value range of the raster, or outside the holes of the markers.
    /// Its other shapes go above them.
    Masked(LayerId, MaskedPass),
}

/// The mask of a vector layer from the values of a raster layer: the
/// pixels where the raster layer has a value from `min` up to `max`, in the
/// units of the raster. `None` is no limit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RasterMask {
    pub raster: RasterId,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// The distance in points that the mask grows by. A negative offset
    /// shrinks it.
    pub offset: f32,
    /// How the raster layer smooths its values. The mask of a hidden
    /// raster layer follows it.
    pub smoothing: Smoothing,
}

/// The passes of a vector layer with a raster mask or a markers mask, which
/// wait for the shapes of the layer.
pub struct MaskedPass {
    frame: Arc<Frame>,
    group: Box<Group>,
}

impl MaskedPass {
    /// The pass is for a markers mask, and it waits for its holes.
    pub fn markers(&self) -> bool {
        self.group.holes.is_some()
    }

    /// Sets the holes of a markers mask: meshes as in `callback`.
    pub fn set_holes(
        &mut self,
        pixels_per_point: f32,
        meshes: Vec<(Rect, eframe::egui::Mesh, f32)>,
    ) {
        if self.markers() {
            self.group.holes = Some(VectorShapes {
                pixels_per_point,
                meshes,
            });
        }
    }

    /// The callback that draws the meshes `meshes`, each with its clip
    /// rectangle in points and its alpha, cut to the mask.
    pub fn callback(
        self,
        pixels_per_point: f32,
        meshes: Vec<(Rect, eframe::egui::Mesh, f32)>,
    ) -> GlobeCallback {
        let mut group = self.group;
        group.vector = Some(VectorShapes {
            pixels_per_point,
            meshes,
        });
        GlobeCallback {
            frame: self.frame,
            job: GpuJob::Group(group),
        }
    }
}

/// The reduced copy of a raster layer on the GPU. The globe draws it.
struct DisplayCopy {
    key: MapKey,
    /// The changed texels that wait for the copy.
    uploads: Uploads,
    /// The copy got each texel one time. The globe does not draw a copy
    /// before that.
    loaded: bool,
}

impl DisplayCopy {
    /// The number of texels of the heightmap along one side of a texel of
    /// the copy.
    fn factor(&self, map: &Heightmap) -> usize {
        let factor = map.face_size().div_ceil(self.key.face_size as usize);
        factor.max(1).next_power_of_two()
    }

    /// Adds the changes of the heightmap of the layer.
    fn add(&mut self, map: &Heightmap, changes: &Changes, budget: usize) {
        let factor = self.factor(map);
        if changes.reset {
            let side = self.key.face_size as usize;
            let all = TexelRect {
                x0: 0,
                y0: 0,
                x1: side,
                y1: side,
            };
            self.uploads.restart();
            for face in 0..FACES {
                self.uploads.add(face, all, factor, budget, true);
            }
        } else {
            for &(face, rect) in &changes.rects {
                self.add_rect(map, face, rect, budget);
            }
        }
    }

    /// Adds changed texels of the heightmap of the layer.
    fn add_rect(&mut self, map: &Heightmap, face: usize, rect: TexelRect, budget: usize) {
        let factor = self.factor(map);
        self.uploads
            .add(face, rect.reduced(factor), factor, budget, false);
    }
}

/// The rivers of a visible height layer that the brush does not paint.
struct LayerRivers {
    rivers: Rivers,
    /// The newest channel map of the layer.
    channels: Option<Arc<ChannelMap>>,
    /// The GPU has `channels`.
    sent: bool,
}

/// A raster layer of the world.
///
/// The brush layer has its whole heightmap in `Globe::map`. Each other
/// layer has its whole heightmap here, or only its reduced heightmap. The
/// project file then holds the tiles of the whole heightmap.
struct Layer {
    id: RasterId,
    height: bool,
    /// Texels on one edge of a face of the whole heightmap.
    face_size: usize,
    /// The whole heightmap. `None`: the brush paints the layer, or the
    /// project file holds the tiles.
    full: Option<Heightmap>,
    /// The heightmap at a face size of `DISPLAY_CAP` or less, for a layer
    /// with a larger face. The picture, the rivers, and the readout of a
    /// layer that the brush does not paint come from it. `None`: the whole
    /// heightmap is not larger, and it does that work.
    reduced: Option<Heightmap>,
    /// `Some`: the layer is visible.
    copy: Option<DisplayCopy>,
    /// The copy before `copy`. The globe draws it until `copy` has each
    /// texel.
    old_copy: Option<MapKey>,
    /// `Some`: the layer is a visible height layer that the brush does not
    /// paint.
    rivers: Option<LayerRivers>,
    /// The number of the texels, from `detail::next_edits`.
    edits: u64,
}

/// The number of texels of a heightmap along one side of a texel of its
/// reduced heightmap.
fn reduction(face_size: usize, reduced: &Heightmap) -> usize {
    let factor = face_size.div_ceil(reduced.face_size());
    factor.max(1).next_power_of_two()
}

/// The smooth levels of a copy of `map` on the GPU with a face of
/// `face_size` texels. The copy has the texels that `Uploads::send` sends.
fn copy_pyramid(map: &Heightmap, face_size: u32) -> Pyramid {
    let factor = map.face_size().div_ceil(face_size as usize).max(1);
    let factor = factor.next_power_of_two();
    if factor == 1 {
        return Pyramid::new(map);
    }
    let mut copy = Heightmap::new(face_size as usize, map.base());
    copy.set_undo_steps(false);
    let mut data = Vec::new();
    for (face, rect) in map.allocated_rects() {
        let rect = rect.reduced(factor);
        data.clear();
        map.read_reduced(face, rect, factor, &mut data);
        copy.store_rect(face, rect, &data);
    }
    Pyramid::new(&copy)
}

/// The reduced heightmap of a whole heightmap with a face larger than
/// `DISPLAY_CAP`.
pub fn reduce_map(full: &Heightmap) -> Heightmap {
    let size = reduced_face_size(full.face_size() as u32, DISPLAY_CAP) as usize;
    let mut reduced = Heightmap::new(size, full.base());
    reduced.set_undo_steps(false);
    reduced.bands = full.bands.clone();
    let factor = reduction(full.face_size(), &reduced);
    let mut data = Vec::new();
    for (face, rect) in full.allocated_rects() {
        let rect = rect.reduced(factor);
        data.clear();
        full.read_reduced(face, rect, factor, &mut data);
        reduced.store_rect(face, rect, &data);
    }
    reduced.clear_changes();
    reduced
}

/// The texels of a reduced heightmap under one tile of the whole heightmap,
/// with their rectangle. `pixels` has the tile row by row, with `tile` texels
/// in a row. `None`: each texel of the tile has the level `base`. The whole
/// heightmap has `face_size` texels along one side of a face, and a reduced
/// texel is the mean of `factor` by `factor` of them.
pub fn reduce_tile(
    pixels: Option<&[u16]>,
    base: u16,
    tile: usize,
    face_size: usize,
    factor: usize,
    column: usize,
    row: usize,
) -> Option<(TexelRect, Vec<u16>)> {
    let (x0, y0) = (column * tile, row * tile);
    if x0 >= face_size || y0 >= face_size {
        return None;
    }
    let (x1, y1) = ((x0 + tile).min(face_size), (y0 + tile).min(face_size));
    let rect = TexelRect { x0, y0, x1, y1 }.reduced(factor);
    let mut out = Vec::with_capacity((rect.x1 - rect.x0) * (rect.y1 - rect.y0));
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            let Some(pixels) = pixels else {
                out.push(base);
                continue;
            };
            // The mean of the texels of the face in one block.
            let (sx0, sx1) = (x * factor, ((x + 1) * factor).min(face_size));
            let (sy0, sy1) = (y * factor, ((y + 1) * factor).min(face_size));
            let mut sum = 0u64;
            for sy in sy0..sy1 {
                let at = (sy - y0) * tile;
                let texels = &pixels[at + sx0 - x0..at + sx1 - x0];
                sum += texels.iter().map(|level| u64::from(*level)).sum::<u64>();
            }
            let count = ((sx1 - sx0) * (sy1 - sy0)) as u64;
            out.push(((sum + count / 2) / count) as u16);
        }
    }
    Some((rect, out))
}

impl Layer {
    fn new(id: RasterId, height: bool, face_size: usize) -> Layer {
        Layer {
            id,
            height,
            face_size,
            full: None,
            reduced: None,
            copy: None,
            old_copy: None,
            rivers: None,
            edits: detail::next_edits(),
        }
    }

    /// The heightmap of the picture of the layer. `brush` is the heightmap
    /// that the brush paints.
    fn display<'a>(&'a self, brush: &'a Heightmap) -> &'a Heightmap {
        let own = self.reduced.as_ref().or(self.full.as_ref());
        own.unwrap_or(brush)
    }

    /// Takes the changes of the whole heightmap of the layer to its reduced
    /// heightmap, to its copy on the GPU, and to its rivers. `brush` is the
    /// heightmap that the brush paints, if that is the whole heightmap of
    /// this layer.
    fn changed(&mut self, brush: Option<&Heightmap>, changes: &Changes, budget: usize) {
        if changes.reset || !changes.rects.is_empty() {
            self.edits = detail::next_edits();
        }
        let Some(full) = brush.or(self.full.as_ref()) else {
            return;
        };
        let Some(reduced) = &mut self.reduced else {
            return Layer::display_changed(&mut self.copy, &mut self.rivers, full, changes, budget);
        };
        if reduced.bands != full.bands {
            reduced.bands = full.bands.clone();
        }
        if !changes.reset && changes.rects.is_empty() {
            return;
        }
        let mut display = Changes {
            reset: changes.reset,
            rects: Vec::new(),
        };
        if changes.reset {
            *reduced = reduce_map(full);
        } else {
            let factor = reduction(full.face_size(), reduced);
            let mut data = Vec::new();
            for &(face, rect) in &changes.rects {
                let rect = rect.reduced(factor);
                data.clear();
                full.read_reduced(face, rect, factor, &mut data);
                reduced.store_rect(face, rect, &data);
                display.rects.push((face, rect));
            }
        }
        Layer::display_changed(&mut self.copy, &mut self.rivers, reduced, &display, budget);
    }

    /// Takes the changes of the heightmap of the picture to the copy on the
    /// GPU and to the rivers.
    fn display_changed(
        copy: &mut Option<DisplayCopy>,
        rivers: &mut Option<LayerRivers>,
        map: &Heightmap,
        changes: &Changes,
        budget: usize,
    ) {
        if !changes.reset && changes.rects.is_empty() {
            return;
        }
        if let Some(copy) = copy {
            copy.add(map, changes, budget);
        }
        if let Some(rivers) = rivers {
            if changes.reset {
                rivers.rivers.rebuild(map);
            }
            for &(face, rect) in changes.rects.iter().filter(|_| !changes.reset) {
                rivers.rivers.update(map, face, rect);
            }
            rivers.rivers.request();
        }
    }

    /// Puts one tile of the whole heightmap from the project file into the
    /// reduced heightmap. `pixels` is `None` if the file has no such tile.
    fn restore_tile(
        &mut self,
        column: usize,
        row: usize,
        face: usize,
        pixels: Option<&[u16]>,
        budget: usize,
    ) {
        let Some(reduced) = &mut self.reduced else {
            return;
        };
        self.edits = detail::next_edits();
        let tile = reduced.tile_size();
        let factor = reduction(self.face_size, reduced);
        let base = reduced.base();
        let block = reduce_tile(pixels, base, tile, self.face_size, factor, column, row);
        let Some((rect, data)) = block else {
            return;
        };
        reduced.store_rect(face, rect, &data);
        let changes = Changes {
            reset: false,
            rects: vec![(face, rect)],
        };
        Layer::display_changed(&mut self.copy, &mut self.rivers, reduced, &changes, budget);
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
    /// Pen input that waits for the stroke before it.
    inputs: VecDeque<Input>,
    /// The pen went down while the stroke before it finished, and the
    /// samples until the pen goes up do nothing.
    refused: bool,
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
    basiner: Basiner,
    /// The worker of the island chain brush.
    islander: Islander,
    /// The worker of the Mountains brush and of the Island brush.
    mountaineer: Painter,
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
            basiner: Basiner::new(false),
            islander: Islander::new(false),
            mountaineer: Painter::new(false),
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
            region: false,
            measure_tap: None,
            channels_sent: false,
            test_wanted: None,
            new_face_size: face_size,
            max_face_size: usize::MAX,
            view: GlobeView::centered(15.0, 25.0),
            flat: FlatView::default(),
            world_view: WorldView::default(),
            nav: Nav::new(crate::projects::phone()),
            rect: Rect::ZERO,
            format: None,
            tool: Tool::default(),
            paintable: true,
            preview: Preview::default(),
            brush: BrushSettings::default(),
            world_km: 6371.0,
            world_seed: 0,
            world_rain: Rain::default(),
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
            inputs: VecDeque::new(),
            refused: false,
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

    /// The heightmap of a globe with no raster layer.
    fn empty_map(&self) -> Heightmap {
        Heightmap::new(self.new_face_size, start_level(Elevation::default()))
    }

    /// Makes the globe that of a new world: no raster layer, an empty
    /// heightmap with no undo step, and the first views.
    pub fn clear(&mut self) {
        self.details.clear();
        self.layers.clear();
        self.images.clear();
        self.raster = None;
        self.height = true;
        self.pending = None;
        self.set_map(self.empty_map());
        self.sync_copies();
        self.view = GlobeView::centered(15.0, 25.0);
        self.flat = FlatView::default();
    }

    /// The raster layer that the brush paints.
    pub fn raster(&self) -> Option<RasterId> {
        self.raster
    }

    /// True if the values of the heightmap that the brush paints are
    /// heights in meters. The sea, the rivers, and the brush modes that
    /// need them are for such a heightmap only.
    pub fn is_height(&self) -> bool {
        self.height
    }

    fn layer(&self, id: RasterId) -> Option<&Layer> {
        self.layers.iter().find(|layer| layer.id == id)
    }

    fn layer_mut(&mut self, id: RasterId) -> Option<&mut Layer> {
        self.layers.iter_mut().find(|layer| layer.id == id)
    }

    /// Adds the whole heightmap of a raster layer. The globe draws the layer
    /// when it is in the list of `set_stack`, and the brush paints it after
    /// `activate`. `height`: the unit of the layer is the meter. Returns
    /// `false` if the device cannot show the heightmap. The globe then does
    /// not hold it.
    pub fn add_raster(&mut self, id: RasterId, mut map: Heightmap, height: bool) -> bool {
        if map.face_size() > self.max_face_size {
            return false;
        }
        self.remove_raster(id);
        map.set_undo_steps(self.memory_undo);
        let mut layer = Layer::new(id, height, map.face_size());
        if map.face_size() > DISPLAY_CAP as usize {
            layer.reduced = Some(reduce_map(&map));
        }
        layer.full = Some(map);
        self.layers.push(layer);
        true
    }

    /// Adds a raster layer with its reduced heightmap. The project file
    /// holds the tiles of the whole heightmap, which has `face_size` texels
    /// along one side of a face. `give_full` gives the whole heightmap when
    /// the brush needs it. Returns `false` if the device cannot show the
    /// whole heightmap.
    pub fn add_reduced(
        &mut self,
        id: RasterId,
        mut reduced: Heightmap,
        face_size: usize,
        height: bool,
    ) -> bool {
        if face_size > self.max_face_size {
            return false;
        }
        self.remove_raster(id);
        reduced.set_undo_steps(false);
        let mut layer = Layer::new(id, height, face_size);
        layer.reduced = Some(reduced);
        self.layers.push(layer);
        true
    }

    /// Removes the heightmap of a raster layer. If the brush paints it, a
    /// stroke or an import that runs ends with no result, and the brush then
    /// paints no raster layer.
    pub fn remove_raster(&mut self, id: RasterId) {
        if self.fitting() == Some(id) {
            self.cancel_fit();
        }
        if self.pending == Some(Some(id)) {
            self.pending = None;
        }
        if self.raster == Some(id) {
            self.pending = None;
            self.switch(None);
        }
        self.layers.retain(|layer| layer.id != id);
        if let Some(stack) = &mut self.stack {
            stack.retain(|item| !matches!(item, StackItem::Raster { id: of, .. } if *of == id));
        }
        self.set_paintable(self.paint_wanted);
    }

    /// Makes a raster layer the one that the brush paints. `None`: the
    /// brush paints no raster layer. A stroke or an import that runs ends
    /// first, and the layer changes after it. If the globe has only the
    /// reduced heightmap of the layer, the layer changes after `give_full`.
    /// Returns `false` if the globe does not hold the layer.
    pub fn activate(&mut self, id: Option<RasterId>) -> bool {
        if id == self.raster {
            self.pending = None;
        } else if id.is_some_and(|id| !self.holds(id)) {
            return false;
        } else if self.switch_blocked() || self.needs_full(id) {
            self.pending = Some(id);
        } else {
            self.switch(id);
        }
        self.set_paintable(self.paint_wanted);
        true
    }

    /// Takes the whole heightmap from the brush, while the app shows a
    /// workspace where the brush does not paint. The heightmap goes back to
    /// its raster layer, and the copy on the GPU goes away. After a save,
    /// `release_saved` takes the heightmap from the main memory.
    pub fn rest(&mut self) {
        if self.resting.is_some() {
            return;
        }
        self.resting = Some(self.pending.unwrap_or(self.raster));
        self.activate(None);
    }

    /// Gives the brush the raster layer that it painted before `rest`.
    /// If the main memory no longer has the whole heightmap of the layer,
    /// `load_request` asks for it.
    pub fn wake(&mut self) {
        let Some(id) = self.resting.take() else {
            return;
        };
        let id = id.filter(|id| self.holds(*id));
        if id.is_some() {
            self.activate(id);
        }
    }

    /// True if the GPU keeps a copy of the whole heightmap of the brush.
    pub fn has_full_copy(&self) -> bool {
        self.full.is_some()
    }

    /// True between `rest` and `wake`.
    pub fn is_resting(&self) -> bool {
        self.resting.is_some()
    }

    /// Tells the globe if the app wants the brush to paint the raster layer
    /// of the last `activate`.
    pub fn set_paintable(&mut self, paintable: bool) {
        self.paint_wanted = paintable;
        // With no heightmap for the brush, the brush paints nothing.
        self.paintable = paintable && self.pending.is_none() && self.full.is_some();
    }

    /// True while a stroke or an import of `map` is not complete.
    fn switch_blocked(&self) -> bool {
        let import = self.import.is_some() && self.import_target == self.raster;
        let fit = self.fitting.is_some();
        self.stroke.is_some() || !self.inputs.is_empty() || self.test.is_some() || import || fit
    }

    /// True if the globe does not have the whole heightmap of the layer.
    fn needs_full(&self, id: Option<RasterId>) -> bool {
        let layer = id.and_then(|id| self.layer(id));
        layer.is_some_and(|layer| layer.full.is_none())
    }

    /// The raster layer that waits for its whole heightmap from the project
    /// file, with its face size, before the brush can paint it. `None`
    /// while a stroke or an import runs.
    pub fn load_request(&self) -> Option<(RasterId, usize)> {
        let id = self.pending.flatten().filter(|_| !self.switch_blocked())?;
        let layer = self.layer(id).filter(|layer| layer.full.is_none())?;
        Some((id, layer.face_size))
    }

    /// Gives the whole heightmap of a raster layer from the project file.
    pub fn give_full(&mut self, id: RasterId, mut map: Heightmap) {
        let memory_undo = self.memory_undo;
        if let Some(layer) = self
            .layer_mut(id)
            .filter(|l| l.face_size == map.face_size())
        {
            // The reduced heightmap and its copy on the GPU already have
            // these texels.
            map.take_reset();
            map.take_dirty();
            map.set_undo_steps(memory_undo);
            layer.full = Some(map);
            self.forget_fields();
        }
        self.switch_if_idle();
    }

    /// Keeps the raster layer that the brush paints, and not the one that
    /// waits.
    pub fn cancel_activation(&mut self) {
        self.pending = None;
        self.set_paintable(self.paint_wanted);
    }

    /// True if a raster layer other than the brush layer has its whole
    /// heightmap and its reduced heightmap in memory.
    pub fn has_spare(&self) -> bool {
        let spare = |layer: &Layer| layer.full.is_some() && layer.reduced.is_some();
        self.layers.iter().any(spare)
    }

    /// Takes the whole heightmap from the main memory for each raster layer
    /// that has a reduced heightmap, that the brush does not paint, and
    /// that has no change that the project file does not hold. Call this
    /// only with a project file.
    pub fn release_saved(&mut self) {
        self.sync_maps();
        let waits = self.pending.flatten();
        for layer in &mut self.layers {
            let saved = layer.full.as_ref().is_some_and(|map| !map.has_changes());
            if saved && layer.reduced.is_some() && Some(layer.id) != waits {
                layer.full = None;
            }
        }
    }

    /// Makes the raster layer that waits the one that the brush paints,
    /// after the end of the stroke and of the import.
    fn switch_if_idle(&mut self) {
        let free = |id: &Option<RasterId>| !self.switch_blocked() && !self.needs_full(*id);
        if let Some(id) = self.pending.filter(free) {
            self.switch(id);
            self.set_paintable(self.paint_wanted);
        }
        if let Some(kind) = self.test_wanted.filter(|_| self.pending.is_none()) {
            self.test_wanted = None;
            self.start_stroke_test(kind);
        }
    }

    /// Changes the raster layer that the brush paints. A stroke that runs
    /// ends with no result.
    fn switch(&mut self, id: Option<RasterId>) {
        self.pending = None;
        let next = match id {
            Some(id) => {
                let layer = self.layer_mut(id);
                let Some((map, height)) = layer.and_then(|l| Some((l.full.take()?, l.height)))
                else {
                    return;
                };
                (map, height)
            }
            None => (self.empty_map(), true),
        };
        // The stroke has the undo entry of the old heightmap.
        self.map.cancel_stroke();
        self.sync_maps();
        let old = std::mem::replace(&mut self.map, next.0);
        let channels = self.channels.take();
        if let Some(layer) = self.raster.and_then(|id| self.layer_mut(id)) {
            layer.full = Some(old);
        }
        let last = self.raster;
        (self.raster, self.height) = (id, next.1);
        if self.import_target != id {
            self.import = None;
        }
        self.reset_state();
        self.begin_full();
        self.request_rivers();
        // The layer that the brush painted keeps its rivers.
        self.sync_rivers();
        let rivers = last.and_then(|id| self.layer_mut(id));
        if let Some(rivers) = rivers.and_then(|layer| layer.rivers.as_mut()) {
            rivers.channels = channels;
            rivers.sent = false;
        }
    }

    /// The ID of each raster layer that the globe holds.
    pub fn rasters(&self) -> Vec<RasterId> {
        self.layers.iter().map(|layer| layer.id).collect()
    }

    /// True if the list of layers has the raster layer, so the globe draws
    /// it.
    pub fn draws(&self, id: RasterId) -> bool {
        let stack = self.stack.as_deref().unwrap_or_default();
        let found =
            |item: &StackItem| matches!(item, StackItem::Raster { id: of, .. } if *of == id);
        stack.iter().any(found) && self.source(id).is_some()
    }

    /// True if the globe holds the raster layer.
    pub fn holds(&self, id: RasterId) -> bool {
        self.layer(id).is_some()
    }

    /// The whole heightmap of a raster layer. `None`: the globe does not
    /// hold the layer, or the project file holds its tiles.
    pub fn raster_map(&self, id: RasterId) -> Option<&Heightmap> {
        if self.raster == Some(id) {
            return Some(&self.map);
        }
        self.layer(id).and_then(|layer| layer.full.as_ref())
    }

    /// The whole heightmap of a raster layer. A change goes to the GPU in
    /// the next frame.
    pub fn raster_map_mut(&mut self, id: RasterId) -> Option<&mut Heightmap> {
        if self.raster == Some(id) {
            return Some(&mut self.map);
        }
        self.layer_mut(id).and_then(|layer| layer.full.as_mut())
    }

    /// The heightmap of the picture of a raster layer: the whole heightmap
    /// of a layer with a face of `DISPLAY_CAP` or less, or else the reduced
    /// heightmap.
    pub fn display_map(&self, id: RasterId) -> Option<&Heightmap> {
        Some(self.layer(id)?.display(&self.map))
    }

    /// The heightmap that the expressions read for a raster layer: the
    /// reduced heightmap of a layer with a face larger than `DISPLAY_CAP`,
    /// or else the whole heightmap. It does not change when the brush
    /// gives back the whole heightmap outside the globe workspace.
    pub fn value_map(&self, id: RasterId) -> Option<&Heightmap> {
        let reduced = self.layer(id).and_then(|layer| layer.reduced.as_ref());
        reduced.or_else(|| self.raster_map(id))
    }

    /// The reduced heightmap of each raster layer that has no whole
    /// heightmap in the main memory.
    pub fn reduced_maps(&self) -> impl Iterator<Item = (RasterId, &Heightmap)> {
        let alone = |layer: &Layer| layer.full.is_none() && Some(layer.id) != self.raster;
        let layers = self.layers.iter().filter(move |layer| alone(layer));
        layers.filter_map(|layer| Some((layer.id, layer.reduced.as_ref()?)))
    }

    /// The bands of a raster layer.
    pub fn bands_mut(&mut self, id: RasterId) -> Option<&mut Bands> {
        if self.raster == Some(id) {
            return Some(&mut self.map.bands);
        }
        let layer = self.layer_mut(id)?;
        let map = layer.full.as_mut().or(layer.reduced.as_mut())?;
        Some(&mut map.bands)
    }

    /// Replaces the reduced heightmap of a raster layer that has no whole
    /// heightmap in the main memory.
    pub fn set_reduced(&mut self, id: RasterId, mut reduced: Heightmap) {
        let budget = self.uploads.budget;
        let Some(layer) = self.layer_mut(id).filter(|layer| layer.reduced.is_some()) else {
            return;
        };
        reduced.set_undo_steps(false);
        layer.edits = detail::next_edits();
        let changes = Changes {
            reset: true,
            rects: Vec::new(),
        };
        Layer::display_changed(
            &mut layer.copy,
            &mut layer.rivers,
            &reduced,
            &changes,
            budget,
        );
        layer.reduced = Some(reduced);
    }

    /// Puts one tile of the whole heightmap of a raster layer into its
    /// reduced heightmap, after the project file got the tile back. `pixels`
    /// is `None` if the file has no such tile.
    #[tracing::instrument(name = "globe.restore_tile", skip_all)]
    pub fn restore_tile(
        &mut self,
        id: RasterId,
        face: usize,
        column: usize,
        row: usize,
        pixels: Option<&[u16]>,
    ) {
        let budget = self.uploads.budget;
        self.forget_fields();
        if let Some(layer) = self.layer_mut(id).filter(|_| face < FACES) {
            layer.restore_tile(column, row, face, pixels, budget);
        }
    }

    /// The heightmap of each raster layer that has its whole heightmap in
    /// the main memory, for a save.
    pub fn raster_maps(&mut self) -> Vec<(RasterId, &mut Heightmap)> {
        let fitting = self.fitting.as_ref().map(|(id, _)| *id);
        let shown = self.raster.filter(|id| Some(*id) != fitting);
        let shown = shown.map(|id| (id, &mut self.map));
        let layers = self.layers.iter_mut();
        let others = layers.filter_map(|layer| Some((layer.id, layer.full.as_mut()?)));
        shown.into_iter().chain(others).collect()
    }

    /// The visible layers of the picture, from the bottom: the heightmap
    /// and the opacity of each raster layer, and each vector layer.
    pub fn picture(&self) -> Vec<PictureLayer<'_>> {
        let Some(stack) = &self.stack else {
            return vec![PictureLayer::Raster(&self.map, 1.0)];
        };
        let layer = |item: &StackItem| match *item {
            StackItem::Raster { id, opacity, .. } => {
                Some(PictureLayer::Raster(self.display_map(id)?, opacity))
            }
            StackItem::Vector(id) => Some(PictureLayer::Vector(id)),
            StackItem::Image { .. } => None,
        };
        stack.iter().filter_map(layer).collect()
    }

    /// Gives its own rivers to each visible height layer that the brush
    /// does not paint, and takes them from each other layer.
    fn sync_rivers(&mut self) {
        let sync = self.rivers.sync();
        let lake_area = self.lake_area();
        for at in 0..self.layers.len() {
            let layer = &self.layers[at];
            let wanted =
                layer.height && self.shows_rivers(layer.id) && Some(layer.id) != self.raster;
            let wanted = wanted && self.format.is_some();
            if wanted == layer.rivers.is_some() {
                continue;
            }
            let rivers = wanted.then(|| {
                let mut rivers = Rivers::new(layer.display(&self.map), sync);
                rivers.set_lake_area(lake_area);
                rivers.request();
                LayerRivers {
                    rivers,
                    channels: None,
                    sent: false,
                }
            });
            self.layers[at].rivers = rivers;
        }
    }

    /// Sets the visible layers of the world in draw order, from the bottom.
    /// The globe draws each raster layer of the list with its opacity. A
    /// raster layer that is not in the list holds no memory of the GPU for
    /// the picture.
    pub fn set_stack(&mut self, stack: Vec<StackItem>) {
        let solo = self.stack.is_none();
        let rasters = |stack: &[StackItem]| -> Vec<RasterId> {
            let ids = stack.iter().filter_map(|item| match item {
                StackItem::Raster { id, .. } => Some(*id),
                StackItem::Vector(_) | StackItem::Image { .. } => None,
            });
            let mut ids: Vec<RasterId> = ids.collect();
            ids.sort();
            ids
        };
        let same = self
            .stack
            .as_ref()
            .is_some_and(|old| rasters(old) == rasters(&stack));
        self.stack = Some(stack);
        if solo && self.raster.is_none() {
            // The GPU holds no heightmap that no layer has.
            self.begin_full();
        }
        if !same {
            self.display_cap = self.first_cap();
        }
        self.sync_copies();
        self.sync_images();
        self.sync_rivers();
    }

    /// The visible layers of `set_stack`.
    pub fn stack(&self) -> Option<&[StackItem]> {
        self.stack.as_deref()
    }

    /// Sets the vector layers with a raster mask. The GPU keeps a copy of
    /// each raster layer of a mask, also of a hidden one.
    /// Draws the vector layers `ids` from their tiles, as
    /// `vtiles::VectorTiles` gives them.
    pub fn set_vector_tiles(&mut self, ids: &[LayerId]) {
        if self.vector_tiles != ids {
            self.vector_tiles = ids.to_vec();
        }
    }

    /// Plans the tiles of the vector layers under the view, as
    /// `VectorTiles::plan` does, and sends them to the GPU with a wgpu
    /// renderer.
    pub fn plan_vector_tiles(
        &mut self,
        tiles: &mut vtiles::VectorTiles,
        pixels_per_point: f32,
        block: bool,
    ) {
        let grid = self.view_grid(pixels_per_point);
        let link = self.format.map(|_| &self.link);
        tiles.plan(&grid, link, block);
    }

    /// Sets the vector layers with a markers mask whose point layer is
    /// visible.
    pub fn set_marker_masks(&mut self, layers: Vec<LayerId>) {
        self.marker_masks = layers;
    }

    pub fn set_raster_masks(&mut self, masks: Vec<(LayerId, RasterMask)>) {
        if masks == self.raster_masks {
            return;
        }
        let rasters = |masks: &[(LayerId, RasterMask)]| {
            let mut ids: Vec<RasterId> = masks.iter().map(|(_, m)| m.raster).collect();
            ids.sort();
            ids.dedup();
            ids
        };
        let same = rasters(&masks) == rasters(&self.raster_masks);
        self.raster_masks = masks;
        if !same {
            self.display_cap = self.first_cap();
            self.sync_copies();
        }
    }

    /// Sets the raster layers of the masks of the map frames. The GPU keeps
    /// a copy of each, also of a hidden one.
    pub fn set_frame_mask_rasters(&mut self, mut rasters: Vec<RasterId>) {
        rasters.sort();
        rasters.dedup();
        if rasters == self.frame_mask_rasters {
            return;
        }
        self.frame_mask_rasters = rasters;
        self.display_cap = self.first_cap();
        self.sync_copies();
    }

    /// Sets the raster layers and the image layers that the map frames
    /// draw. The GPU keeps a copy of each, also of one that the globe does
    /// not draw.
    pub fn set_map_rasters(&mut self, mut rasters: Vec<RasterId>, mut images: Vec<ImageId>) {
        rasters.sort();
        rasters.dedup();
        images.sort();
        images.dedup();
        if (&rasters, &images) == (&self.map_rasters.0, &self.map_rasters.1) {
            return;
        }
        self.map_rasters = (rasters, images);
        self.display_cap = self.first_cap();
        self.sync_copies();
        self.sync_images();
    }

    /// The globe or a map frame draws the raster layer, or a mask reads it.
    fn copied(&self, id: RasterId) -> bool {
        self.visible(id)
            || self.raster_masks.iter().any(|(_, m)| m.raster == id)
            || self.frame_mask_rasters.contains(&id)
            || self.map_rasters.0.contains(&id)
    }

    /// The number of the texels of a raster layer, which changes with each
    /// change of a texel.
    pub fn raster_edits(&self, id: RasterId) -> Option<u64> {
        self.layer(id).map(|layer| layer.edits)
    }

    /// True if the list of `set_stack` has the raster layer.
    fn visible(&self, id: RasterId) -> bool {
        let stack = self.stack.iter().flatten();
        stack
            .into_iter()
            .any(|item| matches!(item, StackItem::Raster { id: of, .. } if *of == id))
    }

    /// The layer is in the list of visible layers, and its rivers are on.
    fn shows_rivers(&self, id: RasterId) -> bool {
        let stack = self.stack.iter().flatten();
        stack
            .into_iter()
            .any(|item| matches!(item, StackItem::Raster { id: of, rivers: true, .. } if *of == id))
    }

    /// The largest face size of a reduced copy by the estimate of the
    /// memory of the visible layers.
    fn first_cap(&self) -> u32 {
        let sizes = self.layers.iter().filter(|layer| self.copied(layer.id));
        let sizes: Vec<(u32, usize)> = sizes
            .map(|layer| layer.display(&self.map))
            .map(|map| (map.face_size() as u32, map.allocated_tiles()))
            .collect();
        reduced_cap(&sizes, self.display_budget)
    }

    /// Gives each visible raster layer a reduced copy with the face size of
    /// the cap, and takes the copy from each other raster layer. One call
    /// starts one new copy in the place of a copy of another size, and the
    /// globe draws the old copy until the new one has each texel.
    fn sync_copies(&mut self) {
        let cap = self.display_cap;
        let budget = self.uploads.budget;
        let mut changed = false;
        let mut replacing = self.layers.iter().any(|layer| layer.old_copy.is_some());
        for at in 0..self.layers.len() {
            let id = self.layers[at].id;
            let map = self.layers[at].display(&self.map);
            // With no renderer, no layer has a copy.
            let size = (self.format.is_some() && self.copied(id))
                .then(|| reduced_face_size(map.face_size() as u32, cap));
            let layer = &self.layers[at];
            let old = layer.copy.as_ref().map(|copy| copy.key.face_size);
            if old == size {
                continue;
            }
            // A loaded copy of another size stays until its new copy is
            // ready. One copy at a time has two sizes.
            let keep = layer
                .copy
                .as_ref()
                .filter(|copy| copy.loaded && size.is_some());
            if keep.is_some() && replacing {
                continue;
            }
            let keep = keep.map(|copy| copy.key);
            replacing |= keep.is_some();
            changed = true;
            self.generations += 1;
            let copy = size.map(|face_size| {
                let mut copy = DisplayCopy {
                    key: MapKey {
                        layer: LayerKey::Raster(id),
                        generation: self.generations,
                        kind: MapKind::Copy,
                        face_size,
                    },
                    uploads: Uploads::default(),
                    loaded: false,
                };
                let fresh = Changes {
                    reset: true,
                    rects: Vec::new(),
                };
                copy.add(map, &fresh, budget);
                copy
            });
            let layer = &mut self.layers[at];
            layer.copy = copy;
            layer.old_copy = keep.filter(|_| layer.copy.is_some());
        }
        if changed {
            self.epoch += 1;
        }
    }

    /// The face size of the reduced copy of a raster layer on the GPU.
    /// `None`: the layer is not visible.
    pub fn display_face_size(&self, id: RasterId) -> Option<u32> {
        let copy = self.layer(id)?.copy.as_ref()?;
        Some(copy.key.face_size)
    }

    /// True when the globe has no renderer, or when the core pipelines of
    /// its renderer are ready.
    pub fn pipelines_ready(&self) -> bool {
        self.format.is_none() || self.link.ready()
    }

    /// True while a visible raster layer waits for the texels of its
    /// reduced copy.
    pub fn loading(&self) -> bool {
        let copies = self.layers.iter().filter_map(|layer| layer.copy.as_ref());
        let waits = copies.into_iter().any(|copy| !copy.loaded);
        let wrong = |layer: &Layer| {
            let size = reduced_face_size(
                layer.display(&self.map).face_size() as u32,
                self.display_cap,
            );
            layer
                .copy
                .as_ref()
                .is_some_and(|copy| copy.key.face_size != size)
        };
        let images = self.images_loading();
        self.format.is_some() && (waits || images || self.layers.iter().any(wrong))
    }

    /// The memory of the channel maps of the rivers of the layers on the GPU
    /// after the last frame, in bytes. The budget of the reduced copies
    /// does not count it.
    pub fn river_bytes(&self) -> u64 {
        self.link.copy_bytes().2
    }

    /// The memory of the heightmaps of the raster layers in the main
    /// memory, in bytes: the whole heightmaps and the reduced heightmaps.
    pub fn map_bytes(&self, id: RasterId) -> usize {
        let Some(layer) = self.layer(id) else {
            return 0;
        };
        let brush = (self.raster == Some(id)).then_some(&self.map);
        let maps = [brush, layer.full.as_ref(), layer.reduced.as_ref()];
        maps.into_iter()
            .flatten()
            .map(Heightmap::memory_bytes)
            .sum()
    }

    /// True while texels wait for the full heightmap on the GPU. With no
    /// renderer, no texel waits.
    fn uploading(&self) -> bool {
        self.format.is_some() && self.full.is_some() && !self.uploads.is_empty()
    }

    /// The memory of the reduced copies on the GPU after the last frame, in
    /// bytes.
    pub fn display_bytes(&self) -> u64 {
        self.link.copy_bytes().1
    }

    /// True if the globe draws the raster layer from the full heightmap that
    /// the brush paints, and not from its reduced copy.
    pub fn draws_full(&self, id: RasterId) -> bool {
        self.raster == Some(id) && self.full.is_some() && self.full_loaded
    }

    /// Makes each reduced copy and each copy of an image smaller if the
    /// copies hold more memory than the budget.
    fn check_budget(&mut self) {
        let (epoch, bytes, _) = self.link.copy_bytes();
        let bytes = bytes + self.image_bytes();
        let over = epoch == self.epoch && bytes > self.display_budget && !self.loading();
        if over && self.display_cap > DISPLAY_CAP_MIN {
            self.display_cap /= 2;
        }
        self.sync_copies();
        self.sync_images();
    }

    /// The key of the full heightmap on the GPU for the changes in the
    /// queue of the GPU.
    fn tag(&self) -> MapKey {
        self.full.unwrap_or(NO_MAP)
    }

    /// Replaces the heightmap that the brush paints. The raster layer of
    /// the heightmap stays. A stroke or an import that runs ends with no
    /// result.
    pub fn set_map(&mut self, map: Heightmap) {
        self.map = map;
        self.reset_map();
    }

    /// Makes the state of the globe that of a heightmap that it did not
    /// hold before. The GPU gets each texel again.
    fn reset_map(&mut self) {
        self.map.mark_reset();
        self.import = None;
        self.import_result = None;
        self.fitting = None;
        self.fit_uniform = None;
        self.reset_state();
        self.begin_full();
    }

    /// Makes the state of the brush and of the rivers that of a new
    /// heightmap in `map`.
    fn reset_state(&mut self) {
        self.map.set_undo_steps(self.memory_undo);
        self.rivers = Rivers::new(&self.map, self.rivers.sync());
        self.eroder.cancel();
        self.basiner.cancel();
        self.islander.cancel();
        self.mountaineer.cancel();
        self.channels = None;
        self.channels_sent = false;
        self.chosen = None;
        self.window = None;
        self.stats.face_size = self.map.face_size() as u32;
        self.inputs.clear();
        self.backlog.clear();
        self.stroke = None;
        if let Some(test) = self.test.take() {
            self.brush = test.saved;
        }
        self.follow_range();
    }

    /// Gives the brush the range of `map`.
    fn follow_range(&mut self) {
        self.range = self.map.elevation();
        let range = (self.range.min, self.range.max);
        self.brush.set_layer(range, self.height);
    }

    /// Makes the brush, the rivers, and the jobs follow a new range of
    /// `map`, as a change of the layer does. The levels of the sea and of
    /// the rivers move with the range.
    fn range_changed(&mut self) {
        self.eroder.cancel();
        self.basiner.cancel();
        self.islander.cancel();
        self.mountaineer.cancel();
        self.channels = None;
        self.channels_sent = false;
        self.window = None;
        self.rivers = Rivers::new(&self.map, self.rivers.sync());
        self.follow_range();
        if self.format.is_some() {
            self.request_rivers();
        }
    }

    /// Starts a new full heightmap on the GPU for `map`. The GPU gets each
    /// texel. The GPU holds a full heightmap only for a raster layer, or for
    /// a globe that draws `map` as one layer.
    fn begin_full(&mut self) {
        self.generations += 1;
        let layer = match (self.raster, &self.stack) {
            (Some(id), _) => Some(LayerKey::Raster(id)),
            (None, None) => Some(LayerKey::Solo),
            (None, Some(_)) => None,
        };
        self.full = layer.map(|layer| MapKey {
            layer,
            generation: self.generations,
            kind: MapKind::Full,
            face_size: self.map.face_size() as u32,
        });
        self.full_loaded = false;
        self.uploads.restart();
        let budget = self.uploads.budget;
        for (face, rect) in self.map.allocated_rects() {
            self.uploads.add(face, rect, 1, budget, false);
        }
    }

    /// Sets the largest face that the device can show, as `attach` does.
    #[doc(hidden)]
    pub fn limit_face_size(&mut self, limit: usize) {
        self.max_face_size = limit;
    }

    /// Connects the globe to the renderer of the UI. A face is not larger
    /// than the largest texture of the device.
    pub fn attach(&mut self, render_state: &egui_wgpu::RenderState) {
        self.format = Some(render_state.target_format);
        gpu::start(render_state, &self.link);
        let info = render_state.adapter.get_info();
        self.stats.adapter = format!("{} ({:?})", info.name, info.backend);
        let limit = render_state.device.limits().max_texture_dimension_2d as usize;
        self.max_face_size = limit;
        if self.map.face_size() > limit {
            let id = self.raster.take();
            self.layers.retain(|layer| Some(layer.id) != id);
            self.height = true;
            self.pending = None;
            self.set_face_size(self.new_face_size.min(limit));
        }
        self.layers.retain(|layer| layer.face_size <= limit);
        self.new_face_size = self.new_face_size.min(limit);
        // The renderer has no texel and no river of a layer.
        self.sync_maps();
        for layer in &mut self.layers {
            (layer.copy, layer.old_copy, layer.rivers) = (None, None, None);
        }
        self.details.clear();
        self.sync_copies();
        self.reset_images();
        self.sync_rivers();
        self.reset_state();
        self.begin_full();
        self.request_rivers();
    }

    /// The format of the glass of the cards. `None`: a card has a plain
    /// fill.
    pub fn backdrop(&self) -> Option<wgpu::TextureFormat> {
        self.format.filter(|_| self.glass)
    }

    /// True if the brush is the tool and it can paint the heightmap. If
    /// not, a pen and the mouse move the view.
    pub fn brushing(&self) -> bool {
        self.tool == Tool::Brush && self.paintable
    }

    /// True if the line tool is the tool and it can draw in the selected
    /// layer.
    pub fn lining(&self) -> bool {
        self.tool == Tool::Line && self.lineable
    }

    /// True if the polygon tool is the tool and it can draw in the selected
    /// layer.
    pub fn filling(&self) -> bool {
        self.tool == Tool::Polygon && self.fillable
    }

    /// True if the line tool or the polygon tool can draw now.
    pub fn drawing(&self) -> bool {
        self.lining() || self.filling()
    }

    /// True if the point tool is the tool and it can place a point in the
    /// selected layer.
    pub fn placing(&self) -> bool {
        self.tool == Tool::Point && self.pointable
    }

    /// True if Split is the tool and it can split features of the selected
    /// layer.
    pub fn splitting(&self) -> bool {
        self.tool == Tool::Split && (self.lineable || self.fillable)
    }

    /// True if Vertex is the tool and it can edit features of the selected
    /// layer.
    pub fn vertexing(&self) -> bool {
        self.tool == Tool::Vertex && (self.lineable || self.fillable)
    }

    /// True if the Polygon brush is the tool and it can paint in the
    /// selected layer.
    pub fn sweeping(&self) -> bool {
        self.tool == Tool::PolygonBrush && self.fillable
    }

    /// True if a tool that takes a stroke on a vector layer can take one
    /// now.
    pub fn stroking(&self) -> bool {
        self.drawing() || self.splitting() || self.sweeping()
    }

    /// True if a tool that edits a vector layer can edit now.
    pub fn editing(&self) -> bool {
        self.stroking() || self.placing() || self.vertexing()
    }

    /// True if the Measure tool is the tool.
    pub fn measuring(&self) -> bool {
        self.tool == Tool::Measure
    }

    /// True if the Select tool is the tool.
    pub fn selecting(&self) -> bool {
        self.tool == Tool::Select
    }

    /// True if the tool snaps, so the snap targets are needed.
    pub fn snapping(&self) -> bool {
        self.editing() || self.measuring()
    }

    /// Records a tap of the Measure tool at a screen position on the world.
    pub fn measure_tap(&mut self, pos: Pos2) {
        self.measure_tap = self.unproject(pos).map(|dir| (pos, dir));
    }

    /// The last tap of the Measure tool.
    pub fn take_measure_tap(&mut self) -> Option<(Pos2, V3)> {
        self.measure_tap.take()
    }

    /// The point of the Measure tool at `dir`, snapped to the targets.
    pub fn measure_point(&self, dir: V3) -> crate::measure::MeasurePoint {
        let snap = self
            .targets
            .as_ref()
            .and_then(|t| t.snap(dir, self.radius(), &self.snap, None));
        let lonlat = |dir| {
            let (lon, lat) = math::dir_to_lonlat(dir);
            [lon, lat]
        };
        let (pos, exact) = match snap {
            Some(snap) => match snap.exact {
                Some(exact) => (exact, true),
                None => (lonlat(snap.dir), false),
            },
            None => (lonlat(dir), false),
        };
        crate::measure::MeasurePoint { pos, exact }
    }

    /// Starts a tap of the point tool.
    pub fn point_down(&mut self) {
        self.point_press = Some(None);
    }

    /// Moves the pen of the point tool.
    pub fn point_sample(&mut self, dir: Option<V3>) {
        if let Some(press) = &mut self.point_press {
            *press = dir;
        }
    }

    /// Ends the tap of the point tool. The point is where the pen comes
    /// up, snapped to the targets. `take_point` gives it.
    pub fn point_up(&mut self) {
        let Some(Some(dir)) = self.point_press.take() else {
            return;
        };
        let scale = self.radius();
        let snap = self
            .targets
            .as_ref()
            .and_then(|t| t.snap(dir, scale, &self.snap, None));
        self.point_done = Some(match snap {
            Some(snap) => PlacedPoint {
                dir: snap.dir,
                exact: snap.exact,
            },
            None => PlacedPoint { dir, exact: None },
        });
    }

    /// The position that a vertex at `from` of the feature `feature` moves
    /// to when it is dragged to `dir`, with the stored position of a vertex
    /// that it snaps to. With `shared`, the vertices at `from` of all
    /// features move, so none of them is a target.
    pub fn vertex_snap(&self, dir: V3, from: LonLat, feature: Uuid) -> (V3, Option<LonLat>) {
        let exclude = snap::Exclude::Vertex {
            at: from,
            feature: (!self.vertex.shared).then_some(feature),
        };
        let snap = self
            .targets
            .as_ref()
            .and_then(|t| t.snap_excluding(dir, self.radius(), &self.snap, &exclude));
        match snap {
            Some(snap) => (snap.dir, snap.exact),
            None => (dir, None),
        }
    }

    /// True while the pen of the point tool is down.
    pub fn point_pressed(&self) -> bool {
        self.point_press.is_some()
    }

    /// The last point that the point tool placed.
    pub fn take_point(&mut self) -> Option<PlacedPoint> {
        self.point_done.take()
    }

    /// Sets the snap targets of the visible vector layers.
    pub fn set_targets(&mut self, targets: Option<Arc<Targets>>) {
        self.vectors = targets;
        self.join_targets();
    }

    /// The snap targets of the visible vector layers.
    pub fn vector_targets(&self) -> Option<&Arc<Targets>> {
        self.vectors.as_ref()
    }

    /// Makes the snap targets of the color stops again where a raster layer
    /// changed. Each raster layer that the globe draws in the Bands display
    /// has targets while a tool that edits a vector layer is the tool.
    pub fn refresh_stops(&mut self) {
        let mut keys = Vec::new();
        let stack = self.stack.as_deref().unwrap_or_default();
        let drawn: Vec<(RasterId, f32, RasterDisplay, Smoothing)> = stack
            .iter()
            .filter_map(|item| match *item {
                StackItem::Raster {
                    id,
                    opacity,
                    display,
                    smoothing,
                    blend,
                    ..
                } => Some((id, hides(opacity, blend), display, smoothing)),
                StackItem::Vector(_) | StackItem::Image { .. } => None,
            })
            .filter(|&(id, ..)| self.source(id).is_some())
            .collect();
        // The layers below the top layer that hides them do not show.
        let start = drawn.iter().rposition(|l| l.1 >= 1.0).unwrap_or(0);
        for &(id, _, display, smoothing) in &drawn[start..] {
            let (Some(key), Some(map)) = (self.source(id), self.display_map(id)) else {
                continue;
            };
            if !self.snapping() || display != RasterDisplay::Bands {
                continue;
            }
            let bands = &map.bands;
            keys.push(StopKey {
                id,
                key,
                edits: self.edits,
                levels: (0..bands.stops().len()).map(|i| bands.limit(i)).collect(),
                smoothing,
                sea: sea_of(bands, smoothing),
            });
        }
        if keys.len() == self.stops.len() && keys.iter().zip(&self.stops).all(|(k, s)| *k == s.0) {
            return;
        }
        let mut old = std::mem::take(&mut self.stops);
        for key in keys {
            let built = match old.iter().position(|s| s.0 == key) {
                Some(i) => Some(old.swap_remove(i).1),
                None => {
                    let map = match self.draws_full(key.id) {
                        true => &self.map,
                        false => self.display_map(key.id).expect("a drawn layer"),
                    };
                    let levels = key.levels.iter().map(|&l| l / 65535.0);
                    let face_size = key.key.face_size;
                    let snapshot = map.snapshot();
                    let (smoothing, sea) = (key.smoothing, key.sea);
                    let built =
                        StopTargets::new(key.id, snapshot, face_size, smoothing, sea, levels);
                    built.map(Arc::new)
                }
            };
            if let Some(built) = built {
                self.stops.push((key, built));
            }
        }
        self.join_targets();
    }

    fn join_targets(&mut self) {
        let stops: Vec<_> = self.stops.iter().map(|s| s.1.clone()).collect();
        self.targets = match (&self.vectors, stops.is_empty()) {
            (None, true) => None,
            (Some(vectors), true) => Some(vectors.clone()),
            (vectors, false) => {
                let layers = vectors.as_ref().map(|v| v.layers().to_vec());
                Some(Arc::new(Targets::new(layers.unwrap_or_default(), stops)))
            }
        };
    }

    /// Starts a stroke of the line or polygon tool.
    pub fn line_down(&mut self) {
        let scale = self.radius();
        let targets = self.targets.clone().zip(self.draw_layer);
        let snap = &self.snap;
        let tracer = targets
            .filter(|_| !self.sweeping())
            .map(|(t, layer)| Tracer::new(t, snap.clone(), scale, layer));
        self.line_stroke = Some(LineStroke {
            screen: Vec::new(),
            dirs: Vec::new(),
            pressure: Vec::new(),
            scale,
            off: false,
            tracer,
            runs: Vec::new(),
            reshape: None,
            mode: self.line.polygon_mode,
            split: self.splitting(),
            sweep: self.sweeping(),
        });
    }

    /// Reads the keys during a stroke of the polygon tool. Shift chooses
    /// Add, and Option chooses Subtract, until the pen comes up.
    pub fn line_keys(&mut self, shift: bool, option: bool) {
        let Some(stroke) = self.line_stroke.as_mut() else {
            return;
        };
        if shift {
            stroke.mode = PolygonMode::Add;
        } else if option {
            stroke.mode = PolygonMode::Subtract;
        }
    }

    /// Adds one sample to the stroke of the line or polygon tool. The stroke ends at
    /// the first sample off the world. `pressure` is from 0 to 1.
    pub fn line_sample(&mut self, pos: Pos2, dir: Option<V3>, pressure: f32) {
        let first = self.line_stroke.as_ref().is_some_and(|s| s.dirs.is_empty());
        let reshape = match (dir, &self.targets, self.draw_layer) {
            (Some(dir), Some(targets), Some(layer))
                if first
                    && self.line.reshape
                    && self.line.polygon_mode == PolygonMode::New
                    && !self.splitting()
                    && !self.sweeping() =>
            {
                let scale = self.radius();
                targets.reshape(layer, dir, scale, reshape::REACH / scale)
            }
            _ => None,
        };
        let Some(stroke) = self.line_stroke.as_mut().filter(|s| !s.off) else {
            return;
        };
        if let Some(uuid) = reshape {
            stroke.reshape = Some(uuid);
            stroke.tracer = stroke.tracer.take().map(|t| t.excluding(uuid));
        }
        match dir {
            Some(dir) => {
                stroke.screen.push(pos);
                stroke.dirs.push(dir);
                stroke.pressure.push(pressure);
                if let Some(tracer) = &mut stroke.tracer {
                    tracer.push(dir);
                }
            }
            None => stroke.off = !stroke.dirs.is_empty(),
        }
    }

    /// Ends the stroke of the line or polygon tool. `take_line` gives it.
    pub fn line_up(&mut self) {
        self.line_done = self.line_stroke.take().map(|mut stroke| {
            stroke.runs = match stroke.tracer.take() {
                Some(tracer) => tracer.finish(),
                None => vec![Run::Free(stroke.dirs.clone())],
            };
            stroke
        });
    }

    /// The target that the stroke of the line or polygon tool snaps to or traces now.
    /// Before the stroke, it is the point where a stroke from the pen or
    /// the mouse starts.
    pub fn snap_highlight(&self) -> Option<Highlight> {
        if let Some(stroke) = &self.line_stroke {
            return stroke.tracer.as_ref()?.highlight();
        }
        if self.measuring() {
            let dir = self.unproject(self.input.pos?)?;
            let snap = self
                .targets
                .as_ref()?
                .snap(dir, self.radius(), &self.snap, None)?;
            return Some(Highlight {
                span: Vec::new(),
                point: Some(snap.dir),
            });
        }
        if !self.editing() || self.vertexing() || self.sweeping() {
            return None;
        }
        let dir = self.unproject(self.input.pos?)?;
        let targets = self.targets.as_ref()?;
        let point = targets.start(self.draw_layer?, dir, self.radius(), &self.snap)?;
        Some(Highlight {
            span: Vec::new(),
            point: Some(point),
        })
    }

    /// The stroke of the line or polygon tool while the pen is down, in screen points.
    pub fn line_preview(&self) -> Option<&[Pos2]> {
        self.line_stroke.as_ref().map(|s| s.screen.as_slice())
    }

    /// The held area of the Mountains, Basin, Island, or Compress mode, the
    /// band of an Add stroke while the pen is down, and the rivers of a
    /// basin with the river that the pen draws. A Subtract stroke shows only
    /// as the cut in the outline of the area.
    pub fn area_preview(&self) -> Option<AreaPreview> {
        let modes = matches!(
            self.brush.mode,
            Mode::Mountains | Mode::Basin | Mode::Island | Mode::Compress
        );
        if self.tool != Tool::Brush || !modes {
            return None;
        }
        let active = self
            .stroke
            .as_ref()
            .filter(|a| !a.ended || a.held.is_some())?;
        // A point closer to the last point than 1.5 points is left out.
        let screen = |dirs: &mut dyn Iterator<Item = V3>| -> Vec<Pos2> {
            let mut out: Vec<Pos2> = Vec::new();
            for pos in dirs.filter_map(|dir| self.project(dir)) {
                match out.last() {
                    Some(last) if last.distance(pos) < 1.5 => {}
                    _ => out.push(pos),
                }
            }
            out
        };
        let rings = |rings: &[Vec<snap::PathVertex>]| -> Vec<Vec<Pos2>> {
            (rings.iter())
                .map(|ring| screen(&mut ring.iter().map(|v| v.dir())))
                .collect()
        };
        let (paint, rivers) = match (&active.mountains, &active.basin) {
            (Some(mountains), _) => (&mountains.paint, Vec::new()),
            (None, Some(basin)) => {
                let kept = basin.rivers[..basin.river_count()].iter();
                let drawing = (basin.river && !active.ended).then_some(&basin.drawing);
                let rivers = kept.chain(drawing);
                let rivers = rivers.map(|r| screen(&mut r.iter().copied())).collect();
                (&basin.paint, rivers)
            }
            (None, None) => return None,
        };
        let band = if active.ended || paint.subtract {
            Vec::new()
        } else {
            rings(&paint.band)
        };
        Some(AreaPreview {
            outline: rings(&paint.area),
            band,
            rivers,
        })
    }

    /// The stroke of the Polygon brush in New or Add while the pen is down:
    /// each sample in screen points, with the brush radius there in points.
    /// A Subtract stroke shows only as the cut in the polygons.
    pub fn sweep_preview(&self) -> Option<Vec<(Pos2, f32)>> {
        let stroke =
            (self.line_stroke.as_ref()).filter(|s| s.sweep && s.mode != PolygonMode::Subtract)?;
        let size = self.line.brush_size;
        Some(
            stroke
                .screen
                .iter()
                .zip(&stroke.pressure)
                .map(|(&p, &f)| (p, size * f))
                .collect(),
        )
    }

    /// The samples, the pressure, and the scale of a Subtract stroke of the
    /// Polygon brush while the pen is down.
    pub fn erase_stroke(&self) -> Option<(&[V3], &[f32], f64)> {
        let stroke =
            (self.line_stroke.as_ref()).filter(|s| s.sweep && s.mode == PolygonMode::Subtract)?;
        Some((&stroke.dirs, &stroke.pressure, stroke.scale))
    }

    /// The mode of the stroke while the pen is down.
    pub fn stroke_mode(&self) -> Option<PolygonMode> {
        self.line_stroke.as_ref().map(|s| s.mode)
    }

    /// The feature that the stroke of the line or polygon tool reshapes.
    pub fn reshape_preview(&self) -> Option<Uuid> {
        let stroke = self.line_stroke.as_ref()?;
        stroke.reshape.filter(|_| stroke.mode == PolygonMode::New)
    }

    /// The center line of an ocean ridge or a trench in screen points, while
    /// the pen draws it and while it is held, or the line of a hotspot track
    /// or an island chain while the pen draws it.
    pub fn ridge_preview(&self) -> Option<Vec<Pos2>> {
        let active = self
            .stroke
            .as_ref()
            .filter(|a| !a.ended || a.held.is_some())?;
        if let Some(island) = &active.island {
            let pen = self.input.pos.filter(|_| !active.ended);
            let mut points: Vec<Pos2> = Vec::new();
            for pos in (island.points.iter())
                .filter_map(|&dir| self.project(dir))
                .chain(pen)
            {
                match points.last() {
                    Some(last) if last.distance(pos) < 1.5 => {}
                    _ => points.push(pos),
                }
            }
            return Some(points);
        }
        let ridge = active.ridge.as_ref()?;
        if matches!(ridge.line, BrushLine::Range(_)) {
            return None;
        }
        let mut points: Vec<Pos2> = Vec::new();
        let pen = self
            .input
            .pos
            .filter(|_| !active.ended && ridge.guide.is_none());
        for pos in ridge
            .points
            .iter()
            .filter_map(|&(dir, _)| self.project(dir))
            .chain(pen)
        {
            match points.last() {
                Some(last) if last.distance(pos) < 1.5 => {}
                _ => points.push(pos),
            }
        }
        Some(points)
    }

    /// The axis of a trench in screen points, while the pen draws it and
    /// while it is held, with teeth on the side of the overriding plate, as
    /// on a map of a subduction zone.
    pub fn trench_axis(&self) -> Option<TrenchAxis> {
        let trench = self.stroke.as_ref().and_then(|a| a.ridge.as_ref());
        if !trench.is_some_and(|r| matches!(r.line, BrushLine::Trench(_))) {
            return None;
        }
        let axis = self.ridge_preview().filter(|a| a.len() > 1)?;
        let left = self.brush.trench_side == TrenchSide::Left;
        Some(toothed(&axis, left))
    }

    /// The teeth of `trench_axis`.
    pub fn trench_teeth(&self) -> Vec<[Pos2; 3]> {
        self.trench_axis().map(|a| a.teeth).unwrap_or_default()
    }

    /// Moves the overriding plate of the trench mode to the other side of
    /// the line. A held trench follows.
    pub fn flip_trench(&mut self) {
        self.brush.flip_trench_side();
    }

    /// The drawn fracture zones of a held ocean ridge in screen points, and
    /// the one that the pen draws, which ends at the pen.
    pub fn fracture_preview(&self) -> Vec<Vec<Pos2>> {
        let active = self.stroke.as_ref().filter(|a| a.held.is_some());
        let Some(ridge) = active.and_then(|a| a.ridge.as_ref()) else {
            return Vec::new();
        };
        let BrushLine::Ridge(line) = &ridge.line else {
            return Vec::new();
        };
        let screen = |dirs: &[V3], pen: Option<Pos2>| -> Vec<Pos2> {
            let mut points: Vec<Pos2> = Vec::new();
            for pos in dirs.iter().filter_map(|&dir| self.project(dir)).chain(pen) {
                match points.last() {
                    Some(last) if last.distance(pos) < 1.5 => {}
                    _ => points.push(pos),
                }
            }
            points
        };
        let mut lines: Vec<Vec<Pos2>> = line
            .guide_strokes()
            .iter()
            .map(|g| screen(g, None))
            .collect();
        if let Some(guide) = &ridge.guide {
            lines.push(screen(guide, self.input.pos));
        }
        lines
    }

    /// The last stroke of the line or polygon tool that ended.
    pub fn take_line(&mut self) -> Option<LineStroke> {
        self.line_done.take()
    }

    /// Starts a stroke. While the stroke before it shows its work, the pen
    /// does nothing until it goes up.
    pub fn pen_down(&mut self) {
        self.refused = self.finishing().is_some();
        if !self.refused {
            self.inputs.push_back(Input::Down);
        }
    }

    /// Adds one sample to the stroke. `time` is the start of the frame that
    /// read the sample.
    pub fn pen_sample(&mut self, sample: Sample, time: Instant) {
        if !self.refused {
            self.inputs.push_back(Input::Sample(sample, time));
        }
    }

    pub fn pen_up(&mut self) {
        if std::mem::take(&mut self.refused) {
            return;
        }
        self.inputs.push_back(Input::Up);
    }

    /// The size of one radian on screen, in points. On the globe, this is
    /// the radius of the globe. On the flat map, it is true where the
    /// projection has its true scale.
    pub fn radius(&self) -> f64 {
        match self.world_view {
            WorldView::Globe => self.view.radius(self.rect),
            WorldView::Flat => self.flat.scale(self.rect),
        }
    }

    /// The world direction under a screen position, or `None` off the world.
    pub fn unproject(&self, pos: Pos2) -> Option<V3> {
        match self.world_view {
            WorldView::Globe => self.view.unproject(self.rect, pos),
            WorldView::Flat => self.flat.unproject(self.rect, pos),
        }
    }

    /// The screen position of a world direction, or `None` if it does not
    /// show.
    pub fn project(&self, dir: V3) -> Option<Pos2> {
        match self.world_view {
            WorldView::Globe => self.view.project(self.rect, dir),
            WorldView::Flat => self.flat.project(self.rect, dir),
        }
    }

    /// Moves the view, so the place at the screen position `from` goes to
    /// `to`.
    pub fn move_place(&mut self, from: Pos2, to: Pos2) {
        match self.world_view {
            WorldView::Globe => self.view.gesture(self.rect, from, to, 1.0, 0.0),
            WorldView::Flat => self.flat.gesture(self.rect, from, to, 1.0, 0.0),
        }
    }

    /// Sets the flatten level from the heightmap at a place. During a stroke
    /// the heightmap is behind the GPU, and the level does not change.
    pub fn pick(&mut self, dir: Option<V3>) {
        if let Some(dir) = dir.filter(|_| !self.busy()) {
            self.brush.flatten_level = Some(self.map.sample(dir));
            self.pick_level = false;
        }
    }

    /// The smoothing of a raster layer in the list of layers. A layer that
    /// is not in the list has the default smoothing.
    fn smoothing(&self, id: RasterId) -> Smoothing {
        let stack = self.stack.as_deref().unwrap_or_default();
        let found = stack.iter().find_map(|item| match *item {
            StackItem::Raster {
                id: of, smoothing, ..
            } if of == id => Some(smoothing),
            _ => None,
        });
        found.unwrap_or_default()
    }

    /// The levels of the smooth field for a source of `face_size` texels
    /// with `bands` at the zoom of the view.
    fn lod_of(&self, smoothing: Smoothing, bands: &Bands, face_size: u32) -> Lod {
        let sea = sea_of(bands, smoothing);
        Lod::of(smoothing, sea, self.radius(), face_size)
    }

    /// The levels of the smooth field that the globe shows for a raster
    /// layer at the zoom of the view. A layer that the globe does not draw
    /// has the full detail.
    fn shown_lod(&self, id: RasterId) -> Lod {
        let Some((key, map)) = self.source(id).zip(self.display_map(id)) else {
            return Lod::FULL;
        };
        self.lod_of(self.smoothing(id), &map.bands, key.face_size)
    }

    /// The level of the smooth field that the globe shows above sea level
    /// for a raster layer at the zoom of the view. 0 is the full detail, and
    /// so is a layer that the globe does not draw.
    pub fn smoothing_level(&self, id: RasterId) -> f64 {
        self.shown_lod(id).land
    }

    /// The level of the smooth field that the globe shows far below sea
    /// level for a raster layer, as `smoothing_level`. A layer with no sea
    /// level has the level of `smoothing_level`.
    pub fn sea_smoothing_level(&self, id: RasterId) -> f64 {
        self.shown_lod(id).sea_lod
    }

    /// The value that the globe shows for a raster layer at a direction,
    /// from 0 to 1 as a level of the heightmap over 65,535. It is the field
    /// of `smoothing_level`, with the blend to the field of
    /// `sea_smoothing_level` below sea level, from the same heightmap as the
    /// GPU. Where a texel of a level is smaller than a pixel, the field is
    /// at the level of `pixel_level`. `None`: the globe does not draw the
    /// layer.
    pub fn shown_field(&self, id: RasterId, dir: V3) -> Option<f64> {
        let key = self.source(id)?;
        let map = match self.draws_full(id) {
            true => &self.map,
            false => self.display_map(id)?,
        };
        let mut lod = self.lod_of(self.smoothing(id), &map.bands, key.face_size);
        let fine = self.pixel_level(dir, key.face_size);
        lod.land = lod.land.max(fine);
        lod.sea_lod = lod.sea_lod.max(fine);
        let mut fields = self.fields.lock().expect("no panic holds the lock");
        let found = fields
            .iter()
            .find(|(of, _)| *of == key)
            .map(|(_, p)| p.clone());
        let pyramid = found.unwrap_or_else(|| {
            let pyramid = Arc::new(copy_pyramid(map, key.face_size));
            fields.retain(|(of, _)| of.layer != key.layer);
            fields.push((key, pyramid.clone()));
            pyramid
        });
        let shown = pyramid.shown_slope(dir, lod.land, lod.sea_lod, lod.sea, lod.depth);
        Some(shown[0])
    }

    /// The level of a source of `face_size` texels where one texel at `dir`
    /// covers half a pixel to one pixel of the last frame, as the GPU finds it. On
    /// the flat map, a pixel covers its size at the true scale.
    pub fn pixel_level(&self, dir: V3, face_size: u32) -> f64 {
        let ppp = self
            .view_grid
            .as_ref()
            .map_or(1.0, |(place, _)| f64::from(place.pixels_per_point));
        let mut pixel = 1.0 / (self.radius() * ppp);
        if self.world_view == WorldView::Globe {
            pixel /= self.view.rot.mul_vec(dir)[2].max(0.05);
        }
        (pixel * f64::from(face_size) / FRAC_PI_2).log2().floor()
    }

    fn forget_fields(&mut self) {
        self.stops.clear();
        self.join_targets();
        self.fields
            .get_mut()
            .expect("no panic holds the lock")
            .clear();
    }

    /// True while a stroke, a stroke test, or an import is not complete,
    /// texels wait for the full heightmap on the GPU, or the brush waits for
    /// another raster layer.
    pub fn busy(&self) -> bool {
        self.pending.is_some()
            || self.test_wanted.is_some()
            || self.stroke.is_some()
            || !self.inputs.is_empty()
            || self.test.is_some()
            || self.uploading()
            || self.import.is_some()
            || self.fitting.is_some()
    }

    /// The count of the strokes and the imports that changed the heightmap.
    pub fn edits(&self) -> u64 {
        self.edits
    }

    /// With `false`, the heightmap keeps no undo and redo steps, because
    /// the project file keeps them.
    pub fn set_memory_undo(&mut self, on: bool) {
        if self.memory_undo != on {
            self.memory_undo = on;
            self.map.set_undo_steps(on);
            for map in self.layers.iter_mut().filter_map(|l| l.full.as_mut()) {
                map.set_undo_steps(on);
            }
        }
    }

    /// True if an undo can put back the heightmap from before the last
    /// stroke, or change or discard the held stroke.
    pub fn can_undo(&self) -> bool {
        if let Some((undo, _, _)) = self.area_steps() {
            return undo;
        }
        self.holding().is_some() || (!self.busy() && self.map.can_undo())
    }

    /// Whether the held area of the Mountains, Island, or Compress mode, or
    /// the held basin, can take back a stroke, whether it can paint one again, and its number of
    /// strokes. `None` if no area is held.
    fn area_steps(&self) -> Option<(bool, bool, usize)> {
        let active = self.stroke.as_ref()?;
        match self.holding()? {
            Mode::Mountains | Mode::Island | Mode::Compress => {
                let mountains = active.mountains.as_ref()?;
                let idle = mountains.done && !mountains.rebuild;
                let strokes = mountains.history.len();
                Some((
                    idle && strokes > 0,
                    idle && !mountains.redo.is_empty(),
                    strokes,
                ))
            }
            Mode::Basin => {
                let basin = active.basin.as_ref()?;
                let strokes = basin.history.len();
                Some((strokes > 0, !basin.redo.is_empty(), strokes))
            }
            _ => None,
        }
    }

    /// Takes back the last stroke of the held area, or paints the stroke
    /// that the last undo took back again. The heightmap and its undo steps
    /// do not change.
    fn area_step(&mut self, step: MountainStep) {
        let (km, seed) = (self.world_km, self.world_seed);
        let Some(active) = self.stroke.as_mut() else {
            return;
        };
        if let Some(basin) = &mut active.basin {
            basin.step(step == MountainStep::Undo);
            return;
        }
        let Some(mountains) = &mut active.mountains else {
            return;
        };
        let Some(anchor) = mountains.paint.anchor else {
            return;
        };
        let moved = match step {
            MountainStep::Undo => (mountains.history.pop()).map(|a| mountains.redo.push(a)),
            _ => (mountains.redo.pop()).map(|a| mountains.history.push(a)),
        };
        if moved.is_none() {
            return;
        }
        let area = mountains.history.last().cloned().unwrap_or_default();
        mountains.paint.reset(area);
        (mountains.last, mountains.done) = (true, false);
        let settings = mountains.area(&self.brush, Vec::new(), anchor, km, seed);
        self.mountaineer.request(Some(settings), step);
    }

    /// Takes the last fracture zone away from a held ocean ridge, discards
    /// another held stroke, or puts back the heightmap from before the last
    /// stroke.
    pub fn undo(&mut self) -> bool {
        if self.holding() == Some(Mode::OceanRidge)
            && let Some(ridge) = self.stroke.as_mut().and_then(|a| a.ridge.as_mut())
            && let BrushLine::Ridge(line) = &mut ridge.line
            && line.pop_guide()
        {
            ridge.resend();
            return true;
        }
        // An undo of the first stroke of a held area discards it.
        if let Some((undo, _, strokes)) = self.area_steps()
            && (!undo || strokes > 1)
        {
            if undo {
                self.area_step(MountainStep::Undo);
            }
            return undo;
        }
        if self.holding().is_some() {
            self.discard_held();
            return true;
        }
        self.can_undo() && self.map.undo()
    }

    pub fn can_redo(&self) -> bool {
        if let Some((_, redo, _)) = self.area_steps() {
            return redo;
        }
        !self.busy() && self.map.can_redo()
    }

    /// Puts back the last stroke that `undo` took away, or paints the last
    /// stroke of a held area that an undo took back again.
    pub fn redo(&mut self) -> bool {
        if let Some((_, redo, _)) = self.area_steps() {
            if redo {
                self.area_step(MountainStep::Redo);
            }
            return redo;
        }
        self.can_redo() && self.map.redo()
    }

    /// True until the rivers of the last change of the heightmap arrive.
    pub fn rivers_pending(&self) -> bool {
        let layers = self.layers.iter().filter_map(|layer| layer.rivers.as_ref());
        self.rivers.pending() || layers.into_iter().any(|rivers| rivers.rivers.pending())
    }

    /// With `sync`, a change of the heightmap waits for its rivers, and an
    /// erode stroke waits for each step. Without it, worker threads compute
    /// them.
    pub fn set_rivers_sync(&mut self, sync: bool) {
        self.rivers.set_sync(sync);
        let layers = self.layers.iter_mut();
        for rivers in layers.filter_map(|layer| layer.rivers.as_mut()) {
            rivers.rivers.set_sync(sync);
        }
        self.eroder.set_sync(sync);
        self.basiner.set_sync(sync);
        self.islander.set_sync(sync);
        self.mountaineer.set_sync(sync);
    }

    /// With `hold`, an island chain stroke waits before its last texels
    /// until a call with `false`, so a test sees its erosion.
    #[doc(hidden)]
    pub fn hold_island_erosion(&mut self, hold: bool) {
        self.islander.hold_last(hold);
    }

    /// True until the basin of the last basin stroke arrives.
    pub fn basin_pending(&self) -> bool {
        self.basiner.pending()
    }

    /// True until each step that the erode stroke asked for arrives.
    pub fn erode_pending(&self) -> bool {
        self.eroder.pending()
    }

    /// The window of the brush of the erode stroke in work. `None`: no
    /// erode stroke is in work, or the stroke works on the cells of the
    /// view.
    pub fn erode_window(&self) -> Option<Window> {
        self.stroke.as_ref()?.erode.as_ref()?.window
    }

    /// The ground of an erode stroke in the view of this frame. With
    /// `brush`, the cells are those of that window, and the water of the
    /// view comes in. Without it, the cells are those of the view: the
    /// cells of the window of small rivers, or the cells of the global map
    /// in a far view.
    fn erode_ground(&self, brush: Option<Window>) -> Ground {
        let global = self.rivers.coarse().clone();
        let view = self.chosen.map(|view| WindowHeights::new(&self.map, view));
        match (brush, view) {
            (Some(brush), view) => Ground::Nested {
                heights: WindowHeights::new(&self.map, brush),
                view,
                global,
            },
            (None, Some(heights)) => Ground::Window { heights, global },
            (None, None) => Ground::Global {
                heights: global,
                face_size: self.map.face_size(),
            },
        }
    }

    /// The newest channel map of the rivers that went to the GPU.
    pub fn channels(&self) -> Option<&ChannelMap> {
        self.channels.as_deref()
    }

    /// The newest window of small rivers that went to the GPU. A near view
    /// has one. Its rivers come before the rivers of `channels` on the ground
    /// that it covers.
    pub fn window(&self) -> Option<&ChannelWindow> {
        self.window.as_deref()
    }

    /// The angle that the canvas covers on the world along its larger side,
    /// in radians.
    fn span(&self) -> f64 {
        let side = f64::from(self.rect.width().max(self.rect.height()));
        let radius = self.radius();
        match self.world_view {
            // The canvas shows one half of the globe at most.
            WorldView::Globe if side >= 2.0 * radius => PI,
            WorldView::Globe => 2.0 * (side / (2.0 * radius)).asin(),
            WorldView::Flat => side / radius,
        }
    }

    /// The window of small rivers for the view of this frame.
    fn view_window(&self) -> Option<Window> {
        if !self.height || self.rect.width() <= 0.0 || self.rect.height() <= 0.0 {
            return None;
        }
        let middle = self.unproject(self.rect.center())?;
        choose_window(middle, self.span(), self.map.face_size(), self.chosen)
    }

    /// The solid angle of the smallest lake, in steradians.
    fn lake_area(&self) -> f64 {
        self.preview.lake_km2 / (self.world_km * self.world_km)
    }

    /// Asks for the rivers of the heightmap as it is now. A heightmap with
    /// no heights in meters has no rivers.
    #[tracing::instrument(name = "globe.request_rivers", skip_all)]
    fn request_rivers(&mut self) {
        if !self.height {
            return;
        }
        self.rivers.set_world_km(self.world_km);
        self.rivers.request();
        if let Some(window) = self.chosen {
            self.rivers.request_window(&self.map, window);
        }
    }

    /// Takes the changes of the whole heightmap of each raster layer to its
    /// reduced heightmap. With a renderer, the changes also go to the queues
    /// of the GPU and to the rivers. `attach` gives a new renderer each
    /// texel.
    #[tracing::instrument(name = "globe.sync_maps", skip_all)]
    pub fn sync_maps(&mut self) {
        if self.map.elevation() != self.range {
            self.range_changed();
        }
        let gpu = self.format.is_some();
        let budget = self.uploads.budget;
        let changes = gpu::take_changes(&mut self.map);
        if changes.reset || !changes.rects.is_empty() {
            self.forget_fields();
        }
        if gpu {
            if changes.reset {
                self.uploads.restart();
                self.rivers.rebuild(&self.map);
            }
            for &(face, rect) in &changes.rects {
                self.uploads.add(face, rect, 1, budget, false);
                if !changes.reset {
                    self.rivers.update(&self.map, face, rect);
                }
            }
            // The rivers of an import follow its last band of rows.
            let importing = self.import.as_ref().is_some_and(|job| job.started);
            if (changes.reset || !changes.rects.is_empty()) && !importing {
                self.request_rivers();
            }
        }
        let active = self.raster;
        for layer in &mut self.layers {
            if Some(layer.id) == active {
                layer.changed(Some(&self.map), &changes, budget);
            } else if let Some(map) = &mut layer.full {
                let changes = gpu::take_changes(map);
                if changes.reset || !changes.rects.is_empty() {
                    self.fields
                        .get_mut()
                        .expect("no panic holds the lock")
                        .clear();
                }
                layer.changed(None, &changes, budget);
            }
        }
    }

    /// Moves the changes of each CPU heightmap to the GPU: to the full
    /// heightmap that the brush paints, and to the reduced copy of each
    /// visible layer. One call sends the texels of one budget. Asks for the
    /// rivers of the changes. Asks for the window of the view if the view
    /// left the last one. Sends the rivers that arrived to the GPU.
    fn queue_changes(&mut self) {
        let tag = self.tag();
        let budget = self.uploads.budget;
        self.sync_maps();
        let lake_area = self.lake_area();
        if self.rivers.set_lake_area(lake_area) {
            self.request_rivers();
        }
        for layer in &mut self.layers {
            if let Some(rivers) = &mut layer.rivers
                && rivers.rivers.set_lake_area(lake_area)
            {
                rivers.rivers.request();
            }
            // The rivers of the layer that arrived.
            if let Some(rivers) = &mut layer.rivers
                && let Some(channels) = rivers.rivers.poll()
            {
                rivers.channels = Some(channels);
                rivers.sent = false;
            }
        }

        // The full heightmap comes first. While a copy waits for texels, the
        // full heightmap gets one half of the budget.
        let copies = self.layers.iter().filter_map(|layer| layer.copy.as_ref());
        let waiting = copies.into_iter().any(|copy| !copy.uploads.is_empty());
        let mut room = budget;
        let mut first = true;
        match self.full {
            Some(key) => {
                let part = if waiting { budget / 2 } else { budget };
                let sent = self.uploads.send(&self.map, key, &self.link, part, true);
                room = room.saturating_sub(sent);
                first = sent == 0;
                self.full_loaded |= self.uploads.is_empty();
            }
            None => self.uploads.clear(),
        }
        for layer in &mut self.layers {
            let own = layer.reduced.as_ref().or(layer.full.as_ref());
            let map = own.unwrap_or(&self.map);
            let Some(copy) = &mut layer.copy else {
                continue;
            };
            let sent = copy.uploads.send(map, copy.key, &self.link, room, first);
            room = room.saturating_sub(sent);
            first &= sent == 0;
            copy.loaded |= copy.uploads.is_empty();
            if copy.loaded {
                layer.old_copy = None;
            }
        }

        // A stroke with inlets keeps the rivers on the GPU until its end.
        if self
            .stroke
            .as_ref()
            .is_some_and(|active| active.keeps_rivers)
        {
            return;
        }
        let window = self.view_window();
        if window != self.chosen {
            self.chosen = window;
            match window {
                Some(window) => {
                    self.rivers.set_world_km(self.world_km);
                    self.rivers.request_window(&self.map, window);
                }
                None => {
                    self.rivers.drop_window();
                    // The window on the GPU stays until the next one
                    // arrives. A far view has no next one.
                    if self.window.take().is_some() {
                        self.link.push(tag, Op::Window(None));
                    }
                }
            }
        }
        if let Some(channels) = self.rivers.poll() {
            self.link.push(tag, Op::Channels(channels.clone()));
            self.channels = Some(channels);
            self.channels_sent = false;
        }
        if let Some(window) = self.rivers.poll_window() {
            self.link.push(tag, Op::Window(Some(window.clone())));
            self.window = Some(window);
        }
    }

    /// Starts the import of an equirectangular image on a worker thread. The
    /// image replaces the heightmap. One import runs at a time.
    pub fn start_import(&mut self, path: PathBuf) {
        // The import is for the raster layer that the brush paints after
        // the stroke that runs.
        let target = self.pending.unwrap_or(self.raster);
        self.start_import_into(target, Source::Path(path));
    }

    /// Starts the import of an image into a raster layer. The faces wait
    /// until the brush paints that layer.
    pub fn start_import_into(&mut self, target: Option<RasterId>, source: Source) {
        if let Some(job) = &self.import {
            let name = match &source {
                Source::Path(path) => import::file_name(path),
                Source::Image { name, .. } => name.clone(),
            };
            let text = format!("Cannot import {name}: {} is still importing", job.name);
            self.import_result = Some(Err(text));
            return;
        }
        self.import_result = None;
        let layer = target.and_then(|id| self.layer(id));
        let face_size = layer.map_or(self.map.face_size(), |layer| layer.face_size);
        self.import = Some(Job::start(source, face_size));
        self.import_target = target;
        self.import_fit = false;
    }

    /// Starts the import of an image file into a raster layer, with a fit at
    /// its end. The levels of the image stay in an open stroke until
    /// `finish_fit` or `cancel_fit`.
    pub fn start_fit_import(&mut self, target: Option<RasterId>, path: PathBuf) {
        if self.fitting.is_some() {
            let name = import::file_name(&path);
            self.import_result = Some(Err(format!("Cannot import {name}: a fit is open")));
            return;
        }
        let running = self.import.is_some();
        self.start_import_into(target, Source::Path(path));
        self.import_fit = !running;
    }

    /// The raster layer of the fit that is open.
    pub fn fitting(&self) -> Option<RasterId> {
        self.fitting.as_ref().map(|(id, _)| *id)
    }

    /// The fit that the shader applies to the layer under fit.
    pub fn fit_uniform(&self) -> Option<level_fit::FitUniform> {
        self.fit_uniform
    }

    /// Shows the layer under fit with `uniform`, from `LevelFit::uniform`,
    /// in the elevation range `range`, with the bands of
    /// `level_fit::preview_bands`. An invalid range keeps the range.
    pub fn set_fit(&mut self, uniform: level_fit::FitUniform, range: Elevation) {
        if self.fitting.is_none() {
            return;
        }
        if range.min.is_finite() && range.max.is_finite() && range.min < range.max {
            self.map.bands = level_fit::preview_bands(range);
        }
        self.fit_uniform = Some(uniform);
    }

    /// Ends the fit that is open. Each level of the image becomes the level
    /// at its index in `table`, the layer gets the elevation range `range`,
    /// and the import with its fit becomes one undo step. Returns `false`
    /// with no fit or an invalid range.
    pub fn finish_fit(&mut self, table: &[u16], range: Elevation) -> bool {
        let Some((_, old)) = &self.fitting else {
            return false;
        };
        let Some(bands) = old.with_range_kept(range.min, range.max) else {
            return false;
        };
        let new_range = (old.min(), old.max()) != (range.min, range.max);
        self.map.map_levels(table);
        self.map.bands = bands;
        self.map.end_stroke();
        if new_range && self.memory_undo {
            // The undo steps in memory hold levels of the old range.
            self.map.set_undo_steps(false);
            self.map.set_undo_steps(true);
        }
        self.edits += 1;
        self.fitting = None;
        self.fit_uniform = None;
        self.request_rivers();
        true
    }

    /// Closes the fit that is open, and puts back the heightmap and the
    /// bands from before the import. The undo and redo steps stay as they
    /// are.
    pub fn cancel_fit(&mut self) {
        let Some((_, bands)) = self.fitting.take() else {
            return;
        };
        self.fit_uniform = None;
        self.map.cancel_stroke();
        self.map.bands = bands;
        // The import started after a save.
        self.map.clear_changes();
        self.map.mark_reset();
    }

    pub fn importing(&self) -> bool {
        self.import.is_some()
    }

    /// The text that tells how far the import is, or `None` with no import.
    pub fn import_progress(&self) -> Option<String> {
        self.import.as_ref().map(Job::progress)
    }

    /// How far the import is, from 0 to 1: the part of the faces that it
    /// stored. `None` with no import.
    pub fn import_fraction(&self) -> Option<f32> {
        (self.import.as_ref()).map(|job| {
            let part = job.part.as_ref().map_or(0.0, import::Part::fraction);
            (job.faces as f32 + part) / FACES as f32
        })
    }

    /// Waits for the end of the import. If a stroke is not complete, the call
    /// returns before the first face, and `advance` continues the import.
    pub fn wait_import(&mut self) {
        self.pump_import(true);
    }

    /// Takes the result of the last import.
    pub fn take_import_result(&mut self) -> Option<ImportResult> {
        self.import_result.take()
    }

    /// Moves the faces that the worker made into the heightmap. Without
    /// `block`, one call takes one face at most.
    fn pump_import(&mut self, block: bool) {
        loop {
            self.switch_if_idle();
            if self.import.is_some() && self.import_target != self.raster {
                return;
            }
            // A stroke that is open owns the undo entry of the heightmap, and
            // its texels come back from the GPU later. The first face waits
            // for the end of each stroke.
            let idle = self.stroke.is_none() && self.inputs.is_empty() && self.test.is_none();
            let Some(job) = &mut self.import else {
                return;
            };
            // Before the worker has the file, it sends no face.
            if job.info.is_some() && !job.started && !idle {
                return;
            }
            let mut part = match job.part.take() {
                Some(part) => part,
                None => match job.next(block) {
                    Step::Wait => return,
                    Step::Read => continue,
                    Step::Face(face, levels) => import::Part {
                        face,
                        levels,
                        row: 0,
                    },
                    Step::Failed(text) => {
                        // The faces that arrived go back out of the heightmap.
                        if job.started {
                            self.map.cancel_stroke();
                        }
                        self.import = None;
                        self.import_result = Some(Err(text));
                        continue;
                    }
                },
            };
            if !job.started {
                self.map.begin_stroke();
                job.started = true;
            }
            // One frame takes a band of rows, so that the frame stays short.
            let n = self.map.face_size();
            let end = (part.row + import_rows(n, self.map.tile_size())).min(n);
            let rows = &part.levels[part.row * n..end * n];
            self.map.store_rows(part.face, part.row, rows);
            part.row = end;
            if end < n {
                job.part = Some(part);
            } else {
                job.faces += 1;
            }
            if job.faces == FACES {
                let fit = std::mem::take(&mut self.import_fit);
                match self.import_target.or(self.raster).filter(|_| fit) {
                    Some(id) => self.fitting = Some((id, self.map.bands.clone())),
                    None => self.edits += u64::from(self.map.end_stroke()),
                }
                self.import_result = self.import.take().and_then(|job| job.info).map(Ok);
            }
            if !block {
                return;
            }
        }
    }

    /// Starts the export of a heightmap to a GeoTIFF file on a worker
    /// thread. The file gets the heightmap of this moment, and painting
    /// continues. `raster` is the record of the raster layer in the project.
    /// With no record, the file gets the heightmap that the brush paints.
    /// One export runs at a time. Returns `false` with an error result if
    /// the globe is busy or an export runs.
    pub fn start_export(
        &mut self,
        path: PathBuf,
        world: &vale_store::World,
        raster: Option<&vale_store::Raster>,
    ) -> bool {
        self.start_export_of(path, world, raster, RasterExport::default(), None)
    }

    /// The same as `start_export`. `loaded` is the whole heightmap of the
    /// layer from the project file, for a layer that has only its reduced
    /// heightmap here.
    pub fn start_export_of(
        &mut self,
        path: PathBuf,
        world: &vale_store::World,
        raster: Option<&vale_store::Raster>,
        options: RasterExport,
        loaded: Option<Heightmap>,
    ) -> bool {
        let name = import::file_name(&path);
        let refusal = match &self.export {
            Some(job) => Some(format!("{} is still exporting", job.name)),
            // The heightmap is behind the GPU during a stroke.
            None if self.busy() => Some("an edit is still in progress".to_string()),
            None => None,
        };
        if let Some(why) = refusal {
            let text = format!("Cannot export {name}: {why}");
            self.export_result = Some(Err(ExportError::Failed(text)));
            return false;
        }
        self.export_result = None;
        let map = raster.and_then(|raster| self.raster_map(raster.id));
        let map = match (map, loaded) {
            (Some(map), _) => map.snapshot(),
            (None, Some(loaded)) => loaded,
            (None, None) => self.map.snapshot(),
        };
        let job = export::Job::start(map, world.clone(), raster.cloned(), options, path);
        self.export = Some(job);
        true
    }

    pub fn exporting(&self) -> bool {
        self.export.is_some()
    }

    /// The text that tells how far the export is, or `None` with no export.
    pub fn export_progress(&self) -> Option<String> {
        self.export.as_ref().map(export::Job::progress)
    }

    /// The share of the export that is done, from 0 to 1, or `None` with no
    /// export.
    pub fn export_fraction(&self) -> Option<f32> {
        self.export.as_ref().map(export::Job::fraction)
    }

    /// Stops the export. The result is a cancel after the worker stops.
    pub fn cancel_export(&mut self) {
        if let Some(job) = &self.export {
            job.cancel();
        }
    }

    /// Waits for the end of the export.
    pub fn wait_export(&mut self) {
        self.pump_export(true);
    }

    /// Takes the result of the last export.
    pub fn take_export_result(&mut self) -> Option<ExportResult> {
        self.export_result.take()
    }

    /// Gives the export that did not start its error text.
    pub fn fail_export(&mut self, text: String) {
        self.export_result = Some(Err(ExportError::Failed(text)));
    }

    /// Moves the result of the worker to `export_result`.
    fn pump_export(&mut self, block: bool) {
        let result = self.export.as_mut().and_then(|job| job.result(block));
        if result.is_some() {
            self.export = None;
            self.export_result = result;
        }
    }

    /// Starts the stroke test or the ridge test.
    pub fn start_stroke_test(&mut self, kind: stroke_test::Kind) {
        // The test paints the raster layer that waits for the brush.
        if self.pending.is_some() {
            self.test_wanted = Some(kind);
            return;
        }
        // The first stroke waits for the texels that go to the GPU.
        let free = !self.switch_blocked() && self.import.is_none();
        if self.format.is_some() && free {
            self.test = Some(StrokeTest::new(self.brush, kind));
            self.test_report = None;
        }
    }

    /// Starts the zoom test in the current view. It takes `seconds`.
    pub fn start_zoom_test(&mut self, seconds: f64) {
        self.zoom_test = Some(ZoomTest::new(self.zoom(), seconds));
        self.zoom_report = None;
    }

    /// True while the stroke test or the ridge test runs.
    pub fn stroke_testing(&self) -> bool {
        self.test.is_some()
    }

    /// True while the zoom test runs.
    pub fn zoom_testing(&self) -> bool {
        self.zoom_test.is_some()
    }

    /// The zoom of the current view.
    pub fn zoom(&self) -> f64 {
        match self.world_view {
            WorldView::Globe => self.view.zoom,
            WorldView::Flat => self.flat.zoom,
        }
    }

    pub fn set_zoom(&mut self, zoom: f64) {
        match self.world_view {
            WorldView::Globe => self.view.zoom = zoom.clamp(view::ZOOM_MIN, view::ZOOM_MAX),
            WorldView::Flat => self.flat.zoom = zoom.clamp(flat::ZOOM_MIN, flat::ZOOM_MAX),
        }
    }

    /// Sets the zoom of the frame that starts at `now`. Returns `true`
    /// while the zoom test runs.
    fn run_zoom_test(&mut self, now: Instant) -> bool {
        let Some(mut test) = self.zoom_test.take() else {
            return false;
        };
        match test.zoom(now) {
            Some(zoom) => {
                self.set_zoom(zoom);
                self.zoom_test = Some(test);
                true
            }
            None => {
                self.set_zoom(test.saved);
                self.zoom_report = Some(test.report());
                false
            }
        }
    }

    /// Runs the brush for one frame. `now` is the start of the frame. Returns
    /// `true` if the brush needs one more frame.
    #[tracing::instrument(name = "globe.advance", skip_all)]
    pub fn advance(&mut self, now: Instant) -> bool {
        let zooming = self.run_zoom_test(now);
        self.details.idle_frame();
        if self.format.is_none() {
            self.sync_maps();
            self.inputs.clear();
            self.pump_import(false);
            self.pump_export(false);
            return zooming || self.import.is_some() || self.export.is_some();
        }
        // The count comes first. A result that arrives after this line makes
        // one more frame.
        let in_flight = self.link.busy.any();
        self.switch_if_idle();
        self.check_budget();
        // An import starts in the frame after the end of a stroke, so that
        // the stroke and the import are two edits.
        self.pump_import(false);
        self.pump_export(false);
        self.read_events();
        // An undo or a redo goes to the GPU before the stamps of the next
        // stroke.
        self.queue_changes();
        self.run_test(now, in_flight);
        self.read_inputs();
        self.erode(now);
        self.uplift(now);
        self.hold(now, in_flight);
        self.ridge(now, in_flight);
        self.range();
        self.mountains(now);
        self.volcanoes();
        self.margin();
        self.basin();
        self.island_chain();
        self.island_area();
        self.send_stamps(now);
        if let Some(active) = &mut self.stroke
            && active.ended
            && active.held.is_none()
        {
            active.finishing.get_or_insert(now);
        }
        // A held stroke with no work in progress needs no frames.
        let busy = (self.busy() && !self.held_idle()) || self.loading() || self.details_loading();
        let compiling = compile::compiling();
        zooming || in_flight || busy || compiling || self.rivers.pending() || self.export.is_some()
    }

    #[tracing::instrument(name = "globe.read_events", skip_all)]
    fn read_events(&mut self) {
        while let Ok(event) = self.events.try_recv() {
            match event {
                Event::Done {
                    stroke,
                    sample,
                    done,
                } => self.stats.delay(stroke, sample, done),
                Event::Passes { stroke, passes } => self.stats.passes(stroke, passes),
                Event::Texels {
                    stroke,
                    face,
                    rect,
                    data,
                } => {
                    let Some(active) = self.stroke.as_mut().filter(|a| a.id == stroke) else {
                        continue;
                    };
                    let _span = tracing::info_span!(
                        "globe.texels",
                        face,
                        width = rect.x1 - rect.x0,
                        height = rect.y1 - rect.y0
                    )
                    .entered();
                    // Only the tiles that the stroke changed go to the
                    // rivers, the reduced heightmap, and the reduced copy
                    // of the layer.
                    let face = face as usize;
                    let changed = tracing::info_span!("heightmap.store_rect")
                        .in_scope(|| self.map.store_rect_changed(face, rect, &data));
                    tracing::info_span!("rivers.update", tiles = changed.len()).in_scope(|| {
                        for &rect in &changed {
                            self.rivers.update(&self.map, face, rect);
                        }
                    });
                    let budget = self.uploads.budget;
                    let stored = Changes {
                        reset: false,
                        rects: changed.into_iter().map(|rect| (face, rect)).collect(),
                    };
                    let layer = self.layers.iter_mut().find(|l| Some(l.id) == self.raster);
                    if let Some(layer) = layer {
                        let _span = tracing::info_span!("layer.changed").entered();
                        layer.changed(Some(&self.map), &stored, budget);
                    }
                    let left = active.reading.get_or_insert(1);
                    *left -= 1;
                    if *left == 0 {
                        // The fill marks its tiles as changed, so the next
                        // frame sends them to the GPU and the rivers.
                        if active.fills_holes {
                            let _span = tracing::info_span!("heightmap.fill_coast_holes").entered();
                            self.map.fill_coast_holes();
                        }
                        self.request_rivers();
                        let _span = tracing::info_span!("heightmap.end_stroke").entered();
                        self.edits += u64::from(self.map.end_stroke());
                        self.stroke = None;
                    }
                }
            }
        }
    }

    fn run_test(&mut self, now: Instant, in_flight: bool) {
        let Some(mut test) = self.test.take() else {
            return;
        };
        // A held stroke of the test is applied after its pen up.
        if test.waiting() {
            let active = self.stroke.as_mut().filter(|a| a.ended);
            if let Some(held) = active.and_then(|a| a.held.as_mut()) {
                held.apply = true;
            }
        }
        let idle = self.stroke.is_none() && self.inputs.is_empty();
        if !test.drawing() && idle {
            test.finish(now);
            match test.next() {
                Some(part) => {
                    self.brush = test.brush(part);
                    self.inputs.push_back(Input::Down);
                    test.begin(now, part);
                }
                // The last delay must arrive before the report.
                None if in_flight => {}
                None => {
                    self.brush = test.saved;
                    let mut report = self.stats.report(test.count());
                    report.push_str(&test.times_report());
                    self.test_report = Some(report);
                    return;
                }
            }
        }
        let radius = (test.radius()).unwrap_or_else(|| self.brush.radius(self.radius()));
        for dir in test.due(now) {
            let sample = Sample {
                dir: Some(dir),
                flow: brush::FIXED_FLOW,
                radius,
            };
            self.inputs.push_back(Input::Sample(sample, now));
        }
        if test.end_if_complete(now) {
            self.inputs.push_back(Input::Up);
        }
        self.test = Some(test);
    }

    #[tracing::instrument(name = "globe.read_inputs", skip_all)]
    fn read_inputs(&mut self) {
        while let Some(&input) = self.inputs.front() {
            match input {
                Input::Down => {
                    // A new stroke on a held basin changes its area or draws
                    // a river, in the same undo step. It does not wait for
                    // the worker.
                    if self.tool == Tool::Brush && self.brush.mode == Mode::Basin {
                        let active = self.stroke.as_mut().filter(|a| a.ended);
                        let held = active.filter(|a| a.held.as_ref().is_some_and(|h| !h.apply));
                        if let Some(active) = held
                            && let Some(basin) = &mut active.basin
                        {
                            basin.next_stroke(self.brush.area_paint);
                            active.stroke = Stroke::default();
                            active.sampled = None;
                            active.ended = false;
                            active.finishing = None;
                            self.inputs.pop_front();
                            continue;
                        }
                    }
                    // A new stroke on a held Mountains area or island changes
                    // the area, in the same undo step. It does not wait for
                    // the worker: the build that waits goes first, and the
                    // builds of the new stroke follow it.
                    if self.tool == Tool::Brush && builds_area(self.brush.mode) {
                        let active = self.stroke.as_mut().filter(|a| a.ended);
                        let held = active.filter(|a| a.held.as_ref().is_some_and(|h| !h.apply));
                        if let Some(active) = held
                            && let (Some(held), Some(paint)) =
                                (&mut active.held, &mut active.mountains)
                        {
                            // A change of the settings that waits to hold
                            // still builds the area now.
                            if held.wanted != (held.spec, held.flow) {
                                (held.spec, held.flow) = held.wanted;
                                paint.rebuild = true;
                            }
                            let map = &self.map;
                            paint.flush(
                                &mut self.mountaineer,
                                &self.brush,
                                (self.world_km, self.world_seed),
                                || map.snapshot(),
                                Instant::now(),
                            );
                            paint.next_stroke(self.brush.area_subtract());
                            active.stroke = Stroke::default();
                            active.sampled = None;
                            active.ended = false;
                            active.finishing = None;
                            self.inputs.pop_front();
                            continue;
                        }
                    }
                    // A new stroke that starts near the line of a held ocean
                    // ridge draws a fracture zone of it, in the same undo
                    // step.
                    if self.tool == Tool::Brush && self.brush.mode == Mode::OceanRidge {
                        let active = self.stroke.as_mut().filter(|a| a.ended);
                        let held = active.filter(|a| a.held.as_ref().is_some_and(|h| !h.apply));
                        if let Some(active) = held
                            && let (Some(held), Some(ridge)) = (&active.held, &mut active.ridge)
                        {
                            // The first place of the pen decides.
                            let first = match self.inputs.get(1) {
                                None => break,
                                Some(Input::Sample(sample, _)) => sample.dir,
                                Some(_) => None,
                            };
                            let reach = FRACTURE_REACH * held.radius;
                            if first.is_some_and(|p| ridge.distance(p) <= reach) {
                                ridge.guide = Some(Vec::new());
                                active.stroke = Stroke::default();
                                active.sampled = None;
                                active.ended = false;
                                self.inputs.pop_front();
                                continue;
                            }
                        }
                    }
                    if let Some(active) = &mut self.stroke {
                        // The stroke before this one still waits for its
                        // texels. A new stroke applies a held one.
                        active.ended = true;
                        active.held = None;
                        break;
                    }
                    // A strip that waits has texels from before the stroke.
                    // It must reach the GPU before the first stamp.
                    if self.uploading() {
                        break;
                    }
                    // The import has the undo entry of the heightmap.
                    if self.import.as_ref().is_some_and(|job| job.started) {
                        break;
                    }
                    self.strokes += 1;
                    // `queued` counts the inputs that wait behind this one.
                    tracing::info!(
                        mode = ?self.brush.mode,
                        tool = ?self.tool,
                        queued = self.inputs.len() - 1,
                        "stroke.begin"
                    );
                    self.map.begin_stroke();
                    if matches!(
                        self.brush.mode,
                        Mode::Paint
                            | Mode::Coastline
                            | Mode::Seamounts
                            | Mode::AbyssalHills
                            | Mode::Margin
                            | Mode::Plateau
                            | Mode::Scarp
                            | Mode::Trench
                    ) {
                        // The stamps of the last stroke are in the queue
                        // before this change.
                        let tag = self.tag();
                        self.link.push(tag, Op::BeginStroke);
                    }
                    let points = self.brush.points(self.radius());
                    self.stats
                        .begin_stroke(self.strokes, self.brush.mode, points);
                    let erode = (self.brush.mode == Mode::Erode).then(Eroding::default);
                    let eroding = self.brush.mode == Mode::Uplift && self.brush.erosion > 0.0;
                    let uplift = eroding.then(Uplifting::default);
                    let sea = SeaStroke::of(
                        &self.brush,
                        self.world_km,
                        self.world_seed,
                        self.map.face_size(),
                    );
                    let mountains = builds_area(self.brush.mode).then(|| {
                        // The worker gets the ground of the area at its
                        // first build.
                        self.mountaineer.cancel();
                        Mountaining::new(self.brush.mode, self.brush.area_subtract())
                    });
                    let basin = (self.brush.mode == Mode::Basin).then(|| {
                        self.basiner.cancel();
                        let rain = self.world_rain;
                        let spec = self.brush.basin_spec(self.world_km, self.world_seed, rain);
                        Basining::new(self.brush.area_paint, spec)
                    });
                    self.stroke = Some(Active {
                        id: self.strokes,
                        stroke: Stroke::default(),
                        touched: [None; FACES],
                        sampled: None,
                        erode,
                        uplift,
                        ridge: None,
                        basin,
                        island: None,
                        mountains,
                        sea,
                        held: None,
                        ended: false,
                        reading: None,
                        finishing: None,
                        keeps_rivers: self.brush.mode == Mode::Coastline
                            && self.brush.inlet_kind != vale_terrain::InletKind::None,
                        fills_holes: self.brush.mode == Mode::Coastline,
                    });
                }
                Input::Sample(sample, time) => {
                    if let Some(active) = self.stroke.as_mut().filter(|a| !a.ended) {
                        // The first sample gives the radius of the line.
                        // A fracture zone of a held ocean ridge is not a new
                        // stroke.
                        let guide = active.ridge.as_ref().is_some_and(|r| r.guide.is_some());
                        if active.sampled.is_none() && !guide {
                            let (km, seed, n) =
                                (self.world_km, self.world_seed, self.map.face_size());
                            active.ridge = line_of(&self.brush, km, seed, n, sample.radius);
                            if self.brush.mode == Mode::IslandChain {
                                let island =
                                    Islanding::new(&self.brush, km, seed, n, sample.radius);
                                active.island = Some(island);
                            }
                            if let Some(mountains) = &mut active.mountains {
                                mountains.paint.radius = sample.radius;
                            }
                            if let Some(basin) = &mut active.basin {
                                basin.paint.radius = sample.radius;
                            }
                            // The first stroke of the Mountains mode or of
                            // the Island mode starts a held area.
                            if active.mountains.is_some() && active.held.is_none() {
                                let spec = HeldSpec::area(self.brush.mode, &self.brush, km, seed);
                                active.held = Some(Held {
                                    mode: self.brush.mode,
                                    size: (self.brush.size_points, self.brush.lock),
                                    radius: sample.radius,
                                    drawn_flow: self.brush.flow,
                                    flow: self.brush.flow,
                                    spec,
                                    wanted: (spec, self.brush.flow),
                                    changed: time,
                                    apply: false,
                                });
                            }
                            let spec = match &active.ridge {
                                Some(Ridging {
                                    line: BrushLine::Ridge(line),
                                    ..
                                }) => Some(HeldSpec::Ridge(line.spec())),
                                Some(Ridging {
                                    line: BrushLine::Trench(line),
                                    ..
                                }) => Some(HeldSpec::Trench(line.spec())),
                                _ => None,
                            };
                            if let Some(spec) = spec {
                                active.held = Some(Held {
                                    mode: self.brush.mode,
                                    size: (self.brush.size_points, self.brush.lock),
                                    radius: sample.radius,
                                    drawn_flow: self.brush.flow,
                                    flow: self.brush.flow,
                                    spec,
                                    wanted: (spec, self.brush.flow),
                                    changed: time,
                                    apply: false,
                                });
                            }
                        }
                        active.sampled = Some(time);
                        if let Some(erode) = &mut active.erode {
                            erode.sample(&self.brush, sample);
                        } else {
                            let map = &self.map;
                            let level_at = |dir: V3| map.sample(dir);
                            let mut stamps = Vec::new();
                            active.stroke.add_sample(
                                &self.brush,
                                map.face_size(),
                                sample,
                                level_at,
                                &mut stamps,
                            );
                            if let Some(ridge) = &mut active.ridge {
                                ridge.extend(&stamps);
                                stamps.clear();
                            }
                            if let Some(basin) = &mut active.basin {
                                basin.extend(&stamps);
                                stamps.clear();
                            }
                            if let Some(island) = &mut active.island {
                                island.extend(&stamps);
                                stamps.clear();
                            }
                            if let Some(mountains) = &mut active.mountains {
                                mountains.paint.extend(&stamps);
                                stamps.clear();
                            }
                            if let Some(sea) = &mut active.sea {
                                sea.extend(map, &stamps, time);
                                stamps.clear();
                            }
                            for stamp in &mut stamps {
                                set_world(
                                    stamp,
                                    &self.brush,
                                    map.face_size(),
                                    self.world_km,
                                    self.world_seed,
                                );
                                // The relief of the noise mode needs heights.
                                if !self.height {
                                    stamp.relief = 0.0;
                                }
                                self.backlog.push(map.stamp_plan(stamp), time);
                            }
                            if let Some(uplift) = &mut active.uplift {
                                uplift.stamps.extend(stamps);
                            }
                        }
                    }
                }
                Input::Up => {
                    if let Some(active) = self.stroke.as_mut().filter(|a| !a.ended) {
                        active.ended = true;
                        let map = &self.map;
                        let mut stamps = Vec::new();
                        active
                            .stroke
                            .finish(&self.brush, map.face_size(), &mut stamps);
                        if let Some(ridge) = &mut active.ridge {
                            ridge.extend(&stamps);
                            stamps.clear();
                            // A fracture zone that the line cannot take
                            // changes nothing.
                            if let Some(guide) = ridge.guide.take()
                                && let BrushLine::Ridge(line) = &mut ridge.line
                                && line.add_guide(&guide)
                            {
                                ridge.resend();
                            }
                            // The heightmap holds the ground from before
                            // the stroke.
                            if let BrushLine::Hotspot(line) = &mut ridge.line {
                                line.finish(map);
                            }
                        }
                        if let Some(basin) = &mut active.basin {
                            basin.extend(&stamps);
                            stamps.clear();
                            let time = active.sampled.unwrap_or_else(Instant::now);
                            let changed = basin.end_stroke();
                            // The first stroke that gives an area makes a held
                            // basin.
                            if changed && active.held.is_none() && !basin.paint.area.is_empty() {
                                let spec = HeldSpec::Basin(basin.spec);
                                active.held = Some(Held {
                                    mode: Mode::Basin,
                                    size: (self.brush.size_points, self.brush.lock),
                                    radius: basin.paint.radius,
                                    drawn_flow: self.brush.flow,
                                    flow: self.brush.flow,
                                    spec,
                                    wanted: (spec, self.brush.flow),
                                    changed: time,
                                    apply: false,
                                });
                            }
                            if active.held.is_none() {
                                basin.stale = false;
                            }
                        }
                        if let Some(island) = &mut active.island {
                            island.extend(&stamps);
                            stamps.clear();
                        }
                        if let Some(mountains) = &mut active.mountains {
                            mountains.paint.extend(&stamps);
                            stamps.clear();
                        }
                        if let Some(sea) = &mut active.sea {
                            let time = active.sampled.unwrap_or_else(Instant::now);
                            sea.extend(map, &stamps, time);
                            stamps.clear();
                        }
                        for stamp in &mut stamps {
                            set_world(
                                stamp,
                                &self.brush,
                                map.face_size(),
                                self.world_km,
                                self.world_seed,
                            );
                            if !self.height {
                                stamp.relief = 0.0;
                            }
                            let time = active.sampled.unwrap_or_else(Instant::now);
                            self.backlog.push(map.stamp_plan(stamp), time);
                        }
                        if let Some(uplift) = &mut active.uplift {
                            uplift.stamps.extend(stamps);
                        }
                    }
                }
            }
            self.inputs.pop_front();
        }
    }

    /// Sends the erode step that arrived to the GPU. Then asks for the next
    /// step, with the places of the pen after the last one. A pen that holds
    /// still makes a step at its place. One step is in work at a time.
    ///
    /// The first request sets the cells of the stroke. If the stroke has the
    /// window of the brush, that window follows the pen.
    fn erode(&mut self, now: Instant) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(erode) = &mut active.erode else {
            return;
        };
        if let Some(step) = self.eroder.poll().filter(|step| !step.is_empty()) {
            for (touched, rect) in active.touched.iter_mut().zip(step.rects()) {
                if let Some(rect) = rect {
                    *touched = Some(union(*touched, rect));
                }
            }
            let stroke = active.id;
            self.link.push(tag, Op::Erode { stroke, step });
        }
        if self.eroder.pending() {
            return;
        }
        let mut brushes = std::mem::take(&mut erode.brushes);
        if brushes.is_empty() && !active.ended {
            brushes.extend(erode.held);
        }
        if brushes.is_empty() {
            return;
        }
        let seconds = match erode.stepped {
            Some(last) if !self.rivers.sync() => {
                let seconds = now.saturating_duration_since(last).as_secs_f64();
                seconds.clamp(*ERODE_SECONDS.start(), *ERODE_SECONDS.end())
            }
            _ => ERODE_SYNC_SECONDS,
        };
        erode.stepped = Some(now);
        let (first, last) = (brushes[0], brushes[brushes.len() - 1]);
        let face_size = self.map.face_size();
        let (begun, window) = (erode.begun, erode.window);
        let mut next = window;
        if !begun {
            next = erode_window(self.chosen, first.center, first.radius, face_size);
            self.eroder.begin(self.erode_ground(next));
        } else if let Some(window) = window
            && near_side(&window, last.center, last.radius)
        {
            let moved = brush_window(last.center, last.radius, face_size);
            if moved != window {
                let heights = WindowHeights::new(&self.map, moved);
                self.eroder.move_to(Ground::Follow(heights));
                next = Some(moved);
            }
        }
        if let Some(erode) = self.stroke.as_mut().and_then(|a| a.erode.as_mut()) {
            (erode.begun, erode.window) = (true, next);
        }
        let rate = self.brush.strength_m * ERODE_RATE * seconds;
        self.eroder.set_rain(self.world_rain);
        self.eroder
            .set_branching(self.world_seed, self.brush.branching);
        self.eroder.set_deposition(self.brush.deposition);
        self.eroder
            .set_channel(self.brush.channel_shape(self.world_km));
        self.eroder
            .request(brushes, rate, Lift::None, self.brush.limits());
    }

    /// Sends the erode step of an uplift stroke that arrived to the GPU, and
    /// then weather stamps on the ground of that step. Then asks for the
    /// next step, with the stamps after the last one. One step is in work at
    /// a time.
    ///
    /// The rate of a step grows with the number of its stamps. Thus the
    /// erosion follows the uplift, and not the speed of the worker.
    fn uplift(&mut self, now: Instant) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(uplift) = &mut active.uplift else {
            return;
        };
        let erosion = self.brush.erosion.clamp(0.0, 1.0);
        if let Some(step) = self.eroder.poll() {
            if !step.is_empty() {
                for (touched, rect) in active.touched.iter_mut().zip(step.rects()) {
                    if let Some(rect) = rect {
                        *touched = Some(union(*touched, rect));
                    }
                }
                let stroke = active.id;
                self.link.push(tag, Op::Erode { stroke, step });
            }
            let stamps = std::mem::take(&mut uplift.asked);
            for stamp in stamps.iter().step_by(UPLIFT_WEATHER_EVERY) {
                let stamp = Stamp {
                    mode: Mode::Weather,
                    flow: stamp.flow * erosion,
                    ..*stamp
                };
                self.backlog.push(self.map.stamp_plan(&stamp), now);
            }
        }
        if self.eroder.pending() || uplift.stamps.is_empty() {
            return;
        }
        let stamps = std::mem::take(&mut uplift.stamps);
        // The cells follow the size of the brush, and the window of the
        // cells follows the pen.
        let (first, last) = (stamps[0], stamps[stamps.len() - 1]);
        let face_size = self.map.face_size();
        match uplift.window {
            None => {
                let window = brush_window(first.center, first.radius, face_size);
                let heights = WindowHeights::new(&self.map, window);
                self.eroder.begin(Ground::Alone(heights));
                uplift.window = Some(window);
            }
            Some(window) if near_side(&window, last.center, last.radius) => {
                let next = brush_window(last.center, last.radius, face_size);
                if next != window {
                    let heights = WindowHeights::new(&self.map, next);
                    self.eroder.move_to(Ground::Alone(heights));
                    uplift.window = Some(next);
                }
            }
            Some(_) => {}
        }
        let brushes = stamps.iter().map(|stamp| ErodeBrush {
            center: stamp.center,
            radius: stamp.radius,
            hardness: stamp.hardness,
            flow: stamp.flow,
        });
        // A slope with no valley erodes less with smaller cells, so the
        // rate grows with the number of cells in the radius.
        let cells = uplift.window.map_or(1.0, |window| {
            let cell = FRAC_PI_2 * window.cell as f64 / window.face_size as f64;
            first.radius / cell
        });
        let rate = erosion * UPLIFT_ERODE_RATE * (cells / 16.0).sqrt() * stamps.len() as f64;
        let limits = self.brush.limits();
        self.eroder.set_rain(self.world_rain);
        self.eroder
            .set_branching(self.world_seed, self.brush.branching);
        self.eroder.set_deposition(self.brush.deposition);
        self.eroder
            .set_channel(self.brush.channel_shape(self.world_km));
        let lift = Lift::Raise(stamps[0].strength);
        self.eroder.request(brushes.collect(), rate, lift, limits);
        uplift.asked = stamps;
    }

    /// Ends the held stroke when another tool, another mode, another layer,
    /// a stroke test, or an import needs the heightmap. Else makes the held
    /// stroke follow the settings of the brush, after they hold still for
    /// `HOLD_SETTLE`. A new change restarts an ocean ridge, after the GPU
    /// did the work before it. A basin follows after its last basin
    /// arrived. After `apply_held`, the stroke ends when its texels follow
    /// the settings.
    fn hold(&mut self, now: Instant, in_flight: bool) {
        let Some(mode) = self.holding() else {
            return;
        };
        let other = self.tool != Tool::Brush || self.brush.mode != mode;
        if other || self.pending.is_some() || self.test_wanted.is_some() || self.import.is_some() {
            if let Some(active) = &mut self.stroke {
                active.held = None;
            }
            return;
        }
        let (km, seed, n) = (self.world_km, self.world_seed, self.map.face_size());
        let globe_radius = self.radius();
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(held) = &mut active.held else {
            return;
        };
        // A line that changes no texel holds nothing. A basin stays held with
        // no area. The erosion of a held trench waits until the stroke is
        // applied.
        let sent = active.ridge.as_ref().is_none_or(Ridging::all_sent);
        let done = active.basin.as_ref().is_none_or(Basining::idle)
            && active.mountains.as_ref().is_none_or(|r| r.done);
        let empty = active.touched.iter().all(Option::is_none);
        if sent && done && active.basin.is_none() && empty {
            active.held = None;
            return;
        }
        let size = (self.brush.size_points, self.brush.lock);
        if size != held.size {
            held.size = size;
            held.radius = self.brush.radius(globe_radius);
        }
        let spec = match held.spec {
            HeldSpec::Mountains(..) => HeldSpec::mountains(&self.brush, km, seed),
            HeldSpec::Island(..) => HeldSpec::area(Mode::Island, &self.brush, km, seed),
            HeldSpec::Compress(..) => HeldSpec::area(Mode::Compress, &self.brush, km, seed),
            HeldSpec::Ridge(_) => HeldSpec::Ridge(self.brush.ridge_spec(held.radius, km, seed)),
            HeldSpec::Basin(_) => HeldSpec::Basin(self.brush.basin_spec(km, seed, self.world_rain)),
            HeldSpec::Trench(_) => HeldSpec::Trench(self.brush.trench_spec(held.radius, km, seed)),
        };
        let wanted = (spec, self.brush.flow);
        if wanted != held.wanted {
            (held.wanted, held.changed) = (wanted, now);
        }
        if wanted == (held.spec, held.flow) {
            if held.apply && sent && done {
                active.held = None;
            }
            return;
        }
        let settled = now.saturating_duration_since(held.changed) >= HOLD_SETTLE;
        if !held.apply && !settled {
            return;
        }
        // A Mountains, Island, or Compress area builds again with the new
        // settings.
        if let (
            HeldSpec::Mountains(..) | HeldSpec::Island(..) | HeldSpec::Compress(..),
            Some(paint),
        ) = (spec, &mut active.mountains)
        {
            if paint.done {
                (held.spec, held.flow) = wanted;
                (paint.rebuild, paint.done) = (true, false);
            }
            return;
        }
        match (spec, &mut active.ridge, &mut active.basin) {
            (HeldSpec::Ridge(_) | HeldSpec::Trench(_), Some(ridge), _) => {
                if in_flight {
                    return;
                }
                let smaller = match (spec.radius(), held.spec.radius()) {
                    (Some(new), Some(old)) => new < old,
                    _ => false,
                };
                (held.spec, held.flow) = wanted;
                let scale = held.flow / held.drawn_flow.max(1e-6);
                let points = ridge.points.iter();
                let points = points.map(|&(dir, flow)| (dir, (flow * scale).min(1.0)));
                ridge.line = match (spec, &ridge.line) {
                    (HeldSpec::Ridge(spec), BrushLine::Ridge(old)) => {
                        let mut line = RidgeLine::new(spec, n, self.brush.elevation);
                        points.for_each(|(dir, flow)| line.push(dir, flow));
                        for guide in old.guide_strokes() {
                            line.add_guide(guide);
                        }
                        BrushLine::Ridge(line)
                    }
                    (HeldSpec::Trench(spec), BrushLine::Trench(_)) => {
                        let mut line = TrenchLine::new(spec, n, self.brush.elevation);
                        points.for_each(|(dir, flow)| line.push(dir, flow));
                        BrushLine::Trench(line)
                    }
                    _ => return,
                };
                ridge.resend();
                // Each part of a plan writes the ground from before the
                // stroke and then the ridge into its rectangle. With the
                // same line, the parts of a radius that is not smaller
                // cover each texel in the reach of the old line. Thus the
                // old ridge shows until the new one covers it. A smaller ridge needs the ground back
                // first.
                if smaller {
                    restore(&self.map, &self.link, tag, &mut active.touched);
                }
            }
            (HeldSpec::Basin(spec), _, Some(basin)) => {
                if !done || self.basiner.pending() {
                    return;
                }
                (held.spec, held.flow) = wanted;
                basin.spec = spec;
                basin.stale = true;
            }
            _ => {}
        }
    }

    /// True if a stroke is held, its texels follow the settings, and no
    /// work of it waits on the CPU. Its last work can still be on the GPU.
    pub fn held_idle(&self) -> bool {
        let Some(active) = self.stroke.as_ref().filter(|a| a.ended) else {
            return false;
        };
        let Some(held) = &active.held else {
            return false;
        };
        let sent = active.ridge.as_ref().is_none_or(Ridging::all_sent);
        let done = active.basin.as_ref().is_none_or(Basining::idle)
            && active.mountains.as_ref().is_none_or(|r| r.done);
        let current = held.wanted == (held.spec, held.flow);
        current && sent && done && self.inputs.is_empty() && self.backlog.is_empty()
    }

    /// True while the held stroke follows a change of the settings.
    pub fn held_updating(&self) -> bool {
        self.holding().is_some() && !self.held_idle()
    }

    /// The work of the stroke after the pen goes up or the held stroke is
    /// applied, if it takes longer than `finish_show`.
    pub fn finishing(&self) -> Option<Finish> {
        let active = self
            .stroke
            .as_ref()
            .filter(|a| a.ended && a.held.is_none())?;
        if active.finishing?.elapsed() < self.finish_show {
            return None;
        }
        if let Some(ridge) = active.ridge.as_ref().filter(|r| !r.all_sent()) {
            let share = ridge.sent as f32 / ridge.line.len().max(1) as f32;
            return Some(Finish::Drawing(share));
        }
        // The worker lays the island chain before it erodes it.
        if let Some(island) = active.island.as_ref().filter(|i| !i.done && !i.laid) {
            let share = if island.asked {
                self.islander.laid_share()
            } else {
                0.0
            };
            return Some(Finish::Drawing(share));
        }
        if self.eroder.pending() || self.islander.pending() {
            return Some(Finish::Eroding);
        }
        Some(Finish::Finishing)
    }

    /// The highest elevation of a held mountains area, in meters, or `None`
    /// before its first result.
    pub fn held_peak_m(&self) -> Option<f64> {
        (self.holding() == Some(Mode::Mountains))
            .then(|| self.mountaineer.peak())?
            .map(|level| self.range.meters(level))
    }

    /// The mode of the held stroke. After the pen goes up, an ocean ridge, a
    /// trench, or a basin shows and follows the settings, and the heightmap
    /// waits for `apply_held`.
    pub fn holding(&self) -> Option<Mode> {
        let active = self.stroke.as_ref().filter(|a| a.ended)?;
        Some(active.held.as_ref()?.mode)
    }

    /// Ends the held stroke after its texels follow the settings. The
    /// heightmap gets its texels, as one undo step.
    pub fn apply_held(&mut self) {
        let active = self.stroke.as_mut().filter(|a| a.ended);
        if let Some(held) = active.and_then(|a| a.held.as_mut()) {
            held.apply = true;
        }
    }

    /// The number of rivers of the held basin.
    pub fn basin_rivers(&self) -> usize {
        let basin = self.stroke.as_ref().and_then(|a| a.basin.as_ref());
        basin.map_or(0, Basining::river_count)
    }

    /// Ends the held stroke with no change. The GPU gets the ground from
    /// before the stroke again.
    pub fn discard_held(&mut self) {
        if self.holding().is_none() {
            return;
        }
        let tag = self.tag();
        if let Some(active) = &mut self.stroke {
            self.basiner.cancel();
            self.islander.cancel();
            self.mountaineer.cancel();
            restore(&self.map, &self.link, tag, &mut active.touched);
        }
        self.map.end_stroke();
        self.stroke = None;
    }

    /// True while the work of the stroke after the pen goes up can stop with
    /// no change: an island chain that the worker lays or erodes.
    pub fn can_cancel_finish(&self) -> bool {
        let active = self.stroke.as_ref().filter(|a| a.ended && a.held.is_none());
        let island = active.and_then(|a| a.mountains.as_ref());
        let island = island.is_some_and(|p| p.mode == Mode::Island && p.working());
        island
            || active
                .and_then(|a| a.island.as_ref())
                .is_some_and(|i| !i.done)
    }

    /// Stops the work of the stroke after the pen goes up, if
    /// `can_cancel_finish`. The GPU gets the ground from before the stroke
    /// again, or an island of the Island mode is held again. The heightmap,
    /// the undo steps, and the project do not change.
    pub fn cancel_finish(&mut self) {
        if !self.can_cancel_finish() {
            return;
        }
        // An applied island stops its erosion and is held again, while the
        // brush is in the Island mode.
        let island = self.tool == Tool::Brush && self.brush.mode == Mode::Island;
        if let Some(active) = self.stroke.as_mut().filter(|_| island)
            && let Some(paint) = active.mountains.as_mut().filter(|p| p.mode == Mode::Island)
        {
            self.islander.cancel();
            let (km, seed) = (self.world_km, self.world_seed);
            let spec = match &paint.settings {
                Some(area) => HeldSpec::island(area),
                None => HeldSpec::area(Mode::Island, &self.brush, km, seed),
            };
            (paint.eroding, paint.eroded) = (false, false);
            active.finishing = None;
            active.held = Some(Held {
                mode: Mode::Island,
                size: (self.brush.size_points, self.brush.lock),
                radius: paint.paint.radius,
                drawn_flow: self.brush.flow,
                flow: self.brush.flow,
                spec,
                wanted: (spec, self.brush.flow),
                changed: Instant::now(),
                apply: false,
            });
            return;
        }
        let tag = self.tag();
        if let Some(active) = &mut self.stroke {
            self.islander.cancel();
            self.mountaineer.cancel();
            restore(&self.map, &self.link, tag, &mut active.touched);
        }
        // The heightmap gets the texels of an island chain only after its
        // work, so it holds the ground from before the stroke.
        self.map.cancel_stroke();
        self.stroke = None;
    }

    /// Sends the ocean ridge, the range, or the trench of the new points of
    /// the line to the GPU. Each plan goes with the ground from before the
    /// stroke, which the heightmap holds until the texels of the stroke come
    /// back.
    ///
    /// The plans of a frame go after the GPU did the plans before them, and
    /// they hold at most `LINE_TEXELS_PER_FRAME` texels after the first
    /// one. An ocean ridge, a trench, and a hotspot track go to the GPU after
    /// the pen goes up.
    #[tracing::instrument(name = "globe.ridge", skip_all)]
    fn ridge(&mut self, now: Instant, in_flight: bool) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(ridge) = &mut active.ridge else {
            return;
        };
        let later = active.held.is_some() || matches!(ridge.line, BrushLine::Hotspot(_));
        if in_flight || (later && !active.ended) {
            return;
        }
        let time = active.sampled.unwrap_or(now);
        let mut texels = 0;
        while !ridge.all_sent() && texels < LINE_TEXELS_PER_FRAME {
            let plan = match ridge.pieces.pop_front() {
                Some(piece) => piece,
                None => {
                    let (plan, end) =
                        tracing::info_span!("line.plan").in_scope(|| ridge.line.plan(ridge.sent));
                    ridge.sent = end;
                    match plan {
                        LineOp::Ridge(plan) => {
                            let pieces = line_pieces(&*plan, |p| &mut p.line, later);
                            ridge.pieces.extend(pieces.map(LineOp::Ridge));
                            continue;
                        }
                        LineOp::Hotspot(plan) => {
                            let pieces = line_pieces(&*plan, |p| &mut p.line, later);
                            ridge.pieces.extend(pieces.map(LineOp::Hotspot));
                            continue;
                        }
                        LineOp::Trench(plan) => {
                            let pieces = line_pieces(&*plan, |p| &mut p.line, later);
                            ridge.pieces.extend(pieces.map(LineOp::Trench));
                            continue;
                        }
                        plan => plan,
                    }
                }
            };
            let mut ground = Vec::new();
            for (face, rect) in plan.rects().iter().enumerate() {
                let Some(rect) = *rect else { continue };
                active.touched[face] = Some(union(active.touched[face], rect));
                let mut data = Vec::new();
                tracing::info_span!("heightmap.read_rect")
                    .in_scope(|| self.map.read_rect(face, rect, &mut data));
                ground.push((face as u32, rect, data));
            }
            if ground.is_empty() {
                continue;
            }
            let count: usize = ground.iter().map(|(_, _, data)| data.len()).sum();
            texels += count;
            self.stats.stamps(active.id, 1, count as u64);
            tracing::info!(texels = count, queued = ridge.pieces.len(), "line.push");
            let stroke = active.id;
            let op = Op::Line {
                plan,
                ground,
                stroke,
                time,
            };
            self.link.push(tag, op);
        }
    }

    /// Holds the erode step of a range stroke that arrived. Then asks for
    /// the steps of the part of the line that new points no longer change.
    /// After the last plan and the last step, sends the held steps to the
    /// GPU. One request is in work at a time.
    fn range(&mut self) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(Ridging {
            line: BrushLine::Range(line),
            sent,
            range: Some(range),
            ..
        }) = &mut active.ridge
        else {
            return;
        };
        if range.done {
            return;
        }
        if let Some(step) = self.eroder.poll().filter(|step| !step.is_empty()) {
            for (touched, rect) in active.touched.iter_mut().zip(step.rects()) {
                if let Some(rect) = rect {
                    *touched = Some(union(*touched, rect));
                }
            }
            let last = range.held.last_mut().and_then(Arc::get_mut);
            if !last.is_some_and(|last| last.merge(&step)) {
                range.held.push(step);
            }
        }
        if self.eroder.pending() {
            return;
        }
        let all = active.ended && *sent == line.len();
        let settled = if all { line.length() } else { line.settled() };
        let spec = line.spec();
        if settled - range.lifted >= spec.radius || (all && settled > range.lifted) {
            let u = range.lifted..settled;
            let brushes = line.brushes(u.clone());
            let Some(center) = brushes.get(brushes.len() / 2).map(|b| b.center) else {
                range.lifted = settled;
                return;
            };
            let face_size = self.map.face_size();
            match range.window {
                None => {
                    let window = range_window(center, &spec, face_size);
                    let heights = WindowHeights::new(&self.map, window);
                    self.eroder.begin(Ground::Alone(heights));
                    range.window = Some(window);
                }
                Some(window) if near_side(&window, center, spec.radius) => {
                    let next = range_window(center, &spec, face_size);
                    if next != window {
                        let heights = WindowHeights::new(&self.map, next);
                        self.eroder.move_to(Ground::Alone(heights));
                        range.window = Some(next);
                    }
                }
                Some(_) => {}
            }
            self.eroder.set_rain(self.world_rain);
            self.eroder
                .set_channel(self.brush.channel_shape(self.world_km));
            let erosion = self.brush.erosion.clamp(0.0, 1.0);
            let lift = Lift::Range(Arc::new(line.clone()), u);
            self.eroder.request(Vec::new(), erosion, lift, spec.limits);
            range.lifted = settled;
        } else if all {
            for step in range.held.drain(..) {
                let stroke = active.id;
                self.link.push(tag, Op::Erode { stroke, step });
            }
            range.done = true;
        }
    }

    /// Asks for the band of the stroke, and sends the texels of the builds
    /// that arrived to the GPU. When the worker is idle and the area
    /// changed, asks for the relief of the area, at most each `AREA_GAP`.
    /// After the pen goes up, asks for the last area when its band holds
    /// each point. After a change of the settings, asks for a build of the
    /// whole area.
    fn mountains(&mut self, now: Instant) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(mountains) = active.mountains.as_mut().filter(|r| !r.done) else {
            return;
        };
        mountains.paint.outline(self.mountaineer.sync());
        while let Some(texels) = self.mountaineer.poll() {
            let count = texels.iter().map(|(_, _, data)| data.len() as u64).sum();
            self.stats.stamps(active.id, 1, count);
            for (face, rect, data) in texels {
                active.touched[face] = Some(union(active.touched[face], rect));
                let face = face as u32;
                self.link.push(tag, Op::Upload { face, rect, data });
            }
        }
        if !self.mountaineer.idle() {
            return;
        }
        let (km, seed) = (self.world_km, self.world_seed);
        let paint = &mut mountains.paint;
        if mountains.rebuild {
            mountains.rebuild = false;
            mountains.last = true;
            if let Some(anchor) = paint.anchor.filter(|_| !paint.area.is_empty()) {
                let rings = area::ring_dirs(&paint.area);
                let area = mountains.area(&self.brush, rings, anchor, km, seed);
                self.mountaineer.request(Some(area), MountainStep::Fresh);
            }
            return;
        }
        if mountains.last {
            mountains.done = true;
            return;
        }
        let step = if active.ended {
            // The last build waits for the area of each point.
            if !paint.current() {
                return;
            }
            mountains.last = true;
            // A stroke with no points leaves the area as it is.
            if paint.points.is_empty() {
                return;
            }
            MountainStep::Last
        } else {
            let early = paint.built_at.is_some_and(|t| now - t < AREA_GAP);
            if !paint.changed() || early {
                return;
            }
            MountainStep::Part
        };
        paint.built(now);
        if mountains.last {
            mountains.history.push(paint.area.clone());
            mountains.redo.clear();
        }
        if paint.area.is_empty() {
            // An area with no paint left puts back the ground.
            self.mountaineer.request(None, step);
            return;
        }
        if !self.mountaineer.begun() {
            // The heightmap holds the ground from before the first stroke.
            let ground = tracing::info_span!("heightmap.snapshot").in_scope(|| self.map.snapshot());
            self.mountaineer.begin(ground);
        }
        let Some(anchor) = paint.anchor else {
            return;
        };
        let rings = area::ring_dirs(&paint.area);
        let area = mountains.area(&self.brush, rings, anchor, km, seed);
        self.mountaineer.request(Some(area), step);
    }

    /// After a held island is applied and its last build went to the GPU,
    /// asks the worker to erode it. Sends the texels of the erosion to the
    /// GPU when they arrive.
    fn island_area(&mut self) {
        let tag = self.tag();
        let Some(active) = self.stroke.as_mut().filter(|a| a.ended && a.held.is_none()) else {
            return;
        };
        let Some(paint) =
            (active.mountains.as_mut()).filter(|p| p.mode == Mode::Island && p.done && !p.eroded)
        else {
            return;
        };
        if !paint.eroding {
            let settings = paint.settings.clone();
            let (Some(anchor), Some(settings)) = (paint.paint.anchor, settings) else {
                paint.eroded = true;
                return;
            };
            if paint.paint.area.is_empty() {
                paint.eroded = true;
                return;
            }
            let area = vale_terrain::IslandArea {
                rings: area::ring_dirs(&paint.paint.area),
                anchor,
                ..settings
            };
            // The heightmap holds the ground from before the first stroke.
            let map = tracing::info_span!("heightmap.snapshot").in_scope(|| self.map.snapshot());
            let erosion = ChainErosion {
                amount: self.brush.erosion.clamp(0.0, 1.0),
                rain: self.world_rain,
                channel: self.brush.channel_shape(self.world_km),
                branching: (self.world_seed, self.brush.branching),
            };
            self.islander.request_island(map, area, erosion);
            paint.eroding = true;
        }
        while let Some((last, texels)) = self.islander.poll() {
            let count = texels.iter().map(|(_, _, data)| data.len() as u64).sum();
            self.stats.stamps(active.id, 1, count);
            for (face, rect, data) in texels {
                active.touched[face] = Some(union(active.touched[face], rect));
                let face = face as u32;
                self.link.push(tag, Op::Upload { face, rect, data });
            }
            if last {
                paint.eroded = true;
                return;
            }
        }
        if !self.islander.pending() {
            // A reset of the heightmap canceled the request.
            paint.eroded = true;
        }
    }

    /// After the last plan of a hotspot track or of an applied trench went
    /// to the GPU, asks the worker to erode the volcanoes. When the step
    /// arrives, sends it to the GPU.
    fn volcanoes(&mut self) {
        let tag = self.tag();
        let Some(active) = self.stroke.as_mut().filter(|a| a.ended && a.held.is_none()) else {
            return;
        };
        let Some(ridge) = active.ridge.as_mut() else {
            return;
        };
        let ready = ridge.all_sent();
        let Some(erosion) = &mut ridge.volcanoes else {
            return;
        };
        if !ready || erosion.done {
            return;
        }
        if !erosion.asked {
            let n = self.map.face_size();
            // The heightmap holds the ground from before the stroke.
            let map = &self.map;
            let work = match &ridge.line {
                _ if erosion.amount <= 0.0 => None,
                BrushLine::Hotspot(line) if line.is_finished() => {
                    let windows = hotspot_windows(line, n);
                    let span = tracing::info_span!("window_heights", windows = windows.parts.len());
                    let parts = span.in_scope(|| {
                        (windows.parts.iter())
                            .map(|&part| WindowHeights::new(map, part))
                            .collect()
                    });
                    Some((
                        Ground::Islands(windows, parts),
                        Lift::Hotspot(Arc::new(line.clone())),
                        line.spec().limits,
                    ))
                }
                BrushLine::Trench(line) if line.spec().arc && !line.is_empty() => Some((
                    Ground::Alone(WindowHeights::new(map, trench_window(line, n))),
                    Lift::Trench(Arc::new(line.clone())),
                    line.spec().limits,
                )),
                _ => None,
            };
            let Some((ground, lift, limits)) = work else {
                erosion.done = true;
                return;
            };
            self.eroder.begin(ground);
            self.eroder.set_rain(self.world_rain);
            self.eroder
                .set_branching(self.world_seed, erosion.branching);
            self.eroder
                .set_channel(self.brush.channel_shape(self.world_km));
            self.eroder
                .request(Vec::new(), erosion.amount, lift, limits);
            erosion.asked = true;
        }
        let Some(step) = self.eroder.poll() else {
            if !self.eroder.pending() {
                // A reset of the heightmap canceled the request.
                erosion.done = true;
            }
            return;
        };
        if !step.is_empty() {
            for (touched, rect) in active.touched.iter_mut().zip(step.rects()) {
                if let Some(rect) = rect {
                    *touched = Some(union(*touched, rect));
                }
            }
            let stroke = active.id;
            self.link.push(tag, Op::Erode { stroke, step });
        }
        erosion.done = true;
    }

    /// After the last plan of a margin stroke went to the GPU, asks the
    /// worker to erode the margin of all its plans. When the step arrives,
    /// sends it to the GPU.
    fn margin(&mut self) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(sea) = active.sea.as_mut() else {
            return;
        };
        let ready = active.ended && !sea.waiting() && sea.plans.is_empty();
        let Some(erosion) = sea.erosion.as_mut().filter(|e| ready && !e.done) else {
            return;
        };
        let amount = self.brush.erosion.clamp(0.0, 1.0);
        if !erosion.asked {
            if erosion.plans.is_empty() || amount <= 0.0 {
                erosion.done = true;
                return;
            }
            // The heightmap holds the ground from before the stroke.
            let plans = std::mem::take(&mut erosion.plans);
            let window = margin_window(&plans, self.map.face_size());
            let heights = WindowHeights::new(&self.map, window);
            self.eroder.begin(Ground::Alone(heights));
            self.eroder.set_rain(self.world_rain);
            self.eroder
                .set_branching(self.world_seed, self.brush.branching);
            self.eroder
                .set_channel(self.brush.channel_shape(self.world_km));
            let limits = self.brush.limits();
            let lift = Lift::Margin(Arc::new(plans));
            self.eroder.request(Vec::new(), amount, lift, limits);
            erosion.asked = true;
        }
        let Some(step) = self.eroder.poll() else {
            if !self.eroder.pending() {
                // A reset of the heightmap canceled the request.
                erosion.done = true;
            }
            return;
        };
        if !step.is_empty() {
            for (touched, rect) in active.touched.iter_mut().zip(step.rects()) {
                if let Some(rect) = rect {
                    *touched = Some(union(*touched, rect));
                }
            }
            let stroke = active.id;
            self.link.push(tag, Op::Erode { stroke, step });
        }
        erosion.done = true;
    }

    /// Asks for the band of a basin stroke while the pen paints. After a
    /// change of the basin, sends its line to the
    /// worker. When the basin arrives, sends its texels to the GPU.
    fn basin(&mut self) {
        let tag = self.tag();
        let n = self.map.face_size();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(basin) = active.basin.as_mut() else {
            return;
        };
        if !active.ended && !basin.river {
            basin.paint.outline(self.mountaineer.sync());
        }
        if basin.stale {
            basin.stale = false;
            self.basiner.cancel();
            if basin.paint.area.is_empty() {
                // An area with no paint left puts back the ground.
                restore(&self.map, &self.link, tag, &mut active.touched);
                basin.done = true;
            } else {
                // The heightmap holds the ground from before the stroke.
                let map =
                    tracing::info_span!("heightmap.snapshot").in_scope(|| self.map.snapshot());
                self.basiner.request(map, basin.line(n));
                basin.done = false;
            }
        }
        if basin.done {
            return;
        }
        let Some(cut) = self.basiner.poll() else {
            return;
        };
        // The cut covers the ground from before the stroke, so the texels
        // of an earlier basin go back to that ground first.
        restore(&self.map, &self.link, tag, &mut active.touched);
        let texels = cut.rects.iter().map(|(_, _, data)| data.len() as u64).sum();
        self.stats.stamps(active.id, 1, texels);
        for (face, rect, data) in cut.rects {
            active.touched[face] = Some(union(active.touched[face], rect));
            let face = face as u32;
            self.link.push(tag, Op::Upload { face, rect, data });
        }
        basin.done = true;
    }

    /// After the pen of an island chain stroke goes up, sends the line to the
    /// worker. Sends the texels of the laid chain to the GPU when they
    /// arrive, and then the texels of its erosion.
    fn island_chain(&mut self) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        let Some(island) = active.island.as_mut().filter(|i| active.ended && !i.done) else {
            return;
        };
        if !island.asked {
            if island.line.len() < 2 {
                island.done = true;
                return;
            }
            // The heightmap holds the ground from before the stroke.
            let map = tracing::info_span!("heightmap.snapshot").in_scope(|| self.map.snapshot());
            let erosion = ChainErosion {
                amount: island.amount,
                rain: self.world_rain,
                channel: self.brush.channel_shape(self.world_km),
                branching: (self.world_seed, island.branching),
            };
            self.islander.request(map, island.line.clone(), erosion);
            island.asked = true;
        }
        // The laid chain shows at once, and its erosion follows.
        while let Some((last, texels)) = self.islander.poll() {
            let count = texels.iter().map(|(_, _, data)| data.len() as u64).sum();
            self.stats.stamps(active.id, 1, count);
            for (face, rect, data) in texels {
                active.touched[face] = Some(union(active.touched[face], rect));
                let face = face as u32;
                self.link.push(tag, Op::Upload { face, rect, data });
            }
            island.laid = true;
            if last {
                island.done = true;
                return;
            }
        }
        if !self.islander.pending() {
            // A reset of the heightmap canceled the request.
            island.done = true;
        }
    }

    /// Sends the stamps of this frame to the GPU. After the last stamp of a
    /// stroke and the last step of an erode stroke or of an uplift stroke, asks for the texels that
    /// the stroke changed.
    #[tracing::instrument(name = "globe.send_stamps", skip_all)]
    fn send_stamps(&mut self, now: Instant) {
        let tag = self.tag();
        let Some(active) = &mut self.stroke else {
            return;
        };
        if !active.ended || !self.backlog.is_empty() {
            self.stats.frame(active.id, now);
        }
        let frame = self.backlog.take_frame();
        if !frame.is_empty() {
            let texels = frame.iter().map(|(plan, _)| plan_texels(plan)).sum();
            self.stats.stamps(active.id, frame.len(), texels);
        }
        for (plan, time) in frame {
            for (touched, rect) in active.touched.iter_mut().zip(plan.rects) {
                if let Some(rect) = rect {
                    *touched = Some(union(*touched, rect));
                }
            }
            let (plan, stroke) = (Box::new(plan), active.id);
            self.link.push(tag, Op::Stamp { plan, stroke, time });
        }
        if let Some(sea) = &mut active.sea {
            sea.poll(now);
            let (mut passes, mut texels, mut count) = (0, 0, 0);
            while let Some((plan, _)) = sea.plans.front() {
                let more = plan.rects().iter().flatten().count();
                let more_texels = rect_texels(plan.rects());
                let full = passes + more > FRAME_PASSES || texels + more_texels > FRAME_TEXELS;
                if full && count > 0 {
                    break;
                }
                let Some((plan, time)) = sea.plans.pop_front() else {
                    break;
                };
                (passes, texels, count) = (passes + more, texels + more_texels, count + 1);
                for (touched, rect) in active.touched.iter_mut().zip(plan.rects()) {
                    if let Some(rect) = *rect {
                        *touched = Some(union(*touched, rect));
                    }
                }
                let stroke = active.id;
                self.link.push(tag, Op::Sea { plan, stroke, time });
            }
            if count > 0 {
                self.stats.stamps(active.id, count, texels);
            }
        }
        self.stats.backlog = self.backlog.len();
        if !active.ended || !self.backlog.is_empty() || active.reading.is_some() {
            return;
        }
        // The readback follows the last step in the queue.
        if let Some(erode) = &active.erode
            && (!erode.brushes.is_empty() || self.eroder.pending())
        {
            return;
        }
        if let Some(uplift) = &active.uplift
            && (!uplift.stamps.is_empty() || self.eroder.pending())
        {
            return;
        }
        // The readback of a range stroke follows its held steps, so one undo
        // step has the whole stroke.
        if let Some(ridge) = &active.ridge
            && (!ridge.finished() || ridge.range.as_ref().is_some_and(|r| !r.done))
        {
            return;
        }
        // The readback of a Mountains area follows the build of its last
        // area, and the readback of an island follows its erosion, so one
        // undo step has each stroke of the area.
        if active.mountains.as_ref().is_some_and(Mountaining::working) {
            return;
        }
        // The readback of a margin stroke follows its erosion step, so one
        // undo step has the whole stroke.
        if active.sea.as_ref().is_some_and(|s| {
            !s.plans.is_empty() || s.waiting() || s.erosion.as_ref().is_some_and(|e| !e.done)
        }) {
            return;
        }
        // The readback of a basin follows its texels.
        if active.basin.as_ref().is_some_and(|b| !b.idle()) {
            return;
        }
        // The readback of an island chain stroke follows its texels.
        if active.island.as_ref().is_some_and(|i| !i.done) {
            return;
        }
        // A held stroke waits for `apply_held`.
        if active.held.is_some() {
            return;
        }
        let rects = active.touched.iter().enumerate();
        let rects: Vec<(usize, TexelRect)> = rects.filter_map(|(f, r)| Some((f, (*r)?))).collect();
        if rects.is_empty() {
            self.map.end_stroke();
            self.stroke = None;
            return;
        }
        active.reading = Some(rects.len());
        for (face, rect) in rects {
            let (stroke, face) = (active.id, face as u32);
            self.link.push(tag, Op::Readback { stroke, face, rect });
        }
    }

    /// The uniforms of one pass. `layer` is the raster layer of a layer
    /// pass.
    fn uniforms(
        &self,
        canvas: Canvas,
        layer: Option<&LayerDraw>,
        graticule: bool,
        frame: Option<&FramePlace>,
    ) -> Uniforms {
        let row = |r: V3| [r[0] as f32, r[1] as f32, r[2] as f32, 0.0];
        let center = self.rect.center();
        let radius = self.radius() as f32;
        let (zoom, flat_center) = match (frame, self.world_view) {
            (Some(frame), _) => (1.0, frame.map_center),
            (None, WorldView::Globe) => (self.view.zoom, [0.0; 2]),
            (None, WorldView::Flat) => {
                let center = self.flat.center;
                (self.flat.zoom, [center.x as f32, center.y as f32])
            }
        };
        let pixels_per_point = canvas.pixels_per_point;
        let scale = point_scale(pixels_per_point, frame);
        let fit = layer.and_then(|layer| layer.fit);
        let rivers = layer
            .and_then(|layer| layer.rivers)
            .filter(|_| fit.is_none());
        let sea = layer.map_or(0.0, |layer| coast_of(layer.bands) as f32);
        let window = self.window.as_deref();
        let window = window.filter(|_| rivers.is_some() && layer.is_some_and(|l| l.window));
        let (window, cell) = match window.map(ChannelWindow::window) {
            Some(w) => ([1.0, w.face as f32, w.x0 as f32, w.y0 as f32], w.cell),
            None => ([0.0; 4], 1),
        };
        let window_size = (2 * vale_terrain::WINDOW_CELLS) as f32;
        let graticule_degrees: f64 = if !graticule {
            0.0
        } else if zoom < 3.0 {
            15.0
        } else if zoom < 12.0 {
            5.0
        } else {
            1.0
        };
        let (bands, band_count) = match layer {
            Some(layer) => band_uniforms(layer.bands),
            None => ([[[0.0; 4]; 3]; preview::BAND_SLOTS], 0),
        };
        let lines = match layer {
            Some(layer) if layer.lines => line_uniforms(layer.bands, scale),
            _ => [[[0.0; 4]; 2]; preview::LINE_SLOTS],
        };
        let color = |c: eframe::egui::Color32| {
            let [r, g, b] = [c.r(), c.g(), c.b()].map(|c| f32::from(c) / 255.0);
            [r, g, b, 1.0]
        };
        Uniforms {
            rot: self.view.rot.0.map(row),
            globe: match frame {
                Some(frame) => [
                    frame.center[0],
                    frame.center[1],
                    frame.units_to_pixels,
                    pixels_per_point,
                ],
                None => [
                    center.x * scale,
                    center.y * scale,
                    radius * scale,
                    pixels_per_point,
                ],
            },
            params: [
                layer.map_or(1.0, |layer| layer.key.face_size as f32),
                graticule_degrees.to_radians() as f32,
                preview::mode(layer.map_or(self.preview.display, |layer| layer.display)),
                band_count as f32,
            ],
            flat: [
                sea,
                rivers.map_or(0.0, |size| size as f32),
                flat_center[0],
                flat_center[1],
            ],
            screen: [0.0; 4],
            window,
            rivers: [
                cell as f32,
                window_size,
                self.preview.river_width * scale,
                self.preview.river_opacity,
            ],
            layer: [
                layer.map_or(1.0, |layer| layer.opacity),
                0.0,
                if fit.is_some() { 1.0 } else { 0.0 },
                0.0,
            ],
            shade: match layer {
                Some(layer) => {
                    let radius_m = self.world_km * 1000.0;
                    let range = layer.bands.max() - layer.bands.min();
                    let relief = (range / radius_m) as f32;
                    let h = &layer.hillshade;
                    let opacity = if h.on { h.opacity.clamp(0.0, 1.0) } else { 0.0 };
                    let highlights = if h.highlights { 1.0 } else { 0.0 };
                    [opacity, highlights, relief, radius_m as f32]
                }
                None => [0.0; 4],
            },
            light: layer.map_or([0.0, 0.0, 1.0, 1.0], |layer| light(&layer.hillshade)),
            shadow: match layer {
                Some(layer) => {
                    let [r, g, b] = layer.hillshade.color;
                    color(eframe::egui::Color32::from_rgb(r, g, b))
                }
                None => [0.0; 4],
            },
            ground: color(crate::ui::pad::theme::ground()),
            back: color(canvas.background),
            detail: match layer {
                Some(layer) => {
                    let size = layer.key.face_size;
                    let lod = match frame {
                        // A map frame smooths by the scale of the page, so
                        // the zoom of the screen does not change it.
                        Some(frame) => {
                            let sea = sea_of(layer.bands, layer.smoothing);
                            Lod::of(layer.smoothing, sea, frame.points_per_radian, size)
                        }
                        None => self.lod_of(layer.smoothing, layer.bands, size),
                    };
                    let max = match layer.key.kind {
                        // A detail map has only the levels in its tiles.
                        MapKind::Detail { levels, .. } => max_level(size).min(levels - 1),
                        _ => max_level(size),
                    };
                    let lod = lod.min(f64::from(max));
                    let [land, sea_lod, depth] = [lod.land, lod.sea_lod, lod.depth];
                    // The raw levels of an image under fit have no sea blend.
                    let depth = if fit.is_some() { -1.0 } else { depth as f32 };
                    [land as f32, max as f32, sea_lod as f32, depth]
                }
                None => [0.0, 0.0, 0.0, -1.0],
            },
            edges: [0.0; 4],
            turn: {
                let (sin, cos) = frame.map_or(0.0, |frame| frame.rotation).sin_cos();
                let blend = layer.map_or(0, |layer| layer.blend.index());
                [cos as f32, sin as f32, blend as f32, 0.0]
            },
            range: [0.0; 4],
            fit_greys: fit.map_or([0.0; 4], |fit| fit[0]),
            fit: fit.map_or([0.0; 4], |fit| fit[1]),
            bands,
            lines,
        }
    }

    /// The fit that a pass of the heightmap `key` applies: the fit of the
    /// layer under fit, for its full heightmap.
    fn fit_of(&self, key: MapKey) -> Option<level_fit::FitUniform> {
        let fitting = self.fitting().filter(|id| Some(*id) == self.raster);
        fitting
            .and(self.fit_uniform)
            .filter(|_| Some(key) == self.full)
    }

    /// The heightmap on the GPU that the globe draws a raster layer from:
    /// the full heightmap of the layer that the brush paints, or else the
    /// reduced copy. `None`: the GPU does not have each texel of the layer.
    fn source(&self, id: RasterId) -> Option<MapKey> {
        if self.draws_full(id) {
            return self.full;
        }
        let layer = self.layer(id)?;
        let copy = layer.copy.as_ref()?;
        copy.loaded.then_some(copy.key).or(layer.old_copy)
    }

    /// Sends the channel map of each layer that the GPU does not have, and
    /// returns the layers that have rivers in the picture, each with the
    /// size of its channel map. The rivers of the layer that the brush
    /// paints are those of the brush.
    fn send_rivers(&mut self) -> Vec<(LayerKey, usize)> {
        let key = |layer| MapKey { layer, ..NO_MAP };
        let mut out = Vec::new();
        let brush = match (self.raster, &self.stack) {
            (Some(id), _) if self.shows_rivers(id) => Some(LayerKey::Raster(id)),
            (None, None) => Some(LayerKey::Solo),
            _ => None,
        };
        match (brush, &self.channels) {
            (Some(layer), Some(channels)) if self.height => {
                if !std::mem::replace(&mut self.channels_sent, true) {
                    let op = Op::LayerChannels(channels.clone());
                    self.link.push(key(layer), op);
                }
                out.push((layer, channels.size()));
            }
            _ => self.channels_sent = false,
        }
        for layer in &mut self.layers {
            let Some(rivers) = &mut layer.rivers else {
                continue;
            };
            let Some(channels) = &rivers.channels else {
                continue;
            };
            let layer = LayerKey::Raster(layer.id);
            if !std::mem::replace(&mut rivers.sent, true) {
                self.link
                    .push(key(layer), Op::LayerChannels(channels.clone()));
            }
            out.push((layer, channels.size()));
        }
        out
    }

    /// The heightmaps on the GPU for the callbacks of one frame of the UI.
    fn gpu_frame(
        &self,
        format: wgpu::TextureFormat,
        smooth_full: bool,
        river_layers: &[(LayerKey, usize)],
        flat: Option<Arc<flat::FlatMesh>>,
    ) -> Arc<Frame> {
        Arc::new(Frame {
            format,
            link: self.link.clone(),
            full: self.full,
            smooth_full,
            copies: {
                let layers = self.layers.iter();
                let keys = |l: &Layer| [l.copy.as_ref().map(|copy| copy.key), l.old_copy];
                layers.flat_map(keys).flatten().collect()
            },
            details: self.details.keys(),
            rivers: river_layers.iter().map(|(layer, _)| *layer).collect(),
            images: self.image_keys(),
            vector_tiles: self.vector_tiles.clone(),
            extent: self.extent.clone(),
            flat,
            epoch: self.epoch,
            line_layers: Vec::new(),
        })
    }

    /// The passes of the layers that a map frame shows, one list for each
    /// run of `FrameDraw::runs`, and `true` if one reads the full heightmap.
    /// The layers below the top raster layer that hides them do not show,
    /// in its run and in the runs below it. A layer that the GPU does not
    /// have does not show.
    fn frame_passes(
        &self,
        canvas: Canvas,
        frame: &FrameDraw,
        clip: [f32; 4],
    ) -> (Vec<Vec<Draw>>, bool) {
        let mut smooth_full = false;
        let mut runs: Vec<Vec<FrameLayer>> = Vec::new();
        for run in frame.runs() {
            let mut shown = Vec::new();
            for item in run {
                match item {
                    FrameItem::Raster(id, look) => {
                        let source = self.source(*id).zip(self.display_map(*id));
                        let Some((key, map)) = source else { continue };
                        smooth_full |= Some(key) == self.full;
                        let layer = LayerDraw {
                            key: self.details.source(frame.id, *id).unwrap_or(key),
                            bands: look.bands.as_ref().unwrap_or(&map.bands),
                            opacity: look.look.opacity.clamp(0.0, 1.0),
                            display: look.look.display,
                            smoothing: look.smoothing,
                            hillshade: look.hillshade,
                            rivers: None,
                            window: false,
                            lines: look.lines,
                            blend: look.look.blend,
                            fit: self.fit_of(key),
                        };
                        shown.push(FrameLayer::Raster(layer));
                    }
                    FrameItem::Image(id, look) => {
                        if let Some(key) = self.image_source(*id) {
                            shown.push(FrameLayer::Image(ImageDraw {
                                key,
                                opacity: look.opacity.clamp(0.0, 1.0),
                                blend: look.blend,
                            }));
                        }
                    }
                    FrameItem::Cut => {}
                }
            }
            runs.push(shown);
        }
        let hides = |layer: &FrameLayer| matches!(layer, FrameLayer::Raster(l) if l.opacity >= 1.0 && l.blend == BlendMode::Normal);
        let top = (runs.iter().enumerate().rev())
            .find_map(|(k, run)| Some((k, run.iter().rposition(hides)?)));
        if let Some((k, start)) = top {
            runs[..k].iter_mut().for_each(Vec::clear);
            runs[k].drain(..start);
        }
        let place = Some(&frame.place);
        let pass = |layer: &FrameLayer| match layer {
            FrameLayer::Raster(layer) => Draw {
                pass: Pass::Layer(layer.key.layer),
                source: Some(layer.key),
                image: None,
                rivers: false,
                lines: layer.lines
                    && layer.fit.is_none()
                    && layer.display == RasterDisplay::Bands
                    && layer.bands.stops().iter().any(|stop| stop.line.on),
                clip,
                uniforms: self.uniforms(canvas, Some(layer), false, place),
            },
            FrameLayer::Image(image) => self.image_pass(canvas, image, clip, place),
        };
        let passes = runs.iter().map(|run| run.iter().map(pass).collect());
        (passes.collect(), smooth_full)
    }

    /// The pass of an image layer.
    fn image_pass(
        &self,
        canvas: Canvas,
        image: &ImageDraw,
        clip: [f32; 4],
        frame: Option<&FramePlace>,
    ) -> Draw {
        let mut uniforms = self.uniforms(canvas, None, false, frame);
        let key = image.key;
        uniforms.params = [key.width as f32, key.mips as f32, 0.0, 0.0];
        uniforms.layer[0] = image.opacity;
        uniforms.turn[2] = image.blend.index() as f32;
        Draw {
            pass: Pass::Image(key.image),
            source: None,
            image: Some(key),
            rivers: false,
            lines: false,
            clip,
            uniforms,
        }
    }

    /// The callbacks that draw the raster layers and the image layers in the
    /// map frames of a page, for each frame one for each run of
    /// `FrameDraw::runs`, or `None` with no wgpu renderer. A run with nothing
    /// to draw has no callback. A run draws its layers in the flat map of the
    /// projection of its frame, in a target of its own. It draws no rivers.
    /// `pixel_grid` is the `Group::pixel_grid` of each frame.
    pub fn paint_frames(
        &mut self,
        canvas: Canvas,
        frames: Vec<FrameDraw>,
        pixel_grid: [f32; 3],
    ) -> Option<Vec<(u32, Vec<Option<GlobeCallback>>)>> {
        let format = self.format?;
        self.queue_changes();
        let river_layers = self.send_rivers();
        let mut smooth_full = false;
        let mut draws = Vec::new();
        for frame in frames {
            let [x, y, w, h] = frame.rect;
            let clip = [0.0, 0.0, w as f32, h as f32];
            let (runs, full) = self.frame_passes(canvas, &frame, clip);
            smooth_full |= full;
            let groups = (runs.into_iter().enumerate()).map(|(k, passes)| {
                (!passes.is_empty()).then(|| Group {
                    target: run_target(FRAME_TARGET, frame.id, k),
                    place: Some([x, y, w, h]),
                    mesh: Some(frame.mesh.clone()),
                    mask: frame.mask.clone(),
                    draws: passes,
                    capture: None,
                    vector: None,
                    cover: None,
                    cover_offset: 0.0,
                    holes: None,
                    pixel_grid,
                    cache: false,
                })
            });
            draws.push((frame.id, groups.collect::<Vec<_>>()));
        }
        let gpu = self.gpu_frame(format, smooth_full, &river_layers, None);
        let callback = |group: Group| GlobeCallback {
            frame: gpu.clone(),
            job: GpuJob::Group(Box::new(group)),
        };
        let frames = draws.into_iter().map(|(id, groups)| {
            let callbacks = groups.into_iter().map(|g| g.map(callback));
            (id, callbacks.collect())
        });
        Some(frames.collect())
    }

    /// Makes the callbacks that draw and return the raster layers and the
    /// image layers of one map frame, one for each run of
    /// `FrameDraw::runs`. A run with nothing to draw has no callback. The
    /// callbacks do not paint on the screen. `None` with no wgpu renderer.
    #[allow(clippy::type_complexity)]
    pub fn capture_frame(
        &mut self,
        canvas: Canvas,
        frame: FrameDraw,
    ) -> Option<Vec<Option<(GlobeCallback, mpsc::Receiver<Result<Captured, String>>)>>> {
        let format = self.format?;
        self.queue_changes();
        let river_layers = self.send_rivers();
        let clip = [0.0, 0.0, frame.rect[2] as f32, frame.rect[3] as f32];
        let (runs, smooth_full) = self.frame_passes(canvas, &frame, clip);
        let gpu = self.gpu_frame(format, smooth_full, &river_layers, None);
        let captures = (runs.into_iter().enumerate()).map(|(k, draws)| {
            if draws.is_empty() {
                return None;
            }
            let (capture, receiver) = Capture::new();
            let group = Group {
                target: run_target(CAPTURE_TARGET, frame.id, k),
                place: Some([0, 0, frame.rect[2], frame.rect[3]]),
                mesh: Some(frame.mesh.clone()),
                mask: frame.mask.clone(),
                draws,
                capture: Some(capture),
                vector: None,
                cover: None,
                cover_offset: 0.0,
                holes: None,
                pixel_grid: [0.0; 3],
                cache: false,
            };
            let callback = GlobeCallback {
                frame: gpu.clone(),
                job: GpuJob::Group(Box::new(group)),
            };
            Some((callback, receiver))
        });
        Some(captures.collect())
    }

    /// True if the GPU has all that the mask of `mask` in a map frame
    /// needs: the texels of its raster layer, and the detail maps of the
    /// frame if the frame shows the layer.
    pub fn mask_ready(&self, frame: &FrameDraw, mask: &RasterMask) -> bool {
        let id = mask.raster;
        let copy = self.layer(id).and_then(|layer| layer.copy.as_ref());
        let texels = match self.draws_full(id) {
            true => !self.uploading(),
            false => copy.is_some_and(|copy| copy.loaded),
        };
        let details = frame.raster_look(id).is_none() || self.details.ready(frame.id);
        self.format.is_some() && texels && details
    }

    /// Makes a callback that draws and returns the cover of the raster mask
    /// `mask` in a map frame: for each pixel of the frame, the part inside
    /// the value range, from 0 to 255, at the band edges that the frame
    /// draws. The mask reads the raster layer with its look in the map of
    /// the frame. A frame draws no lakes. Masks of one frame need different
    /// numbers `index`. The callback does not paint on the screen. `None`
    /// with no wgpu renderer, or while the GPU does not have the raster
    /// layer.
    pub fn capture_frame_mask(
        &mut self,
        canvas: Canvas,
        frame: &FrameDraw,
        mask: &RasterMask,
        index: u16,
    ) -> Option<(GlobeCallback, mpsc::Receiver<Result<Captured, String>>)> {
        let format = self.format?;
        self.queue_changes();
        let river_layers = self.send_rivers();
        let id = mask.raster;
        let (key, map) = self.source(id).zip(self.display_map(id))?;
        // A raster layer that the frame does not draw has no lines.
        let (display, smoothing, lines, bands) = match frame.raster_look(id) {
            Some(look) => (look.look.display, look.smoothing, look.lines, &look.bands),
            None => {
                let hidden = frame.mask_looks.iter().find(|(r, _)| *r == id);
                match hidden {
                    Some((_, look)) => (RasterDisplay::Bands, look.smoothing, false, &look.bands),
                    None => (RasterDisplay::Bands, mask.smoothing, false, &None),
                }
            }
        };
        let bands = bands.as_ref().unwrap_or(&map.bands);
        let key = self.details.source(frame.id, id).unwrap_or(key);
        let smooth_full = Some(key) == self.full;
        let layer = LayerDraw {
            key,
            bands,
            opacity: 1.0,
            display,
            smoothing,
            hillshade: Hillshade::default(),
            rivers: None,
            window: false,
            lines,
            blend: BlendMode::Normal,
            fit: self.fit_of(key),
        };
        let [.., w, h] = frame.rect;
        let mut uniforms = self.uniforms(canvas, Some(&layer), false, Some(&frame.place));
        uniforms.range = mask_range(bands, mask);
        let cover = Draw {
            pass: Pass::Layer(key.layer),
            source: Some(key),
            image: None,
            rivers: false,
            lines: lines
                && display == RasterDisplay::Bands
                && bands.stops().iter().any(|stop| stop.line.on),
            clip: [0.0, 0.0, w as f32, h as f32],
            uniforms,
        };
        let (capture, receiver) = Capture::new();
        let group = Group {
            target: MASK_CAPTURE_TARGET + (u64::from(index) << 32) + u64::from(frame.id),
            place: Some([0, 0, w, h]),
            mesh: Some(frame.mesh.clone()),
            mask: None,
            draws: Vec::new(),
            capture: Some(capture),
            vector: None,
            cover: Some(cover),
            cover_offset: mask.offset * point_scale(canvas.pixels_per_point, Some(&frame.place)),
            holes: None,
            pixel_grid: [0.0; 3],
            cache: false,
        };
        let gpu = self.gpu_frame(format, smooth_full, &river_layers, None);
        let callback = GlobeCallback {
            frame: gpu,
            job: GpuJob::Group(Box::new(group)),
        };
        Some((callback, receiver))
    }

    /// Tells the globe the map frames that draw in this frame of the UI, so
    /// that each frame gets the detail of its raster layers. Call it one
    /// time in each frame of the UI that draws frames, before
    /// `paint_frames`, with each frame that draws, the frames of an export
    /// too. Each frame needs its own `id`.
    ///
    /// A frame that needs finer texels than the copy of a raster layer has
    /// gets the tiles of a detail map under it. The tiles of a layer that
    /// has its whole heightmap in the main memory arrive in this call, for
    /// a limited time in each call. The tiles of a layer whose tiles are in
    /// the project file come from `detail_requests` and
    /// `give_detail_tile`. With no renderer, the globe finds what the
    /// frames need, and a tile from the main memory arrives with no texels.
    pub fn want_frames(&mut self, frames: &[FrameDraw]) {
        let mut shown = Vec::new();
        for frame in frames {
            for (id, look) in frame.rasters() {
                let Some(layer) = self.layer(id).filter(|_| self.copied(id)) else {
                    continue;
                };
                let full_face = layer.face_size as u32;
                let map = layer.display(&self.map);
                let bands = look.bands.as_ref().unwrap_or(&map.bands);
                let sea = sea_of(bands, look.smoothing);
                let ppr = frame.place.points_per_radian;
                // The tiles are for the finer of the two levels, and their
                // levels reach the coarser one.
                let lod = Lod::of(look.smoothing, sea, ppr, full_face);
                shown.push(detail::Shown {
                    frame: frame.id,
                    raster: id,
                    full_face,
                    copy_face: self.copy_face(id),
                    base: layer.display(&self.map).base(),
                    edits: layer.edits,
                    lod: lod.finest(),
                    coarse: lod.coarsest(),
                });
            }
        }
        let link = self.format.map(|_| &self.link);
        self.details
            .want_frames(frames, &shown, link, &mut self.generations);
        self.load_memory_tiles();
    }

    /// Finds the tiles of the detail maps that the view needs, as
    /// `want_frames` does for the map frames: for each raster layer that
    /// the view draws, under the part of the world that shows, at the level
    /// with one texel or more in each pixel of the screen.
    pub fn want_view(&mut self, pixels_per_point: f32) {
        let Some(stack) = self.stack.as_deref() else {
            return;
        };
        // The view draws from the top raster layer that hides each layer
        // below it, as `paint` does.
        let opaque = |item: &StackItem| match *item {
            StackItem::Raster {
                id, opacity, blend, ..
            } => {
                let drawn = self.layer(id).is_some() && self.visible(id);
                drawn && opacity >= 1.0 && blend == BlendMode::Normal
            }
            _ => false,
        };
        let start = stack.iter().rposition(opaque).unwrap_or(0);
        let mut shown = Vec::new();
        for item in &stack[start..] {
            let StackItem::Raster { id, smoothing, .. } = *item else {
                continue;
            };
            let Some(layer) = self.layer(id).filter(|_| self.visible(id)) else {
                continue;
            };
            let full_face = layer.face_size as u32;
            let bands = &layer.display(&self.map).bands;
            let lod = self.lod_of(smoothing, bands, full_face);
            shown.push(detail::Shown {
                frame: detail::VIEW,
                raster: id,
                full_face,
                copy_face: self.copy_face(id),
                base: layer.display(&self.map).base(),
                edits: layer.edits,
                lod: lod.finest(),
                coarse: lod.coarsest(),
            });
        }
        let grid = self.view_grid(pixels_per_point);
        let link = self.format.map(|_| &self.link);
        self.details
            .want_view(grid, &shown, link, &mut self.generations);
        self.load_memory_tiles();
    }

    /// The grid of the view, from the last call if the view did not move.
    fn view_grid(&mut self, pixels_per_point: f32) -> Arc<detail::Grid> {
        let place = ViewPlace {
            world_view: self.world_view,
            globe: self.view,
            flat_center: self.flat.center,
            flat_zoom: self.flat.zoom,
            spec: self.flat.mesh().spec,
            rect: self.rect,
            pixels_per_point,
        };
        if let Some((_, grid)) = self.view_grid.as_ref().filter(|(p, _)| *p == place) {
            return grid.clone();
        }
        let size = self.rect.size() * pixels_per_point;
        let size = [size.x.max(1.0) as u32, size.y.max(1.0) as u32];
        let min = self.rect.min;
        let grid = Arc::new(detail::Grid::from_fn(size, |x, y| {
            let at = Vec2::new(x as f32, y as f32) / pixels_per_point;
            self.unproject(min + at)
        }));
        self.view_grid = Some((place, grid.clone()));
        grid
    }

    /// Gives the detail maps the tiles that they need from the main memory,
    /// for a limited time.
    #[tracing::instrument(name = "globe.load_memory_tiles", skip_all)]
    fn load_memory_tiles(&mut self) {
        let link = self.format.map(|_| &self.link);
        let start = Instant::now();
        let gpu = self.format.is_some();
        for req in self.details.missing() {
            if start.elapsed() > DETAIL_TIME {
                break;
            }
            let Some(map) = memory_map(&self.layers, &self.map, self.raster, req.raster) else {
                continue;
            };
            let data = gpu.then(|| detail::detail_tile(map, &req));
            self.details.store(&req, data, link);
        }
    }

    /// True while a map frame waits for tiles of a detail map: from the
    /// main memory, or from the project file.
    pub fn details_loading(&self) -> bool {
        self.details.loading()
            && (self.details.in_flight() > 0 || !self.details.missing().is_empty())
    }

    /// The heightmap on the GPU that the view draws a raster layer from: a
    /// detail map when the view needs finer texels than `source` has and
    /// the detail map is ready, or else `source`.
    fn view_source(&self, id: RasterId) -> Option<MapKey> {
        self.details.source(detail::VIEW, id).or(self.source(id))
    }

    /// The level of the whole heightmap that the view reads a raster layer
    /// at, by the last `want_view`. `None`: the view reads `source`.
    pub fn view_detail_level(&self, id: RasterId) -> Option<u32> {
        self.details.level(detail::VIEW, id)
    }

    /// True if the GPU has each tile of the detail maps that the view of
    /// the last `want_view` needs.
    pub fn view_details_ready(&self) -> bool {
        self.details.ready(detail::VIEW)
    }

    /// True if the view of the last `want_view` reads each raster layer at
    /// the level that its pixels need.
    pub fn view_fits(&self) -> bool {
        self.details.fits(detail::VIEW)
    }

    /// The face size of the copy that a frame reads a raster layer from
    /// when it has no detail map.
    fn copy_face(&self, id: RasterId) -> u32 {
        if let Some(key) = self.source(id) {
            return key.face_size;
        }
        let map = self.layer(id).map(|layer| layer.display(&self.map));
        map.map_or(1, |map| {
            reduced_face_size(map.face_size() as u32, self.display_cap)
        })
    }

    /// New tiles of detail maps that the project file must give, for the
    /// raster layers that do not have their whole heightmap in the main
    /// memory. Each one then waits for `give_detail_tile`. At most
    /// `DETAIL_IN_FLIGHT` wait at one time.
    pub fn detail_requests(&mut self) -> Vec<DetailRequest> {
        let room = detail::DETAIL_IN_FLIGHT.saturating_sub(self.details.in_flight());
        let from_file = |req: &DetailRequest| {
            memory_map(&self.layers, &self.map, self.raster, req.raster).is_none()
        };
        let missing = self.details.missing().into_iter().filter(from_file);
        let reqs: Vec<DetailRequest> = missing.take(room).collect();
        self.details.start(&reqs);
        reqs
    }

    /// True if a request of `detail_requests` still waits, so a frame
    /// needs its tile. The project file can skip a request that no frame
    /// needs.
    pub fn wants_detail(&self, req: &DetailRequest) -> bool {
        self.details.wants(req)
    }

    /// Gives the texels of the tile of a request of `detail_requests`:
    /// level 0 of the tile, row by row, and the block of each higher level
    /// under it, as `detail::detail_tile` makes them. `None`: each texel of the tile
    /// has the base level. The globe drops a tile that no frame needs any
    /// more.
    pub fn give_detail_tile(&mut self, req: DetailRequest, data: Option<Vec<Vec<u16>>>) {
        if !self.details.finish(&req) {
            return;
        }
        let link = self.format.map(|_| &self.link);
        self.details.store(&req, data, link);
    }

    /// True if the GPU has all that a map frame needs: the copy of each
    /// raster layer and each image layer that it shows, and each tile of
    /// its detail maps. A frame that the last `want_frames` did not have
    /// is not ready.
    pub fn frame_ready(&self, frame: &FrameDraw) -> bool {
        let mut rasters = frame.rasters().filter(|(id, _)| self.copied(*id));
        let copies = rasters.all(|(id, _)| {
            let copy = self.layer(id).and_then(|layer| layer.copy.as_ref());
            self.draws_full(id) || copy.is_some_and(|copy| copy.loaded)
        });
        let mut images = frame.images().filter(|id| self.image_visible(*id));
        let images = images.all(|id| self.image_source(id).is_some());
        let copies = self.format.is_none() || (copies && images);
        copies && self.details.ready(frame.id)
    }

    /// True if a map frame of the last `want_frames` reads each raster
    /// layer at the level that its pixels need. With a need over the
    /// memory of the detail maps, a frame reads a coarser level.
    pub fn frame_fits(&self, frame: u32) -> bool {
        self.details.fits(frame)
    }

    /// The level of the whole heightmap that a map frame reads a raster
    /// layer at, by the last `want_frames`. `None`: the frame reads the
    /// copy.
    pub fn frame_detail_level(&self, frame: u32, id: RasterId) -> Option<u32> {
        self.details.level(frame, id)
    }

    /// True if the GPU has each tile of the detail maps that a map frame of
    /// the last `want_frames` needs.
    pub fn frame_details_ready(&self, frame: u32) -> bool {
        self.details.ready(frame)
    }

    /// The tiles of the detail map that a map frame needs for a raster
    /// layer, by the last `want_frames`: the face, the column, and the row
    /// of each.
    pub fn frame_detail_tiles(&self, frame: u32, id: RasterId) -> Vec<detail::TileKey> {
        self.details.tiles(frame, id)
    }

    /// The memory of the detail maps on the GPU, in bytes, by the estimate
    /// of the globe.
    pub fn detail_bytes(&self) -> u64 {
        self.details.bytes()
    }

    /// Sets the memory of the GPU for the detail maps, in bytes. `None`:
    /// `detail::DETAIL_BUDGET`.
    pub fn set_detail_budget(&mut self, budget: Option<u64>) {
        self.details.budget = budget;
    }

    /// The layer of a raster mask, as the canvas draws its raster layer: with
    /// the look of the raster layer in the list `stack`, or with no lines
    /// and no rivers for a hidden raster layer. `None` while the GPU does
    /// not have the raster layer.
    fn mask_draw(
        &self,
        stack: &[StackItem],
        mask: &RasterMask,
        rivers: &impl Fn(LayerKey, RasterDisplay, bool) -> Option<usize>,
    ) -> Option<(LayerDraw<'_>, RasterMask)> {
        let (key, map) = self
            .source(mask.raster)
            .zip(self.display_map(mask.raster))?;
        let shown = stack.iter().find_map(|item| match *item {
            StackItem::Raster {
                id,
                display,
                smoothing,
                rivers,
                lines,
                ..
            } if id == mask.raster => Some((display, smoothing, rivers, lines)),
            _ => None,
        });
        let (display, smoothing, on, lines) =
            shown.unwrap_or((RasterDisplay::Bands, mask.smoothing, false, false));
        let draw = LayerDraw {
            key,
            bands: &map.bands,
            opacity: 1.0,
            display,
            smoothing,
            hillshade: Hillshade::default(),
            rivers: rivers(key.layer, display, on),
            window: key.kind == MapKind::Full,
            lines,
            blend: BlendMode::Normal,
            fit: self.fit_of(key),
        };
        Some((draw, *mask))
    }

    /// The things that the canvas paints in this frame, from the bottom, or
    /// `None` with no wgpu renderer.
    ///
    /// The list has one pass for each visible raster layer, between the
    /// vector layers, in the draw order. It starts at the top raster layer
    /// that hides each layer below it. With no such layer, it starts with
    /// the plain ground. The graticule and the soft edge of the globe are
    /// above the top raster layer.
    pub fn paint(&mut self, canvas: Canvas) -> Option<Vec<Paint>> {
        self.want_view(canvas.pixels_per_point);
        let format = self.format?;
        self.queue_changes();
        let river_layers = self.send_rivers();
        let rivers = |layer: LayerKey, display: RasterDisplay, on: bool| {
            let found = river_layers.iter().find(|(of, _)| *of == layer);
            let shown = on && display != RasterDisplay::Grey;
            found.map(|(_, size)| *size).filter(|_| shown)
        };

        // Each layer of the list, with the heightmap of a raster layer. A
        // vector layer with a raster mask has the layer of the mask, or
        // `None` while the GPU does not have it.
        enum Item<'a> {
            Raster(LayerDraw<'a>),
            Image(ImageDraw),
            Vector(LayerId),
            Tiles(LayerId),
            Masked(LayerId, Option<(LayerDraw<'a>, RasterMask)>),
            Markers(LayerId),
        }
        let mut items: Vec<Item> = Vec::new();
        match &self.stack {
            None => {
                let key = self.full.expect("a globe with no list has a heightmap");
                let display = self.preview.display;
                items.push(Item::Raster(LayerDraw {
                    key,
                    bands: &self.map.bands,
                    opacity: 1.0,
                    display,
                    smoothing: Smoothing::default(),
                    hillshade: Hillshade::default(),
                    rivers: rivers(key.layer, display, self.preview.rivers),
                    window: true,
                    lines: true,
                    blend: BlendMode::Normal,
                    fit: self.fit_of(key),
                }));
            }
            Some(stack) => {
                for item in stack {
                    match *item {
                        StackItem::Vector(id) => {
                            let mask = self.raster_masks.iter().find(|(of, _)| *of == id);
                            items.push(match mask {
                                Some((_, mask)) => {
                                    Item::Masked(id, self.mask_draw(stack, mask, &rivers))
                                }
                                None if self.marker_masks.contains(&id) => Item::Markers(id),
                                None if self.vector_tiles.contains(&id) => Item::Tiles(id),
                                None => Item::Vector(id),
                            });
                        }
                        StackItem::Image { id, opacity, blend } => {
                            if let Some(key) = self.image_source(id) {
                                let opacity = opacity.clamp(0.0, 1.0);
                                items.push(Item::Image(ImageDraw {
                                    key,
                                    opacity,
                                    blend,
                                }));
                            }
                        }
                        StackItem::Raster {
                            id,
                            opacity,
                            display,
                            smoothing,
                            hillshade,
                            rivers: on,
                            lines,
                            blend,
                        } => {
                            let source = self.view_source(id).zip(self.display_map(id));
                            if let Some((key, map)) = source {
                                items.push(Item::Raster(LayerDraw {
                                    key,
                                    bands: &map.bands,
                                    opacity: opacity.clamp(0.0, 1.0),
                                    display,
                                    smoothing,
                                    hillshade,
                                    rivers: rivers(key.layer, display, on),
                                    window: key.kind == MapKind::Full,
                                    lines,
                                    blend,
                                    fit: self.fit_of(key),
                                }));
                            }
                        }
                    }
                }
            }
        }
        // A layer that blends shows the layers below it through itself.
        let opaque = |item: &Item| matches!(item, Item::Raster(layer) if layer.opacity >= 1.0 && layer.blend == BlendMode::Normal);
        let start = items.iter().rposition(opaque);
        let top = items
            .iter()
            .rposition(|i| matches!(i, Item::Raster(..) | Item::Image(..)));

        let smooth_full = items.iter().any(|item| match item {
            Item::Raster(layer) | Item::Masked(_, Some((layer, _))) => Some(layer.key) == self.full,
            _ => false,
        });
        let flat_mesh = (self.world_view == WorldView::Flat).then(|| self.flat.mesh());
        let frame = self.gpu_frame(format, smooth_full, &river_layers, flat_mesh.clone());
        let draw_job = |draw| GpuJob::Draw(Box::new(draw));
        let callback = |job| {
            Paint::Callback(GlobeCallback {
                frame: frame.clone(),
                job,
            })
        };
        let clip = {
            let r = self.rect * canvas.pixels_per_point;
            [r.min.x, r.min.y, r.max.x, r.max.y]
        };
        let plain = |pass, graticule| Draw {
            pass,
            source: None,
            image: None,
            rivers: false,
            lines: false,
            clip,
            uniforms: self.uniforms(canvas, None, graticule, None),
        };
        let layer = |item: &Item| match item {
            Item::Raster(layer) => Some(Draw {
                pass: Pass::Layer(layer.key.layer),
                source: Some(layer.key),
                image: None,
                rivers: layer.rivers.is_some() && layer.fit.is_none(),
                lines: layer.lines
                    && layer.fit.is_none()
                    && layer.display == RasterDisplay::Bands
                    && layer.bands.stops().iter().any(|stop| stop.line.on),
                clip,
                uniforms: self.uniforms(canvas, Some(layer), false, None),
            }),
            Item::Image(image) => Some(self.image_pass(canvas, image, clip, None)),
            Item::Tiles(id) => Some(Draw {
                pass: Pass::VectorTiles(*id),
                ..plain(Pass::Ground, false)
            }),
            Item::Vector(_) | Item::Masked(..) | Item::Markers(_) => None,
        };

        let mut out = Vec::new();
        let graticule = self.preview.graticule;
        // The graticule, and then the soft edge of the globe.
        let over = || {
            let graticule = graticule.then(|| plain(Pass::Graticule, true));
            let passes = graticule.into_iter().chain([plain(Pass::Rim, false)]);
            passes.map(|draw| callback(draw_job(draw)))
        };
        // The passes of the raster layers between two vector layers. A run
        // draws into a target of its own, which keeps the picture between
        // frames, and a blend reads the pixels below the layer there.
        let mut run: Vec<Draw> = Vec::new();
        let mut groups = 0;
        let mut masked = 0;
        let mut flush = |run: &mut Vec<Draw>, out: &mut Vec<Paint>| {
            let draws = std::mem::take(run);
            if draws.is_empty() {
                return;
            }
            groups += 1;
            let group = Group {
                target: groups,
                place: None,
                mesh: flat_mesh.clone(),
                mask: None,
                draws,
                capture: None,
                vector: None,
                cover: None,
                cover_offset: 0.0,
                holes: None,
                pixel_grid: [0.0; 3],
                cache: true,
            };
            out.push(callback(GpuJob::Group(Box::new(group))));
        };
        if start.is_none() {
            run.push(plain(Pass::Ground, false));
        }
        if top.is_none() {
            flush(&mut run, &mut out);
            out.extend(over());
        }
        for (at, item) in items.iter().enumerate().skip(start.unwrap_or(0)) {
            match item {
                Item::Vector(id) => {
                    flush(&mut run, &mut out);
                    out.push(Paint::Vector(*id));
                }
                // The layer does not draw until the GPU has its mask.
                Item::Masked(_, None) => {}
                Item::Masked(id, Some((draw, mask))) => {
                    flush(&mut run, &mut out);
                    masked += 1;
                    let Some(mut cover) = layer(&Item::Raster(*draw)) else {
                        continue;
                    };
                    cover.uniforms.range = mask_range(draw.bands, mask);
                    let group = Group {
                        target: MASK_TARGET + masked,
                        place: None,
                        mesh: flat_mesh.clone(),
                        mask: None,
                        draws: Vec::new(),
                        capture: None,
                        vector: None,
                        cover: Some(cover),
                        cover_offset: mask.offset * canvas.pixels_per_point,
                        holes: None,
                        pixel_grid: [0.0; 3],
                        cache: false,
                    };
                    let frame = frame.clone();
                    out.push(Paint::Masked(
                        *id,
                        MaskedPass {
                            frame,
                            group: Box::new(group),
                        },
                    ));
                }
                Item::Markers(id) => {
                    flush(&mut run, &mut out);
                    masked += 1;
                    let group = Group {
                        target: MASK_TARGET + masked,
                        place: None,
                        mesh: flat_mesh.clone(),
                        mask: None,
                        draws: Vec::new(),
                        capture: None,
                        vector: None,
                        cover: None,
                        cover_offset: 0.0,
                        holes: Some(VectorShapes {
                            pixels_per_point: canvas.pixels_per_point,
                            meshes: Vec::new(),
                        }),
                        pixel_grid: [0.0; 3],
                        cache: false,
                    };
                    let frame = frame.clone();
                    out.push(Paint::Masked(
                        *id,
                        MaskedPass {
                            frame,
                            group: Box::new(group),
                        },
                    ));
                }
                // A layer from tiles draws above the graticule, as the
                // other vector layers do.
                Item::Tiles(_) => run.extend(layer(item)),
                Item::Raster(..) | Item::Image(..) => {
                    run.extend(layer(item));
                    if top == Some(at) {
                        flush(&mut run, &mut out);
                        out.extend(over());
                    }
                }
            }
        }
        flush(&mut run, &mut out);
        if self.extent.is_some() {
            let mut shade = plain(Pass::Extent, false);
            shade.uniforms.layer[0] = EXTENT_SHADE;
            out.push(callback(draw_job(shade)));
        }
        Some(out)
    }
}

/// The opacity of the shade outside the extent of a map.
const EXTENT_SHADE: f32 = 0.3;

/// The value range of a raster mask for the shader: the limits as levels
/// over the highest level, then 1 for each limit inside the range of the
/// bands.
fn mask_range(bands: &Bands, mask: &RasterMask) -> [f32; 4] {
    let level = |v: f64| f32::from(bands.level(v)) / 65535.0;
    let min = mask.min.filter(|&v| v > bands.min());
    let max = mask.max.filter(|&v| v < bands.max());
    [
        min.map_or(0.0, level),
        max.map_or(1.0, level),
        if min.is_some() { 1.0 } else { 0.0 },
        if max.is_some() { 1.0 } else { 0.0 },
    ]
}

/// The opacity of a layer for the test of what it hides. A layer that
/// blends hides nothing.
fn hides(opacity: f32, blend: BlendMode) -> f32 {
    if blend == BlendMode::Normal {
        opacity
    } else {
        0.0
    }
}

/// The light of a hillshade for the shader: its direction in east, north,
/// and up, and the exaggeration of the slopes.
fn light(h: &Hillshade) -> [f32; 4] {
    let (az, alt) = (h.azimuth.to_radians(), h.altitude.to_radians());
    [
        az.sin() * alt.cos(),
        az.cos() * alt.cos(),
        alt.sin(),
        h.exaggeration,
    ]
}

/// The whole heightmap of a raster layer in the main memory.
fn memory_map<'a>(
    layers: &'a [Layer],
    brush: &'a Heightmap,
    raster: Option<RasterId>,
    id: RasterId,
) -> Option<&'a Heightmap> {
    if raster == Some(id) {
        return Some(brush);
    }
    let layer = layers.iter().find(|layer| layer.id == id)?;
    layer.full.as_ref()
}

/// One raster layer in a frame.
#[derive(Clone, Copy)]
struct LayerDraw<'a> {
    /// The heightmap on the GPU that the pass reads.
    key: MapKey,
    bands: &'a Bands,
    opacity: f32,
    display: RasterDisplay,
    smoothing: Smoothing,
    hillshade: Hillshade,
    /// The size of the channel map of the rivers of the layer. `None`: the
    /// pass draws no rivers.
    rivers: Option<usize>,
    /// The pass reads the full heightmap, so it has the window of small
    /// rivers.
    window: bool,
    /// The pass draws the lines of the stops.
    lines: bool,
    blend: BlendMode,
    /// The fit of an imported heightmap that the pass applies to the levels.
    fit: Option<level_fit::FitUniform>,
}

/// One image layer in a frame.
#[derive(Clone, Copy)]
struct ImageDraw {
    /// The copy on the GPU that the pass reads.
    key: ImageKey,
    opacity: f32,
    blend: BlendMode,
}

/// One layer of a map frame.
#[derive(Clone, Copy)]
enum FrameLayer<'a> {
    Raster(LayerDraw<'a>),
    Image(ImageDraw),
}

/// Pixels in one point of a width, with `pixels_per_point` pixels in one
/// point of the screen. A map frame draws a width in points of the page.
fn point_scale(pixels_per_point: f32, frame: Option<&FramePlace>) -> f32 {
    frame.map_or(pixels_per_point, |frame| frame.pixels_per_page_point)
}

/// The first number of a target of a map frame. The numbers below it are for
/// the groups of the canvas.
pub const FRAME_TARGET: TargetId = 1 << 32;
const CAPTURE_TARGET: TargetId = 1 << 48;
/// The target of run `run` of the frame `frame`, from the first number
/// `base`. The run is in the bits from 33, below `MASK_TARGET`.
fn run_target(base: TargetId, frame: u32, run: usize) -> TargetId {
    base + u64::from(frame) + ((run.min(MAX_RUNS - 1) as u64) << 33)
}
/// The first target of the captures of the raster masks of the map frames.
const MASK_CAPTURE_TARGET: TargetId = 1 << 52;
/// The first target of the vector layers with a raster mask.
const MASK_TARGET: TargetId = 1 << 40;

#[cfg(test)]
mod tests {
    use eframe::egui::Vec2;
    use vale_store::{Geometry, GeometryKind, LonLat};

    use super::*;
    use math::lonlat_to_dir;

    #[test]
    fn a_new_height_layer_starts_at_the_start_elevation_in_its_range() {
        let start = |min, max| start_level(Elevation::new(min, max).unwrap());
        let range = Elevation::default();
        assert_eq!(start(range.min, range.max), range.level(START_ELEVATION));
        assert_eq!(start(0.0, 3000.0), 0);
        assert_eq!(start(200.0, 3000.0), 0);
        assert_eq!(start(-1000.0, 1000.0), 0);
        let deep = Elevation::new(-6000.0, -200.0).unwrap();
        assert_eq!(start(deep.min, deep.max), deep.level(START_ELEVATION));
    }

    #[test]
    fn the_teeth_of_a_trench_are_on_the_side_of_the_overriding_plate() {
        // A line to the right of the screen and then down, in short steps.
        let mut line: Vec<Pos2> = (0..=50).map(|i| Pos2::new(2.0 * i as f32, 0.0)).collect();
        line.extend((1..=50).map(|i| Pos2::new(100.0, 2.0 * i as f32)));
        let left = toothed(&line, true);
        assert_eq!(left.teeth.len(), 7);
        let middle = |t: [Pos2; 3]| t[0].lerp(t[1], 0.5);
        // The spacing is even around the corner.
        assert_eq!(middle(left.teeth[0]), Pos2::new(14.0, 0.0));
        assert_eq!(middle(left.teeth[4]), Pos2::new(100.0, 26.0));
        // Left of a line to the right is up, and left of a line down is to
        // the right of the screen.
        assert_eq!(left.teeth[0][2], Pos2::new(14.0, -TOOTH_HEIGHT));
        assert_eq!(left.teeth[4][2], Pos2::new(100.0 + TOOTH_HEIGHT, 26.0));
        let right = toothed(&line, false);
        assert_eq!(right.teeth[0][2], Pos2::new(14.0, TOOTH_HEIGHT));
        assert_eq!(right.teeth[4][2], Pos2::new(100.0 - TOOTH_HEIGHT, 26.0));
        // The outline is one path: it goes out to each tip and back, and no
        // point of the line lies under the base of a tooth.
        let outline = &left.outline;
        assert_eq!(outline[0], line[0]);
        assert_eq!(outline[outline.len() - 1], line[line.len() - 1]);
        for tooth in &left.teeth {
            let i = outline.iter().position(|&p| p == tooth[0]).unwrap();
            assert_eq!(&outline[i..i + 3], &[tooth[0], tooth[2], tooth[1]]);
        }
        assert!(
            outline
                .iter()
                .all(|p| line.contains(p) || left.teeth.iter().any(|t| t.contains(p)))
        );
        let base = |p: &Pos2| p.y == 0.0 && p.x > 8.5 && p.x < 19.5;
        assert!(!outline.iter().any(base));
    }

    #[test]
    fn the_pieces_of_a_ridge_plan_are_small_parts_of_its_rectangles() {
        let brush = BrushSettings::default();
        let n = 8192;
        let mut line = RidgeLine::new(brush.ridge_spec(0.1, 6371.0, 7), n, Elevation::default());
        for i in 0..=30 {
            line.push(lonlat_to_dir(f64::from(i), 0.0), 1.0);
        }
        let LineOp::Ridge(plan) = BrushLine::Ridge(line).plan(0).0 else {
            unreachable!();
        };
        let texels = |r: TexelRect| (r.x1 - r.x0) * (r.y1 - r.y0);
        let whole: usize = plan.rects.iter().flatten().map(|&r| texels(r)).sum();
        assert!(whole > 4 * RIDGE_PIECE_TEXELS, "{whole}");
        let pieces: Vec<_> = line_pieces(&*plan, |p| &mut p.line, true).collect();
        assert!(pieces.len() > 4, "{}", pieces.len());
        let mut parts: Vec<(usize, TexelRect)> = Vec::new();
        for piece in &pieces {
            let rects: Vec<_> = piece.rects.iter().enumerate().collect();
            let rects: Vec<_> = rects.into_iter().filter(|(_, r)| r.is_some()).collect();
            assert_eq!(rects.len(), 1);
            let (face, rect) = (rects[0].0, rects[0].1.unwrap());
            let whole = plan.rects[face].unwrap();
            assert!(texels(rect) <= RIDGE_PIECE_TEXELS);
            assert!(rect.x0 >= whole.x0 && rect.x1 <= whole.x1);
            assert!(rect.y0 >= whole.y0 && rect.y1 <= whole.y1);
            let overlaps = |(f, r): &(usize, TexelRect)| {
                *f == face && r.x0 < rect.x1 && rect.x0 < r.x1 && r.y0 < rect.y1 && rect.y0 < r.y1
            };
            assert!(!parts.iter().any(overlaps));
            parts.push((face, rect));
        }
    }

    #[test]
    fn a_frame_scales_the_widths_by_the_page() {
        let frame = |pixels_per_page_point| FramePlace {
            center: [0.0; 2],
            map_center: [0.0; 2],
            units_to_pixels: 1.0,
            rotation: 0.0,
            points_per_radian: 1.0,
            pixels_per_page_point,
        };
        assert_eq!(point_scale(2.0, None), 2.0);
        assert_eq!(point_scale(2.0, Some(&frame(0.5))), 0.5);
        assert_eq!(point_scale(2.0, Some(&frame(3.0))), 3.0);
    }
    use snap::LayerTargets;
    use snap::tests::{layer, pen};

    #[test]
    fn the_default_light_is_from_the_northwest_and_45_degrees_up() {
        let [east, north, up, exaggeration] = light(&Hillshade::default());
        let near = |a: f32, b: f32| (a - b).abs() < 1e-4;
        assert!(near(east, -0.5), "{east}");
        assert!(near(north, 0.5), "{north}");
        assert!(near(up, std::f32::consts::FRAC_1_SQRT_2), "{up}");
        assert_eq!(exaggeration, 1.0);
    }

    #[test]
    fn a_stroke_from_an_outline_with_reshape_on_shows_its_feature() {
        let square = vec![vec![
            [0.0, 0.0],
            [10.0, 0.0],
            [10.0, 10.0],
            [0.0, 10.0],
            [0.0, 0.0],
        ]];
        let areas = layer(
            9,
            GeometryKind::Polygon,
            vec![Geometry::Polygons(vec![square])],
        );
        let uuid = areas.features[0].uuid();
        let built = Arc::new(LayerTargets::build(areas.id, &areas));
        let mut globe = Globe {
            rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0 / 0.45)),
            view: GlobeView::centered(5.0, 0.0),
            draw_layer: Some(LayerId(9)),
            fillable: true,
            tool: Tool::Polygon,
            ..Globe::default()
        };
        globe.set_targets(Some(Arc::new(Targets::new(vec![built], Vec::new()))));
        globe.snap.targets = snap::TargetSet::every(globe.vector_targets().unwrap());
        let stroke = |globe: &mut Globe, lon: f64, lat: f64| {
            globe.line_down();
            globe.line_sample(Pos2::ZERO, Some(lonlat_to_dir(lon, lat)), 1.0);
            let reshape = globe.reshape_preview();
            globe.line_up();
            globe.take_line();
            reshape
        };
        assert_eq!(stroke(&mut globe, 5.0, 0.2), None);
        globe.line.reshape = true;
        assert_eq!(stroke(&mut globe, 5.0, 0.2), Some(uuid));
        assert_eq!(stroke(&mut globe, 5.0, 5.0), None);
    }

    #[test]
    fn a_stroke_of_the_polygon_brush_shows_its_band_and_does_not_snap() {
        let ours = layer(9, GeometryKind::Polygon, Vec::new());
        let built = Arc::new(LayerTargets::build(ours.id, &ours));
        let mut globe = Globe {
            rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0 / 0.45)),
            view: GlobeView::centered(5.0, 0.0),
            draw_layer: Some(LayerId(9)),
            fillable: true,
            tool: Tool::PolygonBrush,
            ..Globe::default()
        };
        globe.set_targets(Some(Arc::new(Targets::new(vec![built], Vec::new()))));
        globe.line.brush_size = 10.0;
        assert!(globe.sweeping() && globe.stroking());
        globe.line_down();
        globe.line_keys(true, false);
        assert_eq!(globe.stroke_mode(), Some(PolygonMode::Add));
        globe.line_sample(Pos2::new(10.0, 10.0), Some(lonlat_to_dir(5.0, 0.0)), 1.0);
        globe.line_sample(Pos2::new(20.0, 10.0), Some(lonlat_to_dir(6.0, 0.0)), 0.5);
        let band = globe.sweep_preview().expect("a band");
        assert_eq!(
            band,
            vec![(Pos2::new(10.0, 10.0), 10.0), (Pos2::new(20.0, 10.0), 5.0)]
        );
        assert!(globe.snap_highlight().is_none());
        globe.line_up();
        let stroke = globe.take_line().expect("a stroke");
        assert!(stroke.sweep);
        assert_eq!(stroke.pressure, vec![1.0, 0.5]);
        assert_eq!(stroke.mode, PolygonMode::Add);
    }

    #[test]
    fn a_subtract_stroke_of_the_polygon_brush_shows_no_band() {
        let mut globe = Globe {
            rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0 / 0.45)),
            view: GlobeView::centered(5.0, 0.0),
            draw_layer: Some(LayerId(9)),
            fillable: true,
            tool: Tool::PolygonBrush,
            ..Globe::default()
        };
        for (option, band) in [(false, true), (true, false)] {
            globe.line_down();
            globe.line_keys(false, option);
            globe.line_sample(Pos2::new(10.0, 10.0), Some(lonlat_to_dir(5.0, 0.0)), 1.0);
            globe.line_sample(Pos2::new(20.0, 10.0), Some(lonlat_to_dir(6.0, 0.0)), 0.5);
            assert_eq!(globe.sweep_preview().is_some(), band);
            assert_eq!(globe.erase_stroke().is_some(), !band);
            if let Some((dirs, pressure, _)) = globe.erase_stroke() {
                assert_eq!((dirs.len(), pressure), (2, &[1.0, 0.5][..]));
            }
            globe.line_up();
            assert!(globe.erase_stroke().is_none());
        }
    }

    #[test]
    fn a_hover_shows_where_the_stroke_starts() {
        let line = |id: u32, part: Vec<LonLat>| {
            layer(id, GeometryKind::Line, vec![Geometry::Lines(vec![part])])
        };
        let ours = line(9, vec![[0.0, 0.0], [10.0, 0.0]]);
        let other = line(1, vec![[0.0, 5.0], [5.0, 5.0], [10.0, 5.0]]);
        let built = [&ours, &other].map(|l| Arc::new(LayerTargets::build(l.id, l)));
        let mut globe = Globe {
            rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0 / 0.45)),
            view: GlobeView::centered(5.0, 0.0),
            draw_layer: Some(LayerId(9)),
            lineable: true,
            tool: Tool::Line,
            ..Globe::default()
        };
        globe.set_targets(Some(Arc::new(Targets::new(built.to_vec(), Vec::new()))));
        globe.snap.targets = snap::TargetSet::every(globe.vector_targets().unwrap());
        let at = |globe: &Globe, lon: f64, lat: f64| {
            globe.view.project(globe.rect, lonlat_to_dir(lon, lat))
        };
        let lit = |globe: &mut Globe, lon: f64, lat: f64| {
            globe.input.pos = at(globe, lon, lat);
            globe.snap_highlight().and_then(|h| h.point)
        };
        let near = |p: Option<V3>, lon: f64, lat: f64| {
            p.is_some_and(|p| angle(p, lonlat_to_dir(lon, lat)) < 1e-9)
        };
        // Near the end of a line in the layer: the stroke extends it.
        assert!(near(lit(&mut globe, 10.5, 0.5), 10.0, 0.0));
        // Near a vertex of another layer: the start snaps to it.
        assert!(near(lit(&mut globe, 5.3, 5.3), 5.0, 5.0));
        // Far from each target.
        assert_eq!(lit(&mut globe, 5.0, 20.0), None);
        // With snapping off, only the end of a line shows.
        globe.snap.on = false;
        assert_eq!(lit(&mut globe, 5.3, 5.3), None);
        assert!(near(lit(&mut globe, 10.5, 0.5), 10.0, 0.0));
        // While the stroke starts at that end, the end shows.
        globe.line_down();
        globe.line_sample(Pos2::ZERO, Some(lonlat_to_dir(10.5, 0.5)), 1.0);
        assert!(near(
            globe.snap_highlight().and_then(|h| h.point),
            10.0,
            0.0
        ));
    }

    #[test]
    fn the_highlight_shows_the_traced_span() {
        let part = (0..=10).map(|i| [3.0 * f64::from(i), 0.0]).collect();
        let river = layer(1, GeometryKind::Line, vec![Geometry::Lines(vec![part])]);
        let targets = Targets::new(
            vec![Arc::new(LayerTargets::build(river.id, &river))],
            Vec::new(),
        );
        // A globe of 300 points radius.
        let mut globe = Globe {
            rect: Rect::from_min_size(Pos2::ZERO, Vec2::splat(300.0 / 0.45)),
            view: GlobeView::centered(15.0, 0.0),
            draw_layer: Some(LayerId(9)),
            lineable: true,
            tool: Tool::Line,
            ..Globe::default()
        };
        globe.set_targets(Some(Arc::new(targets)));
        globe.snap.targets = snap::TargetSet::every(globe.vector_targets().unwrap());
        globe.line_down();
        let samples = pen(&[[0.0, 6.0], [4.0, 0.0], [20.0, 0.0], [24.0, 8.0]], 0.0);
        let mut traced = false;
        let mut left = false;
        for &p in &samples {
            globe.line_sample(Pos2::ZERO, Some(p), 1.0);
            let lit = globe.snap_highlight().filter(|h| h.span.len() > 1);
            if let Some(h) = lit {
                traced = true;
                assert!(h.point.is_some());
                assert!(h.span.iter().all(|d| d[2].abs() < 1e-9));
            } else if traced {
                left = true;
            }
        }
        assert!(traced, "no highlight while the stroke traces");
        assert!(left, "the highlight stays after the stroke leaves");
        assert!(globe.snap_highlight().is_none());
        globe.line_up();
        assert!(globe.snap_highlight().is_none());
        let stroke = globe.take_line().expect("a stroke");
        assert!(
            stroke
                .runs
                .iter()
                .any(|r| matches!(r, Run::Traced(v) if v.len() > 1))
        );
    }
}
