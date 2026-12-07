//! The island brush.
//!
//! The user paints the rough shape of one island. The signed distance to
//! the painted edge gives the footprint of the island, and the relief, the
//! coast, and the pedestal of the island chain brush build the island on
//! it. While the user paints, the island is laid without erosion. At the
//! end, the rivers and the waves of the island chain shape it once
//! (`erode_island`).

use crate::area::{AreaGrid, bilinear, euclid, max_filter};
use crate::cube::{Elevation, FACES};
use crate::erode::{ErodeStep, Erosion};
use crate::flow::{Window, WindowHeights};
use crate::heightmap::{Heightmap, Limits, TexelRect, hash, noise3};
use crate::islands::{
    FOOTHILLS, HILL_LENGTH, HILL_M, ISLAND_LEVEL, ISLANDS_HEIGHT_RANGE, ISLANDS_RADIUS_KM,
    ISLANDS_RIDGE, LOWLAND_M, MASSIF_ANGLE, MASSIF_LENGTH, MASSIF_WIDTH, Massif, SALT_BLOCK,
    SALT_HILLS, SALT_MASSIF, SALT_SILL, SALT_WARP, SILL_SIZE, Shaping, WARP, WARP_SIZE, brushes_of,
    erode_and_shape, fractal_with, hardness, massifs_m, outline, pedestal_m, rough_part, sill_m,
    surface_m,
};
use crate::line::{smoothstep, unit};
use crate::margin::circle_window;
use crate::math::{V3, add, angle, normalize, scale};

/// The range of the setting of how closely the coast follows the paint,
/// and its default.
pub const ISLAND_FOLLOW_RANGE: (f64, f64) = (0.0, 1.0);
pub const ISLAND_FOLLOW: f64 = 0.4;
/// The strength of the bend, the bays, and the capes at a follow of 0, and
/// the power of its rise as the follow falls from 1.
const LOOSE: f64 = 5.0;
const LOOSE_POWER: f64 = 1.35;
/// The distance inside the coast of a filled lake, in `r`.
const LAKE_FILL: f64 = 0.05;
/// The most of the inward move of the coast, as a part of the local
/// half-width, so the middle of each part of the paint stays land.
const KEEP: f64 = 0.6;
/// The ground that the island changes past the painted edge, in `r`, the
/// size of the features of the island.
const REACH: f64 = 8.5;
/// The size of an island, as its largest distance inside the edge, in the
/// half-width of the pedestal of the island chain, from which the features
/// grow with the island.
const GROW_FROM: f64 = 1.5;
/// The largest move of the coast by the large bays and capes, as a part of
/// the local half-width and at most in `r`, and the size of their noise in
/// `r`.
const COAST: f64 = 0.4;
const COAST_MOST: f64 = 0.7;
const COAST_SIZE: f64 = 1.2;
/// The local half-widths, in `r`, at which the bays and capes start and
/// are full, so thin parts and small islands keep their shape.
const COAST_HALF: (f64, f64) = (0.25, 1.0);
/// The size of the noise of the inlets, and the distance inside the paint
/// where they end, in `r`.
const INLET_SIZE: f64 = 0.8;
const INLET_END: f64 = 0.8;
const SALT_COAST: u32 = 0x63_7374;
/// The largest bend of the painted shape, in `r`, and the size of its
/// noise. It breaks up the straight runs and the corners of the paint.
const BEND: f64 = 0.6;
const BEND_SIZE: f64 = 2.2;
const SALT_BEND: u32 = 0x62_6e64;
/// The least part of the bend and of its size on a small island.
const BEND_LEAST: f64 = 0.3;
const SALT_SPINE: u32 = 0x73_706e;
/// The spacing of the places of the massifs of the main range, in `r`, and
/// the largest slope of the distance to the edge on its line.
const SPINE_SPACING: f64 = 0.16;
const SPINE_SLOPE: f64 = 0.6;
/// The move of the main range toward a coast, as a part of the distance to
/// the edge: the largest seeded move of an island, the change along the
/// island, and the most. The size of the noise of the change and of the
/// gaps of the range, in `r`.
const SPINE_OFF: (f64, f64, f64) = (0.6, 0.45, 0.8);
const SPINE_SIZE: f64 = 0.9;
/// The width of the coastal plain inside the coast, in `r`, and at most
/// as a part of the local half-width.
const FRINGE: f64 = 0.15;
const FRINGE_THIN: f64 = 0.4;
/// The height of the highest peak before the erosion, per the Height
/// setting above the lowland. The erosion wears the peaks down.
const PEAK_AIM: f64 = 1.2;
/// The width inside the edge over which the footprint rises to its top, at
/// most the local half-width, and the width outside the edge over which it
/// falls to 0, in `r`.
const RISE_IN: f64 = 0.5;
const FALL_OUT: f64 = 0.45;
/// The depth of the deepest bay of the outline noise inside the moved
/// coast, in `r`.
const BAY: f64 = 0.3;
/// The size of the noise of the top of the footprint, in `r`.
const TOP_SIZE: f64 = 1.5;
/// The reach of the local half-width of the island, in `r`, and the
/// half-widths at which the outline noise starts and is full.
const HALF_REACH: f64 = 0.25;
const HALF_NOISE: (f64, f64) = (0.1, 0.4);
/// The width of the pedestal past the edge: a base, a part of the size of
/// the island, and the most, in `r`. The pedestal fades to the old ground
/// over `PEDESTAL_FADE` past its width.
const PEDESTAL: (f64, f64, f64) = (0.3, 0.6, 1.1);
const PEDESTAL_FADE: f64 = 0.3;
/// The spacing of the places of the massifs and of the hills, in `r`.
const MASSIF_SPACING: f64 = 0.4;
const HILL_SPACING: f64 = 0.22;
/// The spacing of the samples of the highest peak, in `r`.
const PEAK_SPACING: f64 = 0.03;
/// The spacing of the grid of the distance, in `r`.
const CELL: f64 = 1.0 / 48.0;
const MOST_NODES: usize = 3_000_000;

