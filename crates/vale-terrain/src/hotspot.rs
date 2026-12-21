//! The hotspot track brush.
//!
//! The line of a stroke is the track of a plate over a hotspot. The end of
//! the line is over the hotspot, and the age of each point of the line is its
//! distance from the end over the plate speed. After the pen goes up,
//! `HotspotLine::finish` places a chain of shield volcanoes along the line,
//! on the floor from before the stroke, smoothed along the line. A texel
//! near the line gets the swell of the hotspot, the moats of the volcanoes,
//! and the volcanoes, each by its age.

use std::cell::Cell;
use std::f64::consts::FRAC_PI_2;
use std::ops::Deref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use crate::channel::ChannelShape;
use crate::cube::{Elevation, FACES};
use crate::erode::{ErodeBrush, ErodeGrid, ErodeStep, Erosion, near_start};
use crate::flow::{Window, WindowHeights};
use crate::heightmap::{Heightmap, Limits, hash};
use crate::line::{LinePlace, LinePlan, LinePoint, REACH, StrokeLine, bump, noise1, smoothstep};
use crate::line_field::{LineField, wander};
use crate::margin::{circle_window, smooth_min};
use crate::math::{V3, add, angle, cross, dot, normalize, scale};
use crate::rain::Rain;
use crate::seamount::{
    BREAK, CAP, FLEX, GROWTH, HEIGHT, LAGOON, NO_CAP, PEDESTAL_ALONG, REEF, RIM, SHORE, Volcano,
    draw, gdh1_age, gdh1_depth, shield_volcano,
};

/// The brush radius of the app on a world of the size of the Earth, in
/// kilometers. The chain of volcanoes is about this wide on each side of
/// the line.
pub const HOTSPOT_RADIUS_KM: f64 = 200.0;

/// The swell of the hotspot reaches this many brush radii from the line.
pub const SWELL_REACH: f64 = 2.5;
/// The most volcanoes in the plan of a hotspot track.
const HOTSPOT_VOLCANOES: usize = 256;

/// The default summit of the tallest volcano of the group at the hotspot,
/// in meters above sea level, and the range of the setting. Mauna Kea rises
/// 4,207 m above the sea (USGS, "Mauna Kea", Hawaiian Volcano Observatory).
pub const HOTSPOT_HEIGHT_M: f64 = 4000.0;
pub const HOTSPOT_HEIGHT_RANGE: (f64, f64) = (-4000.0, 9000.0);

/// The default factor on the mean distance between two volcanoes, and the
/// range of the setting.
pub const HOTSPOT_SPACING: f64 = 1.0;
pub const HOTSPOT_SPACING_RANGE: (f64, f64) = (0.5, 3.0);

/// The default age of a non-age-progressive chain in millions of years, and
/// the range of the setting.
pub const HOTSPOT_CHAIN_AGE_MYR: f64 = 3.0;
pub const HOTSPOT_CHAIN_AGE_RANGE: (f64, f64) = (0.0, 50.0);

/// The default plate speed in millimeters per year, and the range of the
/// setting.
pub const HOTSPOT_SPEED_MM: f64 = 90.0;
pub const HOTSPOT_SPEED_RANGE: (f64, f64) = (10.0, 200.0);

/// The height of a volcano over its base radius. The smaller volcanoes of
/// the old chain are steeper, up to `OLD_RATIO`. The change follows the
/// start of the eras.
const HOTSPOT_RATIO: f64 = 0.1;
const OLD_RATIO: f64 = 0.13;

/// The places of the volcanoes are parts of a length of this part of the
/// brush radius. The base radius of a volcano is that length times
/// `PLACE_RATIO` over its ratio of height over base radius, times its part
/// of the size of the largest.
const PLACE: f64 = 0.375;
const PLACE_RATIO: f64 = 0.12;

/// The ratio of height over base radius of a volcano stays in this range.
/// Over it, the volcano is lower. Under it, its base is smaller.
const RATIO_RANGE: (f64, f64) = (0.05, 0.2);

/// The floor under the chain is the mean of the floor on the line and
/// `FLOOR_ACROSS` lengths of the places to each side, smoothed along the
/// line with a spread of `FLOOR_SMOOTH` mean distances.
const FLOOR_ACROSS: f64 = 0.5;
const FLOOR_SMOOTH: f64 = 1.5;

/// The height of the swell over the hotspot, in meters (Crough 1983).
const SWELL_M: f64 = 1000.0;

/// The field of the line changes the swell over this many brush radii. The
/// width and the height of the swell change by up to these parts, and its
/// middle moves off the line by up to `SWELL_SHIFT` brush radii.
const SWELL_SIZE: f64 = 3.0;
const SWELL_WIDTH: f64 = 0.3;
const SWELL_HEIGHT: f64 = 0.25;
const SWELL_SHIFT: f64 = 0.12;

/// The mean distance between two volcanoes, as a part of the base radius of
/// the largest volcano, and the smallest and the largest part of that
/// distance of one step. The Spacing setting multiplies the mean distance of
/// the steps and the gaps. The sizes of the fields along the line, the fades,
/// and the envelope are in mean distances at a Spacing of 1.
const SPACING: f64 = 0.5;
const STEP: (f64, f64) = (0.6, 1.4);

/// Two lines of volcanoes side by side, as the Loa and the Kea trends: the
/// size of the noise along the line in mean distances, the noise above which
/// the line is double, and the distance of each line from the middle and the
/// height of its volcanoes. The distance is a part of the base radius of the
/// largest volcano.
const DOUBLE_SIZE: f64 = 8.0;
const DOUBLE_ABOVE: f64 = 0.0;
const DOUBLE_ACROSS: f64 = 0.4;
const DOUBLE_HEIGHT: f64 = 0.85;

/// The distance between the two lines changes by up to this part along
/// the chain.
const DOUBLE_CHANGE: f64 = 0.25;
/// The two lines open over this much of the noise above `DOUBLE_ABOVE`,
/// and in the old chain the noise must be `DOUBLE_OLD` higher.
const DOUBLE_RAMP: f64 = 0.4;
const DOUBLE_OLD: f64 = 0.4;

/// The field of the line moves the volcanoes across the line. Its largest
/// octave is this many mean distances, and each octave moves them by up to
/// `BEND_SLOPE` of its size.
const BEND_SIZE: f64 = 10.0;
const BEND_SLOPE: f64 = 0.06;

/// The field of the line changes the spacing and the size of the volcanoes
/// along the chain by up to these parts, with this size in mean distances.
const WANDER_SIZE: f64 = 12.0;
const WANDER_SPACING: f64 = 0.35;
const WANDER_HEIGHT: f64 = 0.2;

/// The supply of the hotspot changes along the line with this size in mean
/// distances, from this part of the most. The change starts at the end of
/// the group at the hotspot and grows to its full size over `FLUX_FADE`
/// mean distances.
const FLUX_SIZE: f64 = 6.0;
const FLUX_LOW: f64 = 0.5;
const FLUX_FADE: f64 = 3.0;

/// The supply of the hotspot pulses, so the volcanoes form in groups of
/// 1 to `GROUP_MOST`. The group over the hotspot has at least 2. Between two
/// groups is a gap of 1 to 2 mean distances with no volcano. The volcanoes
/// of a group have a common size, from `GROUP_LOW` of the most. The group
/// over the hotspot has the most.
const GROUP_MOST: f64 = 4.0;
const GROUP_GAP: (f64, f64) = (1.0, 2.0);
/// The supply of the hotspot has strong and weak eras along the line, with
/// this size in mean distances. In a weak era, the volcanoes are smaller,
/// down to `ERA_LOW` of the size of a strong era, the gaps between groups
/// are longer, and the volcanoes of a group are farther apart. A part of the
/// gaps, larger in a weak era, are long gaps of `LONG_GAP` mean distances.
const ERA_SIZE: f64 = 30.0;
/// The eras start past the group at the hotspot and grow to their full
/// size over this many mean distances, so the young chain is strong.
const ERA_FADE: f64 = 20.0;
const ERA_LOW: f64 = 0.6;
const LONG_GAP_PART: f64 = 0.2;
const LONG_GAP: (f64, f64) = (3.0, 6.0);
/// In a weak era, the gaps between groups are up to `1 + WEAK_GAP` times
/// as long, and the volcanoes of a group are up to `1 + WEAK_SPREAD` times
/// as far apart.
const WEAK_GAP: f64 = 0.5;
const WEAK_SPREAD: f64 = 0.2;

/// The gap after the group at the hotspot, in mean distances, so its
/// island stands apart.
const FIRST_GAP: (f64, f64) = (2.4, 3.4);
const GROUP_LOW: f64 = 0.7;
/// Each volcano has a seeded size from `SIZE_LOW` of the most.
const SIZE_LOW: f64 = 0.4;
/// A volcano of the old chain is smaller by up to this part. The old
/// chain as a whole is taller by up to `OLD_BOOST`, under the envelope.
const OLD_SMALL: f64 = 0.3;
const OLD_BOOST: f64 = 0.6;

/// No volcano rises higher over the floor and the swell than the summit of
/// the setting times an envelope. The envelope is 1 in the group at the
/// hotspot. Past it, the envelope falls by `OLDER` over `OLDER_SIZE` mean
/// distances, and then by up to `OLDEST` more with a size of `OLDEST_SIZE`
/// mean distances. In a non-age-progressive chain, the envelope is 1.
const OLDER: f64 = 0.15;
const OLDER_SIZE: f64 = 8.0;
const OLDEST: f64 = 0.1;
const OLDEST_SIZE: f64 = 40.0;

/// The volcano over the hotspot grows to at most this part of the tallest
/// other volcano of its group. Each other volcano of that group and of the
/// next is at most `OTHERS` of the tallest, so the young island is one large
/// shield with smaller ones.
const HOTSPOT_PART: f64 = 0.8;
const OTHERS: f64 = 0.75;

/// The tallest volcano in meters.
const HEIGHT_MOST_M: f64 = 13000.0;

/// The part of the volcanoes off the line, their distance from it in base
/// radii of the largest volcano, and their height.
const OFF_LINE: (f64, f64) = (0.1, 0.4);
const OFF_ACROSS: (f64, f64) = (0.5, 0.9);
const OFF_HEIGHT: (f64, f64) = (0.3, 0.85);
/// The part of the volcanoes off the line goes from the first to the second
/// number of `OFF_LINE` as the eras grow, and their farthest distance goes
/// to `OFF_FAR` base radii of the largest volcano. Their height is a part
/// from the first to the second number of `OFF_HEIGHT`.
const OFF_FAR: f64 = 2.2;

