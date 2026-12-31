//! The island chain brush.
//!
//! The line of a stroke is the axis of a drowned mountain chain.
//! `IslandLine::finish` places the blocks of the chain along the line: long
//! ridges of very different lengths, in a row and side by side, with gaps
//! between them. A texel near the line gets a block of land with
//! mountain relief, on a shallow pedestal under the sea.
//!
//! The chain then goes through the steps that make real islands. Rivers cut
//! valleys into the blocks down to a sea level of an ice age, below the sea
//! of now. The sea of now drowns the low part, so the
//! valleys become bays and the spurs become headlands and islets. Waves cut
//! a shallow shelf around each island and cliffs into the exposed headlands,
//! and sediment fills a part of each bay. Each step only lowers the ground
//! from the blocks, so the steps are the drops of one erode step.
//!
//! The blocks of a chain come from its start and its seed, and the line only
//! cuts them off at its end. Thus the part of the chain that the pen left
//! behind does not change, and `ChainWork` lays and erodes it while the pen
//! draws.

mod work;

pub use work::ChainWork;

use std::f64::consts::FRAC_PI_2;
use std::sync::{Arc, LazyLock};

use crate::cube::{Elevation, FACES};
use crate::erode::{ErodeBrush, ErodeStep, Erosion};
use crate::flow::{Window, WindowHeights};
use crate::heightmap::{Heightmap, Limits, floor, hash, noise3, noise3x};
use crate::line::{LinePoint, REACH, StrokeLine, bump, noise1, smoothstep, unit};
use crate::math::{V3, scale};

/// The brush radius of the app on a world of the size of the Earth, in
/// kilometers. The widest islands reach about this far on each side of the
/// line.
pub const ISLANDS_RADIUS_KM: f64 = 75.0;

/// The half-width of the pedestal of the chain, per brush radius. All
/// sizes of the chain are parts of the half-width of the pedestal.
pub const ISLANDS_RIDGE: f64 = 1.6;

/// The radius of the ground that a chain changes, per brush radius.
pub const ISLANDS_REACH: f64 = REACH * ISLANDS_RIDGE;

/// The default height of the highest peak above sea level in meters, and
/// the range of the setting.
pub const ISLANDS_HEIGHT_M: f64 = 2500.0;
pub const ISLANDS_HEIGHT_RANGE: (f64, f64) = (200.0, 6000.0);

/// The default part of the length of the chain that is land.
pub const ISLANDS_LAND: f64 = 0.55;

/// The number of erode steps and the rate of the erosion of a chain.
pub const ISLANDS_ERODE_STEPS: usize = 25;
pub const ISLANDS_ERODE_RATE: f64 = 10.0;

/// The number of steps of the fine pass. The steps together have the rate
/// of the erosion of the chain.
pub const ISLANDS_FINE_STEPS: usize = 2;

/// The depth of the crest of the pedestal under the chain, in meters. It
/// changes along the chain between these depths, over about `SILL_SIZE`
/// brush radii, so some straits are shallow and some are deep.
const SILL_M: (f64, f64) = (-700.0, -2800.0);
pub(crate) const SILL_SIZE: f64 = 2.5;
/// The pedestal is a ridge that reaches the old floor at this part of the
/// radius from the axis. Its crest is `PEDESTAL_IN` wide.
const PEDESTAL_IN: f64 = 0.0;
const PEDESTAL_OUT: f64 = 1.15;
pub(crate) const SALT_SILL: u32 = 0x73_696c;

/// The lengths of the blocks, in brush radii. Short blocks are common and
/// long ones are rare.
const LENGTH: (f64, f64) = (0.5, 3.6);
/// The gap between two blocks in a row, in brush radii.
const GAP: (f64, f64) = (0.1, 0.55);
/// Between these Land settings, the part of the blocks that join the next
/// block grows from 0 to `JOIN_MOST`. A block that joins overlaps the next
/// one by this part of its length, at most one brush radius.
const JOIN_LAND: (f64, f64) = (0.45, 0.95);
const JOIN_MOST: f64 = 0.85;
const JOIN_OVERLAP: f64 = 0.3;
/// The part of the blocks that overlap the block before them, beside it,
/// as the blocks of a fold belt step to the side.
const BESIDE: f64 = 0.3;
/// The half-width of a block of length one brush radius, in brush radii,
/// and the power of the length that sets the width.
const WIDTH: f64 = 0.24;
const WIDTH_POWER: f64 = 0.45;
const WIDTH_MOST: f64 = 0.6;
/// A line shorter than `SHORT_LINE.0` radii is short, and one longer than
/// `SHORT_LINE.1` radii is long. The block of a short line has a half-width
/// between `SHORT_WIDTH` brush radii, and its coast lies inside it. Its
/// length is at least `SHORT_ROUND` times its half-width.
const SHORT_LINE: (f64, f64) = (0.5 * LENGTH.1, LENGTH.1);
const SHORT_WIDTH: (f64, f64) = (1.3, 1.7);
const SHORT_ROUND: f64 = 1.6;
/// The chain of a short line reaches this many radii past its ends, and
/// the circles of its erosion reach `SHORT_GROUP` radii farther.
const SHORT_PAST: f64 = 0.6;
const SHORT_GROUP: f64 = 0.35;
/// The axis of the chain bends across the line by up to this many brush
/// radii, over about `BEND_SIZE` radii.
const BEND: f64 = 0.3;
const BEND_SIZE: f64 = 7.0;
/// The width of a block changes along it by up to this part, at two sizes
/// in brush radii, so its coast has bays and points at the scale of the
/// island.
const LOBES: [(f64, f64); 3] = [(0.35, 1.3), (0.2, 0.5), (0.06, 0.2)];

/// The lengths of the stretches of the chain, in brush radii. In each
/// stretch, the largest blocks are land and the largest one is a summit.
const STRETCH: (f64, f64) = (4.0, 8.0);
/// The height of the summits after the first one, as a part of the Height
/// setting.
const SUMMIT: (f64, f64) = (0.7, 1.0);
/// The height of a massif before its scale that gets the full height on an
/// island with no summit.
const RAW_MOST: f64 = 1.05;
/// The blocks are placed this many brush radii past the end of the line,
/// because the land of a block depends on the blocks near it.
const PAST_END: f64 = 8.0;

/// Small islets per brush radius of the chain, the length of the cells
/// that hold them, and their radius in brush radii.
const ISLETS: f64 = 1.4;
const ISLET_CELL: f64 = 2.5;
const ISLET_RADIUS: (f64, f64) = (0.025, 0.09);

/// The warp that bends the outline of each block, in brush radii, and the
/// size of its features.
pub(crate) const WARP: f64 = 0.07;
pub(crate) const WARP_SIZE: f64 = 0.3;

/// The sea level of an ice age, in meters. The rivers cut their valleys to
/// it, and the sea of now drowns them.
const LOWSTAND_M: f64 = 1.0;

/// Two groups of islands for the erosion have at least this many brush
/// radii of sea between them, and the circles of a group reach this many
/// brush radii from the line.
const GROUP_GAP: f64 = 0.25;
const GROUP_RADIUS: f64 = 0.95;

/// The shelf of the waves around each island: its width in kilometers for
/// the brush radius `ISLANDS_RADIUS_KM`, and its depth at its edge.
const SHELF_KM: f64 = 2.5;
const SHELF_M: f64 = -55.0;
/// The part of the depth below the shelf that sediment fills in a drowned
/// valley.
const FILL: f64 = 0.65;
/// The exposure of a coast is the part of the sea in a circle of this
/// radius in kilometers. A coast with less exposure than `SHELTERED` and
/// lower than `BEACH_M` gets a beach plain, out to `BEACH_KM` from the
/// coast.
const EXPOSURE_KM: f64 = 8.0;
const SHELTERED: f64 = 0.45;
const BEACH_M: f64 = 30.0;
const BEACH_KM: f64 = 2.5;

pub(crate) const SALT_BLOCK: u32 = 0x62_6c6b;
const SALT_STRETCH: u32 = 0x73_7472;
const SALT_ISLET: u32 = 0x69_736c;
const SALT_BEND: u32 = 0x62_6e64;
const SALT_LOBE: u32 = 0x6c_6f62;
const SALT_RELIEF: u32 = 0x72_6c66;
pub(crate) const SALT_WARP: u32 = 0x77_7270;
const SALT_OUTLINE: u32 = 0x6f_746c;
pub(crate) const SALT_MASSIF: u32 = 0x6d_7366;

