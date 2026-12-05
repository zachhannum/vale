//! The island chain brush.
//!
//! The line of a stroke is the axis of a drowned mountain chain. After the
//! pen goes up, `IslandLine::finish` places the blocks of the chain along the
//! line: long ridges of very different lengths, in a row and side by side,
//! with gaps between them. A texel near the line gets a block of land with
//! mountain relief, on a shallow pedestal under the sea.
//!
//! The chain then goes through the steps that make real islands. Rivers cut
//! valleys into the blocks down to a sea level of an ice age, below the sea
//! of now (`erode_island_chain`). The sea of now drowns the low part, so the
//! valleys become bays and the spurs become headlands and islets. Waves cut
//! a shallow shelf around each island and cliffs into the exposed headlands,
//! and sediment fills a part of each bay. Each step only lowers the ground
//! from the blocks, so the steps are the drops of one erode step.

use std::f64::consts::FRAC_PI_2;
use std::sync::Arc;

use crate::cube::{Elevation, FACES};
use crate::erode::{ErodeBrush, ErodeStep, Erosion};
use crate::flow::Window;
use crate::heightmap::{Heightmap, Limits, hash, noise3};
use crate::line::{
    LinePlace, LinePlan, LinePoint, REACH, StrokeLine, bump, noise1, smoothstep, unit,
};
use crate::margin::circle_window;
use crate::math::{V3, scale};

/// The brush radius of the app on a world of the size of the Earth, in
/// kilometers. The pedestal of the chain is this wide on each side of the
/// line.
pub const ISLANDS_RADIUS_KM: f64 = 120.0;

/// The default height of the highest peak above sea level in meters, and
/// the range of the setting.
pub const ISLANDS_HEIGHT_M: f64 = 2500.0;
pub const ISLANDS_HEIGHT_RANGE: (f64, f64) = (200.0, 6000.0);

/// The default part of the length of the chain that is land.
pub const ISLANDS_LAND: f64 = 0.55;

/// The number of erode steps and the rate of the erosion of a chain.
pub const ISLANDS_ERODE_STEPS: usize = 60;
pub const ISLANDS_ERODE_RATE: f64 = 24.0;

/// The depth of the crest of the pedestal under the chain, in meters. It
/// changes along the chain between these depths, over about `SILL_SIZE`
/// brush radii, so some straits are shallow and some are deep.
const SILL_M: (f64, f64) = (-180.0, -2400.0);
const SILL_SIZE: f64 = 2.5;
/// The pedestal is a ridge that reaches the old floor at this part of the
/// radius from the axis. Its crest is `PEDESTAL_IN` wide.
const PEDESTAL_IN: f64 = 0.0;
const PEDESTAL_OUT: f64 = 1.15;
/// The depth of a shoal block, the top of a block that stays under the
/// sea.
const SHOAL_M: f64 = -260.0;
const SALT_SILL: u32 = 0x73_696c;

/// The lengths of the blocks, in brush radii. Short blocks are common and
/// long ones are rare.
const LENGTH: (f64, f64) = (0.4, 7.0);
/// The gap between two blocks in a row, in brush radii.
const GAP: (f64, f64) = (0.04, 0.7);
/// The part of the blocks that overlap the block before them, beside it,
/// as the blocks of a fold belt step to the side.
const BESIDE: f64 = 0.3;
/// The half-width of a block of length one brush radius, in brush radii,
/// and the power of the length that sets the width.
const WIDTH: f64 = 0.24;
const WIDTH_POWER: f64 = 0.45;
const WIDTH_MOST: f64 = 0.6;
/// The axis of the chain bends across the line by up to this many brush
/// radii, over about `BEND_SIZE` radii.
const BEND: f64 = 0.3;
const BEND_SIZE: f64 = 7.0;
/// The width of a block changes along it by up to this part, at two sizes
/// in brush radii, so its coast has bays and points at the scale of the
/// island.
const LOBES: [(f64, f64); 3] = [(0.6, 1.3), (0.4, 0.5), (0.18, 0.2)];

/// Small islets per brush radius of the chain, their radius in brush radii,
/// and their height as a part of the setting.
const ISLETS: f64 = 1.4;
const ISLET_RADIUS: (f64, f64) = (0.025, 0.09);
const ISLET_HEIGHT: (f64, f64) = (0.03, 0.3);

