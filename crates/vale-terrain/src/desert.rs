//! The desert brush.
//!
//! The user paints the area of a sand sea. Sand fills the low ground of the
//! area toward the level of the ground around it, and megadunes (draa) rise
//! on that floor. A single dune is smaller than a texel, so the brush makes
//! only the large forms: ridges along the wind, crests across the wind, or
//! star dunes, with flat corridors and playas where the sand is thin.

use std::f64::consts::{FRAC_PI_2, TAU};

use crate::area::{AreaGrid, Plane};
use crate::cube::{Elevation, FACES};
use crate::heightmap::{Heightmap, Limits, TexelRect, hash};
use crate::hotspot::place_seed;
use crate::line::{smoothstep, unit};
use crate::math::V3;
use crate::trench::noise2;

/// The range of the height of the dunes, in meters, and its default.
pub const DESERT_HEIGHT_RANGE: (f64, f64) = (20.0, 500.0);
pub const DESERT_HEIGHT_M: f64 = 150.0;
/// The range of the distance between the dunes, in kilometers, and its
/// default.
pub const DESERT_SPACING_KM_RANGE: (f64, f64) = (1.0, 20.0);
pub const DESERT_SPACING_KM: f64 = 4.0;
/// The range of the direction that the wind blows to, in degrees clockwise
/// from north, and its default.
pub const DESERT_WIND_RANGE: (f64, f64) = (0.0, 360.0);
pub const DESERT_WIND_DEG: f64 = 225.0;
/// The range of the part of the low ground that the sand fills, and its
/// default.
pub const DESERT_BURY_RANGE: (f64, f64) = (0.0, 1.0);
pub const DESERT_BURY: f64 = 0.6;
/// The range of the feather, in kilometers, and its default.
pub const DESERT_FEATHER_KM_RANGE: (f64, f64) = (0.0, 500.0);
pub const DESERT_FEATHER_KM: f64 = 30.0;
/// The least distance between the dunes, in texels.
const LEAST_SPACING: f64 = 3.0;
/// The radius of the floor of the sand sea, in spacings, and its least
/// radius, in kilometers.
const FLOOR_SPACINGS: f64 = 4.0;
const FLOOR_KM: f64 = 60.0;
/// The distance in from the edge over which the dunes grow, in spacings.
const GROW_SPACINGS: f64 = 2.0;
/// The height above sea level over which the dunes grow, in meters.
const COAST_M: f64 = 30.0;
/// The room around the area on its grid, in texels.
const PAD: f64 = 4.0;
const MOST_NODES: usize = 3_000_000;

/// The form of the dunes.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum DunePattern {
    /// Long ridges along the wind, with Y-junctions.
    #[default]
    Linear,
    /// Sinuous crests across the wind, with a gentle side to the wind and a
    /// steep side away from it.
    Transverse,
    /// Peaks with arms, on a network.
    Star,
}

/// The settings of a desert area.
#[derive(Clone, Debug, PartialEq)]
pub struct DesertArea {
    /// The rings of the painted area, by the even-odd rule.
    pub rings: Vec<Vec<V3>>,
    /// A fixed place of the area, for example the first point of the paint.
    pub anchor: V3,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    /// The seed of the world.
    pub seed: u32,
    pub limits: Limits,
    pub pattern: DunePattern,
    /// The height of the highest dunes above the floor, in meters.
    pub height_m: f64,
    /// The distance between the dunes, in kilometers.
    pub spacing_km: f64,
    /// The direction that the wind blows to, in degrees clockwise from
    /// north.
    pub wind_deg: f64,
    /// The part of the low ground that the sand fills, from 0 to 1.
    pub bury: f64,
    /// The width of the blend inside the painted edge, in kilometers.
    pub feather_km: f64,
}

/// The sand sea of a painted area, ready to lay.
#[derive(Clone, Debug)]
pub struct Desert {
    area: DesertArea,
    grid: AreaGrid,
    /// The level of the floor of the sand sea at each node of the grid, in
    /// meters.
    floor: Vec<f64>,
    /// The distance between the dunes, in kilometers, at least
    /// `LEAST_SPACING` texels.
    spacing_km: f64,
    /// The width of the feather and the width of the growth of the dunes,
    /// in radians.
    feather: f64,
    grow: f64,
    /// The sine and the cosine of the direction of the wind.
    wind: (f64, f64),
    seed: u32,
    elevation: Elevation,
}