/// The strength of the footprint of a block above the sea and of a shoal,
/// and of an islet.
pub(crate) const ISLAND_LEVEL: (f64, f64) = (1.35, 2.3);
const SHOAL_LEVEL: (f64, f64) = (0.35, 0.85);
const ISLET_LEVEL: (f64, f64) = (0.6, 1.35);
/// The height of the lowland at its highest, in meters, and the part of the
/// footprint over 1 over which it rises.
pub(crate) const LOWLAND_M: f64 = 180.0;
/// Under the sea, the floor rises fastest from this footprint to the coast.
const SHORE_FROM: f64 = 0.6;
/// How much the start of that rise moves with the width of the shallow
/// water, the size in brush radii of the changes of the width, the size of
/// the gullies, and how much a gully takes from the rise.
const SHORE_WIDE: f64 = 0.45;
const SHELF_SIZE: f64 = 0.3;
const GULLY_SIZE: f64 = 0.08;
const GULLY: f64 = 0.8;
const SALT_SHELF: u32 = 0x73_686c;
const SALT_CELLS: u32 = 0x63_6c6c;
/// The sizes in brush radii of the large and the small cells of the
/// outline, and the width of the blend at the edge of a cell, as a part of
/// the size.
const CELL_SIZE: (f64, f64) = (0.4, 0.14);
const CELL_EDGE: f64 = 0.08;
/// The passes of the blur of the change of the coast.
const BLUR_PASSES: usize = 3;
const LOWLAND_RISE: f64 = 0.35;
/// Massifs per brush radius of an island, their half-length in brush radii,
/// their width as a part of their length, their largest angle to the line
/// in radians, and how far they sit off the middle of the island as a part
/// of its half-width.
pub(crate) const MASSIFS: f64 = 2.6;
pub(crate) const MASSIF_LENGTH: (f64, f64) = (0.15, 0.7);
pub(crate) const MASSIF_WIDTH: (f64, f64) = (0.3, 0.7);
pub(crate) const MASSIF_ANGLE: f64 = 0.8;
pub(crate) const MASSIF_OFF: f64 = 0.75;
/// The foothills of a massif reach this many times its outline.
pub(crate) const FOOTHILLS: f64 = 1.8;
/// The mean distance between two crests of a massif in brush radii, and
/// how many times longer a crest is along the massif than across it.
const RIDGE_SPACING: f64 = 0.16;
const GRAIN: f64 = 2.2;
const RIDGE_OCTAVES: usize = 6;
/// Groups of hills per brush radius of an island, their half-length in
/// brush radii, and their height in meters above the lowland.
pub(crate) const HILLS: f64 = 5.0;
pub(crate) const HILL_LENGTH: (f64, f64) = (0.06, 0.2);
pub(crate) const HILL_M: (f64, f64) = (60.0, 650.0);
pub(crate) const SALT_HILLS: u32 = 0x68_696c;
/// No stretch of the chain longer than this many brush radii is without
/// land.
const EMPTY: f64 = 3.0;
/// The roughness of the coast: the size of its patches in brush radii, and
/// the value of its noise where the rough stretches start. About a third of
/// the coast is rough.
const ROUGH_SIZE: f64 = 1.2;
const ROUGH_FROM: f64 = 0.1;
const SALT_ROUGH: u32 = 0x72_6768;
const SALT_HARD: u32 = 0x68_7264;
/// The rock of the coast: its hardness on the smooth stretches, how much
/// the rough stretches mix hard and soft rock, the size of the mix in brush
/// radii, and the hardness that high ground adds.
const HARD_BASE: f64 = 0.35;
const HARD_MIX: f64 = 1.0;
const HARD_SIZE: f64 = 0.09;
const HEIGHT_HARD: f64 = 0.2;
/// The waves: the number of steps, the most that fully soft rock wears back
/// in kilometers, the radius in kilometers of the exposure that gives the
/// energy, the exposures of no energy and of full energy, and the depth of
/// the worn platform in meters.
const WAVE_STEPS: usize = 60;
const WAVE_KM: f64 = 30.0;
const WAVE_REACH_KM: f64 = 6.0;
const WAVE_EXPOSURE: (f64, f64) = (0.3, 0.7);
const WAVE_PLATFORM_M: f64 = -4.0;

/// The noise of the outlines: its largest features in brush radii and its
/// height as a part of the setting. It is largest near sea level, so it
/// moves the coast and gives the islands arms, points, and bays.
const OUTLINE_SIZE: f64 = 0.7;
const OUTLINE: f64 = 0.4;

/// The settings of an island chain stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Islands {
    /// The brush radius as an angle, in radians. It is about the half-width
    /// of the widest islands.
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

impl Islands {
    /// The half-width of the pedestal, in radians.
    fn ridge(&self) -> f64 {
        self.radius * ISLANDS_RIDGE
    }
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
    /// The strength of the footprint. A block above 1 rises above the sea,
    /// and a block below 1 is a shoal.
    level: f64,
    /// How much steeper one side is than the other, from -1 to 1.
    tilt: f64,
    /// The height of its highest massif as a part of the Height setting, if
    /// the block is a summit.
    top: Option<f64>,
    /// The seed of the shape.
    seed: u32,
}

/// A place for a block on the endless chain that starts at the start of the
/// line. It does not depend on the end of a long line.
struct Slot {
    /// Where the row of blocks goes on, in radians along the line.
    row: f64,
    block: Block,
    /// The length of the line that reaches past the block.
    until: f64,
    /// The size as a part of the largest size in its stretch, and the size
    /// where the land of the stretch begins.
    part: f64,
    cut: f64,
    /// Rises above the sea.
    land: bool,
}

/// A mountain massif on an island: an oval of mountains at an angle to the
/// line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Massif {
    /// The place along and across the line, in radians.
    pub u: f64,
    pub across: f64,
    /// The cosine and the sine of the angle of its long axis to the line.
    pub cos: f64,
    pub sin: f64,
    /// The half-length and the half-width, in radians.
    pub length: f64,
    pub width: f64,
    /// The height in meters above the lowland.
    pub height_m: f64,
    /// The seed of its ridges.
    pub seed: u32,
}

/// The blocks of a line.
#[derive(Clone, Debug)]
struct Chain {
    seed: u32,
    /// The blocks, by their start along the line.
    blocks: Vec<Block>,
    /// The longest reach of a block along the line, in radians.
    reach: f64,
    /// The massifs, by their place along the line.
    massifs: Vec<Massif>,
    /// The longest reach of a massif along the line, in radians.
    massif_reach: f64,
    /// The length of the line, in radians.
    length: f64,
    /// How short the line is, from 0 to 1.
    short: f64,
    /// New points of the line do not change the blocks that start before
    /// this place, in radians along the line.
    fixed: f64,
    elevation: Elevation,
}

/// The line of one island chain stroke.
#[derive(Clone, Debug)]
pub struct IslandLine {
    spec: Islands,
    line: StrokeLine,
    chain: Option<Arc<Chain>>,
}

impl IslandLine {
    /// Starts a line with no points on a heightmap with `face_size` texels
    /// along one side of a face. The settings go inside their limits.
    pub fn new(spec: Islands, face_size: usize) -> IslandLine {
        let step = FRAC_PI_2 / face_size as f64;
        let radius = spec.radius.clamp(
            8.0 * step / ISLANDS_RIDGE,
            crate::ridge::MAX_RIDGE_RADIUS / ISLANDS_RIDGE,
        );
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
            line: StrokeLine::new(spec.ridge(), face_size),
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
        self.chain
            .as_ref()
            .is_some_and(|c| c.fixed == f64::INFINITY)
    }

    /// Places the blocks of the chain on the line. `map` holds the ground
    /// from before the stroke. Call it after the last point.
    pub fn finish(&mut self, map: &Heightmap) {
        self.place(map.elevation(), true);
    }

    /// Places the blocks of the chain on the line. If the line has not
    /// `ended`, the blocks from `Chain::fixed` on can still change.
    fn place(&mut self, elevation: Elevation, ended: bool) {
        let spec = self.spec;
        let line = &self.line;
        let r = spec.ridge();
        let length = line.length();
        // How short the line is, from 0 for a long line to 1 for a short one.
        let short = 1.0 - smoothstep(SHORT_LINE.0 * r, SHORT_LINE.1 * r, length);
        let mut chain = Chain {
            seed: spec.seed,
            blocks: Vec::new(),
            reach: 0.0,
            massifs: Vec::new(),
            massif_reach: 0.0,
            length,
            short,
            fixed: if ended {
                f64::INFINITY
            } else {
                f64::NEG_INFINITY
            },
            elevation,
        };
        if line.len() < 2 || (short > 0.0 && !ended) {
            self.chain = Some(Arc::new(chain));
            return;
        }
        // The place of the start goes into the seed, so each chain differs.
        let seed = crate::hotspot::place_seed(spec.seed, line.at(0.0));
        chain.seed = seed;
        let slots = self.slots(seed, short);
        if !ended {
            // The end of the line can still cut these blocks, or change
            // their flow.
            chain.fixed = (slots.iter().filter(|s| s.until > length))
                .map(|s| s.block.start)
                .fold(length - ISLET_RADIUS.1 * r, f64::min);
        }
        let mut blocks = self.blocks_of(&slots, short, ended);
        blocks.extend(islets(seed, r, length));
        blocks.sort_by(|a, b| a.start.total_cmp(&b.start));

        let mut massifs = massifs_of(&blocks, r, spec.height_m);
        massifs.sort_by(|a, b| a.u.total_cmp(&b.u));
        chain.massif_reach = massifs.iter().map(|m| m.length).fold(0.0, f64::max) * FOOTHILLS * 1.1;
        chain.massifs = massifs;
        chain.reach = blocks.iter().map(|b| b.length).fold(0.0, f64::max) * 1.2;
        chain.blocks = blocks;
        self.chain = Some(Arc::new(chain));
    }