/// The relief of the blocks: the size of its largest features in brush
/// radii, its octaves, and its height as a part of the height of the block
/// over the pedestal.
const RELIEF_SIZE: f64 = 0.45;
const RELIEF_OCTAVES: usize = 5;
const RELIEF: f64 = 0.55;
/// The warp that bends the outline of each block, in brush radii, and the
/// size of its features.
const WARP: f64 = 0.07;
const WARP_SIZE: f64 = 0.35;

/// The sea level of an ice age, in meters. The rivers cut their valleys to
/// it, and the sea of now drowns them.
const LOWSTAND_M: f64 = -130.0;

/// The shelf of the waves around each island: its width in kilometers on a
/// world of the size of the Earth for a radius of 120 km, and its depth at
/// its edge.
const SHELF_KM: f64 = 2.5;
const SHELF_M: f64 = -55.0;
/// The part of the depth below the shelf that sediment fills in a drowned
/// valley.
const FILL: f64 = 0.65;
/// The exposure of a coast is the part of the sea in a circle of this
/// radius in kilometers. A coast with more than `CLIFF_EXPOSURE` retreats by
/// up to `RETREAT_KM` and leaves a cliff, if its land is higher than
/// `CLIFF_M`.
const EXPOSURE_KM: f64 = 8.0;
const CLIFF_EXPOSURE: (f64, f64) = (0.45, 0.75);
const RETREAT_KM: f64 = 1.6;
const CLIFF_M: f64 = 25.0;
/// A sheltered coast lower than `BEACH_M` gets a beach plain, out to
/// `BEACH_KM` from the coast.
const BEACH_M: f64 = 30.0;
const BEACH_KM: f64 = 2.5;
/// The closing fills inlets narrower than about twice this width, in
/// kilometers, and the opening takes points narrower than about twice this
/// width.
const CLOSE_KM: f64 = 3.0;
const OPEN_KM: f64 = 2.0;

const SALT_BLOCK: u32 = 0x62_6c6b;
const SALT_ISLET: u32 = 0x69_736c;
const SALT_BEND: u32 = 0x62_6e64;
const SALT_LOBE: u32 = 0x6c_6f62;
const SALT_RELIEF: u32 = 0x72_6c66;
const SALT_WARP: u32 = 0x77_7270;
const SALT_OUTLINE: u32 = 0x6f_746c;

/// The noise of the outlines: its largest features in brush radii and its
/// height as a part of the setting. It is largest near sea level, so it
/// moves the coast and gives the islands arms, points, and bays.
const OUTLINE_SIZE: f64 = 0.8;
const OUTLINE: f64 = 0.55;

/// The settings of an island chain stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Islands {
    /// The brush radius as an angle, in radians.
    pub radius: f64,
    /// The height of the highest peak above sea level, in meters.
    pub height_m: f64,
    /// The part of the length of the chain that is land, from 0 to 1.
    pub land: f64,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    /// The seed of the chain.
    pub seed: u32,
    pub limits: Limits,
}

/// One block of the chain: a ridge along the line, or a small islet.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Block {
    /// The start and the length along the line, in radians.
    start: f64,
    length: f64,
    /// The place across the line at the start and at the end, in radians.
    across: (f64, f64),
    /// The half-width, in radians.
    width: f64,
    /// The height of the top in meters, from sea level.
    top_m: f64,
    /// How much steeper one side is than the other, from -1 to 1.
    tilt: f64,
    /// The seed of the shape.
    seed: u32,
}

/// The blocks of a finished line.
#[derive(Clone, Debug)]
struct Chain {
    seed: u32,
    /// The blocks, by their start along the line.
    blocks: Vec<Block>,
    /// The longest reach of a block along the line, in radians.
    reach: f64,
    elevation: Elevation,
}

/// The line of one island chain stroke.
#[derive(Clone, Debug)]
pub struct IslandLine {
    spec: Islands,
    line: StrokeLine,
    chain: Option<Arc<Chain>>,
}

/// The part of the heightmap that changes after new points of a line.
#[derive(Clone, Debug)]
pub struct IslandPlan {
    /// The settings, inside their limits.
    pub islands: Islands,
    pub line: LinePlan,
    chain: Option<Arc<Chain>>,
}

impl std::ops::Deref for IslandPlan {
    type Target = LinePlan;

    fn deref(&self) -> &LinePlan {
        &self.line
    }
}

