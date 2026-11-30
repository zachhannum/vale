//! The overlay of the rivers: the runoff of a period flows down the flow
//! network of the terrain, and a line of each river has a width that
//! follows its discharge.

use std::sync::Arc;
use std::sync::mpsc::{Receiver, TryRecvError};

use eframe::egui::{self, Color32, Pos2, Rect, Stroke};
use isotherm_fields::{Output, Period};
use isotherm_sim::rivers::{RiverSegment, Rivers, lake_evaporation_mm_day};
use isotherm_world::{Terrain, World};
use vale_terrain::Heightmap;
use vale_terrain::math::V3;

use crate::run::Maps;

/// The least discharge of a river that the overlay draws, in m³/s.
pub const MIN_DISCHARGE: f32 = 300.0;
/// The color of the rivers.
pub const COLOR: Color32 = Color32::from_rgb(86, 168, 255);
/// The color of the outline under the rivers.
const OUTLINE: Color32 = Color32::from_black_alpha(120);
/// The size of the flow network on each face of the terrain at most.
const FLOW_SIZE: usize = vale_terrain::FLOW_SIZE;

/// The width of a river on the screen, in points, from its discharge, in
/// m³/s. The width of a channel grows with the square root of its
/// discharge (Leopold and Maddock 1953).
pub fn width(discharge: f32) -> f32 {
    (0.75 * (discharge / 1000.0).sqrt()).clamp(0.6, 5.0)
}

/// The terrain, the grid, and the radius that a flow network is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NetworkKey {
    pub terrain: u64,
    pub grid: usize,
    pub sea_level: u64,
    pub radius: u64,
}

/// What a set of rivers is for: the network, the period, and the
/// generation of the maps.
type Want = (NetworkKey, Period, u64);

/// The work of a worker: the network and the rivers of one period.
struct Done {
    key: NetworkKey,
    rivers: Arc<Rivers>,
    segments: Vec<RiverSegment>,
}

/// The rivers of the overlay, and the worker that makes them.
#[derive(Default)]
pub struct RiverOverlay {
    network: Option<(NetworkKey, Arc<Rivers>)>,
    job: Option<Receiver<Done>>,
    /// What the job or the segments are for.
    wanted: Option<Want>,
    pub segments: Vec<RiverSegment>,
}

impl RiverOverlay {
    /// True while a worker makes the rivers.
    pub fn busy(&self) -> bool {
        self.job.is_some()
    }

    /// Takes the rivers of a worker that is done.
    fn poll(&mut self) {
        let Some(job) = &self.job else {
            return;
        };
        match job.try_recv() {
            Ok(done) => {
                self.network = Some((done.key, done.rivers));
                self.segments = done.segments;
                self.job = None;
            }
            Err(TryRecvError::Disconnected) => self.job = None,
            Err(TryRecvError::Empty) => {}
        }
    }

    /// Makes the rivers of `period` from `maps`, on a worker unless
    /// `now`. The network is made once for each terrain and grid. While a
    /// worker runs, a new period waits for it.
    #[allow(clippy::too_many_arguments)]
    pub fn sync(
        &mut self,
        world: &World,
        maps: &Maps,
        period: Period,
        key: NetworkKey,
        generation: u64,
        now: bool,
    ) {
        self.poll();
        let want = (key, period, generation);
        if self.job.is_some() || self.wanted == Some(want) {
            return;
        }
        self.wanted = Some(want);
        let Some((runoff, lake)) = inputs(world, maps, period) else {
            self.segments.clear();
            return;
        };
        let network = (self.network.as_ref())
            .filter(|(k, _)| *k == key)
            .map(|(_, rivers)| rivers.clone());
        let source = network.is_none().then(|| flow_world(world));
        let work = move || {
            let rivers = network.unwrap_or_else(|| {
                let world = source.expect("a world for the network");
                Arc::new(Rivers::new(&world, &isotherm_sim::Grid::new(key.grid)))
            });
            let discharge = rivers.discharge(&runoff, &lake);
            let segments = rivers.segments(&discharge, MIN_DISCHARGE);
            Done {
                key,
                rivers,
                segments,
            }
        };
        if now {
            let done = work();
            self.network = Some((done.key, done.rivers));
            self.segments = done.segments;
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = send.send(work());
        });
        self.job = Some(receive);
    }
}

