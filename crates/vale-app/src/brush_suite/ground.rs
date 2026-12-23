//! The ground that the strokes of the suite change.

use vale_globe::math::{V3, angle, cross, dot, normalize};
use vale_terrain::Heightmap;

use super::cases::Ground;

/// The radius of the ground, in kilometers. The heightmap has its base
/// level outside of it.
const SIZE_KM: f64 = 900.0;
/// The width of the edge of the ground, in kilometers.
const EDGE_KM: f64 = 200.0;

/// Smooth noise from -1 to 1, with one value for each unit.
fn noise(x: f64, y: f64) -> f64 {
    let (cx, cy) = (x.floor(), y.floor());
    let corner = |dx: f64, dy: f64| {
        let [x, y] = [cx + dx, cy + dy].map(|v| v as i64 as u32);
        let mut v = x.wrapping_mul(73_856_093) ^ y.wrapping_mul(19_349_663);
        v ^= v >> 13;
        v = v.wrapping_mul(0x5bd1_e995);
        f64::from((v ^ (v >> 15)) & 0xffff) / 32767.5 - 1.0
    };
    let [tx, ty] = [x - cx, y - cy].map(|t| t * t * (3.0 - 2.0 * t));
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let north = lerp(corner(0.0, 1.0), corner(1.0, 1.0), tx);
    lerp(lerp(corner(0.0, 0.0), corner(1.0, 0.0), tx), north, ty)
}

/// Hills from -1 to 1. The largest hills are 160 km wide.
fn hills(x: f64, y: f64) -> f64 {
    let octave = |i: i32| {
        let size = 160.0 / f64::from(1 << i);
        noise(x / size, y / size) / f64::from(1 << i)
    };
    (0..5).map(octave).sum::<f64>() / 1.94
}

impl Ground {
    /// The elevation in meters at a place in kilometers to the east and to
    /// the north of the middle.
    fn elevation_m(self, x: f64, y: f64) -> f64 {
        let land = 1500.0 + 1200.0 * hills(x, y);
        let sea = -4500.0 + 400.0 * hills(x, y);
        match self {
            Ground::Hills => land,
            Ground::Sea => sea,
            Ground::Coast => {
                let t = ((x + 60.0 * hills(x + 700.0, y)) / 160.0 + 0.5).clamp(0.0, 1.0);
                let t = t * t * (3.0 - 2.0 * t);
                0.4 * land * (1.0 - t) + sea * t
            }
        }
    }

    /// The texels of the ground on `map`: the face, the column, the row, and
    /// the level.
    pub(super) fn texels(
        self,
        map: &Heightmap,
        middle: V3,
        world_km: f64,
    ) -> Vec<(usize, usize, usize, u16)> {
        let east = normalize(cross([0.0, 0.0, 1.0], middle));
        let north = cross(middle, east);
        let n = map.face_size();
        let range = map.elevation();
        let base = f64::from(map.base());
        // Half of the diagonal of a block, in kilometers, is less than this.
        const BLOCK: usize = 16;
        let block_km = 2.0 * BLOCK as f64 / n as f64 * world_km;
        let mut texels = Vec::new();
        for face in 0..6 {
            for by in (0..n).step_by(BLOCK) {
                for bx in (0..n).step_by(BLOCK) {
                    let at = map.texel_dir(face, bx, by);
                    if angle(at, middle) * world_km > SIZE_KM + block_km {
                        continue;
                    }
                    for y in by..(by + BLOCK).min(n) {
                        for x in bx..(bx + BLOCK).min(n) {
                            let d = map.texel_dir(face, x, y);
                            let away = angle(d, middle);
                            let edge = ((SIZE_KM - away * world_km) / EDGE_KM).clamp(0.0, 1.0);
                            if edge == 0.0 {
                                continue;
                            }
                            let far = away * world_km / away.sin().max(1e-12);
                            let (e, n) = (dot(d, east) * far, dot(d, north) * far);
                            let level = f64::from(range.level(self.elevation_m(e, n)));
                            let level = base + (level - base) * edge * edge * (3.0 - 2.0 * edge);
                            texels.push((face, x, y, level.round() as u16));
                        }
                    }
                }
            }
        }
        texels
    }
}