/// The frame of each volcano turns by up to an angle from the first to the
/// second number, in radians, as the eras grow.
const TURN: (f64, f64) = (0.35, 1.4);

/// Each volcano scatters about the line with a spread from the first to the
/// second number, in base radii of the largest volcano, as the eras grow.
const SCATTER: (f64, f64) = (0.12, 0.45);

/// A volcano over the hotspot has this part of its height. It grows to its
/// full height at this age in millions of years.
const GROW_FROM: f64 = 0.35;
const GROW_MYR: f64 = 0.5;

/// The deepest sum of the moats under the chain, as a part of the height of
/// the largest volcano.
const LINE_MOAT: f64 = 0.13;

/// The middle of the gap between two volcanoes is at this part of the reach
/// of their pedestals.
const PEDESTAL_MIDDLE: f64 = 0.5;
const PEDESTAL_JOIN: f64 = 3.0;

/// The rounding of the join of two islands, in meters, so lava fills the
/// saddle between them. A volcano with a wave-cut top does not round, and
/// a reef rounds less where it changes the height by up to `FREE_M`.
const JOIN_M: f64 = 800.0;
const FREE_M: f64 = 100.0;

/// The summit of an island goes down by this many meters in each million
/// years.
const ISLAND_EROSION_M: f64 = 200.0;

/// The waves cut the top of a volcano at this depth in meters when it goes
/// under the sea, with a rounding of `CAP_ROUND_M`.
const WAVE_BASE_M: f64 = 20.0;
const CAP_ROUND_M: f64 = 60.0;

/// The waves cut the platform of a sinking island from the time when its
/// summit is this many meters above the sea, so the platform has the
/// outline of the island then. The platform keeps this part of the relief
/// of the island, and it slopes down to its edge.
const PLATFORM_M: f64 = 400.0;
const PLATFORM_RELIEF: f64 = 0.15;

/// After it drowns, a volcano sinks by up to this many meters more, with
/// this time in millions of years, as the younger volcanoes load the plate.
const SINK_M: f64 = 600.0;
const SINK_MYR: f64 = 5.0;

/// The level of the top of a reef and of the floor of a lagoon, in meters.
const REEF_TOP_M: f64 = -1.0;
const LAGOON_M: f64 = -40.0;

/// The width of the band of a reef around the old shore, as a part of the
/// height of its volcano.
const REEF_BAND: f64 = 0.04;

/// The outer wall of a reef is this many times as steep as the flank under
/// it.
const REEF_WALL: f64 = 2.0;

/// A reef grows for this many millions of years after its volcano goes
/// under the sea. It fades over the last `REEF_FADE_MYR` of them.
const REEF_MYR: f64 = 30.0;
const REEF_FADE_MYR: f64 = 5.0;

const SALT_PLACE: u32 = 0x68_6f74;
const SALT_DOUBLE: u32 = 0x64_626c;
const SALT_FLUX: u32 = 0x66_6c78;
const SALT_SHAPE: u32 = 0x73_6870;
const SALT_GROUP: u32 = 0x67_7270;
const SALT_ERA: u32 = 0x65_7261;
const SALT_BEND: u32 = 0x62_6e64;
const SALT_TURN: u32 = 0x74_726e;
const SALT_WANDER: u32 = 0x77_6e64;
const SALT_SWELL: u32 = 0x73_776c;

/// The settings of a hotspot track stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hotspot {
    /// The brush radius as an angle, in radians: the half width of the
    /// chain. The size of the volcanoes and their spacing scale with it.
    /// The swell reaches `SWELL_REACH` brush radii from the line.
    pub radius: f64,
    /// The summit of the tallest volcano of the group at the hotspot at its
    /// full height, before erosion, in meters above sea level.
    pub height_m: f64,
    /// The plate speed, in millimeters per year.
    pub speed_mm: f64,
    /// The factor on the mean distance between two volcanoes along the
    /// line. It does not change the size of the volcanoes.
    pub spacing: f64,
    /// Whether reefs grow at sea level on the sinking volcanoes.
    pub reefs: bool,
    /// Whether the age of the volcanoes grows along the line with the plate
    /// speed. If not, the chain is non-age-progressive, as the Cameroon
    /// Line is: each volcano and each place of the line has the age
    /// `chain_age_myr`, and the plate speed has no effect.
    pub age_progression: bool,
    /// The age of a non-age-progressive chain, in millions of years.
    pub chain_age_myr: f64,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    /// The seed of the chain.
    pub seed: u32,
    pub limits: Limits,
}

/// The volcanoes of a line, and the numbers of its swell.
#[derive(Clone, Debug)]
pub(crate) struct Chain {
    /// The depth of the floor at the end of the line, in meters, and the age
    /// of floor of that depth, in millions of years.
    pub floor_depth: f64,
    pub floor_age: f64,
    /// The hotspot heats the plate to the depth of floor of this age.
    pub reset_age: f64,
    /// The plate speed, in radians per million years.
    pub speed: f64,
    /// The age of each place of a non-age-progressive chain, in millions of
    /// years.
    pub chain_age: Option<f64>,
    /// The seed of the chain, with the place of the hotspot in it.
    pub seed: u32,
    pub volcanoes: Vec<Volcano>,
    /// The age of each volcano, in millions of years.
    pub ages: Vec<f64>,
    /// The height of each volcano before its moats and its erosion, in
    /// meters.
    pub heights_m: Vec<f64>,
    /// The age at which each volcano goes under the sea, or infinity.
    pub drowned: Vec<f64>,
    /// The part of `swell_m` under each volcano.
    pub swell_parts: Vec<f64>,
    /// The elevation range of the heightmap.
    pub elevation: Elevation,
}

/// The line of one hotspot track stroke.
#[derive(Clone, Debug)]
pub struct HotspotLine {
    spec: Hotspot,
    line: StrokeLine,
    chain: Option<Arc<Chain>>,
}

/// The part of the heightmap that changes after new points of a line, and
/// the volcanoes that give the levels there.
#[derive(Clone, Debug)]
pub struct HotspotPlan {
    /// The settings, inside their limits.
    pub hotspot: Hotspot,
    pub line: LinePlan,
    pub(crate) chain: Option<Arc<Chain>>,
    /// Each volcano that reaches a rectangle of the plan, in the order of
    /// the chain. There are `HOTSPOT_VOLCANOES` at most.
    pub volcanoes: Vec<Volcano>,
}

impl Deref for HotspotPlan {
    type Target = LinePlan;

    fn deref(&self) -> &LinePlan {
        &self.line
    }
}

impl Chain {
    /// The age of the place `to_end` radians along the line from its end,
    /// in millions of years.
    pub fn age_at(&self, to_end: f64) -> f64 {
        self.chain_age
            .unwrap_or_else(|| to_end.max(0.0) / self.speed)
    }

    /// The height of the swell over the line at an age in millions of
    /// years, in meters. The heated plate sinks by the GDH1 curve, and the
    /// swell ends where it is as deep as the floor around it.
    pub fn swell_m(&self, age: f64) -> f64 {
        (self.floor_depth - gdh1_depth(self.reset_age + age.max(0.0))).max(0.0)
    }

    /// The part of `swell_m` at unit direction `p`, `across` radians across
    /// a line and `past` radians past its end. The swell reaches `radius`.
    /// The field of the line changes the width and the height of the swell,
    /// and it moves its middle off the line.
    pub fn swell_part(&self, p: V3, across: f64, past: f64, radius: f64) -> f64 {
        let w = wander(p, SWELL_SIZE * radius, self.seed ^ SALT_SWELL);
        let across = across / radius - SWELL_SHIFT * w[2];
        let past = past / radius;
        let distance = (across * across + past * past).sqrt() / (1.0 + SWELL_WIDTH * w[0]);
        (1.0 + SWELL_HEIGHT * w[1]) * bump(distance)
    }
}

impl HotspotLine {
    /// Starts a line with no points on a heightmap with `face_size` texels
    /// along one side of a face. The settings go inside their limits.
    pub fn new(spec: Hotspot, face_size: usize) -> HotspotLine {
        let step = FRAC_PI_2 / face_size as f64;
        let radius = spec
            .radius
            .clamp(4.0 * step, crate::ridge::MAX_RIDGE_RADIUS / SWELL_REACH);
        let spec = Hotspot {
            radius,
            height_m: spec
                .height_m
                .clamp(HOTSPOT_HEIGHT_RANGE.0, HOTSPOT_HEIGHT_RANGE.1),
            speed_mm: spec
                .speed_mm
                .clamp(HOTSPOT_SPEED_RANGE.0, HOTSPOT_SPEED_RANGE.1),
            spacing: spec
                .spacing
                .clamp(HOTSPOT_SPACING_RANGE.0, HOTSPOT_SPACING_RANGE.1),
            chain_age_myr: spec
                .chain_age_myr
                .clamp(HOTSPOT_CHAIN_AGE_RANGE.0, HOTSPOT_CHAIN_AGE_RANGE.1),
            world_km: spec.world_km.max(1.0),
            ..spec
        };
        HotspotLine {
            spec,
            line: StrokeLine::new(SWELL_REACH * radius, face_size),
            chain: None,
        }
    }

