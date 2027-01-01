//! The outline of the ground that a brush with an irregular outline changes.

use eframe::egui::Pos2;
use vale_terrain::{Stamp, stamp_shape};

use super::Globe;
use super::brush::{BrushSettings, FIXED_FLOW, Sample, Stroke, set_world};
use super::math::{V3, add, cross, normalize, scale};
use crate::mask::trace::trace;

/// The samples along one side of the grid over the brush circle.
const SIDE: usize = 65;

/// The outline goes where the brush has this part of its full effect. The
/// ground outside it changes too little to see.
const EDGE: f32 = 0.05;

/// The rings around the ground that `stamp` changes. A stamp on some places
/// has more than one ring.
fn rings(stamp: &Stamp, face_size: usize) -> Vec<Vec<V3>> {
    let c = stamp.center;
    let axis = if c[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let east = normalize(cross(axis, c));
    let north = cross(c, east);
    let half = SIDE as f64 / 2.0;
    // The direction of a place of the grid, at its true distance from the
    // center.
    let dir = |x: f64, y: f64| {
        let (x, y) = ((x - half) / (half - 0.5), (y - half) / (half - 0.5));
        let k = x.hypot(y);
        if k == 0.0 {
            return c;
        }
        let (sin, cos) = (k * stamp.radius).sin_cos();
        let side = add(scale(east, x / k), scale(north, y / k));
        normalize(add(scale(c, cos), scale(side, sin)))
    };
    let grid: Vec<f32> = (0..SIDE * SIDE)
        .map(|i| {
            let p = dir((i % SIDE) as f64 + 0.5, (i / SIDE) as f64 + 0.5);
            stamp_shape(p, stamp, face_size) as f32
        })
        .collect();
    let rings = trace(&grid, SIDE, SIDE, EDGE, f32::INFINITY);
    let ring = |ring: Vec<kurbo::Point>| ring.iter().map(|p| dir(p.x, p.y)).collect();
    rings.into_iter().map(ring).collect()
}

/// The stamp of a tap of the brush at `dir`.
fn tap(
    brush: &BrushSettings,
    dir: V3,
    radius: f64,
    face_size: usize,
    world: (f64, u32),
    outline_seed: u32,
) -> Option<Stamp> {
    let sample = Sample {
        dir: Some(dir),
        radius,
        flow: FIXED_FLOW,
    };
    let mut stamps = Vec::new();
    Stroke::default().add_sample(brush, face_size, sample, |_| 0, &mut stamps);
    let mut stamp = stamps.pop()?;
    set_world(&mut stamp, brush, face_size, world.0, world.1);
    stamp.irregularity.seed = outline_seed;
    Some(stamp)
}

impl Globe {
    /// The seed of the outline of the stroke that the pen paints, or of the
    /// next stroke. Each stroke has its own.
    pub(super) fn outline_seed(&self) -> u32 {
        self.world_seed ^ self.outlines.wrapping_mul(0x9e37_79b9)
    }

    /// The lines on screen around the ground that a brush with an irregular
    /// outline changes at the screen position `pos`. `None`: the brush is a
    /// circle, or it paints an area.
    pub fn brush_outline(&self, pos: Pos2) -> Option<Vec<Vec<Pos2>>> {
        if !self.brush.mode.has_outline() || self.brush.outline(0).amount <= 0.0 {
            return None;
        }
        let dir = self.unproject(pos)?;
        let face_size = self.map.face_size();
        let radius = self.brush.radius(self.radius());
        let world = (self.world_km, self.world_seed);
        let stamp = tap(
            &self.brush,
            dir,
            radius,
            face_size,
            world,
            self.outline_seed(),
        )?;
        let rings = rings(&stamp, face_size);
        Some(rings.iter().flat_map(|r| self.ring_lines(r)).collect())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::globe::math::{dir_to_lonlat, dot, lonlat_to_dir};
    use vale_terrain::{Heightmap, Mode};

    #[test]
    fn the_outline_goes_around_the_ground_that_a_tap_raises() {
        const N: usize = 512;
        let brush = BrushSettings {
            mode: Mode::Uplift,
            uplift_irregularity: 1.0,
            erosion: 0.0,
            ..Default::default()
        };
        for (lon, lat) in [(0.0, 0.0), (20.0, -10.0), (-25.0, 15.0)] {
            let center = lonlat_to_dir(lon, lat);
            let mut stamp = tap(&brush, center, 0.2, N, (6371.0, 3), 4).unwrap();
            let rings = rings(&stamp, N);
            stamp.strength = 20_000.0;
            stamp.flow = 1.0;
            let mut map = Heightmap::new(N, 10_000);
            map.stamp(&stamp);
            // Even-odd on the plane of longitude and latitude, near (0, 0).
            let inside = |p: V3| {
                let p = dir_to_lonlat(p);
                let mut odd = false;
                for ring in &rings {
                    for (i, &a) in ring.iter().enumerate() {
                        let a = dir_to_lonlat(a);
                        let b = dir_to_lonlat(ring[(i + 1) % ring.len()]);
                        if (a.1 > p.1) != (b.1 > p.1)
                            && p.0 < a.0 + (p.1 - a.1) / (b.1 - a.1) * (b.0 - a.0)
                        {
                            odd = !odd;
                        }
                    }
                }
                odd
            };
            let (mut on, mut off) = (0, 0);
            for i in 0..N * N {
                let (x, y) = (i % N, i / N);
                let p = map.texel_dir(0, x, y);
                if dot(p, center) < 0.25_f64.cos() {
                    continue;
                }
                let rise = f64::from(map.get(0, x as i64, y as i64) - 10_000) / stamp.strength;
                // The grid is coarser than the texels, so the ground at the
                // line itself can be on each side.
                if rise > 0.15 {
                    on += 1;
                    assert!(inside(p), "{rise} is outside the outline");
                } else if rise == 0.0 {
                    off += 1;
                    // A step of the grid is about 2 texels.
                    let near = (-2..=2).any(|dy| {
                        (-2..=2).any(|dx| map.get(0, x as i64 + dx, y as i64 + dy) > 10_000)
                    });
                    assert!(near || !inside(p), "the outline has flat ground");
                }
            }
            assert!(on > 100 && off > 100, "{on} {off}");
        }
    }

    #[test]
    fn the_outline_of_each_mode_is_one_piece_with_no_holes() {
        for mode in [
            Mode::Raise,
            Mode::Lower,
            Mode::Flatten,
            Mode::Terrace,
            Mode::Paint,
            Mode::Uplift,
        ] {
            let mut brush = BrushSettings {
                mode,
                ..Default::default()
            };
            *brush.irregularity_mut().unwrap() = 1.0;
            for (hardness, seed) in [0.0, 0.3, 1.0]
                .into_iter()
                .flat_map(|h| (0..40).map(move |seed| (h, seed)))
            {
                brush.hardness = hardness;
                let center = lonlat_to_dir(20.0, -10.0);
                let stamp = tap(&brush, center, 0.05, 8192, (6371.0, 3), seed).unwrap();
                let count = rings(&stamp, 8192).len();
                assert_eq!(count, 1, "{mode:?}, hardness {hardness}, seed {seed}");
            }
        }
    }

    #[test]
    fn manual_time_of_the_outline() {
        let brush = BrushSettings {
            mode: Mode::Uplift,
            uplift_irregularity: 0.5,
            ..Default::default()
        };
        let stamp = tap(&brush, lonlat_to_dir(3.0, 4.0), 0.02, 8192, (6371.0, 0), 4).unwrap();
        let start = std::time::Instant::now();
        for _ in 0..100 {
            std::hint::black_box(rings(&stamp, 8192));
        }
        println!("{:?} for each outline", start.elapsed() / 100);
    }
}
