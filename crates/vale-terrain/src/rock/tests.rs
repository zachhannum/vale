use std::f64::consts::FRAC_PI_2;

use super::*;
use crate::cube::Elevation;
use crate::erode::{ErodeBrush, Erosion};
use crate::flow::{Window, WindowHeights};
use crate::heightmap::RangeMode;
use crate::math::{angle, normalize};

mod detail;
mod ground;
mod list;
mod map;
mod stroke;

const N: usize = 1024;
const MIDDLE: V3 = [1.0, 0.0, 0.0];

/// A list with one thickness over the whole globe.
fn flat_list(layers: &[(f64, f64)]) -> RockList {
    let layer = |&(thickness, hardness)| RockLayer {
        thickness,
        hardness,
    };
    RockList::new(layers.iter().map(layer).collect(), Variation::default()).unwrap()
}

/// Four hard layers and four soft layers.
fn layers() -> RockList {
    flat_list(&[
        (260.0, 0.0),
        (340.0, 1.0),
        (550.0, 0.0),
        (330.0, 1.0),
        (670.0, 0.0),
        (350.0, 1.0),
        (800.0, 0.0),
        (0.0, 1.0),
    ])
}

fn gone_at(map: &Heightmap, dir: V3) -> u16 {
    map.rock().unwrap().at(dir).gone
}

/// The height of the top of the list at each cell of a block.
fn tops(map: &Heightmap, key: RockKey) -> Vec<i32> {
    let rock = map.rock().unwrap();
    let ground = super::ground::block_ground(map, key, rock.cell);
    let top = |(at, m): (usize, u16)| {
        let (x, y) = key.texel(at, rock.cell);
        i32::from(m) + i32::from(rock.cell_of(key.face, x, y).gone)
    };
    ground.into_iter().enumerate().map(top).collect()
}
