//! The tests of the heightmap, and the helpers that more than one topic uses.

use super::*;
use crate::bands::{MIN_BAND, SEA_LEVEL};
use crate::channel::{ChannelLines, channel_size};
use crate::flow::tests::equator_valley;
use crate::flow::{
    CoarseHeights, FlowMap, NONE, OUT, Window, WindowHeights, channel_map, drain, sea,
    window_channels,
};
use crate::math::{angle, arc_motion, dir_to_lonlat, lonlat_to_dir};
use crate::range::{RangeLine, RangeSpec};
use crate::ridge::{Ridge, RidgeLine};

mod brush;
mod carve;
mod coast;
mod deposit;
mod limits;
mod lines;
mod noise;
mod range;
mod shape;
mod tiles;
mod undo;
mod weather;

pub(super) fn raise(center: V3, radius: f64) -> Stamp {
    Stamp {
        center,
        radius,
        hardness: 1.0,
        flow: 1.0,
        mode: Mode::Raise,
        level: 0,
        strength: 1000.0,
        lower: 1000.0,
        talus: 0.0,
        scale: 0.1,
        seed: 1,
        motion: [0.0; 3],
        ridged: false,
        relief: 0.0,
        grain: 0.0,
        channel: ChannelShape::default(),
        invert: false,
        inlet: Inlet::default(),
        irregularity: 0.0,
        shape: Default::default(),
        profile: None,
        limits: Limits::default(),
    }
}

fn rect(x0: usize, y0: usize, x1: usize, y1: usize) -> TexelRect {
    TexelRect { x0, y0, x1, y1 }
}

/// The latitude of the river in `valley`.
const RIVER_LAT: f64 = 0.18;

/// Land on face 0 with a valley along the equator. The river in the
/// valley goes west to the sea at longitude -30. The map has the channel
/// map of its rivers.
fn valley() -> Heightmap {
    let mut map = valley_land(256);
    let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
    assert!(channels.has_rivers());
    map.set_channels(Some(Arc::new(channels)));
    map
}

/// The land of `valley` with `n` texels along one side of a face, and
/// with no channel map.
fn valley_land(n: usize) -> Heightmap {
    let mut map = Heightmap::new(n, Elevation::default().level(-1000.0));
    let data: Vec<u16> = (0..n * n)
        .map(|i| {
            let (lon, lat) = dir_to_lonlat(map.texel_dir(0, i % n, i / n));
            let across = (lat - RIVER_LAT).abs();
            Elevation::default().level(if lon.abs() < 30.0 && across < 20.0 {
                200.0 + 20.0 * (lon + 30.0) + 60.0 * across
            } else {
                -1000.0
            })
        })
        .collect();
    map.store_rect(0, face_rect(n), &data);
    map
}

fn face_rect(n: usize) -> TexelRect {
    TexelRect {
        x0: 0,
        y0: 0,
        x1: n,
        y1: n,
    }
}

/// The levels of face 0, row by row.
fn face_levels(map: &Heightmap) -> Vec<u16> {
    let mut levels = Vec::new();
    map.read_rect(0, face_rect(map.face_size()), &mut levels);
    levels
}

fn carve(lon: f64, lat: f64, radius: f64) -> Stamp {
    Stamp {
        mode: Mode::Carve,
        ..raise(lonlat_to_dir(lon, lat), radius)
    }
}

/// The place of the texel at a direction in the result of `face_levels`.
fn place(map: &Heightmap, lon: f64, lat: f64) -> usize {
    let (face, a, b) = face_of(lonlat_to_dir(lon, lat));
    assert_eq!(face, 0);
    map.index(warp(b)) * map.face_size() + map.index(warp(a))
}

/// `valley` with a channel map of cells that are 4 texels wide, and a
/// window of `cells` cells of one texel around the river at longitude 0.
fn valley_with_window(cells: usize) -> Heightmap {
    let mut map = valley();
    let flow = FlowMap::new(&CoarseHeights::from_fn(64, |d| map.sample(d)));
    map.set_channels(Some(Arc::new(flow.channels(6371.0))));
    let window = Window::centered(lonlat_to_dir(0.0, RIVER_LAT), 256, 1, cells);
    let channels = window_channels(&WindowHeights::new(&map, window), &flow, 6371.0);
    assert!(channels.has_rivers());
    map.set_window(Some(Arc::new(channels)));
    map
}

/// One stroke of one stamp.
fn stroke(map: &mut Heightmap, stamp: Stamp) -> bool {
    map.begin_stroke();
    map.stamp(&stamp);
    map.end_stroke()
}

fn changed(map: &Heightmap) -> Vec<usize> {
    map.changed().collect()
}

fn weather(center: V3, radius: f64, talus: f64) -> Stamp {
    Stamp {
        mode: Mode::Weather,
        talus,
        ..raise(center, radius)
    }
}