const _: () = assert!(PEDESTAL.2 + PEDESTAL_FADE + (COAST_MOST + BEND) * LOOSE + WARP < REACH);

/// The settings of an island stroke.
#[derive(Clone, Debug, PartialEq)]
pub struct IslandArea {
    /// The rings of the painted area, by the even-odd rule.
    pub rings: Vec<Vec<V3>>,
    /// A fixed place of the area, for example the first point of the
    /// paint. The grids of the island are fixed to it.
    pub anchor: V3,
    /// The height of the highest peak above sea level, in meters.
    pub height_m: f64,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    pub seed: u32,
    pub limits: Limits,
    /// How closely the coast follows the paint, from 0 to 1. At 1 the coast
    /// is near the paint with only a fine roughness. At 0 the paint is a
    /// rough guide, and large bends, bays, and capes move the coast far
    /// from it.
    pub follow: f64,
}

/// The island of a painted area, ready to lay.
#[derive(Clone, Debug)]
pub struct Island {
    area: IslandArea,
    grid: AreaGrid,
    /// The largest signed distance near each place of the grid: the local
    /// half-width of the island.
    half: Vec<f64>,
    /// The size of the features, in radians: the half-width of the
    /// pedestal of the island chain, larger on a large island.
    r: f64,
    /// `r` per the half-width of the pedestal of the island chain.
    grow: f64,
    /// The largest bend of the painted shape and the size of its noise, in
    /// radians.
    bend: f64,
    bend_size: f64,
    /// The strength of the bays and the capes, from the follow setting.
    loose: f64,
    /// The rise of the distance to the coast at each place of the grid
    /// that fills a lake cut off from the sea.
    fill: Vec<f64>,
    /// The signed distance to the painted edge as `grid` holds it, but
    /// exact, for the slopes of the pedestal.
    far: Vec<f64>,
    seed: u32,
    /// The massifs and hills, by `u`, the east place on the plane.
    massifs: Vec<Massif>,
    massif_reach: f64,
    /// The width of the pedestal past the edge, and the reach of the
    /// changes past the edge, in radians.
    pedestal: f64,
    reach: f64,
    /// The middle of the area and the largest angle from it to a changed
    /// place.
    middle: V3,
    extent: f64,
    elevation: Elevation,
}

impl Island {
    /// Builds the island of an area. `map` holds the ground from before
    /// the stroke.
    pub fn new(area: IslandArea, map: &Heightmap) -> Island {
        let area = IslandArea {
            height_m: area
                .height_m
                .clamp(ISLANDS_HEIGHT_RANGE.0, ISLANDS_HEIGHT_RANGE.1),
            world_km: area.world_km.max(1.0),
            follow: area
                .follow
                .clamp(ISLAND_FOLLOW_RANGE.0, ISLAND_FOLLOW_RANGE.1),
            ..area
        };
        let loose = LOOSE * (1.0 - area.follow).powf(LOOSE_POWER);
        let r0 = ISLANDS_RADIUS_KM * ISLANDS_RIDGE / area.world_km;
        let seed = crate::hotspot::place_seed(area.seed, area.anchor);
        let plane = crate::area::Plane::new(area.anchor);
        let texel = std::f64::consts::FRAC_PI_2 / map.face_size() as f64;
        let build = |r: f64| {
            let pad = REACH * r;
            AreaGrid::new(plane, &area.rings, pad, |[x0, y0, x1, y1]| {
                let mut cell = (CELL * r).max(texel);
                while ((x1 - x0 + 2.0 * pad) / cell).ceil() * ((y1 - y0 + 2.0 * pad) / cell).ceil()
                    > MOST_NODES as f64
                {
                    cell *= 2.0;
                }
                cell
            })
        };
        let largest = |grid: &AreaGrid| grid.signed.iter().copied().fold(0.0, f64::max);
        // The features of a large island are larger, so it has massifs and
        // a shelf at its own scale.
        let mut grid = build(r0);
        let grow = (largest(&grid) / (GROW_FROM * r0)).max(1.0);
        let r = r0 * grow;
        if grow > 1.0 {
            grid = build(r);
        }
        let (nx, ny) = grid.size;
        let reach_cells = (HALF_REACH * r / grid.cell).round() as usize;
        let half = max_filter(&grid.signed, nx, ny, reach_cells);
        let size = largest(&grid);
        let inside: Vec<bool> = grid.signed.iter().map(|&d| d > 0.0).collect();
        let far: Vec<f64> = (euclid(&inside, nx, ny).into_iter().zip(&inside))
            .map(|(d, &i)| if i { d } else { -d } * grid.cell)
            .collect();
        let pedestal = (PEDESTAL.0 * r + PEDESTAL.1 * size).min(PEDESTAL.2 * r);
        let reach = pedestal + PEDESTAL_FADE * r;
        let all: Vec<V3> = area.rings.iter().flatten().copied().collect();
        let middle = normalize(all.iter().fold([0.0; 3], |a, &p| add(a, p)));
        let extent = all.iter().map(|&p| angle(p, middle)).fold(0.0, f64::max)
            + reach
            + ((COAST_MOST + BEND) * loose + WARP) * r;
        // The bend of a small island is smaller and has smaller waves, so
        // it bends the shape as much.
        let small = (size / (GROW_FROM * r)).clamp(BEND_LEAST, 1.0);
        // A strong bend has longer waves, so it does not fold the shape.
        let bend = BEND * r * small * loose;
        let bend_size = BEND_SIZE * r * small * (0.75 * loose).max(1.0);
        let mut island = Island {
            area,
            grid,
            half,
            r,
            grow,
            bend,
            bend_size,
            loose,
            fill: vec![0.0; nx * ny],
            far,
            seed,
            massifs: Vec::new(),
            massif_reach: 0.0,
            pedestal,
            reach,
            middle,
            extent,
            elevation: map.elevation(),
        };
        island.fill = island.lake_fill();
        island.place_massifs();
        island
    }