    /// The settings, inside their limits.
    pub fn spec(&self) -> Hotspot {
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

    /// The number of points.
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

    /// The volcanoes of the chain, in the order from the end of the line.
    pub fn volcanoes(&self) -> &[Volcano] {
        self.chain.as_ref().map_or(&[], |chain| &chain.volcanoes)
    }

    /// Places the chain of volcanoes on the line. `map` holds the ground
    /// from before the stroke. Call it after the last point, and again after
    /// new points. Before it, a plan changes nothing.
    pub fn finish(&mut self, map: &Heightmap) {
        let spec = self.spec;
        let line = &self.line;
        let n = line.face_size();
        let step = FRAC_PI_2 / n as f64;
        let km = spec.world_km;
        let length = line.length();
        let flat = !spec.age_progression;
        let speed = spec.speed_mm / km;
        let chain_age = flat.then_some(spec.chain_age_myr);
        // The line reaches as far as the swell.
        let r = line.radius();
        let elevation = map.elevation();
        let per_m = 1.0 / elevation.meters_per_level();
        let mut chain = Chain {
            floor_depth: gdh1_depth(0.0),
            floor_age: 0.0,
            reset_age: 0.0,
            speed,
            chain_age,
            seed: spec.seed,
            volcanoes: Vec::new(),
            ages: Vec::new(),
            heights_m: Vec::new(),
            drowned: Vec::new(),
            swell_parts: Vec::new(),
            elevation,
        };
        if line.len() < 2 {
            self.chain = Some(Arc::new(chain));
            return;
        }
        let end = line.at(length);
        // The place of the hotspot goes into the seed, so each chain differs.
        let spec = Hotspot {
            seed: place_seed(spec.seed, end),
            ..spec
        };
        chain.seed = spec.seed;

        // The places of the volcanoes, from the end of the line back.
        let largest = PLACE * spec.radius;
        // The fields along the line have sizes in mean distances at a
        // Spacing of 1, and the steps and the gaps in mean distances at the
        // Spacing of the setting.
        let mean = SPACING * largest;
        let spacing = mean * spec.spacing;
        let bend = bend_field(spec.seed, mean, step);

        // The floor under the chain, in meters, and the swell and the
        // sinking of the floor at the hotspot.
        let floor_m = smooth_floor(map, line, largest, mean, step);
        let depth = -floor_m(0.0);
        chain.floor_depth = depth;
        chain.floor_age = gdh1_age(depth);
        chain.reset_age = gdh1_age(depth - SWELL_M);
        struct Site {
            s: f64,
            across: f64,
            raw: f64,
            env: f64,
            flow: f64,
            group: u32,
            /// How far the eras have grown at the site, from 0 to 1.
            old: f64,
        }
        let mut sites: Vec<Site> = Vec::new();
        let mut s = 0.0;
        let mut k = 0u32;
        // The group of the volcano, its size, and the volcanoes left in it.
        let mut group = 0u32;
        let mut group_size = 1.0;
        let mut left = 0u32;
        // The start of the second group, where the change of the supply
        // starts.
        let mut second = f64::INFINITY;
        // The strength of the era at `s`, from 0 in a weak era to 1 in a
        // strong one. The era starts past the group at the hotspot.
        let era = |s: f64, second: f64| {
            let n = noise1(s / (ERA_SIZE * mean), SALT_ERA, 0, spec.seed).0;
            let fade = if flat {
                0.0
            } else if second.is_finite() {
                smoothstep(second, second + ERA_FADE * mean, s)
            } else {
                0.0
            };
            (1.0 - (1.0 - smoothstep(-0.6, 0.6, n)) * fade, fade)
        };
        while s <= length && k < 4096 {
            // The group at the hotspot goes on until it has a volcano past
            // the hotspot.
            if left == 0 && (group == 0 || sites.last().is_some_and(|t| t.s > 0.0)) {
                let g = |i: u32| draw(hash(group, spec.seed, SALT_GROUP, 0), i);
                left = 1 + (g(0) * GROUP_MOST) as u32;
                if group == 0 && !flat {
                    left = left.max(2);
                }
                // The group over the hotspot is the largest.
                group_size = if group == 0 && !flat {
                    1.0
                } else {
                    GROUP_LOW + (1.0 - GROUP_LOW) * g(1)
                };
                if group > 0 {
                    let (strong, fade) = era(s, second);
                    let weak = 1.0 - strong;
                    // A non-age-progressive chain has the long gaps of a
                    // strong era.
                    let long = if flat {
                        0.5 * LONG_GAP_PART
                    } else {
                        LONG_GAP_PART * fade * (0.5 + weak)
                    };
                    let (low, high) = if group == 1 && !flat {
                        FIRST_GAP
                    } else if g(3) < long {
                        LONG_GAP
                    } else {
                        let (low, high) = GROUP_GAP;
                        (
                            low * (1.0 + WEAK_GAP * weak),
                            high * (1.0 + WEAK_GAP * weak),
                        )
                    };
                    s += spacing * (low + (high - low) * g(2));
                    if s > length {
                        break;
                    }
                    second = second.min(s);
                }
                group += 1;
            }
            let h = hash(k, spec.seed, SALT_PLACE, 0);
            let d = |i: u32| draw(h, i);
            // How far the eras have grown here, from 0 at the young chain to
            // 1 at the old chain.
            let old = era(s, second).1;
            // The two lines open and close slowly, and they are rarer in the
            // old chain.
            let double = noise1(s / (DOUBLE_SIZE * mean), SALT_DOUBLE, 0, spec.seed).0;
            let above = DOUBLE_ABOVE + DOUBLE_OLD * old;
            let open = smoothstep(above, above + DOUBLE_RAMP, double);
            let double = open > 0.0;
            // The field of the line at the place sets the move across the
            // line, the distance between two lines, the spacing, and the
            // size.
            let (dir, _, flow) = line.frame(length - s);
            let change = wander(dir, WANDER_SIZE * mean, spec.seed ^ SALT_WANDER);
            let off = d(3) < OFF_LINE.0 + (OFF_LINE.1 - OFF_LINE.0) * old;
            // Mostly the two lines take turns.
            let side = if double && d(8) < 0.8 {
                if k.is_multiple_of(2) { 1.0 } else { -1.0 }
            } else if d(7) < 0.5 {
                1.0
            } else {
                -1.0
            };
            // Each volcano scatters about the line, more in the old chain.
            // The sum of three draws is near a normal spread.
            let normal = (d(0) + d(5) + d(6) - 1.5) / 0.5;
            let scatter = normal * (SCATTER.0 + (SCATTER.1 - SCATTER.0) * old) * largest;
            let far = OFF_ACROSS.1 + (OFF_FAR - OFF_ACROSS.1) * old;
            let across = bend.bend(dir)[0]
                + scatter
                + if off {
                    side * (OFF_ACROSS.0 + (far - OFF_ACROSS.0) * d(4)) * largest
                } else if double {
                    let width = DOUBLE_ACROSS * (1.0 + DOUBLE_CHANGE * change[2]);
                    side * width * open * (0.6 + 0.8 * d(9)) * largest
                } else {
                    0.0
                };
            let flux = noise1(s / (FLUX_SIZE * mean), SALT_FLUX, 0, spec.seed).0;
            let flux = FLUX_LOW + (1.0 - FLUX_LOW) * (0.5 + 0.5 * flux);
            let fade = if flat {
                1.0
            } else if second.is_finite() {
                smoothstep(second, second + FLUX_FADE * mean, s)
            } else {
                0.0
            };
            let flux = 1.0 - (1.0 - flux) * fade;
            let env = if second.is_finite() && !flat {
                envelope((s - second) / mean)
            } else {
                1.0
            };
            let (strong, fade) = era(s, second);
            // The old chain has more small volcanoes.
            let size = (SIZE_LOW + (1.0 - SIZE_LOW) * d(1).powf(0.6))
                * (1.0 + WANDER_HEIGHT * change[1])
                * (1.0 - OLD_SMALL * old * d(10) * d(10));
            let part = if off {
                OFF_HEIGHT.0 + (OFF_HEIGHT.1 - OFF_HEIGHT.0) * d(11)
            } else if double {
                DOUBLE_HEIGHT
            } else {
                1.0
            };
            sites.push(Site {
                s,
                across,
                raw: size * flux * group_size * part * (ERA_LOW + (1.0 - ERA_LOW) * strong),
                env,
                flow,
                group,
                old: fade,
            });
            left = left.saturating_sub(1);
            if !off {
                // The volcanoes crowd together in a strong era, and they are
                // farther apart in a weak one.
                let crowd = 1.0 + WEAK_SPREAD * (1.0 - strong) - 0.2 * fade;
                let part =
                    if double { 0.5 } else { 1.0 } * crowd * (1.0 + WANDER_SPACING * change[0]);
                s += spacing * (STEP.0 + (STEP.1 - STEP.0) * d(2)) * part;
            }
            k += 1;
        }
        // The size of each volcano as a part of the largest. The tallest
        // volcano of the group at the hotspot past the hotspot, at its full
        // height, has the part of its flow. No volcano has more than its
        // envelope and its flow. The volcanoes over the hotspot are still
        // growing, so they are smaller. In a non-age-progressive chain, the
        // largest volcano of the chain has the part of its flow.
        let most = (sites.iter())
            .filter(|t| flat || (t.group == 1 && t.s > 0.0))
            .map(|t| t.raw)
            .fold(0.0, f64::max);
        let size_of = |t: &Site| {
            let boost = 1.0 + OLD_BOOST * t.old;
            let part = if most > 0.0 {
                boost * t.raw / most
            } else {
                0.0
            };
            let tallest = t.group == 1 && t.s > 0.0 && t.raw == most;
            let part = part.min(if flat || tallest || t.group > 2 {
                1.0
            } else if t.s == 0.0 {
                HOTSPOT_PART
            } else {
                OTHERS
            });
            t.flow * t.env * part
        };
        let km_m = km * 1000.0;
        let swell_full = chain.swell_m(GROW_MYR);
        for (k, site) in sites.iter().enumerate() {
            let (dir, tangent, _) = line.frame(length - site.s);
            let left = normalize(cross(dir, tangent));
            let a = site.across;
            let center = normalize(add(scale(dir, a.cos()), scale(left, a.sin())));
            let axis = normalize(add(tangent, scale(center, -dot(tangent, center))));
            // Each volcano turns by a seeded angle, more in the old chain.
            let most = TURN.0 + (TURN.1 - TURN.0) * site.old;
            let turn = (2.0 * draw(hash(k as u32, spec.seed, SALT_TURN, 0), 0) - 1.0) * most;
            let axis = add(
                scale(axis, turn.cos()),
                scale(cross(center, axis), turn.sin()),
            );
            let age = chain.age_at(site.s);
            let reach = REACH * r - a.abs() - 2.0 * step;
            let seed = hash(k as u32, spec.seed, SALT_SHAPE, 0);
            let load_age = (chain.floor_age - age).max(0.0);
            // The volcano rises from the smoothed floor and the full swell
            // to its part of the summit of the setting. Its base radius
            // comes from the brush radius.
            let part = chain.swell_part(center, a, 0.0, r);
            let relief = spec.height_m - floor_m(site.s) - swell_full * part;
            let size = size_of(site);
            let height = (relief * size).min(HEIGHT_MOST_M);
            if height <= 0.0 {
                continue;
            }
            let ratio = HOTSPOT_RATIO + (OLD_RATIO - HOTSPOT_RATIO) * site.old;
            let base_m = largest * PLACE_RATIO / ratio * size * km_m;
            let ratio = (height / base_m).clamp(RATIO_RANGE.0, RATIO_RANGE.1);
            let height = height.min(ratio * base_m);
            let Some(mut v) = shield_volcano(
                seed, center, axis, height, ratio, reach, age, load_age, km, n, per_m,
            ) else {
                continue;
            };
            v.0[GROWTH] = growth(age) as f32;
            chain.swell_parts.push(part);
            chain.heights_m.push(v.height() / per_m);
            chain.volcanoes.push(v);
            chain.ages.push(age);
        }

        // The moats add up under the chain. The volcanoes stand on the
        // floor over them.
        let moats = |vs: &[Volcano]| -> Vec<f64> {
            let at = |c: V3| vs.iter().map(|v| v.growth() * v.moat(c)).sum::<f64>();
            vs.iter().map(|v| at(v.center())).collect()
        };
        let most = moats(&chain.volcanoes).into_iter().fold(0.0, f64::max);
        let tallest = chain.heights_m.iter().copied().fold(0.0, f64::max);
        let target = LINE_MOAT * tallest * per_m;
        if most > target {
            let k = target / most;
            for v in &mut chain.volcanoes {
                v.0[FLEX] = (v.get(FLEX) * k) as f32;
            }
        }
        let sums = moats(&chain.volcanoes);

        // The summit of an island goes down, and the waves cut its top flat
        // when it goes under the sea.
        for (i, v) in chain.volcanoes.iter_mut().enumerate() {
            let age = chain.ages[i];
            let moat = sums[i];
            v.0[HEIGHT] = (v.height() + moat) as f32;
            let c = v.center();
            let start_m = elevation.min + map.level_at(c) / per_m;
            let part = chain.swell_parts[i];
            let base_m = start_m + swell_full * part - moat / per_m;
            // The flank breaks at the sea of the time of its growth. A
            // volcano that still grows breaks at the sea of now.
            let height_m = v.height() / per_m;
            v.0[BREAK] = (-base_m / (height_m * v.growth())).clamp(0.05, 1.0) as f32;
            let edifice_m = v.edifice(c) / per_m;
            let peak = base_m + edifice_m;
            let swell = |t: f64| chain.floor_depth - gdh1_depth(chain.reset_age + t);
            let sunk = |t: f64| (swell(GROW_MYR).max(0.0) - swell(t).max(0.0)) * part;
            let above = |t: f64| peak - ISLAND_EROSION_M * (t - GROW_MYR).max(0.0) - sunk(t);
            let mut drowned = f64::INFINITY;
            if peak > 0.0 {
                let (mut low, mut high) = (GROW_MYR, GROW_MYR + 1000.0);
                if above(high) <= 0.0 {
                    for _ in 0..60 {
                        let mid = 0.5 * (low + high);
                        if above(mid) > 0.0 {
                            low = mid;
                        } else {
                            high = mid;
                        }
                    }
                    drowned = high;
                }
            }
            chain.drowned.push(drowned);
            let band = REEF_BAND * chain.heights_m[i] * per_m;
            if age < drowned {
                // Only the land erodes, so a volcano that never rose to the
                // sea keeps its summit.
                if age > GROW_MYR && edifice_m > 0.0 && peak > 0.0 {
                    let base = peak - sunk(age) - edifice_m;
                    let f = ((above(age) - base) / edifice_m).clamp(0.0, 1.0);
                    v.set_lower(1.0 - f);
                }
                if spec.reefs && peak > 0.0 {
                    v.0[RIM] = band as f32;
                    v.0[SHORE] = level_of_m(elevation, 0.0) as f32;
                    v.0[REEF] = 1.0;
                }
            } else {
                let since = age - drowned;
                let sink = SINK_M * (1.0 - (-since / SINK_MYR).exp());
                let cap = level_of_m(elevation, -WAVE_BASE_M - (sunk(age) - sunk(drowned)) - sink);
                v.0[CAP] = cap as f32;
                // The top keeps the erosion of the time when the waves began
                // to cut it, and it sinks with the cap.
                if edifice_m > 0.0 {
                    let (mut low, mut high) = (GROW_MYR, drowned);
                    if above(low) > PLATFORM_M {
                        for _ in 0..60 {
                            let mid = 0.5 * (low + high);
                            if above(mid) > PLATFORM_M {
                                low = mid;
                            } else {
                                high = mid;
                            }
                        }
                    }
                    let eroded = ISLAND_EROSION_M * (low - GROW_MYR);
                    v.set_lower(((eroded + sink) / edifice_m).min(1.0));
                }
                if spec.reefs && since < REEF_MYR {
                    v.0[RIM] = band as f32;
                    v.0[SHORE] = cap as f32;
                    v.0[LAGOON] = level_of_m(elevation, LAGOON_M) as f32;
                    v.0[REEF] =
                        (1.0 - smoothstep(REEF_MYR - REEF_FADE_MYR, REEF_MYR, since)) as f32;
                }
            }
        }
        // The pedestal of each volcano reaches past the middle of the gap to
        // the next volcano along its axis on each side, so the chain stands
        // on one ridge. A neighbor farther than `PEDESTAL_JOIN` base radii
        // does not join it, so the ridge breaks in a long gap. A volcano
        // that never rose to the sea has no pedestal, so it joins none.
        let reaches: Vec<f64> = (chain.volcanoes.iter())
            .map(|v| {
                let mut gap = [f64::INFINITY; 2];
                for w in chain.volcanoes.iter().filter(|w| w.get(BREAK) < 1.0) {
                    let (u, across) = v.local(w.center());
                    if u.abs() > 0.25 && u.abs() > across.abs() {
                        let side = usize::from(u > 0.0);
                        gap[side] = gap[side].min(u.abs());
                    }
                }
                let gap = gap
                    .into_iter()
                    .filter(|&g| g <= PEDESTAL_JOIN)
                    .fold(0.0, f64::max);
                (0.5 * gap / PEDESTAL_MIDDLE).max(PEDESTAL_ALONG)
            })
            .collect();
        for (v, reach) in chain.volcanoes.iter_mut().zip(reaches) {
            v.set_pedestal_reach(reach);
        }

        self.chain = Some(Arc::new(chain));
    }

    /// The plan for the points from `from` on, as `StrokeLine::plan`.
    pub fn plan(&self, from: usize) -> HotspotPlan {
        self.wrap(self.line.plan(from), HOTSPOT_VOLCANOES)
    }

    /// The plan of the whole line, with each volcano.
    pub(crate) fn plan_all(&self) -> HotspotPlan {
        self.wrap(self.line.plan_between(0.0..self.line.length()), usize::MAX)
    }

    /// As `StrokeLine::margin`.
    #[doc(hidden)]
    pub fn margin(&self, p: V3) -> f64 {
        self.line.margin(p)
    }

    fn wrap(&self, mut line: LinePlan, most: usize) -> HotspotPlan {
        let Some(chain) = &self.chain else {
            line.rects = [None; FACES];
            return HotspotPlan {
                hotspot: self.spec,
                line,
                chain: None,
                volcanoes: Vec::new(),
            };
        };
        let circles = line.circles();
        let mut near: Vec<(f64, usize)> = (chain.volcanoes.iter().enumerate())
            .filter_map(|(i, v)| {
                let d = circles.iter().map(|&(c, r)| angle(c, v.center()) - r);
                let d = d.fold(f64::INFINITY, f64::min);
                (d < v.reach()).then_some((d, i))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        near.truncate(most);
        let mut near: Vec<usize> = near.into_iter().map(|(_, i)| i).collect();
        near.sort_unstable();
        HotspotPlan {
            hotspot: self.spec,
            line,
            chain: Some(chain.clone()),
            volcanoes: near.into_iter().map(|i| chain.volcanoes[i]).collect(),
        }
    }

    /// The age of the place at a distance `u` along the line, in millions
    /// of years. Each place of a non-age-progressive chain has the age of
    /// the chain.
    pub fn age(&self, u: f64) -> f64 {
        if self.spec.age_progression {
            (self.line.length() - u).max(0.0) * self.spec.world_km / self.spec.speed_mm
        } else {
            self.spec.chain_age_myr
        }
    }
}

impl HotspotPlan {
    /// The volcanoes as 32-bit numbers, `VOLCANO_FLOATS` for each.
    pub fn floats(&self) -> Vec<f32> {
        self.volcanoes.iter().flat_map(|v| v.0).collect()
    }

    /// Whether the line of the plan has a chain.
    pub fn is_finished(&self) -> bool {
        self.chain.is_some()
    }

    /// The elevation range of the heightmap of the chain.
    pub fn elevation(&self) -> Elevation {
        self.chain
            .as_ref()
            .map_or_else(Elevation::default, |chain| chain.elevation)
    }

    /// The depth of the floor at the end of the line in meters, the reset
    /// age, the plate speed in radians per million years, the seed of the
    /// chain, and the age of a non-age-progressive chain or -1.
    #[cfg(feature = "gpu")]
    pub(crate) fn swell_numbers(&self) -> (f64, f64, f64, u32, f64) {
        self.chain
            .as_ref()
            .map_or((0.0, 0.0, 1.0, 0, -1.0), |chain| {
                (
                    chain.floor_depth,
                    chain.reset_age,
                    chain.speed,
                    chain.seed,
                    chain.chain_age.unwrap_or(-1.0),
                )
            })
    }

    /// The level of a texel at unit direction `p` with level `start` from
    /// before the stroke and place `at` on the line, with only the
    /// volcanoes in `near`.
    pub(crate) fn level_of(&self, near: &[Volcano], start: u16, at: LinePoint, p: V3) -> u16 {
        let Some(chain) = &self.chain else {
            return start;
        };
        let age = chain.age_at(self.line.length - at.u);
        let elevation = chain.elevation;
        let part = chain.swell_part(p, at.across, at.past, self.line.radius);
        let swell = chain.swell_m(age) * part / elevation.meters_per_level();
        let moat: f64 = near.iter().map(|v| v.growth() * v.moat(p)).sum();
        let old = f64::from(start);
        let base = old + swell - moat;
        let mut top = (0.0, 1.0);
        for v in near {
            let e = v.growth() * v.edifice(p);
            if e > 0.0 {
                top = join(elevation, top, shaped(v, elevation, base, e));
            }
        }
        let top = top.0;
        let new = (base + top + 0.5).floor().clamp(0.0, 65535.0);
        self.hotspot.limits.apply(old, new) as u16
    }
}

/// The number of erode steps of a hotspot track, and their rate at an
/// erosion of 1.
pub const HOTSPOT_ERODE_STEPS: usize = 24;
pub const HOTSPOT_ERODE_RATE: f64 = 6.0;

/// The radius of the erode brush of an island, in base radii.
const ISLAND_BRUSH: f64 = 1.3;

/// An eroded cell keeps a part of its drop that grows with the square of
/// its age, and all of it from this age in millions of years. From there to
/// twice this age, the drop grows by up to `OLD_GAIN` more, so the old
/// islands have deep valleys.
const KEEP_MYR: f64 = 3.0;
const OLD_GAIN: f64 = 1.0;

/// The rain shadow makes the drop on the windward side of an island larger
/// by this part times the shadow, and on the lee side smaller by as much.
const WINDWARD: f64 = 1.0;

impl HotspotLine {
    /// One erode brush over each volcano that is an island.
    fn island_brushes(&self) -> Vec<ErodeBrush> {
        let Some(chain) = &self.chain else {
            return Vec::new();
        };
        let islands = (0..chain.volcanoes.len()).filter(|&i| chain.ages[i] < chain.drowned[i]);
        islands
            .map(|i| {
                let v = &chain.volcanoes[i];
                ErodeBrush {
                    center: v.center(),
                    radius: ISLAND_BRUSH * v.base_radius(),
                    hardness: 0.6,
                    flow: 1.0,
                }
            })
            .collect()
    }
}

/// The window of the cells of the erosion of a finished hotspot track: the
/// islands of the chain and room around them for the flow, as
/// `margin_window`. With no islands, it is the window around the end of the
/// line.
pub fn hotspot_window(line: &HotspotLine, face_size: usize) -> Window {
    let mut circles: Vec<(V3, f64)> = (line.island_brushes().iter())
        .map(|b| (b.center, b.radius))
        .collect();
    if circles.is_empty() && !line.is_empty() {
        circles.push((line.line.at(line.length()), line.spec.radius));
    }
    if circles.is_empty() {
        circles.push(([1.0, 0.0, 0.0], line.spec.radius));
    }
    circle_window(&circles, face_size)
}

/// Erodes the islands of a finished hotspot track with stream power, as the
/// Erode brush erodes land. `erosion` holds the cells of the ground from
/// before the stroke. The cells under the islands get the levels of the
/// line, and then `HOTSPOT_ERODE_STEPS` steps erode them. The sea is the
/// base level: the sea floor does not change, and the land goes down to the
/// sea and no lower. A cell keeps a part of its drop that grows with its
/// age, so the old islands have deep valleys and the young ones have few.
/// With a rain shadow, the drop is larger on the side of each island that
/// faces the wind of the rain of `erosion`, and smaller on its lee side.
/// `amount` from 0 to 1 sets the rate. Returns the drops: the levels of the
/// line minus the eroded levels. Lay each plan of the line before the step.
pub fn erode_hotspot(erosion: &mut Erosion, line: &HotspotLine, amount: f64) -> ErodeStep {
    let brushes = line.island_brushes();
    if brushes.is_empty() {
        return erosion.drops_since(erosion.levels(), &brushes);
    }
    erode_with(erosion, line, &line.plan_all(), &brushes, amount)
}

/// `erode_hotspot` with the plan of all of the line and the erode brushes
/// of all of the islands.
fn erode_with(
    erosion: &mut Erosion,
    line: &HotspotLine,
    plan: &HotspotPlan,
    brushes: &[ErodeBrush],
    amount: f64,
) -> ErodeStep {
    let limits = line.spec.limits;
    let elevation = line
        .chain
        .as_ref()
        .map_or_else(Elevation::default, |c| c.elevation);
    // A range with no land keeps each level.
    let sea = elevation.sea_level().min(65535) as u16;
    erosion.set_limits(Limits {
        floor: limits.floor.max(sea),
        ..limits
    });
    let ages: Vec<Cell<f64>> = erosion.levels().iter().map(|_| Cell::new(0.0)).collect();
    let sides: Vec<Cell<f64>> = erosion.levels().iter().map(|_| Cell::new(1.0)).collect();
    let rain = erosion.rain();
    let windward = if rain.is_even() {
        0.0
    } else {
        WINDWARD * rain.shadow.min(1.0)
    };
    erosion.lift_cells(brushes, |i, dir, now| match plan.line.place(dir) {
        LinePlace::On(at) => {
            let age = plan
                .chain
                .as_ref()
                .map_or(0.0, |c| c.age_at(plan.line.length - at.u));
            ages[i].set(age);
            // The side of the nearest island that the cell is on.
            let near = (brushes.iter()).min_by(|a, b| {
                (angle(a.center, dir) / a.radius).total_cmp(&(angle(b.center, dir) / b.radius))
            });
            if let Some(near) = near.filter(|_| windward > 0.0) {
                let out = add(dir, scale(near.center, -dot(dir, near.center)));
                let length = dot(out, out).sqrt();
                if length > 0.0 {
                    let up = dot(scale(out, 1.0 / length), rain.upwind(near.center));
                    sides[i].set(1.0 + windward * up);
                }
            }
            Some(plan.level_of(&plan.volcanoes, now, at, dir))
        }
        _ => None,
    });
    let lifted = erosion.levels().to_vec();
    let radius = brushes.iter().map(|b| b.radius).fold(0.0, f64::max);
    let rate = amount * HOTSPOT_ERODE_RATE * (radius / erosion.cell_angle() / 16.0).sqrt();
    erosion.steps_without_deposits(brushes, rate, HOTSPOT_ERODE_STEPS);
    let kept: Vec<u16> = (lifted
        .iter()
        .zip(erosion.levels())
        .zip(ages.iter().zip(&sides)))
    .map(|((&before, &now), (age, side))| {
        let age = age.get();
        let gain = 1.0 + OLD_GAIN * smoothstep(KEEP_MYR, 2.0 * KEEP_MYR, age);
        let part = (age / KEEP_MYR).min(1.0).powi(2) * gain * side.get();
        let drop = f64::from(before.saturating_sub(now)) * part;
        // The windward drop is larger than the drop of the steps, and
        // it stops at the sea.
        let room = f64::from(before.saturating_sub(sea));
        before - drop.min(room).round() as u16
    })
    .collect();
    erosion.drops_since_to(&lifted, &kept, brushes)
}

/// The room around the erode brush of an island in the window of its
/// part, as a part of the radius of the brush, and the least room in cells.
const PART_ROOM: f64 = 0.15;
const PART_ROOM_CELLS: f64 = 4.0;

/// The windows of the erosion of a finished hotspot track.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HotspotWindows {
    /// The window of all of the chain, as `hotspot_window`. The step of the
    /// erosion has its cells.
    pub whole: Window,
    /// The windows of the cells that erode, on the cells of `whole`. Each
    /// holds the erode brushes of one island or of a group of islands, and
    /// room for the flow. No two parts have a cell in common, so each part
    /// erodes alone.
    pub parts: Vec<Window>,
}

/// The windows of the erosion of a finished hotspot track: the window of
/// all of the chain, and a part of it around each island. The islands
/// whose parts overlap share one part.
pub fn hotspot_windows(line: &HotspotLine, face_size: usize) -> HotspotWindows {
    let whole = hotspot_window(line, face_size);
    let side = whole.cells as i64;
    let down = |c: f64| c.floor() as i64;
    let up = |c: f64| c.ceil() as i64;
    // The cells of each part from its first cell to past its last cell:
    // x0, y0, x1, and y1.
    let mut parts: Vec<[i64; 4]> = Vec::new();
    for brush in line.island_brushes() {
        let reach = brush.radius * (1.0 + PART_ROOM);
        let c = brush.center;
        let other = if c[0].abs() < 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 1.0, 0.0]
        };
        let e1 = normalize(cross(c, other));
        let e2 = cross(c, e1);
        let (mut lo, mut hi) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
        for k in 0..64 {
            let a = std::f64::consts::TAU * k as f64 / 64.0;
            let side = add(scale(e1, a.cos()), scale(e2, a.sin()));
            let d = add(scale(c, reach.cos()), scale(side, reach.sin()));
            if let Some((u, v)) = whole.place(d) {
                lo = [lo[0].min(u), lo[1].min(v)];
                hi = [hi[0].max(u), hi[1].max(v)];
            }
        }
        if lo[0] > hi[0] {
            continue;
        }
        let room = PART_ROOM_CELLS;
        let part = [
            down(lo[0] - room).clamp(0, side),
            down(lo[1] - room).clamp(0, side),
            up(hi[0] + room).clamp(0, side),
            up(hi[1] + room).clamp(0, side),
        ];
        if part[0] < part[2] && part[1] < part[3] {
            parts.push(part);
        }
    }
    // Makes each part square and joins the parts that overlap, until no
    // two overlap.
    let square = |part: &mut [i64; 4]| {
        let size = (part[2] - part[0]).max(part[3] - part[1]);
        for axis in 0..2 {
            part[axis] = part[axis].min(side - size);
            part[axis + 2] = part[axis] + size;
        }
    };
    loop {
        parts.iter_mut().for_each(square);
        let overlap =
            |a: &[i64; 4], b: &[i64; 4]| a[0] < b[2] && b[0] < a[2] && a[1] < b[3] && b[1] < a[3];
        let pair = (0..parts.len())
            .flat_map(|i| (i + 1..parts.len()).map(move |j| (i, j)))
            .find(|&(i, j)| overlap(&parts[i], &parts[j]));
        let Some((i, j)) = pair else {
            break;
        };
        let b = parts.swap_remove(j);
        let a = &mut parts[i];
        *a = [
            a[0].min(b[0]),
            a[1].min(b[1]),
            a[2].max(b[2]),
            a[3].max(b[3]),
        ];
    }
    parts.sort_unstable_by_key(|p| (p[1], p[0]));
    let cell = whole.cell as i64;
    let parts = parts
        .iter()
        .map(|p| Window {
            x0: whole.x0 + p[0] * cell,
            y0: whole.y0 + p[1] * cell,
            cells: (p[2] - p[0]) as usize,
            ..whole
        })
        .collect();
    HotspotWindows { whole, parts }
}