impl IslandLine {
    /// Starts a line with no points on a heightmap with `face_size` texels
    /// along one side of a face. The settings go inside their limits.
    pub fn new(spec: Islands, face_size: usize) -> IslandLine {
        let step = FRAC_PI_2 / face_size as f64;
        let radius = spec
            .radius
            .clamp(8.0 * step, crate::ridge::MAX_RIDGE_RADIUS);
        let spec = Islands {
            radius,
            height_m: spec
                .height_m
                .clamp(ISLANDS_HEIGHT_RANGE.0, ISLANDS_HEIGHT_RANGE.1),
            land: spec.land.clamp(0.0, 1.0),
            world_km: spec.world_km.max(1.0),
            ..spec
        };
        IslandLine {
            spec,
            line: StrokeLine::new(radius, face_size),
            chain: None,
        }
    }

    /// The settings, inside their limits.
    pub fn spec(&self) -> Islands {
        self.spec
    }

    /// Adds a point with a flow from 0 to 1, as `StrokeLine::push`. A new
    /// point ends the chain of `finish`.
    pub fn push(&mut self, dir: V3, flow: f64) {
        let len = self.line.len();
        self.line.push(dir, flow);
        if self.line.len() != len {
            self.chain = None;
        }
    }

    pub fn len(&self) -> usize {
        self.line.len()
    }

    pub fn is_empty(&self) -> bool {
        self.line.is_empty()
    }

    /// The length of the line, in radians.
    pub fn length(&self) -> f64 {
        self.line.length()
    }

    /// Whether the line has a chain from `finish`.
    pub fn is_finished(&self) -> bool {
        self.chain.is_some()
    }

    /// Places the blocks of the chain on the line. `map` holds the ground
    /// from before the stroke. Call it after the last point.
    pub fn finish(&mut self, map: &Heightmap) {
        let spec = self.spec;
        let line = &self.line;
        let r = spec.radius;
        let length = line.length();
        let elevation = map.elevation();
        let mut chain = Chain {
            seed: spec.seed,
            blocks: Vec::new(),
            reach: 0.0,
            elevation,
        };
        if line.len() < 2 {
            self.chain = Some(Arc::new(chain));
            return;
        }
        // The place of the start goes into the seed, so each chain differs.
        let seed = crate::hotspot::place_seed(spec.seed, line.at(0.0));
        chain.seed = seed;

        // The ridges, in rows along the line. A block starts after the
        // block before it, or beside it.
        struct Raw {
            block: Block,
            size: f64,
        }
        let mut raw: Vec<Raw> = Vec::new();
        let mut s = -0.2 * r;
        let mut k = 0u32;
        while s < length + 0.2 * r && k < 4096 {
            let h = hash(k, seed, SALT_BLOCK, 0);
            let d = |i: u32| unit(hash(h, i, 0, 0));
            // Short blocks are common, and long ones are rare.
            let len = LENGTH.0 * (LENGTH.1 / LENGTH.0).powf(d(0).powf(2.2)) * r;
            let len = len.min(length + 0.4 * r - s).max(LENGTH.0 * r);
            let width = (WIDTH * (len / r).powf(WIDTH_POWER)).min(WIDTH_MOST) * r;
            let width = width * (0.75 + 0.5 * d(1));
            // The block steps to the side of the one before it.
            let beside = k > 0 && d(2) < BESIDE;
            let mut side;
            if beside {
                let last = &raw[raw.len() - 1].block;
                side = if last.across.1 > 0.0 { -1.0 } else { 1.0 };
                side *= (last.width + width) * (0.55 + 0.35 * d(3));
            } else {
                side = 0.25 * width * (2.0 * d(3) - 1.0);
            }
            let start = if beside {
                let last = &raw[raw.len() - 1].block;
                last.start + last.length * (0.45 + 0.4 * d(4))
            } else {
                s
            };
            // The block stays inside the reach of the brush.
            let room = (0.95 * r - width).max(0.0);
            side = side.clamp(-room, room);
            // Each block is a little oblique to the line.
            let skew = (2.0 * d(5) - 1.0) * 0.6 * width;
            let flow = line.frame((start + 0.5 * len).clamp(0.0, length)).2;
            let size = (0.3 + 0.7 * d(6).powf(0.8)) * (len / (LENGTH.1 * r)).powf(0.25) * flow;
            raw.push(Raw {
                block: Block {
                    start,
                    length: len,
                    across: (side - skew, side + skew),
                    width,
                    top_m: 0.0,
                    tilt: (2.0 * d(7) - 1.0) * 0.6,
                    seed: hash(h, 9, 0, 0),
                },
                size,
            });
            s = s.max(start + len) + GAP.0 * r + (GAP.1 - GAP.0) * r * d(8).powi(2);
            k += 1;
        }
        // The tops of the blocks: the land part of the length is above the
        // sea, the largest blocks first.
        let total: f64 = raw.iter().map(|b| b.block.length).sum();
        let mut order: Vec<usize> = (0..raw.len()).collect();
        order.sort_by(|&a, &b| raw[b].size.total_cmp(&raw[a].size).then(a.cmp(&b)));
        let most = raw.iter().map(|b| b.size).fold(0.0, f64::max).max(1e-9);
        let mut cut = 0.0;
        let mut sum = 0.0;
        for &i in &order {
            if sum >= spec.land * total {
                cut = raw[i].size / most;
                break;
            }
            sum += raw[i].block.length;
        }
        for b in &mut raw {
            let part = b.size / most;
            b.block.top_m = if part > cut {
                spec.height_m * (part - cut) / (1.0 - cut).max(1e-9)
            } else {
                // A block below the cut is a shoal between the sill and the
                // sea.
                SHOAL_M * (0.15 + 0.85 * (1.0 - part / cut.max(1e-9)))
            };
        }
        let mut blocks: Vec<Block> = raw.into_iter().map(|b| b.block).collect();

        // The islets, scattered over the pedestal.
        let count = (ISLETS * length / r).round() as u32;
        for i in 0..count {
            let h = hash(i, seed, SALT_ISLET, 0);
            let d = |j: u32| unit(hash(h, j, 0, 0));
            let radius = (ISLET_RADIUS.0 + (ISLET_RADIUS.1 - ISLET_RADIUS.0) * d(0).powi(2)) * r;
            let along = d(1) * length;
            let across = (2.0 * d(2) - 1.0) * PEDESTAL_IN * r;
            let part = ISLET_HEIGHT.0 + (ISLET_HEIGHT.1 - ISLET_HEIGHT.0) * d(3).powi(2);
            // Some islets stay under the sea.
            let top_m = spec.height_m * part - 0.12 * spec.height_m * d(4);
            blocks.push(Block {
                start: along - radius,
                length: 2.0 * radius,
                across: (across, across),
                width: radius,
                top_m,
                tilt: 0.0,
                seed: hash(h, 9, 0, 0),
            });
        }
        blocks.sort_by(|a, b| a.start.total_cmp(&b.start));
        chain.reach = blocks.iter().map(|b| b.length).fold(0.0, f64::max) * 1.2;
        chain.blocks = blocks;
        self.chain = Some(Arc::new(chain));
    }