    /// The settings, inside their limits.
    pub fn area(&self) -> &IslandArea {
        &self.area
    }

    fn signed_xy(&self, x: f64, y: f64) -> f64 {
        let g = &self.grid;
        bilinear(&g.signed, g.origin, g.cell, g.size, x, y)
    }

    fn half_xy(&self, x: f64, y: f64) -> f64 {
        let g = &self.grid;
        bilinear(&self.half, g.origin, g.cell, g.size, x, y)
    }

    /// The top of the footprint at unit direction `p`.
    fn top(&self, p: V3) -> f64 {
        let n = noise3(scale(p, 1.0 / (TOP_SIZE * self.r)), self.seed ^ SALT_BLOCK)[0];
        ISLAND_LEVEL.0 + (ISLAND_LEVEL.1 - ISLAND_LEVEL.0) * (0.5 + 0.5 * n).clamp(0.0, 1.0)
    }

    /// Places the massifs and the hills on a jittered grid fixed to the
    /// anchor. Massifs cover most of the land, with lowland between them.
    /// They are higher far from the coast, and the long axis of each runs
    /// along the spine of the island.
    fn place_massifs(&mut self) {
        let r = self.r;
        let g = &self.grid;
        let (x0, y0) = g.origin;
        let (x1, y1) = (x0 + g.size.0 as f64 * g.cell, y0 + g.size.1 as f64 * g.cell);
        let mut massifs: Vec<Massif> = Vec::new();
        let h = 0.15 * r;
        // The main range: long high massifs along the middle line of the
        // island, moved toward one coast or the other by a seeded part of
        // the distance to the edge. On some islands the range breaks into a
        // few massifs, and on some no range stands out.
        let pick = |k: u32| unit(hash(self.seed, k, 0, SALT_SPINE));
        let side = (2.0 * pick(1) - 1.0) * SPINE_OFF.0;
        let (gaps, high) = match pick(2) {
            u if u < 0.4 => (-1.0, 1.0),
            u if u < 0.75 => (0.0, 1.0),
            _ => (0.25, 0.6),
        };
        let step = SPINE_SPACING * r;
        for j in (y0 / step).floor() as i64..=(y1 / step).ceil() as i64 {
            for i in (x0 / step).floor() as i64..=(x1 / step).ceil() as i64 {
                let d = |k: u32| unit(hash(i as u32, j as u32, self.seed ^ k, SALT_SPINE));
                let x = (i as f64 + d(0)) * step;
                let y = (j as f64 + d(1)) * step;
                let thin = self.half_xy(x, y);
                // On the middle line of the island, the distance to the
                // edge rises from both sides, so its slope is small. A
                // place off the line moves up the slope to it, so a thin
                // part also has a range.
                let h = h.min(0.5 * thin).max(1e-9);
                let slope_at = |x: f64, y: f64| {
                    let gx = self.signed_xy(x + h, y) - self.signed_xy(x - h, y);
                    let gy = self.signed_xy(x, y + h) - self.signed_xy(x, y - h);
                    (gx, gy, gx.hypot(gy) / (2.0 * h))
                };
                let (mut x, mut y) = (x, y);
                let (mut gx, mut gy, mut slope) = slope_at(x, y);
                if slope > SPINE_SLOPE {
                    let up = (thin - self.signed_xy(x, y)).max(0.0) / (2.0 * h * slope);
                    (x, y) = (x + gx * up, y + gy * up);
                    (gx, gy, slope) = slope_at(x, y);
                }
                let dist = self.signed_xy(x, y);
                if slope > SPINE_SLOPE || dist <= (2.0 * FRINGE * r).min(FRINGE_THIN * thin) {
                    continue;
                }
                let q = scale(g.plane.dir_at(x, y), 1.0 / (SPINE_SIZE * r));
                if noise3(q, self.seed ^ SALT_SPINE ^ 3)[0] < gaps {
                    continue;
                }
                let half = self.half_xy(x, y).max(1e-9);
                let rise = smoothstep(0.3, 1.0, dist / half);
                let a = gy.atan2(gx) + std::f64::consts::FRAC_PI_2 + (2.0 * d(3) - 1.0) * 0.4;
                // The move toward a coast changes slowly along the island.
                // A thin part keeps its range near its middle.
                let off = (side + SPINE_OFF.1 * noise3(q, self.seed ^ SALT_SPINE ^ 4)[0])
                    .clamp(-SPINE_OFF.2, SPINE_OFF.2)
                    * smoothstep(0.1 * r, 0.4 * r, thin);
                let (x, y) = (x - off * dist * a.sin(), y + off * dist * a.cos());
                let dist = self.signed_xy(x, y);
                if dist <= (FRINGE * r).min(FRINGE_THIN * self.half_xy(x, y)) {
                    continue;
                }
                let length = ((0.45 + 0.4 * d(4)) * r).min(3.0 * dist);
                let width = (0.18 * dist).clamp(0.08 * r, 0.16 * r) * (0.8 + 0.4 * d(5));
                let width = width.min(0.7 * dist);
                massifs.push(Massif {
                    u: x,
                    across: y,
                    cos: a.cos(),
                    sin: a.sin(),
                    length,
                    width,
                    // A thin part of the island has a lower range.
                    height_m: high
                        * (0.75 + 0.25 * d(6))
                        * (0.6 + 0.4 * rise)
                        * (0.7 + 0.3 * smoothstep(0.15 * r, 0.7 * r, dist)),
                    seed: hash(i as u32, j as u32, self.seed, SALT_SPINE ^ 7),
                });
            }
        }
        let step = MASSIF_SPACING * r;
        for j in (y0 / step).floor() as i64..=(y1 / step).ceil() as i64 {
            for i in (x0 / step).floor() as i64..=(x1 / step).ceil() as i64 {
                let d = |k: u32| unit(hash(i as u32, j as u32, self.seed ^ k, SALT_MASSIF));
                let x = (i as f64 + d(0)) * step;
                let y = (j as f64 + d(1)) * step;
                let dist = self.signed_xy(x, y);
                if dist <= (0.5 * FRINGE * r).min(0.5 * FRINGE_THIN * self.half_xy(x, y)) {
                    continue;
                }
                let half = self.half_xy(x, y).max(dist).max(1e-9);
                let inland = smoothstep(0.0, 1.0, dist / half);
                if d(2) >= 0.55 + 0.4 * inland {
                    continue;
                }
                // The spine runs across the slope of the distance.
                let h = h.min(0.5 * half);
                let gx = self.signed_xy(x + h, y) - self.signed_xy(x - h, y);
                let gy = self.signed_xy(x, y + h) - self.signed_xy(x, y - h);
                let spine = gy.atan2(gx) + std::f64::consts::FRAC_PI_2;
                let turn = (2.0 * d(3) - 1.0) * MASSIF_ANGLE;
                let a = spine + turn * (1.0 - 0.6 * inland);
                let length =
                    (MASSIF_LENGTH.0 + (MASSIF_LENGTH.1 - MASSIF_LENGTH.0) * d(4).powi(2)) * r;
                let length = length.min(3.0 * dist).max(0.5 * MASSIF_LENGTH.0 * r);
                let width = length * (MASSIF_WIDTH.0 + (MASSIF_WIDTH.1 - MASSIF_WIDTH.0) * d(5));
                let width = width.min(dist.max(0.03 * r));
                let top = self.top(g.plane.dir_at(x, y));
                let raw = (0.4 + 0.3 * d(6)) * (0.6 + 0.4 * inland);
                massifs.push(Massif {
                    u: x,
                    across: y,
                    cos: a.cos(),
                    sin: a.sin(),
                    length,
                    width,
                    height_m: raw * (top - 1.0).max(0.05).sqrt() / ISLAND_LEVEL.1.sqrt(),
                    seed: hash(i as u32, j as u32, self.seed, SALT_MASSIF ^ 7),
                });
            }
        }
        // The massifs start with the height of the setting, and the hills
        // stay low.
        let most = massifs
            .iter()
            .map(|m| m.height_m)
            .fold(0.0, f64::max)
            .max(1e-9);
        for m in &mut massifs {
            m.height_m *= (self.area.height_m - LOWLAND_M) / most;
        }
        // Hill country over the land, so the land between the massifs is
        // not flat.
        let step = HILL_SPACING * r;
        for j in (y0 / step).floor() as i64..=(y1 / step).ceil() as i64 {
            for i in (x0 / step).floor() as i64..=(x1 / step).ceil() as i64 {
                let d = |k: u32| unit(hash(i as u32, j as u32, self.seed ^ k, SALT_HILLS));
                let x = (i as f64 + d(0)) * step;
                let y = (j as f64 + d(1)) * step;
                if self.signed_xy(x, y) <= 0.0 {
                    continue;
                }
                let length = (HILL_LENGTH.0 + (HILL_LENGTH.1 - HILL_LENGTH.0) * d(2)) * r;
                let a = (2.0 * d(3) - 1.0) * 1.4;
                massifs.push(Massif {
                    u: x,
                    across: y,
                    cos: a.cos(),
                    sin: a.sin(),
                    length,
                    width: length * (0.4 + 0.5 * d(4)),
                    height_m: HILL_M.0 + (HILL_M.1 - HILL_M.0) * d(5).powi(2),
                    seed: hash(i as u32, j as u32, self.seed, SALT_HILLS ^ 9),
                });
            }
        }
        massifs.sort_by(|a, b| a.u.total_cmp(&b.u));
        self.massif_reach = massifs.iter().map(|m| m.length).fold(0.0, f64::max) * FOOTHILLS * 1.1;
        self.massifs = massifs;
        // The crests rise above the height of a massif, so the heights
        // scale to make the highest peak the height of the setting.
        let peak = self.highest_mountain();
        if peak > 0.0 {
            let k = PEAK_AIM * (self.area.height_m - LOWLAND_M) / peak;
            for m in &mut self.massifs {
                m.height_m *= k;
            }
        }
    }