/// The cells of the erosion of a finished hotspot track: one erosion for
/// each part of its `HotspotWindows`.
pub struct IslandErosion {
    whole: Window,
    parts: Vec<Erosion>,
    limits: Limits,
    channel: ChannelShape,
}

impl IslandErosion {
    /// An erosion of the parts of `windows`. `parts` has the cells of each
    /// part, in the order of the parts. No river comes into a part from
    /// outside. A river has the stream power that it has in the whole
    /// window.
    pub fn new(windows: &HotspotWindows, parts: &[WindowHeights]) -> IslandErosion {
        assert_eq!(windows.parts.len(), parts.len(), "the number of parts");
        let parts = (windows.parts.iter().zip(parts))
            .map(|(&window, heights)| {
                assert_eq!(heights.window(), window, "the window of a part");
                let mut erosion = Erosion::window_alone(heights);
                erosion.share_rivers(&windows.whole);
                erosion
            })
            .collect();
        IslandErosion {
            whole: windows.whole,
            parts,
            limits: Limits::default(),
            channel: ChannelShape::default(),
        }
    }

    /// The window of the cells of each step.
    pub fn whole(&self) -> Window {
        self.whole
    }

    /// As `Erosion::set_limits`.
    pub fn set_limits(&mut self, limits: Limits) {
        self.limits = limits;
        self.parts.iter_mut().for_each(|p| p.set_limits(limits));
    }