    /// The places for the blocks from the start of the line to `PAST_END`
    /// brush radii past its end, stretch by stretch.
    fn slots(&self, seed: u32, short: f64) -> Vec<Slot> {
        let r = self.spec.ridge();
        let length = self.line.length();
        // The ridges, in rows along the line. A block starts after the
        // block before it, or beside it.
        let mut slots: Vec<Slot> = Vec::new();
        let mut s = -0.2 * r;
        let mut k = 0u32;
        let mut stretch = 0u32;
        let mut stretch_from = 0;
        let mut stretch_end = f64::NEG_INFINITY;
        // The land that the stretches before this one do not have, in
        // radians.
        let mut missing = 0.0;
        while k < 4096 {
            if s >= stretch_end {
                raise(&mut slots[stretch_from..], self.spec.land, &mut missing);
                if let Some(b) =
                    (slots[stretch_from..].iter_mut()).find(|b| b.land && b.part >= 1.0)
                {
                    let d = unit(hash(stretch, seed, SALT_STRETCH, 1));
                    b.block.top = Some(if stretch == 1 {
                        1.0
                    } else {
                        SUMMIT.0 + (SUMMIT.1 - SUMMIT.0) * d
                    });
                }
                if s >= length + PAST_END * r {
                    break;
                }
                stretch_from = slots.len();
                stretch += 1;
                let d = unit(hash(stretch, seed, SALT_STRETCH, 0));
                stretch_end = s + (STRETCH.0 + (STRETCH.1 - STRETCH.0) * d) * r;
            }
            let h = hash(k, seed, SALT_BLOCK, 0);
            let d = |i: u32| unit(hash(h, i, 0, 0));
            // Short blocks are common, and long ones are rare.
            let drawn = LENGTH.0 * (LENGTH.1 / LENGTH.0).powf(d(0).powf(2.2)) * r;
            let width = (WIDTH * (drawn / r).powf(WIDTH_POWER)).min(WIDTH_MOST) * r;
            // Some islands are much wider for their length.
            let width = (width * (0.8 + 0.9 * d(1).powi(2))).min(WIDTH_MOST * r);
            // A short line is one island about as wide as the brush.
            let wide = SHORT_WIDTH.0 + (SHORT_WIDTH.1 - SHORT_WIDTH.0) * d(1);
            let wide = wide * r / ISLANDS_RIDGE;
            let width = width + (wide - width) * short;
            let mut len = drawn;
            if short > 0.0 {
                len = cut_length(drawn, s, length, r);
                len += (len.max(SHORT_ROUND * wide) - len) * short;
            }
            // The block steps to the side of the one before it.
            let last = slots.last().map(|s| s.block).filter(|_| d(2) < BESIDE);
            let mut side = match last {
                Some(last) => {
                    let side = if last.across.1 > 0.0 { -1.0 } else { 1.0 };
                    side * (last.width + width) * (0.55 + 0.35 * d(3))
                }
                None => 0.25 * width * (2.0 * d(3) - 1.0),
            };
            let start = match last {
                Some(last) => last.start + last.length * (0.45 + 0.4 * d(4)),
                // The island of a short line sits on its middle.
                None if k == 0 => s + (0.5 * (length - len) - s) * short,
                None => s,
            };
            // The block stays inside the reach of the brush.
            let room = (0.95 * r - width).max(0.0);
            side = side.clamp(-room, room);
            // Each block is a little oblique to the line.
            let skew = (2.0 * d(5) - 1.0) * 0.6 * width;
            slots.push(Slot {
                row: s,
                until: s.max(start) + drawn,
                block: Block {
                    start,
                    length: len,
                    across: (side - skew, side + skew),
                    width,
                    level: 0.0,
                    tilt: (2.0 * d(7) - 1.0) * 0.6,
                    top: None,
                    seed: hash(h, 9, 0, 0),
                },
                part: (0.3 + 0.7 * d(6).powf(0.8)) * (drawn / (LENGTH.1 * r)).powf(0.25),
                cut: 0.0,
                land: false,
            });
            // With much land, most blocks join the next block, so the
            // islands are long and follow the line, and some straits stay.
            let join = JOIN_MOST * smoothstep(JOIN_LAND.0, JOIN_LAND.1, self.spec.land);
            s = if d(10) < join {
                s.max(start + len) - JOIN_OVERLAP * len.min(r)
            } else {
                s.max(start + len) + GAP.0 * r + (GAP.1 - GAP.0) * r * d(8).powi(2)
            };
            k += 1;
        }
        // No long stretch of the chain is without land: in a stretch longer
        // than `EMPTY` brush radii, the largest shoal rises above the sea.
        let mut last_land = -0.2 * r;
        let mut best: Option<usize> = None;
        for i in 0..slots.len() {
            let b = &slots[i].block;
            let end = b.start + b.length;
            if slots[i].land {
                last_land = end;
                best = None;
                continue;
            }
            if best.is_none_or(|k| slots[k].part < slots[i].part) {
                best = Some(i);
            }
            if end - last_land > EMPTY * r
                && let Some(k) = best.take()
            {
                slots[k].land = true;
                last_land = slots[k].block.start + slots[k].block.length;
            }
        }
        slots
    }

    /// The blocks of the slots on the line, with their levels.
    fn blocks_of(&self, slots: &[Slot], short: f64, ended: bool) -> Vec<Block> {
        let (r, length) = (self.spec.ridge(), self.line.length());
        let mut blocks: Vec<Block> = Vec::new();
        let mut last_land = -0.2 * r;
        // The largest block and its size.
        let mut largest = (0, 0.0);
        for slot in slots.iter().filter(|s| s.row < length + 0.2 * r) {
            let mut b = slot.block;
            // A flow below the largest flow so far makes the block smaller.
            let flow = self
                .line
                .frame((b.start + 0.5 * b.length).clamp(0.0, length))
                .2;
            let most = self.line.most_flow(b.start + b.length).max(flow).max(1e-9);
            let part = slot.part * (flow / most);
            let end = b.start + b.length;
            // The last land before a long stretch with no land stays.
            let land = slot.land
                && (part > slot.cut || slot.part <= slot.cut || end - last_land > EMPTY * r);
            b.level = if land {
                let over = (part - slot.cut) / (1.0 - slot.cut).max(1e-9);
                ISLAND_LEVEL.0 + (ISLAND_LEVEL.1 - ISLAND_LEVEL.0) * over.max(0.0)
            } else {
                let under = (part / slot.cut.max(1e-9)).min(1.0);
                SHOAL_LEVEL.0 + (SHOAL_LEVEL.1 - SHOAL_LEVEL.0) * under
            };
            if land {
                last_land = end;
            } else {
                b.top = None;
            }
            // The end of the line cuts the length, and the width stays.
            if short == 0.0 {
                b.length = cut_length(b.length, slot.row, length, r);
            }
            if part > largest.1 {
                largest = (blocks.len(), part);
            }
            blocks.push(b);
        }
        // A line that ends before its first summit makes one of its largest
        // block.
        if ended
            && !blocks.iter().any(|b| b.top == Some(1.0))
            && let Some(b) = blocks.get_mut(largest.0)
        {
            if self.spec.land > 0.0 {
                b.level = ISLAND_LEVEL.1;
            }
            b.top = (b.level > 1.0).then_some(1.0);
        }
        blocks
    }

    /// The groups of islands of the erosion. The chain splits at each
    /// strait wider than `GROUP_GAP` brush radii, so each window is small.
    /// Each group owns the part of the line from the middle of the strait
    /// before it to the middle of the strait after it, and it changes only
    /// the ground of that part.
    fn groups(&self) -> Vec<Group> {
        let Some(chain) = &self.chain else {
            return Vec::new();
        };
        let r = self.spec.ridge();
        let length = self.line.length();
        let mut spans: Vec<(f64, f64)> = (chain.blocks.iter())
            .filter(|b| b.level > 1.0)
            .map(|b| (b.start.max(0.0), (b.start + b.length).min(length)))
            .filter(|(a, b)| a < b)
            .collect();
        spans.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut joined: Vec<(f64, f64)> = Vec::new();
        for (a, b) in spans {
            match joined.last_mut() {
                Some(last) if a < last.1 + GROUP_GAP * r => last.1 = last.1.max(b),
                _ => joined.push((a, b)),
            }
        }
        (0..joined.len())
            .map(|k| {
                let (a, b) = joined[k];
                let next = joined.get(k + 1);
                let own = (
                    if k == 0 {
                        f64::NEG_INFINITY
                    } else {
                        0.5 * (joined[k - 1].1 + a)
                    },
                    next.map_or(f64::INFINITY, |next| 0.5 * (b + next.0)),
                );
                let fixed = next.map_or(length, |next| next.0) < chain.fixed
                    && b + 0.3 * r < length.min(chain.fixed);
                let (a, b) = ((a - 0.3 * r).max(0.0), (b + 0.3 * r).min(length));
                let count = ((b - a) / (0.5 * r)).ceil().max(1.0) as usize;
                let circles = (0..=count)
                    .map(|i| {
                        (
                            self.line.at(a + (b - a) * i as f64 / count as f64),
                            (GROUP_RADIUS + SHORT_GROUP * chain.short) * r,
                        )
                    })
                    .collect();
                Group {
                    circles,
                    own,
                    fixed,
                }
            })
            .collect()
    }
}

/// The length of a block of length `drawn` with its row at `s`, on a line of
/// `length`.
fn cut_length(drawn: f64, s: f64, length: f64, r: f64) -> f64 {
    drawn.min(length + 0.4 * r - s).max(LENGTH.0 * r)
}

/// Raises the largest blocks of a stretch above the sea, until the `land`
/// part of the length is land. `missing` is the land that the stretches
/// before it do not have. On entry, the part of each slot is its size.
fn raise(slots: &mut [Slot], land: f64, missing: &mut f64) {
    let total: f64 = slots.iter().map(|s| s.block.length).sum();
    let mut order: Vec<usize> = (0..slots.len()).collect();
    order.sort_by(|&a, &b| slots[b].part.total_cmp(&slots[a].part).then(a.cmp(&b)));
    let most = slots.iter().map(|s| s.part).fold(0.0, f64::max).max(1e-9);
    let mut cut = 0.0;
    let mut sum = 0.0;
    for &i in &order {
        if land < 1.0 && sum >= land * total + *missing {
            cut = slots[i].part / most;
            break;
        }
        sum += slots[i].block.length;
    }
    *missing += land * total - sum;
    for s in slots {
        s.part /= most;
        s.cut = cut;
        s.land = s.part > cut;
    }
}

/// The islets of a line of `length`, scattered over the pedestal.
fn islets(seed: u32, r: f64, length: f64) -> Vec<Block> {
    let cell = ISLET_CELL * r;
    let mut islets = Vec::new();
    for c in 0..(length / cell).ceil() as u32 {
        let count = 2.0 * ISLETS * ISLET_CELL * unit(hash(c, seed, SALT_ISLET, 1));
        for i in 0..count.round() as u32 {
            let h = hash(i, hash(c, seed, SALT_ISLET, 2), SALT_ISLET, 0);
            let d = |j: u32| unit(hash(h, j, 0, 0));
            let radius = (ISLET_RADIUS.0 + (ISLET_RADIUS.1 - ISLET_RADIUS.0) * d(0).powi(2)) * r;
            let along = (f64::from(c) + d(1)) * cell;
            if along > length {
                continue;
            }
            let across = (2.0 * d(2) - 1.0) * PEDESTAL_IN * r;
            // Some islets stay under the sea.
            let level = ISLET_LEVEL.0 + (ISLET_LEVEL.1 - ISLET_LEVEL.0) * d(3);
            islets.push(Block {
                start: along - radius,
                length: 2.0 * radius,
                across: (across, across),
                width: radius,
                level,
                tilt: 0.0,
                top: None,
                seed: hash(h, 9, 0, 0),
            });
        }
    }
    islets
}