    /// The plan for the points from `from` on, as `StrokeLine::plan`.
    pub fn plan(&self, from: usize) -> IslandPlan {
        self.wrap(self.line.plan(from))
    }

    /// The plan of the whole line.
    pub fn plan_all(&self) -> IslandPlan {
        self.wrap(self.line.plan_between(0.0..self.line.length()))
    }

    fn wrap(&self, mut line: LinePlan) -> IslandPlan {
        if self.chain.is_none() {
            line.rects = [None; FACES];
        }
        IslandPlan {
            islands: self.spec,
            line,
            chain: self.chain.clone(),
        }
    }

    /// The circles that hold the pedestal of the chain.
    fn circles(&self) -> Vec<(V3, f64)> {
        let r = self.spec.radius;
        let length = self.line.length();
        let count = (length / r).ceil().max(1.0) as usize;
        (0..=count)
            .map(|i| {
                (
                    self.line.at(length * i as f64 / count as f64),
                    PEDESTAL_OUT * r,
                )
            })
            .collect()
    }

    /// The erode brushes over the chain.
    fn brushes(&self) -> Vec<ErodeBrush> {
        (self.circles().into_iter())
            .map(|(center, radius)| ErodeBrush {
                center,
                radius,
                hardness: 0.85,
                flow: 1.0,
            })
            .collect()
    }
}

impl Chain {
    /// The across place of the axis of the chain at `u` along the line.
    fn axis(&self, u: f64, r: f64) -> f64 {
        let n = |size: f64, b: u32| noise1(u / (size * r), SALT_BEND, b, self.seed).0;
        BEND * r * (0.7 * n(BEND_SIZE, 0) + 0.3 * n(0.4 * BEND_SIZE, 1))
    }

