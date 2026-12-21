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
use crate::heightmap::{Heightmap, Limits, TexelRect, hash, noise3, noise3x};
use crate::islands::{
    FOOTHILLS, HILL_LENGTH, HILL_M, HILLS, ISLAND_LEVEL, ISLANDS_HEIGHT_RANGE, ISLANDS_RADIUS_KM,
    ISLANDS_RIDGE, LOWLAND_M, MASSIF_ANGLE, MASSIF_LENGTH, MASSIF_OFF, MASSIF_WIDTH, MASSIFS,
    Massif, OUTLINE_FROM, SALT_BLOCK, SALT_HILLS, SALT_MASSIF, SALT_SILL, SALT_WARP, SILL_SIZE,
    Shaping, WARP, WARP_SIZE, brushes_of, erode_and_shape, fractal_with, hardness, massifs_m,
    outline, pedestal_m, refine, rough_part, sill_m, surface_m,
};
use crate::line::{smoothstep, unit};
use crate::margin::{circle_window, island_cell_window};
use crate::math::{V3, add, angle, normalize, scale};
use crate::par;

/// The range of the setting of how closely the coast follows the paint,
/// and its default.
pub const ISLAND_FOLLOW_RANGE: (f64, f64) = (0.0, 1.0);
pub const ISLAND_FOLLOW: f64 = 0.4;
/// The strength of the bend, the bays, and the capes at a follow of 0, and
/// the power of its rise as the follow falls from 1.
const LOOSE: f64 = 5.0;
const LOOSE_POWER: f64 = 1.35;
/// The footprint of a filled lake over the coast, and the distance outside
/// the paint, in `r`, from which the sea is open.
const LAKE_LEVEL: f64 = 0.1;
const LAKE_OPEN: f64 = 0.1;
/// The most of the inward move of the coast, as a part of the local
/// half-width, so the middle of each part of the paint stays land.
const KEEP: f64 = 0.6;
/// The ground that the island changes past the painted edge, in `r`, the
/// size of the features of the island.
const REACH: f64 = 8.5;
/// The size of an island, as its largest distance inside the edge, in `r`,
/// from which the bend of the painted shape is full.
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
/// The spacing of the places of the massifs, in `r`, and of the hills, at
/// half of it.
const SPACING: f64 = 0.06;
/// The width inside the edge over which the footprint rises to its top, at
/// most the local half-width, and the width outside the edge over which it
/// falls to 0, in `r`.
const RISE_IN: f64 = 0.5;
const FALL_OUT: f64 = 0.45;
/// The width of the band inside the paint where the bays and the capes
/// move the coast, in `r`. Inland of it, the ground is land.
const COAST_BAND: f64 = 0.35;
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
/// The spacing of the grid of the distance, in `r`.
const CELL: f64 = 1.0 / 48.0;
const MOST_NODES: usize = 3_000_000;