/// The massifs and the hills of each block above the sea. `height_m` is the
/// Height setting.
fn massifs_of(blocks: &[Block], r: f64, height_m: f64) -> Vec<Massif> {
    let mut massifs: Vec<Massif> = Vec::new();
    // The massifs sit anywhere on the island, at an angle to the line, with
    // lowland between them.
    for b in blocks.iter().filter(|b| b.level > 1.0) {
        let from = massifs.len();
        let d = |i: u32, j: u32| unit(hash(b.seed, i, j, SALT_MASSIF));
        let count = 1 + (MASSIFS * b.length / r * d(0, 0)).floor() as u32;
        for j in 1..=count {
            let t = 0.08 + 0.84 * d(j, 1);
            let center = b.across.0 + (b.across.1 - b.across.0) * t;
            let length =
                (MASSIF_LENGTH.0 + (MASSIF_LENGTH.1 - MASSIF_LENGTH.0) * d(j, 2).powi(2)) * r;
            let length = length
                .min(0.45 * b.length)
                .max(0.5 * b.width.min(MASSIF_LENGTH.0 * r));
            let angle = (2.0 * d(j, 3) - 1.0) * MASSIF_ANGLE;
            let raw = (0.3 + 0.7 * d(j, 4)) * (b.level - 1.0).max(0.05).sqrt();
            massifs.push(Massif {
                u: b.start + t * b.length,
                across: center + (2.0 * d(j, 5) - 1.0) * MASSIF_OFF * b.width,
                cos: angle.cos(),
                sin: angle.sin(),
                length,
                width: length * (MASSIF_WIDTH.0 + (MASSIF_WIDTH.1 - MASSIF_WIDTH.0) * d(j, 6)),
                height_m: raw,
                seed: hash(b.seed, j, 7, SALT_MASSIF),
            });
        }
        // The highest massif of the first summit has the height of the
        // setting.
        let of_block = &mut massifs[from..];
        let most = of_block.iter().map(|m| m.height_m).fold(0.0, f64::max);
        let scale = b.top.map_or(1.0 / RAW_MOST, |top| top / most);
        for m in of_block {
            m.height_m = (m.height_m * scale).min(1.0) * (height_m - LOWLAND_M);
        }
    }
    // Hill country: many small low groups of hills over each island, so
    // the land between the massifs is not flat.
    for b in blocks.iter().filter(|b| b.level > 1.0) {
        let d = |i: u32, j: u32| unit(hash(b.seed, i, j, SALT_HILLS));
        let count = (HILLS * b.length / r).round() as u32;
        for j in 0..count {
            let t = d(j, 1);
            let center = b.across.0 + (b.across.1 - b.across.0) * t;
            let length = (HILL_LENGTH.0 + (HILL_LENGTH.1 - HILL_LENGTH.0) * d(j, 2)) * r;
            let angle = (2.0 * d(j, 3) - 1.0) * 1.4;
            massifs.push(Massif {
                u: b.start + t * b.length,
                across: center + (2.0 * d(j, 5) - 1.0) * b.width,
                cos: angle.cos(),
                sin: angle.sin(),
                length,
                width: length * (0.4 + 0.5 * d(j, 6)),
                height_m: HILL_M.0 + (HILL_M.1 - HILL_M.0) * d(j, 4).powi(2),
                seed: hash(b.seed, j, 9, SALT_HILLS),
            });
        }
    }
    massifs
}

/// A group of islands of the erosion.
struct Group {
    /// The circles of its erode brushes.
    circles: Vec<(V3, f64)>,
    /// The part of the line that it changes, in radians along the line.
    own: (f64, f64),
    /// New points of the line do not change the group.
    fixed: bool,
}

/// The erode brushes of circles.
pub(crate) fn brushes_of(circles: &[(V3, f64)]) -> Vec<ErodeBrush> {
    (circles.iter())
        .map(|&(center, radius)| ErodeBrush {
            center,
            radius,
            hardness: 0.85,
            flow: 1.0,
        })
        .collect()
}

impl Chain {
    /// The hardness of the rock of the coast at unit direction `p`, from 0
    /// to 1, before the height adds to it. The smooth stretches of the coast
    /// have even rock, and the rough ones mix hard and soft rock.
    fn hardness(&self, p: V3, r: f64) -> f64 {
        hardness(p, r, self.seed)
    }

    /// The across place of the axis of the chain at `u` along the line.
    fn axis(&self, u: f64, r: f64) -> f64 {
        let n = |size: f64, b: u32| noise1(u / (size * r), SALT_BEND, b, self.seed).0;
        BEND * r * (0.7 * n(BEND_SIZE, 0) + 0.3 * n(0.4 * BEND_SIZE, 1))
    }

    /// The chain with only the blocks and the massifs that can reach the
    /// places from `u.0` to `u.1` along the line. Between these places, it
    /// has the heights of the whole chain.
    fn part(&self, u: (f64, f64), r: f64) -> Chain {
        let wide = (1.6 * WARP + REACH * self.short) * r;
        let (from, to) = (u.0 - wide, u.1 + wide);
        let blocks = (self.blocks.iter())
            .filter(|b| b.start - 0.2 * b.length <= to && b.start + 1.2 * b.length >= from);
        let massifs = (self.massifs.iter()).filter(|m| {
            let reach = 1.01 * FOOTHILLS * m.length;
            m.u - reach <= to && m.u + reach >= from
        });
        Chain {
            blocks: blocks.copied().collect(),
            massifs: massifs.copied().collect(),
            ..*self
        }
    }

    /// The level of a texel at unit direction `p` with level `start` from
    /// before the stroke and place `at` on the line.
    fn level_of(&self, start: u16, at: LinePoint, p: V3, spec: &Islands) -> u16 {
        let old_m = self.elevation.meters(start);
        let m = self.height_m(at, p, old_m, spec.ridge(), spec.height_m);
        let level = self.elevation.level(m);
        let limits = spec.limits;
        if level > start && limits.holds(f64::from(start)) {
            level.min(limits.ceiling).max(start)
        } else {
            start
        }
    }

    /// The height in meters from sea level at a place on the line, with
    /// `old_m` the ground from before the stroke, at unit direction `p`.
    fn height_m(&self, at: LinePoint, p: V3, old_m: f64, r: f64, height: f64) -> f64 {
        let rough_part = rough_part(p, r, self.seed);
        // A warp bends the outlines. Its small part is only on the rough
        // stretches.
        let w = noise3(scale(p, 1.0 / (WARP_SIZE * r)), self.seed ^ SALT_WARP);
        let w2 = noise3(
            scale(p, 1.0 / (0.3 * WARP_SIZE * r)),
            self.seed ^ SALT_WARP ^ 1,
        );
        let small = 0.5 * rough_part;
        // The chain of a short line reaches past the ends of the line, so
        // its island is round.
        let ext = self.short * SHORT_PAST * r;
        let beyond = if at.u < 0.5 * self.length {
            -at.past
        } else {
            at.past
        };
        let u = at.u + beyond * self.short + WARP * r * (w[0] + small * w2[0]);
        let across = at.across + WARP * r * (w[1] + small * w2[1]) - self.axis(at.u, r);
        let end =
            smoothstep(-ext, 0.6 * r, at.end) * (1.0 - smoothstep(ext, ext + 0.5 * r, at.past));

        // The pedestal under the chain.
        let out = across.abs() / r;
        // The flanks of the ridge are steep at the top and gentle at the
        // foot.
        // The crest and the flanks change their width along the chain.
        let wide = 1.0 + 0.35 * noise1(at.u / (1.7 * r), SALT_SILL, 1, self.seed).0;
        let out = out / wide;
        let x = ((out - PEDESTAL_IN) / (PEDESTAL_OUT - PEDESTAL_IN)).clamp(0.0, 1.0);
        // Nothing changes near the reach of the brush.
        let edge = 1.0 - smoothstep(PEDESTAL_OUT, REACH - 0.05, at.across.abs() / r);
        if edge <= 0.0 {
            return old_m;
        }
        let part = (1.0 - x).powf(2.2) * end * edge;
        // The depth of the crest changes along the chain and across it, in
        // patches.
        let pedestal = || {
            if part <= 0.0 {
                return old_m;
            }
            let along = noise1(at.u / (SILL_SIZE * r), SALT_SILL, 0, self.seed).0;
            let sill = sill_m(along, p, r, self.seed);
            pedestal_m(old_m, sill, part, p, r, self.seed)
        };

        // The footprint of the islands: a soft maximum of the blocks, with a
        // smooth noise that gives the outlines bays and peninsulas. The coast
        // is where the footprint is 1.
        let mut f: f64 = 0.0;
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
            let width = b.width * (1.0 + lobes) * (0.3 + 0.7 * taper.sqrt());
            let mut x = (across - center) / width.max(1e-9);
            x *= if x > 0.0 { 1.0 + b.tilt } else { 1.0 - b.tilt };
            let shape = bump(x).sqrt() * taper.sqrt();
            f = soft_max(f, b.level * shape, 0.08);
        }
        let f = outline(f, p, r, self.seed, rough_part);

        // The massifs, near and on the land. A massif sets how high its
        // ground can rise, and ridged noise along its axis gives the crests,
        // the spurs, and the valleys between them. Its foothills reach past
        // its outline and break up into low ridges.
        // A massif can reach the coast, and there the coast is steep.
        let coast = smoothstep(0.85, 1.08, f);
        let mountains = if coast > 0.0 {
            massifs_m(&self.massifs, self.massif_reach, u, across, r, height) * coast
        } else {
            0.0
        };

        let top = surface_m(f, mountains, pedestal, p, r, self.seed);
        old_m + (top - old_m).max(0.0) * edge
    }
}

/// The part of the coast at unit direction `p` that is rough, from 0 to 1.
/// The roughness of the coast changes slowly: most of the coast is smooth,
/// and some stretches are rough. `r` is the half-width of the pedestal.
pub(crate) fn rough_part(p: V3, r: f64, seed: u32) -> f64 {
    let patch = rough(p, ROUGH_SIZE * r, seed ^ SALT_ROUGH, 2, false);
    smoothstep(ROUGH_FROM, ROUGH_FROM + 0.35, patch)
}