    /// The height in meters from sea level at a place on the line, with
    /// `old_m` the ground from before the stroke, at unit direction `p`.
    fn height_m(&self, at: LinePoint, p: V3, old_m: f64, r: f64, height: f64) -> f64 {
        // A warp bends the outlines.
        let w = noise3(scale(p, 1.0 / (WARP_SIZE * r)), self.seed ^ SALT_WARP);
        let w2 = noise3(
            scale(p, 1.0 / (0.3 * WARP_SIZE * r)),
            self.seed ^ SALT_WARP ^ 1,
        );
        let u = at.u + WARP * r * (w[0] + 0.4 * w2[0]);
        let across = at.across + WARP * r * (w[1] + 0.4 * w2[1]) - self.axis(at.u, r);
        let end = smoothstep(0.0, 0.6 * r, at.end) * (1.0 - smoothstep(0.0, 0.5 * r, at.past));

        // The pedestal under the chain.
        let out = across.abs() / r;
        let sill = noise1(at.u / (SILL_SIZE * r), SALT_SILL, 0, self.seed).0;
        let sill = SILL_M.0 + (SILL_M.1 - SILL_M.0) * smoothstep(-0.7, 0.7, sill);
        // The flanks of the ridge are steep at the top and gentle at the
        // foot.
        // The crest and the flanks change their width along the chain.
        let wide = 1.0 + 0.35 * noise1(at.u / (1.7 * r), SALT_SILL, 1, self.seed).0;
        let out = out / wide;
        let x = ((out - PEDESTAL_IN) / (PEDESTAL_OUT - PEDESTAL_IN)).clamp(0.0, 1.0);
        // Nothing changes near the reach of the brush.
        let edge = 1.0 - smoothstep(PEDESTAL_OUT, REACH - 0.05, at.across.abs() / r);
        let part = (1.0 - x).powf(2.2) * end * edge;
        let mut pedestal = old_m.max(old_m + (sill - old_m) * part);
        // The pedestal has a low relief, so no part of it is flat.
        let rise = pedestal - old_m;
        if rise > 0.0 {
            pedestal += 0.25 * rise * fractal_with(p, 0.35 * r, self.seed ^ SALT_SILL, 4, 1);
        }

        // The blocks, with a soft maximum so two blocks join smoothly.
        let mut top = pedestal;
        let first = self.blocks.partition_point(|b| b.start < u - self.reach);
        for b in &self.blocks[first..] {
            // The blocks are by their start, and a later block can be
            // longer, so the search stops past the longest reach.
            if b.start > u + 0.2 * self.reach {
                break;
            }
            let t = (u - b.start) / b.length;
            if !(-0.2..=1.2).contains(&t) {
                continue;
            }
            let center = b.across.0 + (b.across.1 - b.across.0) * t;
            // The width changes along the block, so the coast has bays and
            // points.
            // Each side has its own lobes, so a bulge on one side is a
            // peninsula.
            let left = across > center;
            let lobes: f64 = (LOBES.iter().enumerate())
                .map(|(i, &(amount, size))| {
                    let k = i as u32 + if left { 8 } else { 0 };
                    amount * noise1(u / (size * r), SALT_LOBE, k, b.seed).0
                })
                .sum::<f64>()
                .max(-0.85);
            // The ends of a block narrow to points.
            let taper = smoothstep(-0.2, 0.25, t.min(1.0 - t)) * end;
            let width = b.width * (1.0 + lobes) * (0.25 + 0.75 * taper.sqrt());
            let mut x = (across - center) / width.max(1e-9);
            x *= if x > 0.0 { 1.0 + b.tilt } else { 1.0 - b.tilt };
            // A broad top, so the land takes most of the block, and steep
            // sides under the sea.
            // A shoal under the sea has a round top.
            let (shape, taper) = if b.top_m > 0.0 {
                (0.75 * bump(x).sqrt() + 0.25 * bump(x / 1.9), taper.sqrt())
            } else {
                (bump(x), taper)
            };
            let h = pedestal + (b.top_m - pedestal) * shape * taper;
            top = soft_max(top, h, 0.04 * height);
        }

        // The noise of the outlines, near the coast of the blocks.
        let over = (top - pedestal).max(0.0);
        if over > 0.0 {
            let near_coast = 1.0 - smoothstep(0.0, 0.6 * height, top.abs());
            let reach = smoothstep(0.0, 0.5 * height, over);
            let n = fractal_with(p, OUTLINE_SIZE * r, self.seed ^ SALT_OUTLINE, 4, 0);
            top += OUTLINE * height * n * near_coast.max(0.3) * reach;
        }
        // The relief grows with the height over the pedestal, so the sea
        // floor stays calm.
        let over = (top - pedestal).max(0.0);
        if over > 0.0 {
            let relief = fractal(p, RELIEF_SIZE * r, self.seed ^ SALT_RELIEF);
            top += RELIEF * over * relief;
        }
        old_m + (top - old_m).max(0.0) * edge
    }
}