impl Desert {
    /// Builds the sand sea of an area. `map` holds the ground from before
    /// the stroke.
    pub fn new(area: DesertArea, map: &Heightmap) -> Desert {
        let area = DesertArea {
            world_km: area.world_km.max(1.0),
            height_m: (area.height_m).clamp(DESERT_HEIGHT_RANGE.0, DESERT_HEIGHT_RANGE.1),
            spacing_km: (area.spacing_km)
                .clamp(DESERT_SPACING_KM_RANGE.0, DESERT_SPACING_KM_RANGE.1),
            wind_deg: area.wind_deg.rem_euclid(DESERT_WIND_RANGE.1),
            bury: area.bury.clamp(DESERT_BURY_RANGE.0, DESERT_BURY_RANGE.1),
            feather_km: (area.feather_km)
                .clamp(DESERT_FEATHER_KM_RANGE.0, DESERT_FEATHER_KM_RANGE.1),
            ..area
        };
        let texel = FRAC_PI_2 / map.face_size() as f64;
        let spacing_km = area.spacing_km.max(LEAST_SPACING * texel * area.world_km);
        let pad = PAD * texel;
        let grid = AreaGrid::new(
            Plane::new(area.anchor),
            &area.rings,
            pad,
            |[x0, y0, x1, y1]| {
                let mut cell = texel;
                while ((x1 - x0 + 2.0 * pad) / cell).ceil() * ((y1 - y0 + 2.0 * pad) / cell).ceil()
                    > MOST_NODES as f64
                {
                    cell *= 2.0;
                }
                cell
            },
        );
        let elevation = map.elevation();
        let reach = (FLOOR_SPACINGS * spacing_km).max(FLOOR_KM) / area.world_km / grid.cell;
        let floor = floor_of(&grid, map, elevation, reach);
        let wind = area.wind_deg.to_radians();
        Desert {
            grid,
            floor,
            spacing_km,
            feather: area.feather_km / area.world_km,
            grow: GROW_SPACINGS * spacing_km / area.world_km,
            wind: wind.sin_cos(),
            seed: place_seed(area.seed, area.anchor),
            elevation,
            area,
        }
    }

    /// The settings, inside their limits.
    pub fn area(&self) -> &DesertArea {
        &self.area
    }

    /// The rectangle of each face that holds the texels of the area.
    pub fn rects(&self, map: &Heightmap) -> [Option<TexelRect>; FACES] {
        self.grid.rects(map)
    }

    fn level_of(&self, start: u16, p: V3) -> u16 {
        let limits = self.area.limits;
        if !limits.holds(f64::from(start)) {
            return start;
        }
        let d = self.grid.sample_at(&self.grid.signed, p);
        if d <= 0.0 {
            return start;
        }
        let old_m = self.elevation.meters(start);
        if old_m <= 0.0 {
            return start;
        }
        let w = if self.feather > 0.0 {
            smoothstep(0.0, self.feather, d)
        } else {
            1.0
        };
        let floor_m = self.grid.sample_at(&self.floor, p);
        let fill_m = self.area.bury * (floor_m - old_m).max(0.0);
        let (x, y) = self.grid.plane.to_plane(p);
        let km = self.area.world_km;
        // Hills that stand well above the floor stay bare.
        let height_m = self.area.height_m;
        let sand = smoothstep(0.0, self.grow, d)
            * smoothstep(0.0, COAST_M, old_m)
            * (1.0 - smoothstep(0.5 * height_m, 2.0 * height_m, old_m - floor_m));
        let dune_m = height_m * sand * self.dune(x * km, y * km);
        let new_m = old_m + w * (fill_m + dune_m);
        let ceiling = limits.ceiling.max(start);
        self.elevation.level(new_m).clamp(start, ceiling)
    }