    /// The height of the mountains at a place of the plane, in meters
    /// above the lowland.
    fn mountains_xy(&self, x: f64, y: f64) -> f64 {
        let (r, height) = (self.r, self.area.height_m);
        massifs_m(&self.massifs, self.massif_reach, x, y, r, height)
    }

    /// The highest mountain on the land: the highest of samples on a grid,
    /// then of finer samples around it.
    fn highest_mountain(&self) -> f64 {
        let g = &self.grid;
        let (x0, y0) = g.origin;
        let (x1, y1) = (x0 + g.size.0 as f64 * g.cell, y0 + g.size.1 as f64 * g.cell);
        let step = PEAK_SPACING * self.r;
        let mut best = (0.0, x0, y0);
        let (nx, ny) = (((x1 - x0) / step) as usize, ((y1 - y0) / step) as usize);
        for j in 0..=ny {
            for i in 0..=nx {
                let (x, y) = (x0 + i as f64 * step, y0 + j as f64 * step);
                if self.signed_xy(x, y) < 0.0 {
                    continue;
                }
                let m = self.mountains_xy(x, y);
                if m > best.0 {
                    best = (m, x, y);
                }
            }
        }
        let (_, bx, by) = best;
        for j in -5..=5 {
            for i in -5..=5 {
                let (x, y) = (bx + 0.2 * step * i as f64, by + 0.2 * step * j as f64);
                best.0 = f64::max(best.0, self.mountains_xy(x, y));
            }
        }
        best.0
    }