/// A smooth maximum of two numbers, with a rounding of `k`.
fn soft_max(a: f64, b: f64, k: f64) -> f64 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b * h + a * (1.0 - h) + k * h * (1.0 - h)
}

/// The relief of the blocks, from about -0.6 to 0.6: ridged noise in the
/// large octaves, so the mountains have crests, and plain noise in the
/// small ones.
fn fractal(p: V3, size: f64, seed: u32) -> f64 {
    fractal_with(p, size, seed, RELIEF_OCTAVES, 3)
}

/// Noise of `octaves` octaves from features of `size`, with the first
/// `ridged` octaves ridged.
fn fractal_with(p: V3, size: f64, seed: u32, octaves: usize, ridged: usize) -> f64 {
    let mut sum = 0.0;
    let mut amount = 0.5;
    let mut size = size;
    for i in 0..octaves {
        let n = noise3(scale(p, 1.0 / size), seed.wrapping_add(i as u32))[0];
        let v = if i < ridged { 0.6 - 1.2 * n.abs() } else { n };
        sum += amount * v;
        amount *= 0.5;
        size *= 0.5;
    }
    sum
}

impl IslandPlan {
    /// The level of a texel at unit direction `p` with level `start` from
    /// before the stroke and place `at` on the line.
    pub(crate) fn level_of(&self, start: u16, at: LinePoint, p: V3) -> u16 {
        let Some(chain) = &self.chain else {
            return start;
        };
        let elevation = chain.elevation;
        let old_m = elevation.meters(start);
        let m = chain.height_m(at, p, old_m, self.islands.radius, self.islands.height_m);
        let level = elevation.level(m);
        let limits = self.islands.limits;
        if level > start && limits.holds(f64::from(start)) {
            level.min(limits.ceiling).max(start)
        } else {
            start
        }
    }
}

impl Heightmap {
    /// Lays the blocks of an island chain plan on the ground from before the
    /// stroke. Call this in a stroke. Returns the number of texels that
    /// changed.
    pub fn island_chain(&mut self, plan: &IslandPlan) -> usize {
        let n = self.face_size();
        assert_eq!(plan.face_size, n, "the face size of the plan");
        let mut changed = 0;
        for (face, rect) in plan.rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let p = self.texel_dir(face, x, y);
                    let LinePlace::On(at) = plan.line.place(p) else {
                        continue;
                    };
                    let start = self.level_before(face, x, y);
                    let new = plan.level_of(start, at, p);
                    if new != self.get(face, x as i64, y as i64) {
                        self.set(face, x, y, new);
                        changed += 1;
                    }
                }
            }
        }
        changed
    }
}

/// The window of the cells of the erosion of a finished island chain.
pub fn island_chain_window(line: &IslandLine, face_size: usize) -> Window {
    let mut circles = line.circles();
    if line.is_empty() {
        circles = vec![([1.0, 0.0, 0.0], line.spec.radius)];
    }
    circle_window(&circles, face_size)
}

/// Erodes a finished island chain and shapes its coasts. `erosion` holds the
/// cells of the ground from before the stroke, in the window of
/// `island_chain_window`. The cells get the levels of the blocks, and
/// `ISLANDS_ERODE_STEPS` steps cut valleys into them, down to the sea level
/// of an ice age. Then the sea of now drowns the low ground, and the waves
/// and the sediment shape the coasts. `amount` from 0 to 1 sets the rate of
/// the rivers. Returns the drops: the levels of the blocks minus the shaped
/// levels. Lay each plan of the line before the step.
pub fn erode_island_chain(erosion: &mut Erosion, line: &IslandLine, amount: f64) -> ErodeStep {
    let brushes = line.brushes();
    let Some(chain) = line.chain.clone() else {
        return erosion.drops_since(erosion.levels(), &brushes);
    };
    let elevation = chain.elevation;
    let limits = line.spec.limits;
    let plan = line.plan_all();
    erosion.lift_cells(&brushes, |_, dir, now| match plan.line.place(dir) {
        LinePlace::On(at) => Some(plan.level_of(now, at, dir)),
        _ => None,
    });
    let lifted = erosion.levels().to_vec();
    // The rivers cut down to the sea of the ice age and no lower.
    let low = elevation.level(LOWSTAND_M);
    erosion.set_limits(Limits {
        floor: limits.floor.max(low),
        ..limits
    });
    if amount > 0.0 {
        let cells = line.spec.radius / erosion.cell_angle();
        let rate = amount * ISLANDS_ERODE_RATE * (cells / 16.0).sqrt();
        erosion.steps(&brushes, rate, ISLANDS_ERODE_STEPS);
    }
    let eroded = erosion.levels().to_vec();
    let cell_km = erosion.cell_angle() * line.spec.world_km;
    let size = line.spec.radius * line.spec.world_km / ISLANDS_RADIUS_KM;
    let shaped = coasts(&lifted, &eroded, erosion.side(), cell_km, size, elevation);
    erosion.set_limits(limits);
    erosion.drops_since_to(&lifted, &shaped, &brushes)
}