/// The hardness of the rock of the coast at unit direction `p`, from 0 to
/// 1, before the height adds to it. The smooth stretches of the coast have
/// even rock, and the rough ones mix hard and soft rock.
pub(crate) fn hardness(p: V3, r: f64, seed: u32) -> f64 {
    let rough_part = rough_part(p, r, seed);
    // A mild mix of rock everywhere gives the coast its bays, and a strong
    // small mix on the rough stretches gives coves and stacks.
    let bays = rough(p, HARD_SIZE * r, seed ^ SALT_HARD, 3, false);
    let coves = rough(p, 0.3 * HARD_SIZE * r, seed ^ SALT_HARD ^ 5, 3, false);
    // The rock is in patches that are clearly hard or clearly soft.
    let patches = smoothstep(-0.12, 0.12, bays + rough_part * coves);
    let contrast = HARD_MIX * (0.5 + 0.5 * rough_part);
    let rock = 0.08 + 0.9 * patches;
    (HARD_BASE + (rock - HARD_BASE) * contrast).clamp(0.0, 1.0)
}

/// The depth of the crest of the pedestal at unit direction `p`, in
/// meters. `along` from -1 to 1 is a slow noise along the chain, and
/// patches across it change the depth more.
pub(crate) fn sill_m(along: f64, p: V3, r: f64, seed: u32) -> f64 {
    let patches = rough(p, 0.6 * r, seed ^ SALT_SILL ^ 2, 3, false);
    SILL_M.0 + (SILL_M.1 - SILL_M.0) * smoothstep(-0.6, 0.6, 0.6 * along + 1.2 * patches)
}

/// The pedestal at a `part` of the way from the ground `old_m` to the
/// crest `sill`, in meters. It only rises, and it has a low relief, so no
/// part of it is flat.
pub(crate) fn pedestal_m(old_m: f64, sill: f64, part: f64, p: V3, r: f64, seed: u32) -> f64 {
    let mut pedestal = old_m.max(old_m + (sill - old_m) * part);
    let rise = pedestal - old_m;
    if rise > 0.0 {
        pedestal += 0.25 * rise * fractal_with(p, 0.35 * r, seed ^ SALT_SILL, 4, 1);
    }
    pedestal
}

/// The footprint where the noise of the outline begins.
pub(crate) const OUTLINE_FROM: f64 = 0.05;

/// The footprint `f` with a noise that gives the outlines bays and
/// peninsulas. The coast is where the footprint is 1.
pub(crate) fn outline(f: f64, p: V3, r: f64, seed: u32, rough_part: f64) -> f64 {
    if f <= OUTLINE_FROM {
        return f;
    }
    // The large sizes are everywhere, and the small ones only on the
    // rough stretches.
    // Cells with straight edges give the outline straight stretches
    // that meet at corners, as faults give real coasts.
    let large = 0.25 * rough(p, OUTLINE_SIZE * r, seed ^ SALT_OUTLINE, 1, false)
        + 0.55 * cells(p, CELL_SIZE.0 * r, seed ^ SALT_CELLS)
        + 0.3 * cells(p, CELL_SIZE.1 * r, seed ^ SALT_CELLS ^ 1);
    let fine = rough(
        p,
        0.25 * OUTLINE_SIZE * r,
        seed ^ SALT_OUTLINE ^ 9,
        6,
        false,
    );
    let n = large + 0.75 * rough_part * fine;
    f + OUTLINE * n * smoothstep(OUTLINE_FROM, 0.6, f)
}

/// The height of the massifs at the place `(u, across)` of their frame, in
/// meters above the lowland. `massifs` are by `u`, and `reach` is the
/// longest reach of a massif along `u`. A massif sets how high its ground
/// can rise, and ridged noise along its axis gives the crests, the spurs,
/// and the valleys between them. Its foothills reach past its outline and
/// break up into low ridges.
pub(crate) fn massifs_m(
    massifs: &[Massif],
    reach: f64,
    u: f64,
    across: f64,
    r: f64,
    height: f64,
) -> f64 {
    let mut mountains: f64 = 0.0;
    let first = massifs.partition_point(|m| m.u < u - reach);
    for m in &massifs[first..] {
        if m.u > u + reach {
            break;
        }
        let (du, da) = (u - m.u, across - m.across);
        let along = du * m.cos + da * m.sin;
        let side = da * m.cos - du * m.sin;
        let q = ((along / m.length).powi(2) + (side / m.width).powi(2)).sqrt();
        if q >= FOOTHILLS {
            continue;
        }
        let reach = 0.8 * bump(q).powf(0.6) + 0.2 * bump(q / FOOTHILLS);
        let spacing = RIDGE_SPACING * r;
        let crests = ridged(along / (GRAIN * spacing), side / spacing, m.seed);
        let e = m.height_m * reach * (0.2 + crests);
        mountains = soft_max(mountains, e, 0.03 * height);
    }
    mountains
}

/// The footprint where the lumps of the lowland begin.
const LUMPS_FROM: f64 = 1.05;

/// The ground at unit direction `p` from a footprint `f`, the `mountains`
/// on it, and the `pedestal` under the sea, in meters.
pub(crate) fn surface_m(
    f: f64,
    mountains: f64,
    pedestal: impl FnOnce() -> f64,
    p: V3,
    r: f64,
    seed: u32,
) -> f64 {
    if f >= 1.0 {
        // A coastal plain that rises slowly inland, and the massifs on it.
        let plain = 3.0 + (LOWLAND_M - 3.0) * ((f - 1.0) / LOWLAND_RISE).clamp(0.0, 1.0).powf(1.3);
        // The lumps grow inland, so they do not break up the coast.
        let inland = smoothstep(LUMPS_FROM, 1.35, f);
        let lumps = if inland > 0.0 {
            0.25 * LOWLAND_M * fractal_with(p, 0.12 * r, seed ^ SALT_RELIEF ^ 7, 4, 0)
        } else {
            0.0
        };
        return plain + lumps.max(-0.5 * plain) * inland + mountains;
    }
    // Under the sea, the footprint rises from the pedestal to the coast, so a
    // shoal block is a bank. A massif near the coast rises out of the water.
    // The shallow water around the islands changes its width along the
    // coast, and gullies cut its outer slope.
    let wide = || (1.6 * rough(p, SHELF_SIZE * r, seed ^ SALT_SHELF, 3, false)).clamp(-1.0, 1.0);
    let gully = || {
        let line = rough(p, GULLY_SIZE * r, seed ^ SALT_SHELF ^ 1, 3, true);
        smoothstep(0.45, 0.85, line)
    };
    let pedestal = pedestal();
    pedestal + (-2.0 - pedestal) * shore(f, wide, gully) + mountains.max(0.0)
}

/// The part of the way from the pedestal to the coast at a footprint `f`:
/// the sea floor rises near the coast, so the shallow water is narrow.
///
/// `wide` from -1 to 1 makes the shallow water narrower or wider, and
/// `gully` from 0 to 1 cuts a gully into the slope below it.
fn shore(f: f64, wide: impl FnOnce() -> f64, gully: impl FnOnce() -> f64) -> f64 {
    let flat = 0.35 * f.clamp(0.0, 1.0);
    if f <= SHORE_FROM - SHORE_WIDE {
        return flat;
    }
    let from = SHORE_FROM - SHORE_WIDE * wide();
    // With `from` at 1 or more, the shallow water has no width.
    let x = if from < 1.0 {
        smoothstep(from, 1.0, f)
    } else {
        0.0
    };
    if x <= 0.0 {
        return flat;
    }
    let band = 4.0 * x * (1.0 - x);
    flat + 0.65 * x * x * (1.0 - GULLY * band * gully())
}

/// Ridged multifractal noise at a point of a plane, from 0 to about 1
/// (Musgrave 1994). Each octave folds the noise at zero, so it has sharp
/// crests, and the high parts of an octave weigh the next octave more, so
/// the valleys stay smooth and the crests get detail.
fn ridged(x: f64, y: f64, seed: u32) -> f64 {
    // A warp, so the crests are not straight.
    let w = noise3([0.5 * x, 0.5 * y, 0.37], seed ^ SALT_WARP);
    let (x, y) = (x + 0.45 * w[0], y + 0.45 * w[1]);
    let mut sum = 0.0;
    let mut total = 0.0;
    let mut weight: f64 = 1.0;
    let mut f = 1.0;
    let mut amount = 1.0;
    for i in 0..RIDGE_OCTAVES {
        let n = noise3x(
            [x * f, y * f, 0.71 * f64::from(i as u32)],
            seed.wrapping_add(i as u32),
        );
        let signal = (1.0 - n.abs()).powi(2) * weight;
        weight = (2.0 * signal).clamp(0.0, 1.0);
        sum += signal * amount;
        total += amount;
        f *= 2.1;
        amount *= 0.55;
    }
    sum / total * 1.6
}

/// A smooth maximum of two numbers, with a rounding of `k`.
fn soft_max(a: f64, b: f64, k: f64) -> f64 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b * h + a * (1.0 - h) + k * h * (1.0 - h)
}

/// Noise of `octaves` octaves from features of `size`, from about -1 to 1,
/// with more weight in the small octaves than `fractal_with` gives them, so
/// a coast is rough at each size. With `folded`, each octave folds at zero,
/// which gives narrow inlets and sharp points.
fn rough(p: V3, size: f64, seed: u32, octaves: usize, folded: bool) -> f64 {
    let mut sum = 0.0;
    let mut total = 0.0;
    let mut amount = 1.0;
    let mut size = size;
    for i in 0..octaves {
        // Each octave turns, so the octaves do not line up, and the steps
        // between them are not exactly two.
        let q = turn(scale(p, 1.0 / size), i);
        let n = gradient(q, seed.wrapping_add(i as u32));
        let v = if folded { 1.0 - 2.0 * n.abs() } else { n };
        sum += amount * v;
        total += amount;
        amount *= 0.62;
        size *= 0.47;
    }
    sum / total
}

/// The cells of `cells` around a place, the nearest ones first: 0, 1, and 2
/// are the cell before, at, and after the cell of the place on an axis.
const CELLS_NEAR: [[u8; 3]; 27] = {
    let mut near = [[1; 3]; 27];
    let (mut count, mut away) = (0, 0);
    while away <= 3 {
        let mut k = 0;
        while k < 27 {
            let cell = [k % 3, k / 3 % 3, k / 9];
            let off = (cell[0] != 1) as u8 + (cell[1] != 1) as u8 + (cell[2] != 1) as u8;
            if off == away {
                near[count] = cell;
                count += 1;
            }
            k += 1;
        }
        away += 1;
    }
    near
};