    /// The height in meters from sea level at unit direction `p`, with
    /// `old_m` the ground from before the stroke.
    fn height_m(&self, p: V3, old_m: f64) -> f64 {
        let r = self.r;
        let seed = self.seed;
        let Some((x, y, d, _, far, half, k)) = self.shape(p) else {
            return old_m;
        };
        // The footprint: 1 at the painted edge, rising inland to its top
        // and falling to 0 out to sea.
        let f = if d > 0.0 {
            1.0 + (self.top(p) - 1.0) * smoothstep(0.0, (RISE_IN * r).min(half.max(1e-9)), d).sqrt()
        } else {
            // Away from the coast, the exact distance gives smooth slopes.
            let out = d + (far.min(0.0) - d) * smoothstep(0.0, 0.15 * r, -d);
            (1.0 + out / (FALL_OUT * r)).max(0.0)
        };
        let rough = rough_part(p, r, seed);
        let f = f + k * (outline(f, p, r, seed, rough) - f);
        // The bays reach only a little way into the paint.
        let f = f.max((1.0 + (d - BAY * r) / (0.2 * r)).min(1.1));
        // The pedestal under the island.
        let along = noise3(scale(p, 1.0 / (SILL_SIZE * r)), seed ^ SALT_SILL)[0];
        let sill = sill_m(along, p, r, seed);
        // The exact distance gives the pedestal smooth slopes.
        let out = (-far / self.pedestal).clamp(0.0, 1.0);
        let edge = 1.0 - smoothstep(self.pedestal, self.reach, -far);
        let part = (1.0 - out).powf(2.2) * edge;
        let pedestal = pedestal_m(old_m, sill, part, p, r, seed);

        let mut mountains = self.mountains_xy(x, y);
        // A thin part has a narrower coastal plain, so it has relief too.
        let fringe = (FRINGE * r).min(FRINGE_THIN * half).max(1e-9);
        mountains *= smoothstep(0.85, 1.08, f) * smoothstep(0.0, fringe, d);
        let top = surface_m(f, mountains, pedestal, p, r, seed);
        old_m + (top - old_m).max(0.0) * edge
    }