/// The levels of the cells after the sea of now drowns the eroded ground
/// and the waves and the sediment shape its coasts. `lifted` are the levels
/// of the blocks and `eroded` the levels after the rivers, on a square of
/// `side` cells of `cell_km`. `size` scales the widths of the coast, with 1
/// for a chain of radius `ISLANDS_RADIUS_KM`. No cell goes above its level in
/// `lifted`.
fn coasts(
    lifted: &[u16],
    eroded: &[u16],
    side: usize,
    cell_km: f64,
    size: f64,
    elevation: Elevation,
) -> Vec<u16> {
    let mut m: Vec<f64> = eroded.iter().map(|&l| elevation.meters(l)).collect();
    let cap: Vec<f64> = lifted.iter().map(|&l| elevation.meters(l)).collect();
    let mut sea: Vec<bool> = m.iter().map(|&h| h < 0.0).collect();
    // Beaches and deltas close the narrow inlets, and the waves wear away
    // the thin points: a closing and an opening of the land.
    let close = (CLOSE_KM * size.sqrt() / cell_km).max(1.0);
    let open = (OPEN_KM * size.sqrt() / cell_km).max(1.0);
    let land: Vec<bool> = sea.iter().map(|&s| !s).collect();
    let grown = within(&land, side, close);
    let closed: Vec<bool> = within(&grown.iter().map(|&g| !g).collect::<Vec<_>>(), side, close)
        .into_iter()
        .map(|s| !s)
        .collect();
    let shrunk: Vec<bool> = within(&closed.iter().map(|&c| !c).collect::<Vec<_>>(), side, open)
        .into_iter()
        .map(|s| !s)
        .collect();
    let opened = within(&shrunk, side, open);
    for i in 0..m.len() {
        if opened[i] && sea[i] && cap[i] > 2.0 {
            // A filled inlet is a low plain.
            m[i] = 1.5;
            sea[i] = false;
        } else if !opened[i] && !sea[i] && land_kept(&closed, i) {
            m[i] = SHELF_M * 0.2;
            sea[i] = true;
        }
    }
    // The distance of each sea cell to the land, and of each land cell to
    // the sea, in kilometers.
    let to_land = distances(&sea, side, true);
    let to_sea = distances(&sea, side, false);
    let exposure = exposure(&sea, side, (EXPOSURE_KM * size / cell_km).max(1.5));
    let shelf_km = SHELF_KM * size.sqrt();
    let mut out = Vec::with_capacity(m.len());
    for i in 0..m.len() {
        let h = m[i];
        let cap = cap[i];
        let shaped = if sea[i] {
            let d = to_land[i] * cell_km;
            if d < 2.0 * shelf_km {
                // The shelf of the waves, and the sediment in the drowned
                // valleys.
                let edge = smoothstep(0.0, shelf_km, d);
                let shelf = SHELF_M * edge.powf(0.7) - 2.0;
                let fade = 1.0 - smoothstep(shelf_km, 2.0 * shelf_km, d);
                let target = if h < shelf {
                    h + (shelf - h) * FILL
                } else {
                    shelf
                };
                h + (target - h) * fade
            } else {
                h
            }
        } else {
            let d = to_sea[i] * cell_km;
            let e = exposure[i];
            let retreat =
                RETREAT_KM * size.sqrt() * smoothstep(CLIFF_EXPOSURE.0, CLIFF_EXPOSURE.1, e);
            if h > CLIFF_M && d < retreat {
                // The waves cut the headland back, and the land behind it
                // stands as a cliff.
                SHELF_M * 0.2
            } else if h < BEACH_M && e < CLIFF_EXPOSURE.0 && d < BEACH_KM * size.sqrt() {
                // A sheltered low coast gets a beach plain.
                let k = smoothstep(0.0, BEACH_KM * size.sqrt(), d);
                h.min(1.5 + (h - 1.5) * (0.25 + 0.75 * k))
            } else {
                h
            }
        };
        out.push(elevation.level(shaped.min(cap)).min(lifted[i]));
    }
    out
}

/// Whether a cell is land after the closing, so the opening can take it.
fn land_kept(closed: &[bool], i: usize) -> bool {
    closed[i]
}