    /// As `Erosion::set_rain`.
    pub fn set_rain(&mut self, rain: Rain) {
        self.parts.iter_mut().for_each(|p| p.set_rain(rain));
    }

    /// As `Erosion::set_channel`.
    pub fn set_channel(&mut self, channel: ChannelShape) {
        self.channel = channel;
        self.parts.iter_mut().for_each(|p| p.set_channel(channel));
    }

    /// As `Erosion::set_branching`.
    pub fn set_branching(&mut self, seed: u32, branching: f64) {
        (self.parts.iter_mut()).for_each(|p| p.set_branching(seed, branching));
    }
}

/// Erodes the islands of a finished hotspot track as `erode_hotspot` does,
/// with each part of the erosion on its own cells. The sea stops the water
/// between the parts, so the parts erode on up to `threads` threads at the
/// same time. The result does not depend on `threads`. Returns the drops on
/// the cells of the whole window.
pub fn erode_islands(
    erosion: &mut IslandErosion,
    line: &HotspotLine,
    amount: f64,
    threads: usize,
) -> ErodeStep {
    let brushes = line.island_brushes();
    let count = erosion.parts.len();
    let mut steps: Vec<Option<ErodeStep>> = (0..count).map(|_| None).collect();
    if !brushes.is_empty() && count > 0 {
        // The rain grid of each part is that of the whole window.
        if let Some([x, y]) = near_start(&erosion.whole, &brushes) {
            let whole = erosion.whole;
            let cell = whole.cell as i64;
            for part in &mut erosion.parts {
                let ErodeGrid::Window(window) = part.grid() else {
                    continue;
                };
                let (dx, dy) = ((window.x0 - whole.x0) / cell, (window.y0 - whole.y0) / cell);
                part.set_rain_grid([x as i64 - dx, y as i64 - dy]);
            }
        }
        let plan = line.plan_all();
        // The largest parts start first.
        let mut order: Vec<usize> = (0..count).collect();
        order.sort_by_key(|&i| std::cmp::Reverse(erosion.parts[i].side()));
        let slots: Vec<Mutex<(&mut Erosion, &mut Option<ErodeStep>)>> =
            (erosion.parts.iter_mut().zip(steps.iter_mut()))
                .map(Mutex::new)
                .collect();
        let next = AtomicUsize::new(0);
        let work = || {
            loop {
                let k = next.fetch_add(1, Ordering::Relaxed);
                let Some(&i) = order.get(k) else {
                    break;
                };
                let mut slot = slots[i].lock().expect("a part is not poisoned");
                let (part, step) = &mut *slot;
                let _span =
                    tracing::info_span!("erode.island", cells = part.levels().len()).entered();
                **step = Some(erode_with(part, line, &plan, &brushes, amount));
            }
        };
        let threads = threads.clamp(1, count);
        std::thread::scope(|scope| {
            for _ in 1..threads {
                scope.spawn(work);
            }
            work();
        });
    }
    let steps: Vec<ErodeStep> = steps.into_iter().flatten().collect();
    ErodeStep::of_parts(erosion.whole, &steps, erosion.limits, erosion.channel)
}