    /// The shape of the island at unit direction `p`: the place in the
    /// plane of the paint, the distance to the moved coast and to the
    /// painted edge, the local half-width, and the strength of the outline
    /// noise. `None` is past the reach.
    fn shape(&self, p: V3) -> Option<(f64, f64, f64, f64, f64, f64, f64)> {
        let (r, seed) = (self.r, self.seed);
        let (x0, y0) = self.grid.plane.to_plane(p);
        let (x, y) = (x0, y0);
        // A large bend of the plane breaks up the straight runs and the
        // corners of the paint. The bend is smooth, so no part breaks off.
        let b = |k: u32| {
            let q = scale(p, 1.0 / (self.bend_size));
            noise3(q, seed ^ SALT_BEND ^ k)[0]
                + 0.4 * noise3(scale(q, 2.3), seed ^ SALT_BEND ^ (k + 2))[0]
        };
        let (x, y) = (x + self.bend * b(0), y + self.bend * b(1));
        // The outline noise and the warp are weaker where the island is
        // thin, so thin parts and small islands stay whole.
        let half = self.half_xy(x, y);
        let k = smoothstep(HALF_NOISE.0 * r, HALF_NOISE.1 * r, half);
        let w = noise3(scale(p, 1.0 / (WARP_SIZE * r)), seed ^ SALT_WARP);
        let warp = WARP * r * (0.4 + 0.6 * k);
        let d = self.signed_xy(x + warp * w[0], y + warp * w[1]);
        let g = &self.grid;
        let far = bilinear(
            &self.far,
            g.origin,
            g.cell,
            g.size,
            x + warp * w[0],
            y + warp * w[1],
        );
        if far < -self.reach - COAST_MOST * self.loose * r {
            return None;
        }
        // Large bays, capes, and peninsulas move the coast from the paint.
        let n = (3.5 * fractal_with(p, COAST_SIZE * r, seed ^ SALT_COAST, 4, 0)).clamp(-1.0, 1.0);
        // Bays along the lines where a second noise is zero, on some
        // stretches of the coast.
        let line = noise3(scale(p, 1.0 / (INLET_SIZE * r)), seed ^ SALT_COAST ^ 1)[0];
        let inlet =
            (1.0 - 2.5 * line.abs()).max(0.0) * (1.0 - smoothstep(0.3 * r, INLET_END * r, d));
        let patch = noise3(scale(p, 1.0 / (2.0 * r)), seed ^ SALT_COAST ^ 2)[0];
        // The inlets keep their depth, so a loose coast has no more lakes
        // cut off from the sea.
        let inlet = inlet * smoothstep(-0.1, 0.25, patch) * self.loose.min(1.0);
        let whole = smoothstep(COAST_HALF.0 * r, COAST_HALF.1 * r, half);
        let shift = (COAST * half).min(COAST_MOST * r) * whole * (n * self.loose - inlet);
        let painted = d;
        let d = d + shift.max(-KEEP * half);
        // Lakes that the moves cut off from the sea are filled.
        let d = d + bilinear(&self.fill, g.origin, g.cell, g.size, x0, y0);
        let far = far + d - painted;
        if far < -self.reach {
            return None;
        }
        Some((x, y, d, painted, far, half, k))
    }

    /// The rise of the distance to the coast that fills each lake that the
    /// moves of the coast cut off from the sea. A hole in the paint stays.
    fn lake_fill(&self) -> Vec<f64> {
        let g = &self.grid;
        let (nx, ny) = g.size;
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let rows: Vec<usize> = (0..ny).collect();
        let chunk = ny.div_ceil(threads).max(1);
        // The distance to the moved coast and to the painted edge at each
        // place of the grid.
        let places: Vec<(f64, f64)> = std::thread::scope(|scope| {
            let handles: Vec<_> = (rows.chunks(chunk))
                .map(|js| {
                    scope.spawn(move || {
                        let mut out = Vec::with_capacity(js.len() * nx);
                        for &j in js {
                            for i in 0..nx {
                                let x = g.origin.0 + i as f64 * g.cell;
                                let y = g.origin.1 + j as f64 * g.cell;
                                let shape = self.shape(g.plane.dir_at(x, y));
                                out.push(shape.map_or((-1.0, -1.0), |s| (s.2, s.3)));
                            }
                        }
                        out
                    })
                })
                .collect();
            (handles.into_iter())
                .flat_map(|h| h.join().unwrap())
                .collect()
        });
        // The sea that a flood from the edge of the grid reaches.
        let mut open = vec![false; nx * ny];
        let mut todo: Vec<usize> = (0..nx * ny)
            .filter(|&k| {
                let (i, j) = (k % nx, k / nx);
                (i == 0 || j == 0 || i == nx - 1 || j == ny - 1) && places[k].0 < 0.0
            })
            .collect();
        for &k in &todo {
            open[k] = true;
        }
        while let Some(k) = todo.pop() {
            let (i, j) = (k % nx, k / nx);
            let next = [
                (i > 0).then(|| k - 1),
                (i + 1 < nx).then(|| k + 1),
                (j > 0).then(|| k - nx),
                (j + 1 < ny).then(|| k + nx),
            ];
            for q in next.into_iter().flatten() {
                if !open[q] && places[q].0 < 0.0 {
                    open[q] = true;
                    todo.push(q);
                }
            }
        }
        (0..nx * ny)
            .map(|k| {
                let (d, painted) = places[k];
                if d < 0.0 && !open[k] && painted > 0.0 {
                    LAKE_FILL * self.r - d
                } else {
                    0.0
                }
            })
            .collect()
    }

