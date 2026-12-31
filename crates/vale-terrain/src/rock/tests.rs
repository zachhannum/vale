use std::f64::consts::FRAC_PI_2;

use super::column::MAX_PIECES;
use super::*;
use crate::cube::Elevation;
use crate::erode::{ErodeBrush, ErodeStep, Erosion, ParticleBrush};
use crate::flow::{Window, WindowHeights};
use crate::heightmap::{RangeMode, TexelRect};
use crate::particles::ParticleSettings;

mod detail;
mod erode;
mod lift;
mod map;
mod set;
mod stroke;
mod tile;
mod times;

/// Four tiles on each face.
const N: usize = 512;

/// The reach of the lift, in radians: 16 texels.
const REACH: f64 = 16.0 * FRAC_PI_2 / N as f64;

/// A place in the first tile of face 0.
const PLACE: (usize, usize) = (100, 200);

fn level(m: f64) -> u16 {
    Elevation::default().level(m)
}

/// A globe of one height, with plain rock.
fn flat_world(cell: usize, m: f64) -> Heightmap {
    let mut map = Heightmap::new(N, level(m));
    map.set_rock(Some(RockMap::new(N, cell)));
    map
}

/// Changes the elevations of a rectangle in one stroke.
fn stroke(
    map: &mut Heightmap,
    (rule, seed): (RockRule, u64),
    (face, rect): (usize, TexelRect),
    f: impl Fn(usize, usize, f64) -> f64,
) {
    map.begin_stroke_with(rule, seed, REACH);
    let mut levels = Vec::new();
    map.read_rect(face, rect, &mut levels);
    let (elevation, width) = (map.elevation(), rect.x1 - rect.x0);
    for (k, level) in levels.iter_mut().enumerate() {
        let (x, y) = (rect.x0 + k % width, rect.y0 + k / width);
        *level = elevation.level(f(x, y, elevation.meters(*level)));
    }
    map.store_rect(face, rect, &levels);
    map.end_stroke();
}

/// A rectangle on face 0 with a part of each of its tiles.
const MIDDLE: (usize, TexelRect) = (
    0,
    TexelRect {
        x0: 90,
        y0: 190,
        x1: 270,
        y1: 262,
    },
);

fn pieces(map: &Heightmap, (x, y): (usize, usize)) -> Vec<(u8, u16)> {
    map.rock().unwrap().pieces_at(map.texel_dir(0, x, y))
}

/// The type at each meter, from 0 m up.
fn meters(pieces: &[(u8, u16)]) -> Vec<u8> {
    let up = pieces.iter().rev();
    up.flat_map(|&(kind, thickness)| vec![kind; thickness.into()])
        .collect()
}

/// Each cell has no pieces, or pieces as thick as its ground.
fn assert_fits(map: &Heightmap) {
    let rock = map.rock().unwrap();
    for key in rock.tiles() {
        let (tile, ground) = (rock.read(key).unwrap(), map.rock_ground(rock, key));
        let mut empty = true;
        for (at, ground) in ground.into_iter().enumerate() {
            let pieces: Vec<_> = tile.pieces(at).collect();
            if pieces.is_empty() {
                continue;
            }
            empty = false;
            let sum: u32 = pieces.iter().map(|p| u32::from(p.1)).sum();
            assert_eq!(sum, ground.into(), "{key:?}, cell {at}");
            assert!(pieces.len() <= MAX_PIECES);
            assert!(pieces.iter().any(|p| p.0 != PLAIN));
            assert!(pieces.windows(2).all(|p| p[0].0 != p[1].0));
        }
        assert!(!empty, "{key:?} has only empty cells");
    }
}