/// The levels of all faces.
fn all_levels(map: &Heightmap) -> Vec<u16> {
    let mut levels = Vec::new();
    for face in 0..FACES {
        map.read_rect(face, face_rect(map.face_size()), &mut levels);
    }
    levels
}

fn sum(levels: &[u16]) -> u64 {
    levels.iter().map(|&level| u64::from(level)).sum()
}

fn warp_stamp(center: V3, radius: f64) -> Stamp {
    Stamp {
        mode: Mode::Warp,
        hardness: 0.5,
        strength: 0.5 * radius,
        scale: 0.5 * radius,
        seed: 7,
        ..raise(center, radius)
    }
}

/// A level that is a smooth function of the direction.
fn smooth_level(d: V3) -> f64 {
    let hill = 9000.0 * (3.0 * d[0] + 1.0).sin() * (2.0 * d[1]).cos();
    30000.0 + hill + 6000.0 * (4.0 * d[2] + d[0]).sin()
}

/// Ground with the levels of `level` on each face.
fn ground(n: usize, level: impl Fn(usize, usize, usize, V3) -> u16) -> Heightmap {
    let mut map = Heightmap::new(n, 0);
    for face in 0..FACES {
        let levels: Vec<u16> = (0..n * n)
            .map(|i| level(face, i % n, i / n, map.texel_dir(face, i % n, i / n)))
            .collect();
        map.store_rect(face, face_rect(n), &levels);
    }
    map
}

/// Ground with no step at a face edge.
fn smooth_ground(n: usize) -> Heightmap {
    ground(n, |_, _, _, d| smooth_level(d).round() as u16)
}

/// A face center, a face edge, a cube corner, and a pole.
fn warp_places() -> [(&'static str, V3); 4] {
    [
        ("face center", lonlat_to_dir(1.3, 0.7)),
        ("face edge", lonlat_to_dir(45.0, 0.0)),
        ("cube corner", lonlat_to_dir(45.0, 35.264)),
        ("pole", lonlat_to_dir(0.0, 90.0)),
    ]
}

/// The texels of the rectangles of a stamp.
fn plan_texels(plan: &StampPlan) -> Vec<(usize, usize, usize)> {
    let mut texels = Vec::new();
    for (face, rect) in plan.rects.iter().enumerate() {
        let Some(rect) = rect else { continue };
        for y in rect.y0..rect.y1 {
            texels.extend((rect.x0..rect.x1).map(|x| (face, x, y)));
        }
    }
    texels
}

/// Checks the levels along lines of texels that cross the +u edge of an
/// even face at a right angle, `m` texels along the edge. The jump at
/// the edge is not much larger than the jumps on each side.
fn assert_no_seam(map: &Heightmap, face: usize, m: usize) {
    let (at_edge, inside) = seam_jumps(map, face, m);
    assert!(
        2 * at_edge <= 3 * inside + 4,
        "face {face}, line {m}: the jump at the edge is {at_edge}, and the largest jump \
         inside is {inside}"
    );
}

/// The jump at the +u edge of an even face on the line of
/// `assert_no_seam`, and the largest jump on each side of it.
fn seam_jumps(map: &Heightmap, face: usize, m: usize) -> (i32, i32) {
    let (n, k) = (map.face_size(), 12);
    let next = 2 * ((face / 2 + 1) % 3);
    let near = (n - k..n).map(|x| (face, x, m));
    let far = (0..k).map(|i| (next, m, n - 1 - i));
    let levels: Vec<i32> = near
        .chain(far)
        .map(|(face, x, y)| i32::from(map.get(face, x as i64, y as i64)))
        .collect();
    let jumps: Vec<i32> = levels.windows(2).map(|w| (w[1] - w[0]).abs()).collect();
    let at_edge = jumps[k - 1];
    let inside = jumps.iter().enumerate().filter(|(i, _)| *i != k - 1);
    let inside = inside.map(|(_, jump)| *jump).max().unwrap();
    (at_edge, inside)
}

/// A push stamp at `center` with a motion of a quarter of the radius. The
/// motion goes east, or along +Y at a pole.
fn push_stamp(center: V3, radius: f64) -> Stamp {
    let axis = if center[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    Stamp {
        mode: Mode::Push,
        hardness: 0.5,
        motion: scale(normalize(cross(axis, center)), 0.25 * radius),
        ..raise(center, radius)
    }
}

/// A noise stamp of 8000 levels with a scale of 0.1.
fn noise_stamp(center: V3, radius: f64) -> Stamp {
    Stamp {
        mode: Mode::Noise,
        hardness: 0.5,
        strength: 8000.0,
        lower: 8000.0,
        seed: 7,
        ..raise(center, radius)
    }
}

/// Ground at a level of `meters` above sea level.
fn ground_at(n: usize, meters: f64) -> Heightmap {
    Heightmap::new(n, Elevation::default().level(SEA_LEVEL + meters))
}