/// The cells within `radius` cells of a cell where `mask` is true.
fn within(mask: &[bool], side: usize, radius: f64) -> Vec<bool> {
    let d = distances(mask, side, false);
    d.into_iter().map(|d| d <= radius).collect()
}

/// The distance in cells of each cell to the nearest cell where `mask` is
/// not `of`, for the cells where it is `of`. Others get 0. A chamfer
/// distance with steps of 1 and the square root of 2.
fn distances(mask: &[bool], side: usize, of: bool) -> Vec<f64> {
    let far = 1e9;
    let mut d: Vec<f64> = mask
        .iter()
        .map(|&m| if m == of { far } else { 0.0 })
        .collect();
    let diag = std::f64::consts::SQRT_2;
    let at = |x: i64, y: i64| (y as usize) * side + x as usize;
    let s = side as i64;
    for y in 0..s {
        for x in 0..s {
            let mut v = d[at(x, y)];
            for (dx, dy, w) in [(-1, 0, 1.0), (0, -1, 1.0), (-1, -1, diag), (1, -1, diag)] {
                let (nx, ny) = (x + dx, y + dy);
                if (0..s).contains(&nx) && (0..s).contains(&ny) {
                    v = v.min(d[at(nx, ny)] + w);
                }
            }
            d[at(x, y)] = v;
        }
    }
    for y in (0..s).rev() {
        for x in (0..s).rev() {
            let mut v = d[at(x, y)];
            for (dx, dy, w) in [(1, 0, 1.0), (0, 1, 1.0), (1, 1, diag), (-1, 1, diag)] {
                let (nx, ny) = (x + dx, y + dy);
                if (0..s).contains(&nx) && (0..s).contains(&ny) {
                    v = v.min(d[at(nx, ny)] + w);
                }
            }
            d[at(x, y)] = v;
        }
    }
    d
}

/// The part of the cells that are sea in a square of `radius` cells around
/// each cell.
fn exposure(sea: &[bool], side: usize, radius: f64) -> Vec<f64> {
    let r = radius.round() as i64;
    // A table of sums.
    let n = side + 1;
    let mut sum = vec![0u32; n * n];
    for y in 0..side {
        for x in 0..side {
            sum[(y + 1) * n + x + 1] =
                u32::from(sea[y * side + x]) + sum[y * n + x + 1] + sum[(y + 1) * n + x]
                    - sum[y * n + x];
        }
    }
    let s = side as i64;
    let mut out = Vec::with_capacity(side * side);
    for y in 0..s {
        for x in 0..s {
            let (x0, y0) = ((x - r).max(0) as usize, (y - r).max(0) as usize);
            let (x1, y1) = ((x + r + 1).min(s) as usize, (y + r + 1).min(s) as usize);
            let total = sum[y1 * n + x1] + sum[y0 * n + x0] - sum[y0 * n + x1] - sum[y1 * n + x0];
            let area = ((x1 - x0) * (y1 - y0)) as f64;
            out.push(f64::from(total) / area);
        }
    }
    out
}

const _: () = assert!(REACH >= PEDESTAL_OUT + 0.1);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const KM: f64 = 6371.0;

    #[test]
    #[ignore]
    fn manual_cross_section() {
        let n = 2048;
        let spec = Islands {
            radius: ISLANDS_RADIUS_KM / KM,
            height_m: ISLANDS_HEIGHT_M,
            land: ISLANDS_LAND,
            world_km: KM,
            seed: std::env::var("SEED").map_or(0, |s| s.parse().unwrap()),
            limits: Limits::default(),
        };
        let map = Heightmap::new(n, Elevation::default().level(-4000.0));
        let mut line = IslandLine::new(spec, n);
        for i in 0..=200 {
            line.push(lonlat_to_dir(-10.0 + 0.1 * f64::from(i), 0.0), 1.0);
        }
        line.finish(&map);
        let plan = line.plan_all();
        let lon: f64 = std::env::var("LON").map_or(0.3, |s| s.parse().unwrap());
        for lat in (-20..=20).map(|k| f64::from(k) * 0.1) {
            let p = lonlat_to_dir(lon, lat);
            let LinePlace::On(at) = plan.line.place(p) else {
                println!("{lat:5.1} off");
                continue;
            };
            let l = plan.level_of(Elevation::default().level(-4000.0), at, p);
            println!(
                "{lat:5.1} {:8.0} across {:.3}",
                Elevation::default().meters(l),
                at.across / spec.radius
            );
        }
    }
}