/// The floor under a line in meters at each distance from its end: the mean
/// of the floor of `map` on the line and `FLOOR_ACROSS` times `largest` to
/// each side, smoothed along the line with a spread of `FLOOR_SMOOTH` times
/// `spacing`. A texel is `step` radians.
fn smooth_floor(
    map: &Heightmap,
    line: &StrokeLine,
    largest: f64,
    spacing: f64,
    step: f64,
) -> impl Fn(f64) -> f64 {
    let elevation = map.elevation();
    let meters = elevation.meters_per_level();
    let length = line.length();
    let ds = (0.5 * spacing).max(step).max(length / 4096.0);
    let count = (length / ds).ceil() as usize + 1;
    let ds = length / (count - 1).max(1) as f64;
    let across = FLOOR_ACROSS * largest;
    let raw: Vec<f64> = (0..count)
        .map(|i| {
            let (dir, tangent, _) = line.frame(length - i as f64 * ds);
            let left = normalize(cross(dir, tangent));
            let sum: f64 = [-across, 0.0, across]
                .iter()
                .map(|&a| {
                    let p = normalize(add(scale(dir, a.cos()), scale(left, a.sin())));
                    elevation.min + map.level_at(p) * meters
                })
                .sum();
            sum / 3.0
        })
        .collect();
    let sigma = (FLOOR_SMOOTH * spacing / ds).max(1e-9);
    let half = (3.0 * sigma).ceil() as i64;
    let weights: Vec<f64> = (-half..=half)
        .map(|j| (-0.5 * (j as f64 / sigma).powi(2)).exp())
        .collect();
    let smooth: Vec<f64> = (0..count as i64)
        .map(|i| {
            let (mut sum, mut total) = (0.0, 0.0);
            for (j, w) in (-half..=half).zip(&weights) {
                if let Some(&z) = usize::try_from(i + j).ok().and_then(|k| raw.get(k)) {
                    sum += w * z;
                    total += w;
                }
            }
            sum / total
        })
        .collect();
    move |s: f64| {
        let x = (s / ds).clamp(0.0, (count - 1) as f64);
        let i = (x.floor() as usize).min(count.saturating_sub(2));
        let t = x - i as f64;
        match (smooth.get(i), smooth.get(i + 1)) {
            (Some(&a), Some(&b)) => a + (b - a) * t,
            (Some(&a), None) => a,
            _ => 0.0,
        }
    }
}

/// The field that moves the volcanoes of a chain with seed `seed` across
/// the line, with a mean distance `spacing` and a texel `step` in radians.
fn bend_field(seed: u32, spacing: f64, step: f64) -> LineField {
    LineField {
        seed: seed ^ SALT_BEND,
        coarse: BEND_SIZE * spacing,
        texel: step,
        along_fine: f64::INFINITY,
        slope: BEND_SLOPE,
        along_slope: 0.0,
    }
}

/// The envelope of the heights of the volcanoes `x` mean distances past the
/// group at the hotspot.
fn envelope(x: f64) -> f64 {
    let x = x.max(0.0);
    1.0 - OLDER * (x / OLDER_SIZE).min(1.0)
        - OLDEST * (1.0 - (-(x - OLDER_SIZE).max(0.0) / OLDEST_SIZE).exp())
}

/// The seed of a chain with its hotspot at `end`. The place is in steps of
/// about 1 m on a world of the size of the Earth.
pub(crate) fn place_seed(seed: u32, end: V3) -> u32 {
    let q = |x: f64| (x * f64::from(1u32 << 23)).round() as i64 as u32;
    hash(q(end[0]), q(end[1]), q(end[2]), seed)
}

/// The growth of a volcano at an age in millions of years.
fn growth(age: f64) -> f64 {
    GROW_FROM + (1.0 - GROW_FROM) * smoothstep(0.0, GROW_MYR, age)
}

/// The 16-bit level of an elevation in meters in a range, with no rounding.
fn level_of_m(elevation: Elevation, m: f64) -> f64 {
    (m - elevation.min) / elevation.meters_per_level()
}

/// The height of a volcano with the edifice `e` over the level `base`, with
/// its wave-cut top and its reef, and the part of the rounding of `join`
/// that it takes: 0 with a wave-cut top, else 1 where the reef does not
/// change it, and 0 where the reef changes it by `FREE_M` or more.
fn shaped(v: &Volcano, elevation: Elevation, base: f64, e: f64) -> (f64, f64) {
    let per_m = 1.0 / elevation.meters_per_level();
    let z = base + e;
    let cap = v.get(CAP);
    let mut s = if cap < f64::from(NO_CAP) {
        // The platform is at the cap where the top of the volcano is, and it
        // slopes down to its edge.
        let k = PLATFORM_RELIEF;
        let edge = cap - k / (1.0 - k) * (PLATFORM_M + WAVE_BASE_M) * per_m;
        smooth_min(z, edge + k * (z - edge), CAP_ROUND_M * per_m)
    } else {
        z
    };
    let band = v.get(RIM);
    if band > 0.0 {
        // The reef is flat at its top from `band` below the old shore up,
        // and its outer wall goes down from there.
        let shore = v.get(SHORE);
        let top = level_of_m(elevation, REEF_TOP_M);
        let reef = (top - REEF_WALL * (shore - band - z)).min(top);
        let outer = s.max(reef);
        let lagoon = v.get(LAGOON);
        let inner = if lagoon > 0.0 {
            smoothstep(0.0, 0.15, (z - shore) / band)
        } else {
            0.0
        };
        let reefed = outer + (lagoon - outer) * inner;
        s += (reefed - s) * v.get(REEF);
    }
    let free = if cap < f64::from(NO_CAP) {
        0.0
    } else {
        (1.0 - (s - z).abs() / (FREE_M * per_m)).max(0.0)
    };
    ((s - base).max(0.0), free)
}

/// The join of the heights of two volcanoes, each with the part of the
/// rounding that it takes: their maximum, rounded by `JOIN_M` where both
/// are high. Thus two shields merge, and two flat tops do not get a bump.
fn join(elevation: Elevation, (a, fa): (f64, f64), (b, fb): (f64, f64)) -> (f64, f64) {
    let free = fa.min(fb);
    let k = (JOIN_M / elevation.meters_per_level() * free).min(a).min(b);
    if k <= 0.0 {
        return (a.max(b), free);
    }
    let h = (k - (a - b).abs()).max(0.0) / k;
    (a.max(b) + 0.25 * k * h * h, free)
}