    /// The level of a texel at unit direction `p` with level `start` from
    /// before the stroke. The island only raises the ground.
    fn level_of(&self, start: u16, p: V3) -> u16 {
        let old_m = self.elevation.meters(start);
        let level = self.elevation.level(self.height_m(p, old_m));
        let limits = self.area.limits;
        if level > start && limits.holds(f64::from(start)) {
            level.min(limits.ceiling).max(start)
        } else {
            start
        }
    }

    /// Whether the island can change the ground at unit direction `p`.
    fn covers(&self, p: V3) -> bool {
        self.grid.sample_at(&self.far, p)
            > -self.reach - ((COAST_MOST + BEND) * self.loose + WARP) * self.r
    }

    /// The rectangle of each face that holds the texels that the island
    /// can change.
    pub fn rects(&self, map: &Heightmap) -> [Option<TexelRect>; FACES] {
        let face_size = map.face_size();
        let g = &self.grid;
        let (x0, y0) = g.origin;
        let (x1, y1) = (x0 + g.size.0 as f64 * g.cell, y0 + g.size.1 as f64 * g.cell);
        let texel = std::f64::consts::FRAC_PI_2 / face_size as f64;
        let steps = (((x1 - x0).max(y1 - y0) / (64.0 * texel)).ceil() as usize).clamp(12, 256);
        let mut rects: [Option<TexelRect>; FACES] = [None; FACES];
        for i in 0..=steps {
            for j in 0..=steps {
                let a = x0 + (x1 - x0) * i as f64 / steps as f64;
                let b = y0 + (y1 - y0) * j as f64 / steps as f64;
                let (face, x, y) = map.texel_of(g.plane.dir_at(a, b));
                let t = TexelRect {
                    x0: x.saturating_sub(2),
                    y0: y.saturating_sub(2),
                    x1: (x + 3).min(face_size),
                    y1: (y + 3).min(face_size),
                };
                rects[face] = Some(match rects[face] {
                    Some(old) => TexelRect::union(old, t),
                    None => t,
                });
            }
        }
        rects
    }

    fn circles(&self) -> Vec<(V3, f64)> {
        vec![(self.middle, self.extent)]
    }
}

impl Heightmap {
    /// Lays an island on `ground`, or on the ground from before the stroke
    /// if `ground` is `None`. `ground` holds the ground from before the
    /// first stroke of the area, so paint that is gone puts that ground
    /// back. Returns the rectangle of each face that holds the texels that
    /// changed.
    pub fn island(
        &mut self,
        island: &Island,
        ground: Option<&Heightmap>,
    ) -> [Option<TexelRect>; FACES] {
        let rects = [island.rects(self)];
        self.lay_over(&rects, ground, |start, p| island.level_of(start, p))
            .1
    }
}

/// The window of the erosion of an island.
pub fn island_window(island: &Island, face_size: usize) -> Window {
    circle_window(&island.circles(), face_size)
}