/// Cellular noise at a point, from -1 to 1. Space splits into the cells of
/// the nearest of seeded points (Voronoi cells), and each cell has a seeded
/// value. The value blends to that of the next cell over a narrow band at
/// the edge, and the edges are straight.
fn cells(p: V3, size: f64, seed: u32) -> f64 {
    let q = scale(p, 1.0 / size);
    let base = q.map(floor);
    // The square of the distance along each axis to the cells before, at,
    // and after the cell of the place. The place in a cell is not nearer.
    let gaps = [0, 1, 2].map(|k| {
        let t = q[k] - base[k];
        [t * t, 0.0, (1.0 - t) * (1.0 - t)]
    });
    let base = base.map(|c| c as i32);
    // The squares of the two shortest distances, and the hash of the cell.
    let mut best = (f64::INFINITY, 0);
    let mut next = (f64::INFINITY, 0);
    for [dx, dy, dz] in CELLS_NEAR {
        let gap = gaps[0][dx as usize] + gaps[1][dy as usize] + gaps[2][dz as usize];
        // The part is larger than the rounding.
        if gap * (1.0 - 1e-9) > next.0 {
            continue;
        }
        let cell = [dx, dy, dz].map(|d| i32::from(d) - 1);
        let [cx, cy, cz] = [0, 1, 2].map(|k| base[k] + cell[k]);
        let h = hash(cx as u32, cy as u32, cz as u32, seed);
        let point = [
            f64::from(cx) + unit(h),
            f64::from(cy) + unit(hash(h, 1, 0, 0)),
            f64::from(cz) + unit(hash(h, 2, 0, 0)),
        ];
        let d = (0..3).map(|k| (q[k] - point[k]).powi(2)).sum::<f64>();
        if d < best.0 {
            next = best;
            best = (d, h);
        } else if d < next.0 {
            next = (d, h);
        }
    }
    let [best, next] = [best, next].map(|(d, h)| (d.sqrt(), 2.0 * unit(hash(h, 3, 0, 0)) - 1.0));
    // Half of the difference of the two distances is near the distance to
    // the edge between the two cells.
    let edge = 0.5 * (next.0 - best.0);
    let k = 0.5 * (1.0 - smoothstep(0.0, CELL_EDGE, edge));
    best.1 + (next.1 - best.1) * k
}

/// The most octaves of `rough`.
const TURNS_MOST: usize = 8;

/// A point turned about a seeded axis by an angle that changes with `k`.
fn turn(p: V3, k: usize) -> V3 {
    static TURNS: LazyLock<[(f64, f64); TURNS_MOST]> =
        LazyLock::new(|| std::array::from_fn(|k| (0.9 + 1.3 * k as f64).sin_cos()));
    let (s, c) = TURNS[k];
    // About the axis (1, 1, 1) / sqrt(3), with the formula of Rodrigues.
    let n = [0.577_350_269_189_625_8; 3];
    let d = n[0] * p[0] + n[1] * p[1] + n[2] * p[2];
    let x = [
        n[1] * p[2] - n[2] * p[1],
        n[2] * p[0] - n[0] * p[2],
        n[0] * p[1] - n[1] * p[0],
    ];
    [0, 1, 2].map(|i| p[i] * c + x[i] * s + n[i] * d * (1.0 - c))
}

/// Gradient noise at a point, from about -1 to 1 (Perlin 2002). Each
/// lattice point has a gradient of the 12 directions to the middles of the
/// edges of a cube, and a quintic curve joins the 8 lattice points around
/// the point. Its features are less round than those of `noise3`.
pub(crate) fn gradient(p: V3, seed: u32) -> f64 {
    const DIRS: [[f64; 3]; 12] = [
        [1.0, 1.0, 0.0],
        [-1.0, 1.0, 0.0],
        [1.0, -1.0, 0.0],
        [-1.0, -1.0, 0.0],
        [1.0, 0.0, 1.0],
        [-1.0, 0.0, 1.0],
        [1.0, 0.0, -1.0],
        [-1.0, 0.0, -1.0],
        [0.0, 1.0, 1.0],
        [0.0, -1.0, 1.0],
        [0.0, 1.0, -1.0],
        [0.0, -1.0, -1.0],
    ];
    let cell = p.map(floor);
    let [ix, iy, iz] = cell.map(|c| c as i32 as u32);
    let t = [0, 1, 2].map(|k| p[k] - cell[k]);
    let fade = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let [fx, fy, fz] = t.map(fade);
    let corner = |dx: u32, dy: u32, dz: u32| {
        let h = hash(
            ix.wrapping_add(dx),
            iy.wrapping_add(dy),
            iz.wrapping_add(dz),
            seed,
        );
        let g = DIRS[(h % 12) as usize];
        let d = [
            t[0] - f64::from(dx),
            t[1] - f64::from(dy),
            t[2] - f64::from(dz),
        ];
        g[0] * d[0] + g[1] * d[1] + g[2] * d[2]
    };
    let lerp = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let x00 = lerp(corner(0, 0, 0), corner(1, 0, 0), fx);
    let x10 = lerp(corner(0, 1, 0), corner(1, 1, 0), fx);
    let x01 = lerp(corner(0, 0, 1), corner(1, 0, 1), fx);
    let x11 = lerp(corner(0, 1, 1), corner(1, 1, 1), fx);
    lerp(lerp(x00, x10, fy), lerp(x01, x11, fy), fz)
}

/// Noise of `octaves` octaves from features of `size`, with the first
/// `ridged` octaves ridged.
pub(crate) fn fractal_with(p: V3, size: f64, seed: u32, octaves: usize, ridged: usize) -> f64 {
    let mut sum = 0.0;
    let mut amount = 0.5;
    let mut size = size;
    for i in 0..octaves {
        let n = noise3x(scale(p, 1.0 / size), seed.wrapping_add(i as u32));
        let v = if i < ridged { 0.6 - 1.2 * n.abs() } else { n };
        sum += amount * v;
        amount *= 0.5;
        size *= 0.5;
    }
    sum
}

/// The settings of `erode_and_shape`.
pub(crate) struct Shaping {
    pub elevation: Elevation,
    pub limits: Limits,
    /// The half-width of the pedestal, in radians.
    pub r: f64,
    pub world_km: f64,
    /// The scale of the widths of the coast, with 1 for a brush radius of
    /// `ISLANDS_RADIUS_KM`.
    pub size: f64,
}

/// Erodes laid islands and shapes their coasts. `erosion` holds the cells of
/// the laid ground, and `before` the cells of the same window from before the
/// stroke. `ISLANDS_ERODE_STEPS` steps cut valleys into the islands, down to
/// sea level. Then the waves and the sediment shape the coasts. `amount` from
/// 0 to 1 sets the rate of the rivers. Only the cells that the brush raised
/// change. Returns the drops: the laid levels minus the shaped levels.
/// `place` gives for a unit direction whether the cell is the brush's to
/// change and the hardness of its rock, or `None` for a cell that is not.
pub(crate) fn erode_and_shape(
    erosion: &mut Erosion,
    before: &WindowHeights,
    brushes: &[ErodeBrush],
    shaping: Shaping,
    amount: f64,
    place: impl Fn(V3) -> Option<(bool, f64)> + Sync,
) -> ErodeStep {
    erode_cells(erosion, before, brushes, shaping, amount, place, false)
}

/// `erode_and_shape`. With `land_only`, the water leaves the land at the open
/// sea and does not go on over the sea floor. The drops are nearly the same,
/// and the work is that of the land.
fn erode_cells(
    erosion: &mut Erosion,
    before: &WindowHeights,
    brushes: &[ErodeBrush],
    shaping: Shaping,
    amount: f64,
    place: impl Fn(V3) -> Option<(bool, f64)> + Sync,
    land_only: bool,
) -> ErodeStep {
    let Shaping {
        elevation,
        limits,
        r,
        world_km,
        size,
    } = shaping;
    assert_eq!(before.levels.len(), erosion.levels().len(), "the cells");
    // The cells that the chain did not raise keep their levels.
    let old: Vec<bool> = (erosion.levels().iter().zip(&before.levels))
        .map(|(&laid, &start)| laid <= start)
        .collect();
    // Whether each cell is on the part of the line of the group, and the
    // hardness of its rock.
    let places = erosion.cells_under_with(brushes, |_| true, &place);
    let lifted = erosion.levels().to_vec();
    // The rivers cut down to the sea of the ice age and no lower.
    let low = elevation.level(LOWSTAND_M);
    erosion.set_limits(Limits {
        floor: limits.floor.max(low),
        ..limits
    });
    if amount > 0.0 {
        let cells = r / erosion.cell_angle();
        let rate = amount * ISLANDS_ERODE_RATE * (cells / 16.0).sqrt();
        // After each step, the old ground goes back up, so no river cuts it.
        let rate = rate / ISLANDS_ERODE_STEPS as f64;
        let mut fixed = old.clone();
        if land_only {
            let sea: Vec<bool> = lifted.iter().map(|&l| l < low).collect();
            for (fixed, open) in fixed.iter_mut().zip(open_sea(&sea, erosion.side())) {
                *fixed |= open;
            }
        }
        erosion.cut_steps(brushes, rate, ISLANDS_ERODE_STEPS, &fixed);
    }
    let eroded = erosion.levels().to_vec();
    let cell_km = erosion.cell_angle() * world_km;
    let hard: Vec<f64> = places.iter().map(|p| p.map_or(1.0, |(_, h)| h)).collect();
    let mut shaped = coasts(
        &lifted,
        &eroded,
        &hard,
        &old,
        erosion.side(),
        cell_km,
        size,
        elevation,
    );
    for (i, level) in shaped.iter_mut().enumerate() {
        if old[i] || !places[i].is_some_and(|(own, _)| own) {
            *level = lifted[i];
        }
    }
    erosion.set_limits(limits);
    erosion.drops_since_to(&lifted, &shaped, brushes)
}