    /// The height of the dunes at a place of the plane in kilometers, from
    /// 0 to 1.
    fn dune(&self, x: f64, y: f64) -> f64 {
        let (sin, cos) = self.wind;
        // Along the wind and across it, in spacings.
        let u = (x * sin + y * cos) / self.spacing_km;
        let v = (y * sin - x * cos) / self.spacing_km;
        let s = self.seed;
        let supply = smoothstep(0.2, 0.6, 0.5 + 0.5 * fbm(u / 7.0, v / 7.0, s ^ 0x51));
        if supply <= 0.0 {
            return 0.0;
        }
        let shape = match self.area.pattern {
            DunePattern::Linear => {
                let phase = v
                    + 1.1 * fbm(u / 9.0, v / 9.0, s ^ 0x11)
                    + dislocations(u, v, Along::U, 8.0, (2.5, 7.0), s ^ 0x12);
                let width = 0.55 + 0.3 * noise2(u / 4.0, v / 2.0, 0, s ^ 0x13);
                let height = 0.7 + 0.3 * noise2(u / 5.0, v / 1.5, 0, s ^ 0x14);
                height * ridge(phase, 0.5, width, 1.6)
            }
            DunePattern::Transverse => {
                let height = 0.65 + 0.35 * noise2(u / 2.0, v / 1.6, 0, s ^ 0x21);
                let phase = u
                    + 0.45 * noise2(u / 3.0, v / 3.5, 0, s ^ 0x22)
                    + 0.2 * noise2(u / 1.5, v / 1.7, 0, s ^ 0x23)
                    + 0.2 * height
                    + dislocations(v, u, Along::V, 7.0, (2.0, 5.0), s ^ 0x24);
                let width = 0.85 + 0.15 * noise2(u / 3.0, v / 3.0, 0, s ^ 0x25);
                height * ridge(phase, 0.7, width, 1.2)
            }
            DunePattern::Star => stars(u, v, s ^ 0x31),
        };
        supply * shape
    }
}