/// Erodes a laid island and shapes its coasts, as `erode_island_chain`.
/// `erosion` holds the cells of the ground with the island laid on it, in
/// the window of `island_window`, and `before` holds the cells of the same
/// window from before the stroke. `amount` from 0 to 1 sets the rate of the
/// rivers. Only the cells that the island raised change. Returns the drops.
pub fn erode_island(
    erosion: &mut Erosion,
    before: &WindowHeights,
    island: &Island,
    amount: f64,
) -> ErodeStep {
    let brushes = brushes_of(&island.circles());
    let r = island.r;
    let shaping = Shaping {
        elevation: island.elevation,
        limits: island.area.limits,
        r,
        world_km: island.area.world_km,
        size: island.grow,
    };
    erode_and_shape(erosion, before, &brushes, shaping, amount, |dir| {
        island
            .covers(dir)
            .then(|| (true, hardness(dir, r, island.seed)))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const KM: f64 = 6371.0;
    const N: usize = 512;
    const FLOOR_M: f64 = -4000.0;

    /// A blob of about 1,400 by 1,000 km at the middle of face 0.
    fn area(seed: u32) -> IslandArea {
        let ring: Vec<V3> = (0..24)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 24.0;
                let r = 1.0 + 0.2 * (3.0 * a).sin();
                lonlat_to_dir(6.5 * r * a.cos(), 4.5 * r * a.sin())
            })
            .collect();
        IslandArea {
            anchor: ring[0],
            rings: vec![ring],
            height_m: 2500.0,
            world_km: KM,
            seed,
            limits: Limits::default(),
            follow: ISLAND_FOLLOW,
        }
    }

    fn floor() -> Heightmap {
        Heightmap::new(N, Elevation::default().level(FLOOR_M))
    }

    /// Lays an island on `map`, with its erosion if `erode` is true.
    fn lay_on(area: IslandArea, mut map: Heightmap, erode: bool) -> (Island, Heightmap) {
        let island = Island::new(area, &map);
        let start = map.snapshot();
        map.begin_stroke();
        map.island(&island, None);
        if erode {
            let window = island_window(&island, N);
            let mut erosion = Erosion::window_alone(&WindowHeights::new(&map, window));
            erosion.set_limits(Limits::default());
            let before = WindowHeights::new(&start, window);
            let step = erode_island(&mut erosion, &before, &island, 0.5);
            map.erode(&step);
        }
        map.end_stroke();
        (island, map)
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        let n = map.face_size() as i64;
        (0..FACES)
            .flat_map(|face| (0..n).flat_map(move |y| (0..n).map(move |x| (face, x, y))))
            .map(|(face, x, y)| map.get(face, x, y))
            .collect()
    }

    #[test]
    fn equal_strokes_give_equal_results() {
        let a = levels(&lay_on(area(3), floor(), true).1);
        let b = levels(&lay_on(area(3), floor(), true).1);
        assert!(a == b);
        let c = levels(&lay_on(area(4), floor(), true).1);
        assert!(a != c);
    }

    #[test]
    fn ground_past_the_reach_does_not_change() {
        let (island, map) = lay_on(area(5), floor(), true);
        let floor = Elevation::default().level(FLOOR_M);
        let reach = REACH * island.r;
        let n = map.face_size();
        let mut far = 0;
        for face in 0..FACES {
            for y in (0..n).step_by(3) {
                for x in (0..n).step_by(3) {
                    let p = map.texel_dir(face, x, y);
                    if island.grid.signed_at(p) < -reach || angle(p, island.middle) > 0.5 {
                        assert_eq!(map.get(face, x as i64, y as i64), floor, "{face} {x} {y}");
                        far += 1;
                    }
                }
            }
        }
        assert!(far > 0);
    }

    #[test]
    fn the_paint_is_land_and_the_sea_is_sea_before_erosion() {
        let area = IslandArea {
            follow: 1.0,
            ..area(6)
        };
        let (island, map) = lay_on(area, floor(), false);
        let sea = Elevation::default().level(0.0);
        let r = island.r;
        let n = map.face_size();
        let (mut inside, mut outside) = (0, 0);
        for y in 0..n {
            for x in 0..n {
                let p = map.texel_dir(0, x, y);
                let d = island.grid.signed_at(p);
                let level = map.get(0, x as i64, y as i64);
                // With a follow of 1, only the fine roughness moves the
                // coast.
                if d > (BAY + WARP) * r {
                    assert!(level > sea, "{x} {y}");
                    inside += 1;
                } else if d < -(FALL_OUT + WARP) * r {
                    assert!(level <= sea, "{x} {y}");
                    outside += 1;
                }
            }
        }
        assert!(inside > 0 && outside > 0);
    }

    #[test]
    fn land_from_before_the_stroke_does_not_change() {
        let elevation = Elevation::default();
        let mut start = floor();
        let n = start.face_size();
        // Islands of an earlier stroke inside, at the edge, and outside the
        // paint.
        let old = [(0.0, 0.0), (6.0, 0.0), (0.0, -5.5)].map(|(lon, lat)| lonlat_to_dir(lon, lat));
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    let p = start.texel_dir(face, x, y);
                    if old.iter().any(|&c| angle(p, c) < 0.012) {
                        start.set(face, x, y, elevation.level(400.0));
                    }
                }
            }
        }
        let old_levels = levels(&start);
        let laid = levels(&lay_on(area(7), start.snapshot(), false).1);
        let eroded = levels(&lay_on(area(7), start, true).1);
        let sea = elevation.level(0.0);
        let mut kept = 0;
        for i in 0..old_levels.len() {
            if laid[i] == old_levels[i] && old_levels[i] > sea {
                assert_eq!(eroded[i], old_levels[i], "{i}");
                kept += 1;
            }
        }
        assert!(kept > 0);
    }

    #[test]
    fn the_settings_go_inside_their_limits() {
        let map = floor();
        let high = Island::new(
            IslandArea {
                height_m: 1e6,
                ..area(0)
            },
            &map,
        );
        assert_eq!(high.area().height_m, ISLANDS_HEIGHT_RANGE.1);
        let low = Island::new(
            IslandArea {
                height_m: 1.0,
                ..area(0)
            },
            &map,
        );
        assert_eq!(low.area().height_m, ISLANDS_HEIGHT_RANGE.0);
        for (follow, kept) in [(-1.0, ISLAND_FOLLOW_RANGE.0), (2.0, ISLAND_FOLLOW_RANGE.1)] {
            let island = Island::new(IslandArea { follow, ..area(0) }, &map);
            assert_eq!(island.area().follow, kept);
        }
    }

    #[test]
    fn equal_follow_gives_equal_results() {
        for follow in [0.0, 1.0] {
            let area = |seed| IslandArea {
                follow,
                ..area(seed)
            };
            let a = levels(&lay_on(area(8), floor(), false).1);
            let b = levels(&lay_on(area(8), floor(), false).1);
            assert!(a == b);
        }
    }
}