/// Runs `ISLANDS_FINE_STEPS` erode steps on the cells of eroded islands,
/// with the rate that `erode_and_shape` gives its steps together, and returns the drops from the eroded
/// levels. `laid` holds the cells with the islands laid on the ground, and
/// `before` the cells from before the stroke. Only the cells that the
/// islands raised and that are the brush's to change can change.
#[allow(clippy::too_many_arguments)]
pub(crate) fn refine(
    erosion: &mut Erosion,
    before: &WindowHeights,
    laid: &WindowHeights,
    brushes: &[ErodeBrush],
    shaping: Shaping,
    amount: f64,
    place: impl Fn(V3) -> Option<(bool, f64)> + Sync,
) -> ErodeStep {
    refine_cells(
        erosion, before, laid, brushes, shaping, amount, place, false,
    )
}

/// `refine`, with `land_only` as `erode_cells` has it.
#[allow(clippy::too_many_arguments)]
fn refine_cells(
    erosion: &mut Erosion,
    before: &WindowHeights,
    laid: &WindowHeights,
    brushes: &[ErodeBrush],
    shaping: Shaping,
    amount: f64,
    place: impl Fn(V3) -> Option<(bool, f64)> + Sync,
    land_only: bool,
) -> ErodeStep {
    let start = erosion.levels().to_vec();
    if amount <= 0.0 {
        return erosion.drops_since(&start, brushes);
    }
    let low = shaping.elevation.level(LOWSTAND_M);
    let raised =
        |i: usize| laid.levels[i] > before.levels[i] && !(land_only && erosion.levels()[i] < low);
    let own = erosion.cells_under_with(brushes, raised, |dir| Some(place(dir)?.0));
    let fixed: Vec<bool> = own.into_iter().map(|own| own != Some(true)).collect();
    erosion.set_limits(Limits {
        floor: shaping.limits.floor.max(low),
        ..shaping.limits
    });
    let cells = shaping.r / erosion.cell_angle();
    let rate = amount * ISLANDS_ERODE_RATE * (cells / 16.0).sqrt() / ISLANDS_FINE_STEPS as f64;
    erosion.cut_steps(brushes, rate, ISLANDS_FINE_STEPS, &fixed);
    erosion.set_limits(shaping.limits);
    erosion.drops_since(&start, brushes)
}

/// The levels of the cells after the sea of now drowns the eroded ground
/// and the waves and the sediment shape its coasts. `lifted` are the levels
/// of the blocks and `eroded` the levels after the rivers, on a square of
/// `side` cells of `cell_km`. The waves do not wear the `old` cells. `size`
/// scales the widths of the coast, with 1 for a chain of brush radius
/// `ISLANDS_RADIUS_KM`. No cell goes above its level in `lifted`.
#[allow(clippy::too_many_arguments)]
fn coasts(
    lifted: &[u16],
    eroded: &[u16],
    hard: &[f64],
    old: &[bool],
    side: usize,
    cell_km: f64,
    size: f64,
    elevation: Elevation,
) -> Vec<u16> {
    let eroded_m: Vec<f64> = eroded.iter().map(|&l| elevation.meters(l)).collect();
    let mut m = eroded_m.clone();
    let cap: Vec<f64> = lifted.iter().map(|&l| elevation.meters(l)).collect();
    let sea_level = elevation.sea_level();
    let mut sea: Vec<bool> = eroded.iter().map(|&l| u32::from(l) < sea_level).collect();
    // A hollow under the sea level that does not reach the open sea fills
    // with sediment to a low plain.
    let open = open_sea(&sea, side);
    for i in 0..m.len() {
        if sea[i] && !open[i] && cap[i] > 1.0 {
            m[i] = 1.0;
            sea[i] = false;
        }
    }
    // The distance of each sea cell to the land, and of each land cell to
    // the sea, in kilometers.
    waves(&mut m, &mut sea, &cap, hard, old, side, cell_km, size);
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
            // The shelf is wide where the coast is sheltered and narrow
            // where it is open.
            // It is also wide off soft rock and narrow off hard rock.
            let soft = 1.0 - hard[i];
            let shelf_km =
                shelf_km * (0.15 + 2.2 * (1.0 - exposure[i]).powi(2)) * (0.3 + 1.4 * soft);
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
            if h < BEACH_M && e < SHELTERED && d < BEACH_KM * size.sqrt() {
                // A sheltered low coast gets a beach plain.
                let k = smoothstep(0.0, BEACH_KM * size.sqrt(), d);
                h.min(1.5 + (h - 1.5) * (0.25 + 0.75 * k))
            } else {
                h
            }
        };
        out.push(shaped.min(cap));
    }
    // The change of the coast spreads over a few cells, so the new coast
    // follows a smooth line and not the edges of the cells.
    let change: Vec<f64> = (0..out.len()).map(|i| out[i] - eroded_m[i]).collect();
    let change = blur(&change, side);
    (0..out.len())
        .map(|i| {
            let m = (eroded_m[i] + change[i]).min(cap[i]);
            elevation.level(m).min(lifted[i])
        })
        .collect()
}

/// A blur of a square of `side` cells with weights 1, 2, 1 on each axis,
/// `BLUR_PASSES` times.
fn blur(v: &[f64], side: usize) -> Vec<f64> {
    let pass = |v: &[f64], dx: usize, dy: usize| -> Vec<f64> {
        (0..v.len())
            .map(|i| {
                let (x, y) = (i % side, i / side);
                let a = if x >= dx && y >= dy {
                    v[i - dx - dy * side]
                } else {
                    v[i]
                };
                let b = if x + dx < side && y + dy < side {
                    v[i + dx + dy * side]
                } else {
                    v[i]
                };
                0.25 * a + 0.5 * v[i] + 0.25 * b
            })
            .collect()
    };
    let mut v = v.to_vec();
    for _ in 0..BLUR_PASSES {
        v = pass(&v, 1, 0);
        v = pass(&v, 0, 1);
    }
    v
}

/// Wears the coast with waves. On each of `WAVE_STEPS` steps, each land
/// cell next to the sea wears by the wave energy that reaches it, from its
/// exposure to the open sea, times the softness of its rock. A cell that
/// wears through becomes a shallow platform under the sea. Exposed points
/// wear fastest and sheltered bays slowest, so soft rock between hard
/// points wears into bays, hard rock stays as headlands and stacks, and
/// even rock wears to smooth arcs. `cap` is the height of each cell before
/// the rivers, in meters, and high ground is harder. The `old` cells do not
/// wear.
#[allow(clippy::too_many_arguments)]
fn waves(
    m: &mut [f64],
    sea: &mut [bool],
    cap: &[f64],
    hard: &[f64],
    old: &[bool],
    side: usize,
    cell_km: f64,
    size: f64,
) {
    let reach = (WAVE_REACH_KM * size.sqrt() / cell_km).max(2.0);
    // The wear of a step, as a part of a cell, for fully soft rock in full
    // energy.
    let rate = WAVE_KM * size.sqrt() / (WAVE_STEPS as f64 * cell_km);
    let rock: Vec<f64> = (hard.iter().zip(cap))
        .map(|(&h, &c)| (h + HEIGHT_HARD * smoothstep(50.0, 800.0, c)).clamp(0.0, 1.0))
        .collect();
    let mut worn = vec![0.0f64; m.len()];
    let mut open = SeaCount::new(sea, side);
    let reach = reach.round() as i64;
    for step in 0..WAVE_STEPS {
        let mut through = Vec::new();
        for y in 1..side.saturating_sub(1) {
            for x in 1..side - 1 {
                let i = y * side + x;
                if sea[i] || old[i] {
                    continue;
                }
                let by_sea = sea[i - 1] || sea[i + 1] || sea[i - side] || sea[i + side];
                if !by_sea {
                    continue;
                }
                let energy = smoothstep(WAVE_EXPOSURE.0, WAVE_EXPOSURE.1, open.part(x, y, reach));
                let soft = (1.0 - rock[i]).powf(2.5);
                worn[i] += rate * energy * soft;
                if worn[i] >= 1.0 {
                    through.push(i);
                }
            }
        }
        // The cells are in row order.
        let from = through.first().map_or(side, |i| i / side);
        for i in through {
            sea[i] = true;
            // The platform is deeper where the waves wore through earlier,
            // so it slopes down from the coast.
            let age = (WAVE_STEPS - step) as f64 / WAVE_STEPS as f64;
            m[i] = WAVE_PLATFORM_M * (1.0 + 5.0 * age);
        }
        open.update(sea, from);
    }
}

/// The sea cells that the sea at the edge of a square of `side` cells
/// reaches.
fn open_sea(sea: &[bool], side: usize) -> Vec<bool> {
    let mut open = vec![false; sea.len()];
    let mut stack: Vec<usize> = (0..side)
        .flat_map(|k| [k, (side - 1) * side + k, k * side, k * side + side - 1])
        .filter(|&i| sea[i])
        .collect();
    while let Some(i) = stack.pop() {
        if open[i] {
            continue;
        }
        open[i] = true;
        let (x, y) = (i % side, i / side);
        if x > 0 && sea[i - 1] && !open[i - 1] {
            stack.push(i - 1);
        }
        if x + 1 < side && sea[i + 1] && !open[i + 1] {
            stack.push(i + 1);
        }
        if y > 0 && sea[i - side] && !open[i - side] {
            stack.push(i - side);
        }
        if y + 1 < side && sea[i + side] && !open[i + side] {
            stack.push(i + side);
        }
    }
    open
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
    let open = SeaCount::new(sea, side);
    let r = radius.round() as i64;
    let cells = (0..side).flat_map(|y| (0..side).map(move |x| (x, y)));
    cells.map(|(x, y)| open.part(x, y, r)).collect()
}

/// The number of sea cells before each cell of a square, as a table of
/// sums.
struct SeaCount {
    side: usize,
    sum: Vec<u32>,
}

impl SeaCount {
    fn new(sea: &[bool], side: usize) -> SeaCount {
        let n = side + 1;
        let mut count = SeaCount {
            side,
            sum: vec![0; n * n],
        };
        count.update(sea, 0);
        count
    }