impl Heightmap {
    /// Lays the hotspot track of a plan on the ground from before the
    /// stroke, as `ridge` lays an ocean ridge. Call this in a stroke.
    /// Returns the number of texels that changed.
    pub fn hotspot(&mut self, plan: &HotspotPlan) -> usize {
        let n = self.face_size();
        assert_eq!(plan.face_size, n, "the face size of the plan");
        const BLOCK: usize = 32;
        let mut changed = 0;
        let mut near = Vec::new();
        for (face, rect) in plan.rects.into_iter().enumerate() {
            let Some(rect) = rect else { continue };
            for by in (rect.y0..rect.y1).step_by(BLOCK) {
                for bx in (rect.x0..rect.x1).step_by(BLOCK) {
                    let (x1, y1) = ((bx + BLOCK).min(rect.x1), (by + BLOCK).min(rect.y1));
                    // The volcanoes that reach the block.
                    let middle = self.texel_dir(face, (bx + x1) / 2, (by + y1) / 2);
                    let corners = [(bx, by), (x1 - 1, y1 - 1), (bx, y1 - 1), (x1 - 1, by)];
                    let far = corners
                        .map(|(x, y)| angle(middle, self.texel_dir(face, x, y)))
                        .into_iter()
                        .fold(0.0, f64::max)
                        + 2.0 * FRAC_PI_2 / n as f64;
                    near.clear();
                    near.extend(
                        (plan.volcanoes.iter())
                            .filter(|v| angle(v.center(), middle) < v.reach() + far),
                    );
                    for y in by..y1 {
                        for x in bx..x1 {
                            let p = self.texel_dir(face, x, y);
                            let place = match plan.line.place(p) {
                                LinePlace::Far => continue,
                                LinePlace::Off => None,
                                LinePlace::On(place) => Some(place),
                            };
                            let start = self.level_before(face, x, y);
                            let new = place.map_or(start, |at| plan.level_of(&near, start, at, p));
                            if new != self.get(face, x as i64, y as i64) {
                                self.set(face, x, y, new);
                                changed += 1;
                            }
                        }
                    }
                }
            }
        }
        changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::line::LINE_SPACING;
    use crate::math::lonlat_to_dir;

    const KM: f64 = 6371.0;
    const N: usize = 2048;
    const FLOOR_M: f64 = -5448.0;

    fn test_level(m: f64) -> u16 {
        Elevation::default().level(m)
    }

    fn spec() -> Hotspot {
        Hotspot {
            radius: HOTSPOT_RADIUS_KM / KM,
            height_m: HOTSPOT_HEIGHT_M,
            speed_mm: HOTSPOT_SPEED_MM,
            spacing: HOTSPOT_SPACING,
            reefs: false,
            age_progression: true,
            chain_age_myr: HOTSPOT_CHAIN_AGE_MYR,
            world_km: KM,
            seed: 7,
            limits: Limits::default(),
        }
    }

    fn seeded(seed: u32) -> Hotspot {
        Hotspot { seed, ..spec() }
    }

    /// A line along the equator from longitude `from` to `to` in degrees,
    /// with the point spacing of the app and a flow.
    fn line(spec: Hotspot, n: usize, from: f64, to: f64, flow: f64) -> HotspotLine {
        let mut line = HotspotLine::new(spec, n);
        let step = (LINE_SPACING * line.spec().radius).to_degrees();
        let count = ((to - from).abs() / step).ceil() as usize;
        for i in 0..=count {
            let lon = from + (to - from) * i as f64 / count as f64;
            line.push(lonlat_to_dir(lon, 0.0), flow);
        }
        line
    }

    /// Lays a finished line on flat floor. Returns the map, with the ground
    /// from before the stroke in `before`.
    fn lay(line: &mut HotspotLine, n: usize, floor_m: f64) -> (Heightmap, Heightmap) {
        let before = Heightmap::new(n, test_level(floor_m));
        let mut map = Heightmap::new(n, test_level(floor_m));
        line.finish(&map);
        map.begin_stroke();
        let mut from = 0;
        while from < line.len() {
            let plan = line.plan(from);
            map.hotspot(&plan);
            from = plan.end;
        }
        map.end_stroke();
        (map, before)
    }

    /// Lays a finished line on flat floor with its erosion at `amount`.
    fn lay_eroded(line: &mut HotspotLine, n: usize, amount: f64) -> Heightmap {
        lay_eroded_in(line, n, amount, Rain::default())
    }

    /// `lay_eroded` with a rain.
    fn lay_eroded_in(line: &mut HotspotLine, n: usize, amount: f64, rain: Rain) -> Heightmap {
        let mut map = Heightmap::new(n, test_level(FLOOR_M));
        line.finish(&map);
        let step = island_step(line, &map, amount, rain, 4);
        map.begin_stroke();
        let mut from = 0;
        while from < line.len() {
            let plan = line.plan(from);
            map.hotspot(&plan);
            from = plan.end;
        }
        map.erode(&step);
        map.end_stroke();
        map
    }

    /// The erosion of a finished line on the ground of `map`, on `threads`
    /// threads.
    fn island_step(
        line: &HotspotLine,
        map: &Heightmap,
        amount: f64,
        rain: Rain,
        threads: usize,
    ) -> ErodeStep {
        let windows = hotspot_windows(line, map.face_size());
        let parts: Vec<WindowHeights> = (windows.parts.iter())
            .map(|&w| WindowHeights::new(map, w))
            .collect();
        let mut erosion = IslandErosion::new(&windows, &parts);
        erosion.set_branching(line.spec().seed, 0.5);
        erosion.set_rain(rain);
        erode_islands(&mut erosion, line, amount, threads)
    }

    #[test]
    fn the_islands_of_a_chain_erode_in_separate_windows_on_any_number_of_threads() {
        let mut line = line(spec(), N, -10.0, 10.0, 1.0);
        let map = Heightmap::new(N, test_level(FLOOR_M));
        line.finish(&map);
        let windows = hotspot_windows(&line, N);
        let whole = windows.whole;
        let parts = &windows.parts;
        assert!(parts.len() > 1, "{} parts", parts.len());
        let span = |p: &Window| {
            let end = (p.cells * p.cell) as i64;
            (p.x0, p.y0, p.x0 + end, p.y0 + end)
        };
        let all = span(&whole);
        let cell = whole.cell as i64;
        for part in parts {
            let p = span(part);
            assert_eq!(part.cell, whole.cell);
            assert_eq!(((p.0 - all.0) % cell, (p.1 - all.1) % cell), (0, 0));
            assert!(p.0 >= all.0 && p.1 >= all.1 && p.2 <= all.2 && p.3 <= all.3);
        }
        let area: usize = parts.iter().map(|p| p.cells * p.cells).sum();
        assert!(area < whole.cells * whole.cells);
        // No two parts have a cell in common.
        for (i, a) in parts.iter().enumerate() {
            for b in &parts[i + 1..] {
                let (a, b) = (span(a), span(b));
                assert!(a.2 <= b.0 || b.2 <= a.0 || a.3 <= b.1 || b.3 <= a.1);
            }
        }
        // Each island is in the window of one part.
        for brush in line.island_brushes() {
            let holds = |p: &&Window| {
                let (u, v) = p.place(brush.center).unwrap();
                (0.0..p.cells as f64).contains(&u) && (0.0..p.cells as f64).contains(&v)
            };
            assert_eq!(parts.iter().filter(holds).count(), 1);
        }
        let rain = Rain {
            wind: 45.0,
            shadow: 0.6,
        };
        let one = island_step(&line, &map, 0.5, rain, 1);
        assert_eq!(one.grid(), ErodeGrid::Window(whole));
        assert!(one.drops().iter().any(|&d| d > 0));
        for threads in [2, 3, 16] {
            let many = island_step(&line, &map, 0.5, rain, threads);
            assert!(one.drops() == many.drops(), "{threads} threads");
            assert_eq!(one.rects(), many.rects());
        }
    }

    /// The time of the erosion of a long chain at a face of 8,192 on one
    /// window and on the windows of the islands, and the difference of the
    /// heights of the two.
    #[test]
    #[ignore = "manual"]
    fn manual_island_erosion_time() {
        let n = 8192;
        let mut line = line(spec(), n, -17.0, 17.0, 1.0);
        let map = Heightmap::new(n, test_level(FLOOR_M));
        line.finish(&map);
        let rain = Rain {
            wind: 45.0,
            shadow: 0.6,
        };
        let time = std::time::Instant::now();
        let mut erosion =
            Erosion::window_alone(&WindowHeights::new(&map, hotspot_window(&line, n)));
        erosion.set_branching(line.spec().seed, 0.5);
        erosion.set_rain(rain);
        let old = erode_hotspot(&mut erosion, &line, 0.5);
        let old_s = time.elapsed().as_secs_f64();
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let time = std::time::Instant::now();
        island_step(&line, &map, 0.5, rain, 1);
        let one_s = time.elapsed().as_secs_f64();
        let time = std::time::Instant::now();
        let new = island_step(&line, &map, 0.5, rain, threads);
        let new_s = time.elapsed().as_secs_f64();
        let windows = hotspot_windows(&line, n);
        let whole = windows.whole;
        let cells: usize = windows.parts.iter().map(|p| p.cells * p.cells).sum();
        println!(
            "window {} cells of {} texels, {} parts with {:.1} % of the cells",
            whole.cells,
            whole.cell,
            windows.parts.len(),
            100.0 * cells as f64 / (whole.cells * whole.cells) as f64
        );
        println!(
            "one window {old_s:.2} s, the islands on 1 thread {one_s:.2} s, \
             on {threads} threads {new_s:.2} s"
        );
        let meters = Elevation::default().meters_per_level();
        let eroded = old.drops().iter().filter(|&&d| d > 0).count();
        let diffs: Vec<i32> = (old.drops().iter().zip(new.drops()))
            .map(|(&a, &b)| i32::from(a) - i32::from(b))
            .collect();
        let changed = diffs.iter().filter(|&&d| d != 0).count();
        let largest = diffs.iter().map(|d| d.abs()).max().unwrap_or(0);
        let sum: f64 = diffs.iter().map(|&d| f64::from(d).abs()).sum();
        let drops: f64 = old.drops().iter().map(|&d| f64::from(d)).sum();
        println!(
            "{eroded} eroded cells, largest drop {:.0} m; {changed} cells differ, \
             by {:.1} m at most; the differences are {:.3} % of the sum of the drops",
            f64::from(*old.drops().iter().max().unwrap()) * meters,
            f64::from(largest) * meters,
            100.0 * sum / drops.max(1.0)
        );
    }

    #[test]
    fn age_is_distance_from_the_end_over_plate_speed() {
        let spec = spec();
        let (from, to) = (-6.0, 6.0);
        let mut line = line(spec, N, from, to, 1.0);
        lay(&mut line, N, FLOOR_M);
        let length = line.length();
        // 90 mm/yr is 90 km in a million years.
        assert!((line.age(length - 90.0 / KM) - 1.0).abs() < 1e-9);
        assert_eq!(line.age(length), 0.0);
        let chain = line.chain.clone().unwrap();
        for (v, &age) in chain.volcanoes.iter().zip(&chain.ages) {
            let (_, u) = line.line.nearest(v.center());
            assert!((age - line.age(u)).abs() < 0.02, "{age} {}", line.age(u));
        }
        assert_eq!(chain.ages[0], 0.0);
        assert!(angle(chain.volcanoes[0].center(), lonlat_to_dir(to, 0.0)) < 0.25 * spec.radius);
    }

    #[test]
    fn chains_in_other_places_differ_with_the_same_seed() {
        let spec = spec();
        let chain = |from: f64| {
            let mut line = line(spec, N, from, from + 40.0, 1.0);
            lay(&mut line, N, FLOOR_M);
            line.chain.clone().unwrap()
        };
        let (a, b) = (chain(-20.0), chain(-60.0));
        // The same stroke in the same place gives the same chain.
        assert_eq!(a.heights_m, chain(-20.0).heights_m);
        // The same stroke in another place gives another chain.
        assert_ne!(a.heights_m, b.heights_m);
    }

    /// The summit of each volcano at its full height before erosion, in
    /// meters, on flat floor at `floor_m`.
    fn summits(chain: &Chain, floor_m: f64) -> Vec<f64> {
        let swell = chain.swell_m(GROW_MYR);
        (chain.heights_m.iter().zip(&chain.swell_parts))
            .map(|(h, part)| floor_m + swell * part + h)
            .collect()
    }

    #[test]
    fn the_tallest_volcano_has_its_summit_at_the_height_setting() {
        let meters = Elevation::default().meters_per_level();
        for floor_m in [-2500.0, -6000.0] {
            for seed in 0..4 {
                let spec = seeded(seed);
                let mut line = line(spec, N, -10.0, 10.0, 1.0);
                let floor_m = Elevation::default().meters(test_level(floor_m));
                lay(&mut line, N, floor_m);
                let chain = line.chain.clone().unwrap();
                let top = summits(&chain, floor_m)
                    .into_iter()
                    .fold(f64::MIN, f64::max);
                let error = top - HOTSPOT_HEIGHT_M;
                assert!(error.abs() < meters, "{floor_m} {seed}: {top}");
            }
        }
    }

    #[test]
    fn a_summit_under_the_floor_gives_no_volcanoes() {
        let spec = Hotspot {
            height_m: -4000.0,
            ..spec()
        };
        let mut line = line(spec, N, -6.0, 6.0, 1.0);
        lay(&mut line, N, -3000.0);
        assert!(line.volcanoes().is_empty());
    }

    #[test]
    fn the_size_of_the_volcanoes_scales_with_the_radius() {
        let largest = |radius_km: f64| {
            let spec = Hotspot {
                radius: radius_km / KM,
                height_m: 2000.0,
                ..spec()
            };
            let mut line = line(spec, N, -10.0, 10.0, 1.0);
            let map = Heightmap::new(N, test_level(-4000.0));
            line.finish(&map);
            (line.volcanoes().iter())
                .map(|v| v.base_radius())
                .fold(0.0, f64::max)
        };
        let ratio = largest(200.0) / largest(100.0);
        assert!((ratio - 2.0).abs() < 0.02, "{ratio}");
    }

    #[test]
    fn the_spacing_sets_the_distance_between_volcanoes_and_not_their_size() {
        let chain = |spacing: f64| {
            let spec = Hotspot { spacing, ..spec() };
            let mut line = line(spec, N, -20.0, 20.0, 1.0);
            line.finish(&Heightmap::new(N, test_level(FLOOR_M)));
            let largest = (line.volcanoes().iter())
                .map(|v| v.base_radius())
                .fold(0.0, f64::max);
            (line.volcanoes().len() as f64, largest)
        };
        let (one, one_largest) = chain(1.0);
        let (two, two_largest) = chain(2.0);
        let ratio = two / one;
        assert!((0.35..0.65).contains(&ratio), "{two} of {one}");
        assert!((two_largest / one_largest - 1.0).abs() < 0.02);
    }

    #[test]
    fn the_spacing_goes_inside_its_range() {
        let spacing = |spacing: f64| {
            let spec = Hotspot { spacing, ..spec() };
            HotspotLine::new(spec, N).spec().spacing
        };
        assert_eq!(spacing(0.1), HOTSPOT_SPACING_RANGE.0);
        assert_eq!(spacing(10.0), HOTSPOT_SPACING_RANGE.1);
        assert_eq!(spacing(1.5), 1.5);
    }

    #[test]
    fn a_non_age_progressive_chain_has_one_age_at_any_plate_speed() {
        let chain = |speed_mm: f64| {
            let spec = Hotspot {
                age_progression: false,
                speed_mm,
                ..spec()
            };
            let mut line = line(spec, N, -10.0, 10.0, 1.0);
            let (map, _) = lay(&mut line, N, FLOOR_M);
            (line.chain.clone().unwrap(), map)
        };
        let (slow, slow_map) = chain(30.0);
        let (fast, fast_map) = chain(150.0);
        assert!(slow.ages.len() > 10, "{}", slow.ages.len());
        assert!(slow.ages.iter().all(|&a| a == HOTSPOT_CHAIN_AGE_MYR));
        assert_eq!(slow.ages, fast.ages);
        assert_eq!(slow.heights_m, fast.heights_m);
        assert_same(&slow_map, &fast_map);
    }

    #[test]
    fn the_chain_age_goes_inside_its_range() {
        let age = |chain_age_myr: f64| {
            let spec = Hotspot {
                chain_age_myr,
                ..spec()
            };
            HotspotLine::new(spec, N).spec().chain_age_myr
        };
        assert_eq!(age(-1.0), HOTSPOT_CHAIN_AGE_RANGE.0);
        assert_eq!(age(80.0), HOTSPOT_CHAIN_AGE_RANGE.1);
        assert_eq!(age(12.0), 12.0);
    }

    #[test]
    fn a_non_age_progressive_chain_erodes() {
        let spec = Hotspot {
            age_progression: false,
            chain_age_myr: 3.0,
            ..spec()
        };
        let mut a = line(spec, N, -6.0, 6.0, 1.0);
        let mut b = line(spec, N, -6.0, 6.0, 1.0);
        let eroded = lay_eroded(&mut a, N, 1.0);
        let plain = lay_eroded(&mut b, N, 0.0);
        let sea = test_level(0.0);
        let (mut land, mut lowered) = (0, 0);
        for face in 0..FACES {
            for y in (0..N as i64).step_by(2) {
                for x in (0..N as i64).step_by(2) {
                    let (p, e) = (plain.get(face, x, y), eroded.get(face, x, y));
                    if p > sea {
                        land += 1;
                        lowered += usize::from(e < p);
                    }
                }
            }
        }
        assert!(land > 100, "{land}");
        assert!(lowered > land / 10, "{lowered} of {land}");
    }

    #[test]
    fn erosion_grades_the_islands_to_the_sea() {
        let n = 2 * N;
        let mut line = line(spec(), n, -6.0, 6.0, 1.0);
        let eroded = lay_eroded(&mut line, n, 1.0);
        let (plain, _) = lay(&mut line, n, FLOOR_M);
        let sea = test_level(0.0);
        let (mut land, mut lowered, mut drowned) = (0, 0, 0);
        // The texels of face 0 within 8 degrees of the middle of the line.
        let half = (n as f64 * 8.0 / 90.0) as i64;
        let middle = n as i64 / 2;
        for y in middle - half..middle + half {
            for x in middle - half..middle + half {
                let (a, b) = (plain.get(0, x, y), eroded.get(0, x, y));
                if a > sea {
                    land += 1;
                    lowered += usize::from(b < a);
                    drowned += usize::from(b < sea);
                } else {
                    // The sea floor does not erode.
                    assert_eq!(a, b, "{x} {y}");
                }
            }
        }
        // The land goes down to the sea and no lower, so no island is a
        // ring around a drowned basin.
        assert!(lowered > land / 4, "{lowered} of {land}");
        assert_eq!(drowned, 0);
    }

    #[test]
    fn ground_past_the_reach_of_the_swell_does_not_change() {
        let spec = spec();
        let mut line = line(spec, N, -10.0, 10.0, 1.0);
        let (map, before) = lay(&mut line, N, FLOOR_M);
        let reach = REACH * SWELL_REACH * line.spec().radius;
        let (mut near, mut far) = (0, 0);
        for face in 0..FACES {
            for y in (0..N).step_by(3) {
                for x in (0..N).step_by(3) {
                    let (xi, yi) = (x as i64, y as i64);
                    if map.get(face, xi, yi) == before.get(face, xi, yi) {
                        continue;
                    }
                    let (d, _) = line.line.nearest(map.texel_dir(face, x, y));
                    if d > reach {
                        far += 1;
                    } else {
                        near += 1;
                    }
                }
            }
        }
        assert!(near > 1000);
        assert_eq!(far, 0);
    }

    /// Asserts that two heightmaps have the same level at each other texel.
    fn assert_same(a: &Heightmap, b: &Heightmap) {
        let n = a.face_size();
        for face in 0..FACES {
            for y in (0..n).step_by(2) {
                for x in (0..n).step_by(2) {
                    let (x, y) = (x as i64, y as i64);
                    assert_eq!(a.get(face, x, y), b.get(face, x, y));
                }
            }
        }
    }

    #[test]
    fn equal_strokes_give_equal_results() {
        let spec = spec();
        let mut a = line(spec, N, -6.0, 6.0, 0.8);
        let mut b = line(spec, N, -6.0, 6.0, 0.8);
        let a = lay_eroded(&mut a, N, 0.5);
        let b = lay_eroded(&mut b, N, 0.5);
        assert_same(&a, &b);
    }
}