/// The runoff and the evaporation of open water of each cell in `period`,
/// in mm/day. With no temperature, humidity, or wind, the lakes do not
/// evaporate.
fn inputs(world: &World, maps: &Maps, period: Period) -> Option<(Vec<f32>, Vec<f32>)> {
    let runoff = maps.field(Output::Runoff)?.get(period)?.to_vec();
    let get = |output| maps.field(output).and_then(|f| f.get(period));
    let params = isotherm_sim::Params::earth();
    let air = &world.planet.atmosphere;
    let factor = air.humidity.evaporation_factor();
    let lake = match (
        get(Output::Temperature),
        get(Output::Humidity),
        get(Output::WindEast),
        get(Output::WindNorth),
    ) {
        (Some(t), Some(q), Some(east), Some(north)) => (0..runoff.len())
            .map(|i| {
                let wind = f64::from(east[i].hypot(north[i]));
                let (t, q) = (f64::from(t[i]), f64::from(q[i]));
                let p = air.surface_pressure_pa;
                lake_evaporation_mm_day(&params, p, t, q, wind, factor) as f32
            })
            .collect(),
        _ => vec![0.0; runoff.len()],
    };
    Some((runoff, lake))
}

/// A copy of `world` whose heightmap has the size of the flow network, so
/// that a worker can make the network from it.
fn flow_world(world: &World) -> World {
    let terrain = &world.terrain;
    let n = terrain.heights.face_size();
    let m = n / n.div_ceil(FLOW_SIZE);
    let mut heights = Heightmap::new(m, 0);
    for face in 0..6 {
        for y in 0..m {
            for x in 0..m {
                let level = terrain.heights.sample(heights.texel_dir(face, x, y));
                heights.set(face, x, y, level);
            }
        }
    }
    let mut copy = Terrain::new(heights, terrain.low_m, terrain.high_m);
    copy.sea_level_m = terrain.sea_level_m;
    World {
        name: world.name.clone(),
        planet: world.planet.clone(),
        terrain: copy,
    }
}

/// The lines of the rivers on the screen in `rect`, with their widths. A
/// piece that crosses the edge of a flat map has no line.
pub fn lines(
    segments: &[RiverSegment],
    rect: Rect,
    project: impl Fn(V3) -> Option<Pos2>,
) -> Vec<([Pos2; 2], f32)> {
    let reach = 0.25 * rect.width().max(rect.height());
    let mut out = Vec::new();
    for segment in segments {
        let (Some(a), Some(b)) = (project(segment.from), project(segment.to)) else {
            continue;
        };
        if (!rect.contains(a) && !rect.contains(b)) || a.distance(b) > reach {
            continue;
        }
        out.push(([a, b], width(segment.discharge)));
    }
    out
}

/// The least width of a river with an outline, in points.
const OUTLINED: f32 = 1.2;

/// Paints the lines of the rivers in blue. A wide river has a dark
/// outline.
pub fn paint(painter: &egui::Painter, lines: &[([Pos2; 2], f32)]) {
    for (points, width) in lines.iter().filter(|(_, w)| *w >= OUTLINED) {
        painter.line_segment(*points, Stroke::new(width + 1.5, OUTLINE));
    }
    for (points, width) in lines {
        painter.line_segment(*points, Stroke::new(*width, COLOR));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_width_grows_with_the_square_root_of_the_discharge() {
        assert_eq!(width(10.0), 0.6);
        assert!((width(1000.0) - 0.75).abs() < 1e-6);
        assert!((width(4000.0) - 1.5).abs() < 1e-6);
        assert!((width(16_000.0) - 3.0).abs() < 1e-6);
        assert_eq!(width(200_000.0), 5.0);
    }

    #[test]
    fn a_piece_off_the_screen_has_no_line() {
        let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(100.0, 100.0));
        let piece = |x: f64, q: f32| RiverSegment {
            from: [x, 0.0, 0.0],
            to: [x + 1.0, 0.0, 0.0],
            discharge: q,
        };
        let project = |d: V3| Some(Pos2::new(d[0] as f32, 10.0));
        let lines = lines(&[piece(10.0, 50.0), piece(500.0, 50.0)], rect, project);
        assert_eq!(lines.len(), 1);
        assert_eq!(lines[0].1, 0.6);
    }
}