    /// Counts again from row `from` on, after a change of the `sea` there.
    fn update(&mut self, sea: &[bool], from: usize) {
        let n = self.side + 1;
        for y in from..self.side {
            let (above, row) = self.sum[y * n..(y + 2) * n].split_at_mut(n);
            let mut count = 0;
            for (x, &sea) in sea[y * self.side..][..self.side].iter().enumerate() {
                count += u32::from(sea);
                row[x + 1] = above[x + 1] + count;
            }
        }
    }

    /// The part of the cells that are sea in a square of `r` cells around a
    /// cell.
    fn part(&self, x: usize, y: usize, r: i64) -> f64 {
        let (n, s) = (self.side + 1, self.side as i64);
        let (x, y) = (x as i64, y as i64);
        let (x0, y0) = ((x - r).max(0) as usize, (y - r).max(0) as usize);
        let (x1, y1) = ((x + r + 1).min(s) as usize, (y + r + 1).min(s) as usize);
        let sum = &self.sum;
        let total = sum[y1 * n + x1] + sum[y0 * n + x0] - sum[y0 * n + x1] - sum[y1 * n + x0];
        f64::from(total) / ((x1 - x0) * (y1 - y0)) as f64
    }
}

const _: () = assert!(REACH >= PEDESTAL_OUT + 0.1);
const _: () = assert!(REACH >= SHORT_PAST + 0.6);
const _: () = assert!(REACH >= GROUP_RADIUS + SHORT_GROUP + 0.1);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::lonlat_to_dir;

    const KM: f64 = 6371.0;
    const N: usize = 512;
    const FLOOR_M: f64 = -4000.0;

    fn spec(seed: u32, land: f64) -> Islands {
        Islands {
            radius: 300.0 / KM / ISLANDS_RIDGE,
            height_m: ISLANDS_HEIGHT_M,
            land,
            world_km: KM,
            seed,
            limits: Limits::default(),
        }
    }

    /// A line along the equator from longitude -12 to 12.
    fn line(spec: Islands) -> IslandLine {
        line_on(spec, N, 12.0)
    }

    /// A line along the equator from `-half` to `half` degrees, on a
    /// heightmap of face size `n`.
    fn line_on(spec: Islands, n: usize, half: f64) -> IslandLine {
        let mut line = IslandLine::new(spec, n);
        let count = (20.0 * half).round() as u32;
        for i in 0..=count {
            line.push(lonlat_to_dir(-half + 0.1 * f64::from(i), 0.0), 1.0);
        }
        line
    }

    fn floor(n: usize) -> Heightmap {
        Heightmap::new(n, Elevation::default().level(FLOOR_M))
    }

    fn work(map: Heightmap) -> ChainWork {
        ChainWork::new(map, 0.5, |_| {})
    }

    /// Lays a line on flat floor with its erosion and its coasts.
    fn lay(line: &IslandLine) -> Heightmap {
        work(floor(N)).finish(line, |_| {}, |_, _| {}).0
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        let n = map.face_size() as i64;
        (0..FACES)
            .flat_map(|face| (0..n).flat_map(move |y| (0..n).map(move |x| (face, x, y))))
            .map(|(face, x, y)| map.get(face, x, y))
            .collect()
    }

    fn land(map: &Heightmap) -> usize {
        let sea = Elevation::default().level(0.0);
        levels(map).into_iter().filter(|&l| l > sea).count()
    }

    #[test]
    fn equal_strokes_give_equal_results() {
        let a = lay(&line(spec(3, ISLANDS_LAND)));
        let b = lay(&line(spec(3, ISLANDS_LAND)));
        assert!(levels(&a) == levels(&b));
        assert!(land(&a) > 0);
        let c = lay(&line(spec(4, ISLANDS_LAND)));
        assert!(levels(&a) != levels(&c));
    }

    #[test]
    fn equal_strokes_over_the_cap_of_cells_give_equal_results() {
        // A ridge of more than `RIDGE_CELLS` texels.
        let n = 1024;
        let wide = |seed: u32| {
            let spec = Islands {
                radius: 0.15,
                ..spec(seed, ISLANDS_LAND)
            };
            line_on(spec, n, 4.0)
        };
        let lay = |line: &IslandLine| work(floor(n)).finish(line, |_| {}, |_, _| {}).0;
        let a = lay(&wide(3));
        let b = lay(&wide(3));
        assert!(levels(&a) == levels(&b));
        assert!(land(&a) > 0);
        assert!(levels(&a) != levels(&lay(&wide(4))));
    }

    /// The numbers of points of a line at which the pen asks for early work.
    const STEPS: [usize; 4] = [140, 190, 260, 330];

    /// A line that turns back and crosses itself, with `count` points.
    fn hook(count: usize) -> IslandLine {
        let mut line = IslandLine::new(spec(3, ISLANDS_LAND), N);
        for i in 0..count {
            let t = 0.1 * i as f64;
            let (lon, lat) = if t < 22.0 {
                (t - 12.0, 0.0)
            } else {
                let a = (t - 22.0) / 4.0;
                (10.0 - 4.0 * a, 5.0 * a.sin())
            };
            line.push(lonlat_to_dir(lon, lat), 0.5 + 0.4 * (0.05 * t).sin());
        }
        line
    }

    #[test]
    fn early_work_in_any_order_gives_the_result_of_late_work() {
        let last = 380;
        let result = |work: &ChainWork| {
            let mut laid = Vec::new();
            let (map, _) = work.finish(&hook(last), |_| {}, |map, _| laid = levels(map));
            (laid, levels(&map))
        };
        let late = result(&work(floor(N)));
        assert!(late.0 != late.1);
        let mut parts = 0;
        for order in [[0, 1, 2, 3], [3, 1, 0, 2], [2, 3, 3, 0]] {
            let work = work(floor(N));
            for k in order {
                work.early(&hook(STEPS[k]), || false);
            }
            parts += work.parts().1;
            assert!(result(&work) == late, "{order:?}");
            // A second run finds all its parts.
            let parts = work.parts();
            assert!(result(&work) == late);
            assert_eq!(work.parts(), parts);
        }
        assert!(parts > 0, "no group is early");
    }

    #[test]
    fn early_work_that_stops_gives_the_result_of_late_work() {
        use std::sync::atomic::{AtomicU32, Ordering};
        let late = lay(&line(spec(4, ISLANDS_LAND)));
        for stop in 1..6 {
            let work = work(floor(N));
            let calls = AtomicU32::new(0);
            work.early(&line(spec(4, ISLANDS_LAND)), || {
                calls.fetch_add(1, Ordering::Relaxed) >= stop
            });
            let map = work
                .finish(&line(spec(4, ISLANDS_LAND)), |_| {}, |_, _| {})
                .0;
            assert!(levels(&map) == levels(&late), "{stop}");
        }
    }

    /// The groups that new points do not change are groups of the whole
    /// line, so the work after the pen goes up does not repeat them.
    #[test]
    fn most_early_groups_stay() {
        let work = work(floor(N));
        let long = |half: f64| {
            let mut line = IslandLine::new(spec(5, ISLANDS_LAND), N);
            for i in 0..=(10.0 * (half + 30.0)) as u32 {
                line.push(lonlat_to_dir(-30.0 + 0.1 * f64::from(i), 0.0), 1.0);
            }
            line
        };
        work.early(&long(20.0), || false);
        let early = work.parts();
        assert!(early.1 > 1);
        work.finish(&long(30.0), |_| {}, |_, _| {});
        let mut whole = long(30.0);
        whole.finish(&floor(N));
        // The summit of a line with no summit can change one group.
        assert!(work.parts().1 <= whole.groups().len() + 1);
    }

    #[test]
    fn ground_past_the_reach_does_not_change() {
        let line = line(spec(5, ISLANDS_LAND));
        let map = lay(&line);
        let floor = Elevation::default().level(FLOOR_M);
        let reach = ISLANDS_REACH * line.spec().radius;
        let n = map.face_size();
        for face in 0..FACES {
            for y in (0..n).step_by(3) {
                for x in (0..n).step_by(3) {
                    let p = map.texel_dir(face, x, y);
                    if line.line.nearest(p).0 > reach + 2.0 * FRAC_PI_2 / n as f64 {
                        assert_eq!(map.get(face, x as i64, y as i64), floor, "{face} {x} {y}");
                    }
                }
            }
        }
    }

    #[test]
    fn land_from_before_the_stroke_does_not_change() {
        let elevation = Elevation::default();
        let line = line(spec(6, 0.9));
        let r = line.spec().ridge();
        // Islands of an earlier stroke beside the axis and near the end.
        let old = [(0.0, 0.55), (4.0, -0.7), (12.2, 0.0)].map(|(lon, off)| {
            let lat = off * r.to_degrees();
            (lonlat_to_dir(lon, lat), 0.3 * r)
        });
        let mut start = Heightmap::new(N, elevation.level(FLOOR_M));
        let n = start.face_size();
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    let p = start.texel_dir(face, x, y);
                    if old
                        .iter()
                        .any(|&(c, radius)| crate::math::angle(p, c) < radius)
                    {
                        start.set(face, x, y, elevation.level(400.0));
                    }
                }
            }
        }
        let old_levels = levels(&start);
        let mut laid = Vec::new();
        let (map, _) = work(start).finish(&line, |_| {}, |map, _| laid = levels(map));
        let eroded = levels(&map);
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
    fn more_land_gives_more_land() {
        for seed in 0..3 {
            let few = land(&lay(&line(spec(seed, 0.2))));
            let many = land(&lay(&line(spec(seed, 0.9))));
            assert!(many > few, "{seed}: {few} {many}");
        }
    }

    #[test]
    fn the_settings_go_inside_their_limits() {
        let line = IslandLine::new(
            Islands {
                height_m: 1e6,
                land: 3.0,
                ..spec(0, 0.5)
            },
            N,
        );
        assert_eq!(line.spec().height_m, ISLANDS_HEIGHT_RANGE.1);
        assert_eq!(line.spec().land, 1.0);
        let line = IslandLine::new(
            Islands {
                height_m: 1.0,
                land: -1.0,
                ..spec(0, 0.5)
            },
            N,
        );
        assert_eq!(line.spec().height_m, ISLANDS_HEIGHT_RANGE.0);
        assert_eq!(line.spec().land, 0.0);
    }
}