const _: () = assert!(PEDESTAL.2 + PEDESTAL_FADE + (COAST_MOST + BEND) * LOOSE + WARP < REACH);
const _: () = assert!(LAKE_OPEN < PEDESTAL.0);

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
    /// pedestal of the island chain.
    r: f64,
    /// The largest bend of the painted shape and the size of its noise, in
    /// radians.
    bend: f64,
    bend_size: f64,
    /// The strength of the bays and the capes, from the follow setting.
    loose: f64,
    /// 1 at each place of the grid near a lake that the coast noise cuts
    /// off from the sea, and 0 elsewhere.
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
    /// The distance outside the painted edge past which no place is part of
    /// the island, with the bend and the warp of the plane.
    past: f64,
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
        Island::new_until(area, map, &|| false).expect("the island does not stop")
    }

    /// Builds the island, as `new` does, and stops when `stop` returns
    /// true. `stop` is called between the steps of the work. An island that
    /// stops is `None`.
    pub fn new_until(
        area: IslandArea,
        map: &Heightmap,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<Island> {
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
        let r = ISLANDS_RADIUS_KM * ISLANDS_RIDGE / area.world_km;
        let seed = crate::hotspot::place_seed(area.seed, area.anchor);
        let plane = crate::area::Plane::new(area.anchor);
        let texel = std::f64::consts::FRAC_PI_2 / map.face_size() as f64;
        let pad = REACH * r;
        let grid = AreaGrid::new(plane, &area.rings, pad, |[x0, y0, x1, y1]| {
            let mut cell = (CELL * r).max(texel);
            while ((x1 - x0 + 2.0 * pad) / cell).ceil() * ((y1 - y0 + 2.0 * pad) / cell).ceil()
                > MOST_NODES as f64
            {
                cell *= 2.0;
            }
            cell
        });
        if stop() {
            return None;
        }
        let (nx, ny) = grid.size;
        let reach_cells = (HALF_REACH * r / grid.cell).round() as usize;
        let half = max_filter(&grid.signed, nx, ny, reach_cells);
        let size = grid.signed.iter().copied().fold(0.0, f64::max);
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
        // The bend has a part of 1 and a part of 0.4 along each axis, and the
        // warp has a part of 1. Two cells are more than the blend of the
        // distances changes them.
        let past = reach
            + COAST_MOST * loose * r
            + std::f64::consts::SQRT_2 * (1.4 * bend + WARP * r)
            + 2.0 * grid.cell;
        let mut island = Island {
            area,
            grid,
            half,
            r,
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
            past,
            middle,
            extent,
            elevation: map.elevation(),
        };
        if stop() {
            return None;
        }
        island.fill = island.lake_fill();
        if stop() {
            return None;
        }
        island.place_massifs();
        Some(island)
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

    /// The exact distance to the painted edge at a place of the plane.
    fn far_xy(&self, x: f64, y: f64) -> f64 {
        let g = &self.grid;
        bilinear(&self.far, g.origin, g.cell, g.size, x, y)
    }

    /// The top of the footprint at unit direction `p`.
    fn top(&self, p: V3) -> f64 {
        let n = noise3x(scale(p, 1.0 / (TOP_SIZE * self.r)), self.seed ^ SALT_BLOCK);
        ISLAND_LEVEL.0 + (ISLAND_LEVEL.1 - ISLAND_LEVEL.0) * (0.5 + 0.5 * n).clamp(0.0, 1.0)
    }

    /// Places the massifs and the hills as the island chain places them on
    /// a block. Each piece of the paint is a block with the length of its
    /// area per its mean width. The places are on jittered grids fixed to
    /// the anchor, and each piece takes the places of the highest rank. The
    /// line of the block runs across the slope of the distance to the edge.
    fn place_massifs(&mut self) {
        let r = self.r;
        let g = &self.grid;
        let (nx, ny) = g.size;
        let (x0, y0) = g.origin;
        let (x1, y1) = (x0 + nx as f64 * g.cell, y0 + ny as f64 * g.cell);
        // The pieces of the paint, and the length of each.
        let (piece, pieces) = pieces(&g.signed, nx, ny);
        let mut area = vec![0.0; pieces];
        let mut width = vec![0.0; pieces];
        for k in 0..nx * ny {
            if let Some(&n) = piece.get(k).filter(|&&n| n != u32::MAX) {
                area[n as usize] += 1.0;
                width[n as usize] += 2.0 * self.half[k];
            }
        }
        let length: Vec<f64> = (0..pieces)
            .map(|n| g.cell * g.cell * area[n] / (width[n] / area[n].max(1.0)).max(g.cell))
            .collect();
        let piece_at = |x: f64, y: f64| {
            let i = ((x - x0) / g.cell).round().clamp(0.0, (nx - 1) as f64) as usize;
            let j = ((y - y0) / g.cell).round().clamp(0.0, (ny - 1) as f64) as usize;
            piece[j * nx + i]
        };
        let line_at = |x: f64, y: f64, half: f64| {
            let h = (0.15 * r).min(0.5 * half).max(1e-9);
            let gx = self.signed_xy(x + h, y) - self.signed_xy(x - h, y);
            let gy = self.signed_xy(x, y + h) - self.signed_xy(x, y - h);
            gy.atan2(gx) + std::f64::consts::FRAC_PI_2
        };
        // The places of a jittered grid that `keep` keeps, each with its
        // piece, by rank.
        let places = |step: f64, salt: u32, keep: &dyn Fn(f64, f64) -> bool| {
            let (i0, i1) = ((x0 / step).floor() as i64, (x1 / step).ceil() as i64);
            let (j0, j1) = ((y0 / step).floor() as i64, (y1 / step).ceil() as i64);
            let mut out: Vec<Place> = Vec::new();
            for j in j0..=j1 {
                for i in i0..=i1 {
                    let d = |k: u32| unit(hash(i as u32, j as u32, self.seed ^ k, salt));
                    let (x, y) = ((i as f64 + d(0)) * step, (j as f64 + d(1)) * step);
                    let n = piece_at(x, y);
                    if n != u32::MAX && keep(x, y) {
                        out.push((d(9), (i, j), x, y, n));
                    }
                }
            }
            out.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            out
        };
        let mut massifs: Vec<Massif> = Vec::new();
        // A massif is at most `MASSIF_OFF` of the half-width off the middle
        // of the island.
        let inner = |x: f64, y: f64| {
            let dist = self.signed_xy(x, y);
            dist > (1.0 - MASSIF_OFF) * self.half_xy(x, y).max(dist)
        };
        let mut left: Vec<u32> = (0..pieces)
            .map(|n| {
                let d = unit(hash(n as u32, pieces as u32, self.seed, SALT_MASSIF));
                1 + (MASSIFS * length[n] / r * d).floor() as u32
            })
            .collect();
        for (_, (i, j), x, y, n) in places(SPACING * r, SALT_MASSIF, &inner) {
            if left[n as usize] == 0 {
                continue;
            }
            left[n as usize] -= 1;
            let d = |k: u32| unit(hash(i as u32, j as u32, self.seed ^ k, SALT_MASSIF));
            let dist = self.signed_xy(x, y);
            let half = self.half_xy(x, y).max(dist).max(1e-9);
            let long = (MASSIF_LENGTH.0 + (MASSIF_LENGTH.1 - MASSIF_LENGTH.0) * d(2).powi(2)) * r;
            let long = long
                .min(0.45 * length[n as usize])
                .max(0.5 * half.min(MASSIF_LENGTH.0 * r));
            let a = line_at(x, y, half) + (2.0 * d(3) - 1.0) * MASSIF_ANGLE;
            let level = self.top(g.plane.dir_at(x, y));
            massifs.push(Massif {
                u: x,
                across: y,
                cos: a.cos(),
                sin: a.sin(),
                length: long,
                width: long * (MASSIF_WIDTH.0 + (MASSIF_WIDTH.1 - MASSIF_WIDTH.0) * d(5)),
                height_m: (0.3 + 0.7 * d(4)) * (level - 1.0).max(0.05).sqrt(),
                seed: hash(i as u32, j as u32, self.seed, SALT_MASSIF ^ 7),
            });
        }
        // The highest massif has the height of the setting.
        let most = massifs
            .iter()
            .map(|m| m.height_m)
            .fold(0.0, f64::max)
            .max(1e-9);
        for m in &mut massifs {
            m.height_m *= (self.area.height_m - LOWLAND_M) / most;
        }
        // Hill country: many small low groups of hills over each piece, so
        // the land between the massifs is not flat.
        let mut left: Vec<u32> = (0..pieces)
            .map(|n| (HILLS * length[n] / r).round() as u32)
            .collect();
        let land = |x: f64, y: f64| self.signed_xy(x, y) > 0.0;
        for (_, (i, j), x, y, n) in places(0.5 * SPACING * r, SALT_HILLS, &land) {
            if left[n as usize] == 0 {
                continue;
            }
            left[n as usize] -= 1;
            let d = |k: u32| unit(hash(i as u32, j as u32, self.seed ^ k, SALT_HILLS));
            let long = (HILL_LENGTH.0 + (HILL_LENGTH.1 - HILL_LENGTH.0) * d(2)) * r;
            let half = self.half_xy(x, y).max(1e-9);
            let a = line_at(x, y, half) + (2.0 * d(3) - 1.0) * 1.4;
            massifs.push(Massif {
                u: x,
                across: y,
                cos: a.cos(),
                sin: a.sin(),
                length: long,
                width: long * (0.4 + 0.5 * d(6)),
                height_m: HILL_M.0 + (HILL_M.1 - HILL_M.0) * d(4).powi(2),
                seed: hash(i as u32, j as u32, self.seed, SALT_HILLS ^ 9),
            });
        }
        massifs.sort_by(|a, b| a.u.total_cmp(&b.u));
        self.massif_reach = massifs.iter().map(|m| m.length).fold(0.0, f64::max) * FOOTHILLS * 1.1;
        self.massifs = massifs;
    }

    /// The height of the mountains at a place of the plane, in meters
    /// above the lowland.
    fn mountains_xy(&self, x: f64, y: f64) -> f64 {
        let (r, height) = (self.r, self.area.height_m);
        massifs_m(&self.massifs, self.massif_reach, x, y, r, height)
    }

    /// The footprint of the island at unit direction `p`, as a block of the
    /// island chain has it: 1 at the coast, rising inland to its top and
    /// falling to 0 out to sea, with the outline noise of the chain. Also
    /// the place in the plane, the distance to the painted edge, and the
    /// exact distance. `None` is past the reach.
    fn footprint(&self, p: V3) -> Option<(f64, f64, f64, f64, f64)> {
        let (r, seed) = (self.r, self.seed);
        let (x, y, d, painted, far, half, k) = self.shape(p)?;
        let f = if d > 0.0 {
            1.0 + (self.top(p) - 1.0) * smoothstep(0.0, (RISE_IN * r).min(half.max(1e-9)), d).sqrt()
        } else {
            // Away from the coast, the exact distance gives smooth slopes.
            let out = d + (far.min(0.0) - d) * smoothstep(0.0, 0.15 * r, -d);
            (1.0 + out / (FALL_OUT * r)).max(0.0)
        };
        // The outline of the reach has no noise.
        let f = if f > OUTLINE_FROM && k > 0.0 {
            f + k * (outline(f, p, r, seed, rough_part(p, r, seed)) - f)
        } else {
            f
        };
        // The bays and the capes move the coast only in a band inside the
        // paint, and inland of it the ground is land.
        let f = f.max((1.0 + (painted - COAST_BAND * r) / (0.2 * r)).min(1.1));
        Some((x, y, f, painted, far))
    }

    /// The height in meters from sea level at unit direction `p`, with
    /// `old_m` the ground from before the stroke.
    fn height_m(&self, p: V3, old_m: f64) -> f64 {
        let (r, seed) = (self.r, self.seed);
        let Some((x, y, f, _, far)) = self.footprint(p) else {
            return old_m;
        };
        // A lake that the coast noise cuts off from the sea is land.
        let g = &self.grid;
        let (px, py) = g.plane.to_plane(p);
        let lake = bilinear(&self.fill, g.origin, g.cell, g.size, px, py);
        let f = if lake > 0.0 {
            f.max(1.0 + LAKE_LEVEL * lake)
        } else {
            f
        };
        // The exact distance gives the pedestal smooth slopes.
        let out = (-far / self.pedestal).clamp(0.0, 1.0);
        let edge = 1.0 - smoothstep(self.pedestal, self.reach, -far);
        let part = (1.0 - out).powf(2.2) * edge;
        if edge <= 0.0 || (part <= 0.0 && f <= 0.0) {
            return old_m;
        }
        // The pedestal under the island.
        let pedestal = || {
            let along = noise3x(scale(p, 1.0 / (SILL_SIZE * r)), seed ^ SALT_SILL);
            let sill = sill_m(along, p, r, seed);
            pedestal_m(old_m, sill, part, p, r, seed)
        };
        // A massif can reach the coast, and there the coast is steep.
        let coast = smoothstep(0.85, 1.08, f);
        let mountains = if coast > 0.0 {
            self.mountains_xy(x, y) * coast
        } else {
            0.0
        };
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
        if self.far_xy(x0, y0) < -self.past {
            return None;
        }
        let (x, y) = (x0, y0);
        // A large bend of the plane breaks up the straight runs and the
        // corners of the paint. The bend is smooth, so no part breaks off.
        let b = |k: u32| {
            let q = scale(p, 1.0 / (self.bend_size));
            noise3x(q, seed ^ SALT_BEND ^ k)
                + 0.4 * noise3x(scale(q, 2.3), seed ^ SALT_BEND ^ (k + 2))
        };
        let (x, y) = (x + self.bend * b(0), y + self.bend * b(1));
        let warped = std::f64::consts::SQRT_2 * WARP * r;
        let coast = COAST_MOST * self.loose * r;
        if self.far_xy(x, y) < -self.reach - coast - warped - 2.0 * self.grid.cell {
            return None;
        }
        // The outline noise and the warp are weaker where the island is
        // thin, so thin parts and small islands stay whole.
        let half = self.half_xy(x, y);
        let k = smoothstep(HALF_NOISE.0 * r, HALF_NOISE.1 * r, half);
        let w = noise3(scale(p, 1.0 / (WARP_SIZE * r)), seed ^ SALT_WARP);
        let warp = WARP * r * (0.4 + 0.6 * k);
        let d = self.signed_xy(x + warp * w[0], y + warp * w[1]);
        let far = self.far_xy(x + warp * w[0], y + warp * w[1]);
        if far < -self.reach - coast {
            return None;
        }
        // Large bays, capes, and peninsulas move the coast from the paint.
        let n = (3.5 * fractal_with(p, COAST_SIZE * r, seed ^ SALT_COAST, 4, 0)).clamp(-1.0, 1.0);
        // Bays along the lines where a second noise is zero, on some
        // stretches of the coast.
        let line = noise3x(scale(p, 1.0 / (INLET_SIZE * r)), seed ^ SALT_COAST ^ 1);
        let inlet =
            (1.0 - 2.5 * line.abs()).max(0.0) * (1.0 - smoothstep(0.3 * r, INLET_END * r, d));
        let patch = noise3x(scale(p, 1.0 / (2.0 * r)), seed ^ SALT_COAST ^ 2);
        // The inlets keep their depth, so a loose coast has no more lakes
        // cut off from the sea.
        let inlet = inlet * smoothstep(-0.1, 0.25, patch) * self.loose.min(1.0);
        let whole = smoothstep(COAST_HALF.0 * r, COAST_HALF.1 * r, half);
        let shift = (COAST * half).min(COAST_MOST * r) * whole * (n * self.loose - inlet);
        let painted = d;
        let d = d + shift.max(-KEEP * half);
        let far = far + d - painted;
        if far < -self.reach {
            return None;
        }
        Some((x, y, d, painted, far, half, k))
    }

    /// The places of the grid near each lake that the coast noise cuts off
    /// from the sea. The sea outside the paint and in a hole in the paint
    /// is open.
    fn lake_fill(&self) -> Vec<f64> {
        let g = &self.grid;
        let (nx, ny) = g.size;
        // The footprint and the distance to the painted edge at each place
        // of the grid.
        let places: Vec<(f64, f64)> = par::cells(nx * ny, |k| {
            let x = g.origin.0 + (k % nx) as f64 * g.cell;
            let y = g.origin.1 + (k / nx) as f64 * g.cell;
            let foot = self.footprint(g.plane.dir_at(x, y));
            foot.map_or((0.0, -1.0), |s| (s.2, s.3))
        });
        // The sea that a flood from the edge of the grid and from the sea
        // outside the paint reaches.
        let sea = |k: usize| places[k].0 < 1.0;
        let mut open = vec![false; nx * ny];
        let mut todo: Vec<usize> = (0..nx * ny)
            .filter(|&k| {
                let (i, j) = (k % nx, k / nx);
                let border = i == 0 || j == 0 || i == nx - 1 || j == ny - 1;
                sea(k) && (border || places[k].1 < -LAKE_OPEN * self.r)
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
                if !open[q] && sea(q) {
                    open[q] = true;
                    todo.push(q);
                }
            }
        }
        // Each lake grows by one place, so the land covers it between the
        // places of the grid.
        let lake = |i: usize, j: usize| sea(j * nx + i) && !open[j * nx + i];
        (0..nx * ny)
            .map(|k| {
                let (i, j) = (k % nx, k / nx);
                let near = (j.saturating_sub(1)..=(j + 1).min(ny - 1))
                    .any(|j| (i.saturating_sub(1)..=(i + 1).min(nx - 1)).any(|i| lake(i, j)));
                if near { 1.0 } else { 0.0 }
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
        self.grid.rects(map)
    }

    fn circles(&self) -> Vec<(V3, f64)> {
        vec![(self.middle, self.extent)]
    }
}

/// A place of a jittered grid: its rank, its cell, its place, and its piece.
type Place = (f64, (i64, i64), f64, f64, u32);

/// The pieces of the land of a grid of signed distances: the piece of each
/// place, or `u32::MAX` for the sea, and the count of the pieces.
fn pieces(signed: &[f64], nx: usize, ny: usize) -> (Vec<u32>, usize) {
    let mut piece = vec![u32::MAX; nx * ny];
    let mut count = 0;
    for start in 0..nx * ny {
        if signed[start] <= 0.0 || piece[start] != u32::MAX {
            continue;
        }
        piece[start] = count as u32;
        let mut todo = vec![start];
        while let Some(k) = todo.pop() {
            let (i, j) = (k % nx, k / nx);
            let next = [
                (i > 0).then(|| k - 1),
                (i + 1 < nx).then(|| k + 1),
                (j > 0).then(|| k - nx),
                (j + 1 < ny).then(|| k + nx),
            ];
            for q in next.into_iter().flatten() {
                if signed[q] > 0.0 && piece[q] == u32::MAX {
                    piece[q] = count as u32;
                    todo.push(q);
                }
            }
        }
        count += 1;
    }
    (piece, count)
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
        self.island_until(island, ground, &|| false)
            .expect("the island does not stop")
    }

    /// Lays an island, as `island` does, and stops when `stop` returns
    /// true. An island that stops gives `None`, and it can leave a part of
    /// its texels laid.
    pub fn island_until(
        &mut self,
        island: &Island,
        ground: Option<&Heightmap>,
        stop: &(dyn Fn() -> bool + Sync),
    ) -> Option<[Option<TexelRect>; FACES]> {
        let rects = [island.rects(self)];
        let level_of = |start, p| island.level_of(start, p);
        self.lay_over_until(&rects, ground, level_of, stop)
            .map(|(_, touched)| touched)
    }
}

/// The window of the erosion of an island.
pub fn island_window(island: &Island, face_size: usize) -> Window {
    island_cell_window(&island.circles(), face_size, island.r)
}

/// The window of the fine pass of an island, or `None` where the cells of
/// `island_window` are as small as the cells of the fine pass.
pub fn island_fine_window(island: &Island, face_size: usize) -> Option<Window> {
    let fine = circle_window(&island.circles(), face_size);
    (fine != island_window(island, face_size)).then_some(fine)
}

/// Erodes a laid island and shapes its coasts.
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
    erode_and_shape(erosion, before, &brushes, shaping(island), amount, |dir| {
        place(island, dir)
    })
}

/// Adds the fine valleys to an eroded island, in the window of `island_fine_window`.
pub fn refine_island(
    erosion: &mut Erosion,
    before: &WindowHeights,
    laid: &WindowHeights,
    island: &Island,
    amount: f64,
) -> ErodeStep {
    let brushes = brushes_of(&island.circles());
    refine(
        erosion,
        before,
        laid,
        &brushes,
        shaping(island),
        amount,
        |dir| place(island, dir),
    )
}

fn shaping(island: &Island) -> Shaping {
    Shaping {
        elevation: island.elevation,
        limits: island.area.limits,
        r: island.r,
        world_km: island.area.world_km,
        size: 1.0,
    }
}

fn place(island: &Island, dir: V3) -> Option<(bool, f64)> {
    (island.covers(dir)).then(|| (true, hardness(dir, island.r, island.seed)))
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
            let window = island_window(&island, map.face_size());
            let mut erosion = Erosion::window_alone(&WindowHeights::new(&map, window));
            erosion.set_limits(Limits::default());
            let before = WindowHeights::new(&start, window);
            let step = erode_island(&mut erosion, &before, &island, 0.5);
            let laid = map.snapshot();
            map.erode(&step);
            if let Some(window) = island_fine_window(&island, map.face_size()) {
                let mut erosion = Erosion::window_alone(&WindowHeights::new(&map, window));
                erosion.set_limits(Limits::default());
                let before = WindowHeights::new(&start, window);
                let laid = WindowHeights::new(&laid, window);
                map.erode(&refine_island(&mut erosion, &before, &laid, &island, 0.5));
            }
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

    /// A blob of about 2,000 by 1,300 km across the edge of faces 0 and 2.
    fn edge_area() -> IslandArea {
        let ring: Vec<V3> = (0..24)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 24.0;
                let r = 1.0 + 0.2 * (3.0 * a).sin();
                lonlat_to_dir(45.0 + 9.0 * r * a.cos(), 6.0 * r * a.sin())
            })
            .collect();
        IslandArea {
            anchor: ring[0],
            rings: vec![ring],
            ..area(3)
        }
    }

    #[test]
    fn equal_islands_over_the_cap_of_cells_give_equal_results() {
        // On a small world, the ridge has more than `RIDGE_CELLS` texels.
        let n = 1024;
        let small = |seed: u32| IslandArea {
            world_km: 600.0,
            ..area(seed)
        };
        let floor = || Heightmap::new(n, Elevation::default().level(FLOOR_M));
        let (island, a) = lay_on(small(3), floor(), true);
        assert!(island_window(&island, n).cell > 1);
        let (_, b) = lay_on(small(3), floor(), true);
        assert!(levels(&a) == levels(&b));
        let (_, c) = lay_on(small(4), floor(), true);
        assert!(levels(&a) != levels(&c));
    }

    #[test]
    fn an_island_across_a_face_edge_is_one_piece_with_no_step() {
        let sea = Elevation::default().level(0.0);
        for erode in [false, true] {
            let (island, map) = lay_on(edge_area(), floor(), erode);
            // The land deep inside the paint is one piece on a grid of
            // longitudes and latitudes.
            let (nx, ny) = (260, 180);
            let dir =
                |i: usize, j: usize| lonlat_to_dir(32.0 + 0.1 * i as f64, -9.0 + 0.1 * j as f64);
            let land: Vec<bool> = (0..nx * ny)
                .map(|k| map.sample(dir(k % nx, k / nx)) > sea)
                .collect();
            let deep = |k: usize| {
                island.grid.signed_at(dir(k % nx, k / nx))
                    > (COAST_BAND + WARP) * island.r + island.bend
            };
            let (piece, _) = pieces(
                &land
                    .iter()
                    .map(|&l| if l { 1.0 } else { 0.0 })
                    .collect::<Vec<_>>(),
                nx,
                ny,
            );
            let deep_pieces: std::collections::BTreeSet<u32> = (0..nx * ny)
                .filter(|&k| deep(k))
                .map(|k| piece[k])
                .collect();
            assert_eq!(deep_pieces.len(), 1, "erode {erode}: {deep_pieces:?}");
            assert!(!deep_pieces.contains(&u32::MAX), "erode {erode}");
            // The mean change of level from each column of texels to the
            // next is about the same near the edge and across it.
            let n = N as i64;
            let steps: Vec<f64> = (n - 16..n + 16)
                .map(|x| {
                    (0..n)
                        .map(|y| {
                            (f64::from(map.get(0, x + 1, y)) - f64::from(map.get(0, x, y))).abs()
                        })
                        .sum::<f64>()
                        / n as f64
                })
                .collect();
            let mut sorted = steps.clone();
            sorted.sort_by(f64::total_cmp);
            let median = sorted[sorted.len() / 2];
            let most = sorted[sorted.len() - 1];
            assert!(median > 0.0, "erode {erode}");
            assert!(
                most < 3.0 * median,
                "erode {erode}: {most} {median} {steps:?}"
            );
        }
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
                if d > (COAST_BAND + WARP) * r {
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