/// The level of the floor at each node of the grid: the ground of `map`
/// under the node, blurred over about `reach` cells.
fn floor_of(grid: &AreaGrid, map: &Heightmap, elevation: Elevation, reach: f64) -> Vec<f64> {
    let (nx, ny) = grid.size;
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let rows: Vec<usize> = (0..ny).collect();
    let chunk = ny.div_ceil(threads).max(1);
    let parts: Vec<Vec<f64>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (rows.chunks(chunk))
            .map(|js| {
                scope.spawn(move || {
                    let mut out = Vec::with_capacity(js.len() * nx);
                    for &j in js {
                        let y = grid.origin.1 + j as f64 * grid.cell;
                        for i in 0..nx {
                            let x = grid.origin.0 + i as f64 * grid.cell;
                            let (face, tx, ty) = map.texel_of(grid.plane.dir_at(x, y));
                            out.push(elevation.meters(map.get(face, tx as i64, ty as i64)));
                        }
                    }
                    out
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    let mut floor: Vec<f64> = parts.into_iter().flatten().collect();
    // Three box blurs come near a Gaussian blur.
    let radius = ((reach / 2.0).round() as usize).max(1);
    for _ in 0..3 {
        box_blur(&mut floor, nx, ny, radius);
    }
    floor
}

/// Blurs a grid with a box of `2 radius + 1` cells, along each row and then
/// along each column. A cell past an edge takes the value of the edge.
fn box_blur(v: &mut [f64], nx: usize, ny: usize, radius: usize) {
    let pass = |v: &mut [f64], n: usize, lines: usize, at: &dyn Fn(usize, usize) -> usize| {
        let mut line = vec![0.0; n];
        let k = (2 * radius + 1) as f64;
        for l in 0..lines {
            for (i, x) in line.iter_mut().enumerate() {
                *x = v[at(l, i)];
            }
            let get = |i: i64| line[i.clamp(0, n as i64 - 1) as usize];
            let r = radius as i64;
            let mut sum: f64 = (-r..=r).map(get).sum();
            for i in 0..n {
                v[at(l, i)] = sum / k;
                sum += get(i as i64 + r + 1) - get(i as i64 - r);
            }
        }
    };
    pass(v, nx, ny, &|l, i| l * nx + i);
    pass(v, ny, nx, &|l, i| i * nx + l);
}

/// Two octaves of value noise, from about -1 to 1.
fn fbm(x: f64, y: f64, seed: u32) -> f64 {
    (noise2(x, y, 0, seed) + 0.5 * noise2(2.0 * x + 5.3, 2.0 * y - 1.7, 1, seed)) / 1.5
}

/// A ridge of a pattern of stripes. The stripes are one unit of `phase`
/// apart, the crest is at the part `crest` of a unit, and a ridge covers
/// the part `width` of a unit. Its height is 0 on the flat between two
/// ridges and 1 at the crest, with a smooth foot. A larger `sharp` gives a
/// sharper crest.
fn ridge(phase: f64, crest: f64, width: f64, sharp: f64) -> f64 {
    let f = phase - phase.floor();
    let tri = if f < crest {
        f / crest
    } else {
        (1.0 - f) / (1.0 - crest)
    };
    let g = ((tri - (1.0 - width)) / width).clamp(0.0, 1.0);
    g.powf(sharp)
}

/// The direction of a segment of a dislocation.
#[derive(Clone, Copy)]
enum Along {
    U,
    V,
}

/// The change of the phase of a pattern of stripes at `(a, b)` from pairs
/// of dislocations, in units of the phase. Each pair joins two ends of a
/// segment along `a`, and the phase steps by one unit across the segment,
/// so the pattern gains or loses one stripe along it, with a Y-junction at
/// each end. The cells of the pairs are `cell` units wide, and a segment is
/// from `length.0` to `length.1` units long. A pair has no effect past 1.5
/// times its length from its middle.
fn dislocations(a: f64, b: f64, along: Along, cell: f64, length: (f64, f64), seed: u32) -> f64 {
    let (ci, cj) = ((a / cell).floor() as i32, (b / cell).floor() as i32);
    let mut phase = 0.0;
    for i in ci - 2..=ci + 2 {
        for j in cj - 2..=cj + 2 {
            let h = |k: u32| unit(hash(i as u32, j as u32, k, seed));
            if h(0) > 0.55 {
                continue;
            }
            let mid = (
                (f64::from(i) + 0.2 + 0.6 * h(1)) * cell,
                (f64::from(j) + 0.2 + 0.6 * h(2)) * cell,
            );
            let len = length.0 + (length.1 - length.0) * h(3);
            let (da, db) = (a - mid.0, b - mid.1);
            let r = da.hypot(db);
            if r >= 1.5 * len {
                continue;
            }
            let turn = 0.3 * (2.0 * h(4) - 1.0);
            let (ts, tc) = turn.sin_cos();
            let half = (0.5 * len * tc, 0.5 * len * ts);
            let p = (da + half.0, db + half.1);
            let q = (da - half.0, db - half.1);
            let angle = (p.0 * q.1 - p.1 * q.0).atan2(p.0 * q.0 + p.1 * q.1);
            let sign = if h(5) < 0.5 { 1.0 } else { -1.0 };
            let window = 1.0 - smoothstep(0.6 * len, 1.5 * len, r);
            phase += sign * window * angle / TAU;
        }
    }
    // The pairs are placed on `a` and `b` alike, so only the name of the
    // axis that the stripes cross changes the sign.
    match along {
        Along::U => phase,
        Along::V => -phase,
    }
}

/// Star dunes at `(u, v)` in spacings, from 0 to 1. At the scale of a
/// texel, a star megadune shows as its main arm: a short crest across the
/// wind, curved with its ends downwind, with a gentle side toward the wind
/// and a steep side away from it. Each cell of one spacing holds one dune,
/// with a shorter side arm at an angle to the main arm. The arms of
/// neighbors join into a network.
fn stars(u: f64, v: f64, seed: u32) -> f64 {
    let (ci, cj) = (u.floor() as i32, v.floor() as i32);
    let (mut top, mut sum): (f64, f64) = (0.0, 0.0);
    for i in ci - 2..=ci + 2 {
        for j in cj - 2..=cj + 2 {
            let h = |k: u32| unit(hash(i as u32, j as u32, k, seed));
            let size = 0.6 + 0.4 * h(1);
            let du = u - (f64::from(i) + 0.5 + 0.4 * (h(2) - 0.5));
            let dv = v - (f64::from(j) + 0.5 + 0.4 * (h(3) - 0.5));
            // The main arm runs along `v`, across the wind, turned by up
            // to 15 degrees.
            let turn = (h(4) - 0.5) * 30f64.to_radians();
            let length = 0.8 + 1.2 * h(5);
            let main = crest(du, dv, turn, length, 0.55, 0.2, 0.35);
            // The side arm leaves the middle at 50 to 90 degrees to the
            // main arm, on either side.
            let side = if h(6) < 0.5 { 1.0 } else { -1.0 };
            let angle = turn + side * (50.0 + 40.0 * h(7)).to_radians();
            let (sin, cos) = angle.sin_cos();
            let half = 0.15 + 0.2 * h(8);
            let arm = 0.4
                * crest(
                    du - half * sin,
                    dv - half * cos,
                    angle,
                    2.0 * half,
                    0.3,
                    0.3,
                    0.0,
                );
            let body = size * main.max(arm);
            top = top.max(body);
            sum += body;
        }
    }
    (top + 0.3 * (sum - top)).min(1.0)
}

/// The height of a short crest at `(du, dv)` from its middle, in spacings,
/// from 0 to 1. The crest runs along `v` turned by `turn`, and it is
/// `length` long. The side toward the wind, `-u`, is `stoss` wide, and the
/// side away from it is `lee` wide. The ends of the crest bend downwind by
/// `bend` at the ends, and the crest gets lower toward its ends.
fn crest(du: f64, dv: f64, turn: f64, length: f64, stoss: f64, lee: f64, bend: f64) -> f64 {
    let (sin, cos) = turn.sin_cos();
    let along = dv * cos + du * sin;
    let half = 0.5 * length;
    let t = (along / half).clamp(-1.0, 1.0);
    let across = du * cos - dv * sin - bend * t * t;
    let g = if across < 0.0 {
        1.0 + across / stoss
    } else {
        1.0 - across / lee
    };
    let ends = (1.0 - (along / (half + stoss)).powi(2)).max(0.0);
    g.clamp(0.0, 1.0).powf(1.3) * ends
}

impl Heightmap {
    /// Lays a sand sea on `ground`, or on the ground from before the
    /// stroke if `ground` is `None`. Returns the rectangle of each face
    /// that holds the texels that changed.
    pub fn desert(
        &mut self,
        desert: &Desert,
        ground: Option<&Heightmap>,
    ) -> [Option<TexelRect>; FACES] {
        let rects = [desert.rects(self)];
        self.lay_over(&rects, ground, |start, p| desert.level_of(start, p))
            .1
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const KM: f64 = 6371.0;
    const N: usize = 256;

    /// A blob of about 1,000 by 800 km at the middle of face 0.
    fn area(pattern: DunePattern, seed: u32, bury: f64) -> DesertArea {
        let ring: Vec<V3> = (0..24)
            .map(|k| {
                let a = TAU * k as f64 / 24.0;
                let r = 1.0 + 0.2 * (3.0 * a).sin();
                lonlat_to_dir(4.5 * r * a.cos(), 3.5 * r * a.sin())
            })
            .collect();
        DesertArea {
            anchor: ring[0],
            rings: vec![ring],
            world_km: KM,
            seed,
            limits: Limits::default(),
            pattern,
            height_m: DESERT_HEIGHT_M,
            spacing_km: 150.0,
            wind_deg: DESERT_WIND_DEG,
            bury,
            feather_km: 50.0,
        }
    }

    /// Ground from below sea level to about 1,900 m, with hills and pits.
    fn ground() -> Heightmap {
        let mut map = Heightmap::new(N, 0);
        let e = map.elevation();
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let p = map.texel_dir(face, x, y);
                    let m =
                        400.0 + 900.0 * (60.0 * p[1]).sin() * (50.0 * p[2]).cos() - 600.0 * p[0];
                    map.set(face, x, y, e.level(m));
                }
            }
        }
        map
    }

    fn lay(area: DesertArea) -> (Desert, Heightmap, Heightmap) {
        let before = ground();
        let mut map = before.snapshot();
        let d = Desert::new(area, &map);
        map.begin_stroke();
        map.desert(&d, None);
        map.end_stroke();
        (d, before, map)
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        let n = map.face_size() as i64;
        (0..FACES)
            .flat_map(|face| (0..n).flat_map(move |y| (0..n).map(move |x| (face, x, y))))
            .map(|(face, x, y)| map.get(face, x, y))
            .collect()
    }

    const PATTERNS: [DunePattern; 3] = [
        DunePattern::Linear,
        DunePattern::Transverse,
        DunePattern::Star,
    ];

    #[test]
    fn equal_areas_settings_and_seeds_give_equal_results() {
        for pattern in PATTERNS {
            let a = lay(area(pattern, 7, 0.5)).2;
            let b = lay(area(pattern, 7, 0.5)).2;
            assert!(levels(&a) == levels(&b), "{pattern:?}");
            let c = lay(area(pattern, 8, 0.5)).2;
            assert!(levels(&a) != levels(&c), "{pattern:?}");
        }
    }

    #[test]
    fn ground_outside_the_area_and_at_or_below_sea_level_does_not_change_and_nothing_goes_down() {
        for pattern in PATTERNS {
            let (d, before, after) = lay(area(pattern, 7, 0.5));
            let sea = before.elevation().level(0.0);
            let mut raised = 0;
            for face in 0..FACES {
                for y in 0..N {
                    for x in 0..N {
                        let (old, new) = (
                            before.get(face, x as i64, y as i64),
                            after.get(face, x as i64, y as i64),
                        );
                        assert!(new >= old);
                        if d.grid.signed_at(before.texel_dir(face, x, y)) <= 0.0 || old <= sea {
                            assert_eq!(old, new, "{pattern:?} {face} {x} {y}");
                        }
                        raised += usize::from(new > old);
                    }
                }
            }
            assert!(raised > 0, "{pattern:?}");
        }
    }

    #[test]
    fn more_bury_fills_the_low_ground_more_and_lowers_nothing() {
        // Pits of about 200 km, smaller than the floor of the sand sea.
        let n = 1024;
        let mut ground = Heightmap::new(n, 0);
        let e = ground.elevation();
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    let p = ground.texel_dir(face, x, y);
                    let m = 500.0 + 300.0 * (200.0 * p[1]).sin() * (200.0 * p[2]).sin();
                    ground.set(face, x, y, e.level(m));
                }
            }
        }
        let lay = |bury| {
            let mut map = ground.snapshot();
            let d = Desert::new(area(DunePattern::Linear, 7, bury), &map);
            map.begin_stroke();
            map.desert(&d, None);
            map.end_stroke();
            levels(&map)
        };
        let mut filled = 0;
        for (less, more) in lay(0.0).into_iter().zip(lay(1.0)) {
            assert!(more >= less);
            filled += usize::from(more > less);
        }
        assert!(filled > 0);
    }

    #[test]
    fn the_wind_turns_the_pattern_and_the_spacing_scales_it() {
        // On a small world the least spacing is below both spacings.
        let map = ground();
        let area = |pattern, spacing_km| DesertArea {
            world_km: 100.0,
            spacing_km,
            ..area(pattern, 7, 0.5)
        };
        for pattern in PATTERNS {
            let base = Desert::new(area(pattern, 5.0), &map);
            let turned = Desert::new(
                DesertArea {
                    wind_deg: DESERT_WIND_DEG + 90.0,
                    ..area(pattern, 5.0)
                },
                &map,
            );
            let wide = Desert::new(area(pattern, 10.0), &map);
            let (sin, cos) = (DESERT_WIND_DEG + 90.0).to_radians().sin_cos();
            for k in 0..200 {
                let (x, y) = (37.0 * k as f64 - 3000.0, 11.0 * k as f64 - 900.0);
                let h = base.dune(x, y);
                // The place at the same distances along and across the
                // turned wind.
                let u = x * base.wind.0 + y * base.wind.1;
                let v = y * base.wind.0 - x * base.wind.1;
                let (tx, ty) = (u * sin - v * cos, u * cos + v * sin);
                assert!((turned.dune(tx, ty) - h).abs() < 1e-9, "{pattern:?} {k}");
                assert!(
                    (wide.dune(2.0 * x, 2.0 * y) - h).abs() < 1e-9,
                    "{pattern:?} {k}"
                );
            }
        }
    }

    #[test]
    fn a_spacing_below_three_texels_is_raised_to_three_texels() {
        let map = ground();
        let d = Desert::new(
            DesertArea {
                spacing_km: DESERT_SPACING_KM_RANGE.0,
                ..area(DunePattern::Star, 7, 0.5)
            },
            &map,
        );
        let texel_km = FRAC_PI_2 / N as f64 * KM;
        assert!((d.spacing_km - LEAST_SPACING * texel_km).abs() < 1e-9);
    }

    #[test]
    fn texels_inside_an_area_across_a_face_edge_rise() {
        let n = 1024;
        let mut map = Heightmap::new(n, 0);
        let e = map.elevation();
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    map.set(face, x, y, e.level(500.0));
                }
            }
        }
        let ring: Vec<V3> = (0..48)
            .map(|k| {
                let a = TAU * k as f64 / 48.0;
                lonlat_to_dir(45.0 + 6.0 * a.cos(), 6.0 * a.sin())
            })
            .collect();
        let d = Desert::new(
            DesertArea {
                anchor: ring[0],
                rings: vec![ring],
                spacing_km: 30.0,
                feather_km: 0.0,
                ..area(DunePattern::Linear, 7, 0.5)
            },
            &map,
        );
        let before = map.snapshot();
        map.begin_stroke();
        map.desert(&d, None);
        map.end_stroke();
        let mut faces = [0; FACES];
        for (face, count) in faces.iter_mut().enumerate() {
            for y in 0..n {
                for x in 0..n {
                    let (x, y) = (x as i64, y as i64);
                    *count += usize::from(map.get(face, x, y) > before.get(face, x, y));
                }
            }
        }
        assert!(faces.iter().filter(|&&c| c > 0).count() >= 2, "{faces:?}");
    }
}
