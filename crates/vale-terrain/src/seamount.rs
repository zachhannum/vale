//! The seamounts brush.
//!
//! The volcanoes are the points of a seeded field on the sphere. A step
//! grows the volcanoes under the brush toward their full height. A texel
//! gets its level from before the stroke plus each volcano near it, times
//! the growth of that volcano. Thus a step over grown volcanoes changes
//! nothing, and a step adds no new volcanoes where the field has none.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, PI, TAU};
use std::hash::{BuildHasherDefault, Hasher};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use crate::cube::{FACES, face_dir, unwarp};
use crate::heightmap::{Heightmap, Limits, TexelRect, brush_rect, falloff, hash, noise3};
use crate::line::{smoothstep, unit};
use crate::margin::{smooth_max, smooth_min};
use crate::math::{V3, angle, cross, dot, normalize};

/// The number of 32-bit numbers of one volcano in `SeamountPlan::floats`.
pub const VOLCANO_FLOATS: usize = 64;

/// The largest number of volcanoes in one plan.
pub const PLAN_VOLCANOES: usize = 1024;
/// A rectangle of a step with more volcanoes than a plan holds splits down
/// to this many texels on a side.
const SPLIT_TEXELS: usize = 16;

/// A cell of the moat grid is at most this part of the brush radius.
const MOAT_RADIUS: f64 = 0.125;
/// A cell of the moat grid is at most this part of the flexural length.
const MOAT_FLEX: f64 = 0.25;
/// The moat patch of a plan has at most this many nodes on a side.
pub const MOAT_SIDE: usize = 192;
/// The number of 32-bit numbers before the nodes of a moat patch in
/// `SeamountPlan::floats`.
pub const MOAT_HEADER: usize = 8;
/// The nodes of a tile of the moat grid along one side.
const MOAT_TILE: i64 = 32;
/// The rows of nodes of a tile of the moat grid that one thread adds to at
/// a time.
const MOAT_BAND: usize = 2;
/// A hasher for the keys and the indices of volcanoes.
#[derive(Default)]
struct KeyHasher(u64);

impl Hasher for KeyHasher {
    fn finish(&self) -> u64 {
        self.0
    }

    fn write(&mut self, bytes: &[u8]) {
        for &byte in bytes {
            self.write_u64(u64::from(byte) ^ self.0);
        }
    }

    fn write_u64(&mut self, value: u64) {
        let h = (value ^ self.0).wrapping_mul(0x9E37_79B9_7F4A_7C15);
        self.0 = h ^ (h >> 29);
    }

    fn write_usize(&mut self, value: usize) {
        self.write_u64(value as u64);
    }
}

type KeyMap<K, V> = HashMap<K, V, BuildHasherDefault<KeyHasher>>;

/// A tile of the moat grid: its face and its place on the face, in tiles.
type TileKey = (usize, i64, i64);

/// A rectangle that at least this many volcanoes can reach splits on
/// several threads.
const SPLIT_THREADS_NEAR: usize = 2048;

/// The texels along one side of a bin of a plan.
pub const BIN_TEXELS: usize = 16;
/// The bins of a plan along one side, at most.
const PLAN_BINS: usize = 64;
/// The volcano numbers in the bins of a plan, at most.
const BIN_NUMBERS: usize = 32768;
/// The 32-bit numbers of the bins in `SeamountPlan::floats`, at most.
pub const BIN_FLOATS: usize = PLAN_BINS * PLAN_BINS + 1 + BIN_NUMBERS;

/// The settings of a seamounts stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Seamounts {
    /// The number of seamounts of each height for each 10,000 km².
    pub density: f64,
    /// The characteristic height in meters. The number of seamounts above a
    /// height falls by a factor of e for each step of this height.
    pub height_m: f64,
    /// The age of the floor in millions of years. It sets the elastic
    /// thickness of the plate, and thus the moat of each volcano.
    pub age_myr: f64,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    /// The seed of the field.
    pub seed: u32,
    pub limits: Limits,
}

/// The sea floor under a stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SeaFloor {
    /// The direction of the abyssal hills, a unit vector square to the
    /// center of the window.
    pub fabric: V3,
    /// How strongly the slopes point in one direction, from 0 to 1. Below
    /// `FABRIC_COHERENCE`, `fabric` points north.
    pub coherence: f64,
}

/// One volcano of a plan, as 32-bit numbers. `SeamountPlan::floats` sends
/// them to the shader, which reads the same places.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Volcano(pub [f32; VOLCANO_FLOATS]);

/// The texels that one step changes, and the volcanoes that give the
/// levels there.
#[derive(Clone, Debug)]
pub struct SeamountPlan {
    pub limits: Limits,
    /// The number of texels along one side of a face.
    pub face_size: usize,
    /// The rectangle of each face that changes.
    pub rects: [Option<TexelRect>; FACES],
    /// Each volcano whose edifice reaches a rectangle, with its growth. The
    /// volcanoes that the step grew come first.
    pub volcanoes: Vec<Volcano>,
    /// The number of volcanoes that the step grew.
    pub grown: usize,
    /// The moat of all the volcanoes of the stroke over the rectangle.
    pub moat: MoatPatch,
    /// The volcanoes whose edifice reaches each bin of the rectangle.
    pub bins: PlanBins,
}

/// The volcanoes of a plan whose edifice reaches each bin. Bin `(i, j)`
/// holds the texels from `(i, j) * BIN_TEXELS` of the face, and the bins
/// run from `(x0, y0)`, row by row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PlanBins {
    pub x0: usize,
    pub y0: usize,
    /// The number of bins in a row.
    pub w: usize,
    /// For each bin, the first entry of its volcanoes, then the end of the
    /// last bin. An entry counts from the first of these numbers.
    pub starts: Vec<u32>,
    /// The numbers of the volcanoes of each bin, in the order of the plan.
    pub numbers: Vec<u32>,
}

impl PlanBins {
    /// The bins of `volcanoes` over a rectangle of a face.
    fn new(map: &Heightmap, face: usize, rect: TexelRect, volcanoes: &[Volcano]) -> Self {
        let (x0, y0) = (rect.x0 / BIN_TEXELS, rect.y0 / BIN_TEXELS);
        let (w, h) = bin_count(rect);
        let n = map.face_size();
        let texel = FRAC_PI_2 / n as f64;
        let mut bins = Vec::with_capacity(w * h);
        for j in y0..y0 + h {
            for i in x0..x0 + w {
                let (bx0, by0) = ((i * BIN_TEXELS).max(rect.x0), (j * BIN_TEXELS).max(rect.y0));
                let bx1 = ((i + 1) * BIN_TEXELS).min(rect.x1) - 1;
                let by1 = ((j + 1) * BIN_TEXELS).min(rect.y1) - 1;
                let middle = map.texel_dir(face, (bx0 + bx1) / 2, (by0 + by1) / 2);
                let corners = [(bx0, by0), (bx1, by1), (bx0, by1), (bx1, by0)];
                let size = corners
                    .map(|(x, y)| angle(middle, map.texel_dir(face, x, y)))
                    .into_iter()
                    .fold(0.0, f64::max);
                bins.push((middle, size + 2.0 * texel));
            }
        }
        let mut lists = vec![Vec::new(); w * h];
        let (axis, sign) = (face / 2, if face.is_multiple_of(2) { 1.0 } else { -1.0 });
        for (k, v) in volcanoes.iter().enumerate() {
            let c = v.center();
            // The bins near the center on the face. A texel spans at least
            // half the angle of a texel at the middle of the face.
            let den = sign * c[axis];
            let (a, b) = (c[(axis + 1) % 3] / den, c[(axis + 2) % 3] / den);
            let (mut i0, mut i1, mut j0, mut j1) = (x0, x0 + w, y0, y0 + h);
            if den > 0.0 && a.abs() < 1.5 && b.abs() < 1.5 {
                let at = |s: f64| (crate::cube::warp(s) + 1.0) * 0.5 * n as f64 - 0.5;
                let r = (v.extent() + 4.0 * texel) / (0.5 * texel);
                let range = |m: f64, lo: usize, hi: usize| {
                    let first = ((m - r) / BIN_TEXELS as f64).floor().max(lo as f64);
                    let last = ((m + r) / BIN_TEXELS as f64).floor() + 1.0;
                    (
                        first.min(hi as f64) as usize,
                        last.clamp(lo as f64, hi as f64) as usize,
                    )
                };
                (i0, i1) = range(at(a), i0, i1);
                (j0, j1) = range(at(b), j0, j1);
            }
            for j in j0..j1 {
                for i in i0..i1 {
                    let bin = (j - y0) * w + (i - x0);
                    let (middle, size) = bins[bin];
                    if angle(c, middle) < size + v.extent() {
                        lists[bin].push(k as u32);
                    }
                }
            }
        }
        let first = (w * h + 1) as u32;
        let mut starts = Vec::with_capacity(w * h + 1);
        let mut numbers = Vec::new();
        for list in lists {
            starts.push(first + numbers.len() as u32);
            numbers.extend(list);
        }
        starts.push(first + numbers.len() as u32);
        PlanBins {
            x0,
            y0,
            w,
            starts,
            numbers,
        }
    }
}

/// The number of bins of a rectangle across and down.
fn bin_count(rect: TexelRect) -> (usize, usize) {
    let w = (rect.x1 - 1) / BIN_TEXELS + 1 - rect.x0 / BIN_TEXELS;
    let h = (rect.y1 - 1) / BIN_TEXELS + 1 - rect.y0 / BIN_TEXELS;
    (w, h)
}

/// The nodes of the moat grid that cover the rectangle of a plan. Node
/// `(i, j)` is at texel `(i * stride, j * stride)` of the face, and the
/// nodes run from `(x0, y0)`, row by row. A node holds the sum of growth
/// times moat of each volcano, in 16-bit steps.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MoatPatch {
    pub x0: i64,
    pub y0: i64,
    pub w: usize,
    pub h: usize,
    pub stride: usize,
    pub values: Vec<f64>,
}

/// The moat of all the volcanoes of a stroke, on a grid of each face. The
/// grid has a node at each `stride` texels, and it reaches 2 nodes past the
/// face edge. With a stride of 1, the nodes are the texels.
#[derive(Clone, Debug)]
struct MoatGrid {
    n: usize,
    stride: usize,
    /// Tiles of `MOAT_TILE` by `MOAT_TILE` nodes, by face and tile.
    tiles: HashMap<TileKey, MoatTile>,
    /// The flat face coordinate of each node index from -2.
    flats: Vec<f64>,
    /// With a stride over 1, `e^-ξ (cos ξ + sin ξ)` at each `MOAT_TABLE_STEP`
    /// of ξ, the flexural distance. With a stride of 1, the moat is exact.
    table: Vec<f64>,
}

/// The nodes of one tile of the moat grid, row by row.
#[derive(Clone, Debug)]
struct MoatTile {
    values: Vec<f64>,
    dirs: Vec<V3>,
}

/// The moat of one volcano that a step grew, with the change of its growth.
struct MoatChange {
    center: V3,
    cos_reach: f64,
    reach: f64,
    flex: f64,
    flex_length: f64,
    part: f64,
    volcano: Volcano,
}

/// The step of ξ of the table of the moat kernel, and the last ξ of the
/// table. Past it, the kernel is less than 1e-27.
const MOAT_TABLE_STEP: f64 = 1.0 / 256.0;
const MOAT_TABLE_END: f64 = 64.0;

/// One place of the pen in a stroke that grows in steps: the brush center at
/// a unit direction, its radius in radians, its hardness, and its flow from 0
/// to 1.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PenPlace {
    pub center: V3,
    pub radius: f64,
    pub hardness: f64,
    pub flow: f64,
    /// The pen painted from the place before to this place. The land stroke
    /// uses it.
    pub joined: bool,
}

/// The rate of growth for each second under the brush, at full flow. In 1
/// second, a volcano at the brush center grows to 95% of its height.
pub const SEAMOUNT_RATE: f32 = 3.0;

/// A volcano with less than this part of its growth left is fully grown.
const GROWTH_SNAP: f64 = 1.0 / 512.0;

/// The volcanoes of one stroke, and their growth.
#[derive(Clone, Debug)]
pub struct SeamountStroke {
    spec: Seamounts,
    face_size: usize,
    floor: Option<SeaFloor>,
    volcanoes: Vec<Volcano>,
    /// The index of each volcano in `volcanoes`, by its key in the field.
    keys: KeyMap<u64, usize>,
    /// The moat grid. The first step sets its stride.
    moat: Option<MoatGrid>,
    /// The number of threads of a step.
    threads: usize,
}

// The places in `Volcano`.
const CENTER: usize = 0;
const AXIS: usize = 3;
pub(crate) const GROWTH: usize = 6;
pub(crate) const HEIGHT: usize = 7;
const RADIUS: usize = 8;
const SHIELD: usize = 9;
const TOP: usize = 10;
const CRATER_RADIUS: usize = 11;
const CRATER_DEPTH: usize = 12;
const CONES: usize = 13;
const CONE_OFFSET: usize = 14;
const CONE_HEIGHT: usize = 18;
const STRETCH: usize = 22;
const RIFTS: usize = 23;
const RIFT_ANGLE: usize = 24;
const RIFT_SIZE: usize = 28;
const OUTLINE: usize = 29;
const OUTLINE_PHASE: usize = 32;
const SLIDE: usize = 35;
const GULLIES: usize = 41;
const GULLY_SIZE: usize = 42;
const SEED: usize = 43;
pub(crate) const FLEX: usize = 44;
const FLEX_LENGTH: usize = 45;
const REACH: usize = 46;
const CONE_SIDE: usize = 48;
const CONE_TURN: usize = 52;
pub(crate) const CAP: usize = 56;
pub(crate) const RIM: usize = 57;
pub(crate) const LAGOON: usize = 58;
const EXTENT: usize = 59;
pub(crate) const SHORE: usize = 60;
pub(crate) const REEF: usize = 61;
const CONVEX: usize = 62;
pub(crate) const BREAK: usize = 63;
const PEDESTAL_REACH: usize = 47;

// A volcano with a break uses the places of the noise of the cone profile
// for its own shape: the width of its pedestal, the strength of the bend of
// its outline, and the strength of its rift ridges.
const PEDESTAL_WIDTH: usize = 28;
const WARP: usize = 41;
const RIDGE_PART: usize = 42;

// A volcano with a break has one cone and no outline, so those places hold
// the shape of its island: the reach, the width, and the bend of each rift
// zone, the radius of the summit, the texel size in base radii, the cinder
// cones, the head of each landslide, and the part of the height that
// erosion took from its top. Its third landslide is at `SLIDE_3`.
const ARM_LENGTH: usize = 15;
const ARM_WIDTH: usize = 19;
const ARM_BEND: usize = 49;
const CORE: usize = 53;
const TEXEL: usize = 54;
const CINDERS: usize = 14;
const SLIDE_HEAD: usize = 29;
const SLIDE_3: usize = 32;
const LOWER: usize = 55;

/// The cap of a volcano with no cap.
pub(crate) const NO_CAP: f32 = 65535.0;

/// The number of height bands of the field. A band is one characteristic
/// height. The last band holds e^-24 of the seamounts.
const BANDS: usize = 24;

/// The height of a small cone over its base radius, and the spread of that
/// ratio.
const CONE_RATIO: f64 = 0.2;
const CONE_RATIO_SPREAD: f64 = 0.05;

/// The height over the base radius of a large shield.
const SHIELD_RATIO: f64 = 0.09;

/// The heights in meters where a cone becomes a shield.
const SHIELD_FROM_M: f64 = 1500.0;
const SHIELD_TO_M: f64 = 3000.0;

/// The part of the small cones with a flat top, and the part with a summit
/// crater.
const FLAT_TOPS: f64 = 0.2;
const CRATERS: f64 = 0.15;

/// The part of the volcanoes that are a short ridge of 2 to 4 cones along
/// the fabric.
const RIDGES: f64 = 0.15;

/// The width of a rift zone, as an angle around the summit.
const RIFT_WIDTH: f64 = 0.3;

/// The foot of a flank curves into the floor from this part of the base
/// radius inside the base to the same part outside it.
const FOOT: f64 = 0.35;

/// The farthest reach of a debris apron, in base radii.
const APRON: f64 = 1.9;

/// The extent of a seamount is its size times this margin.
const EXTENT_MARGIN: f64 = 1.1;

/// The plate: Young's modulus in pascals, Poisson's ratio, the densities of
/// the mantle, the volcano, and the sea water in kg/m³, and gravity.
pub(crate) const YOUNG: f64 = 1.0e11;
pub(crate) const POISSON: f64 = 0.25;
pub(crate) const MANTLE: f64 = 3300.0;
const ROCK: f64 = 2800.0;
pub(crate) const WATER: f64 = 1030.0;
pub(crate) const GRAVITY: f64 = 9.81;

/// The elastic thickness in kilometers is this factor times the square root
/// of the age in millions of years (Watts 2001), inside the limits.
const ELASTIC_FACTOR: f64 = 2.7;
const ELASTIC_MIN_KM: f64 = 3.0;
const ELASTIC_MAX_KM: f64 = 40.0;

/// The moat of the volcano is deepest at its center, and it is at most this
/// part of the height.
const FLEX_MAX: f64 = 0.6;

/// The part of the profile of a shield volcano of a line that is convex, as
/// the Hawaiian volcanoes: their submarine flanks are steep, and their tops
/// are gentle.
const CONVEX_SHIELD: f64 = 0.85;

/// The moats of a line of volcanoes add up to a moat that is narrower than
/// the moat of one volcano. The flexural length of a shield volcano of a
/// line is longer by this factor, so the moat and the arch of the line are
/// as far from the line as those of the Hawaiian chain (Watts and ten Brink
/// 1989).
const LINE_FLEX: f64 = 1.3;

/// A volcano of a line with a break grows past the sea: its lava flows
/// spread on land and stop in the sea. Its submarine flank is this many
/// times as steep as its flank on land.
const BREAK_SLOPES: f64 = 10.0;

/// The foot of a volcano with a break curves into the floor over this part
/// of the base radius on each side of the base.
const BREAK_FOOT: f64 = 0.18;

/// The submarine flank of a volcano with a break has slumps and debris:
/// lumps of this part of the height, with this many lumps in a base radius.
const LUMPS: f64 = 0.16;
const LUMP_SIZE: f64 = 3.0;

/// The lumps have two more octaves, each this many times as fine.
const FINE: f64 = 3.0;

/// A volcano with a break stands on a pedestal that runs along its axis, so
/// the volcanoes of a line stand on one ridge. The pedestal is this part of
/// the height at the break, and it reaches at least this many base radii
/// along the axis, and this many across it. It is flat to `PEDESTAL_FLAT`
/// of its reach.
const PEDESTAL: f64 = 0.75;
pub(crate) const PEDESTAL_ALONG: f64 = 1.6;
const PEDESTAL_ACROSS: f64 = 0.9;
pub(crate) const PEDESTAL_FLAT: f64 = 0.35;
/// The pedestal fades out from this break to a break of 1.
const PEDESTAL_SEA: f64 = 0.85;

/// The rift zones of an island join the summit with this rounding, in
/// parts of the reach.
const ARM_BLEND: f64 = 0.35;

/// The lobes of the lava flows bend the outline of an island by up to this
/// part of the reach. Their largest lobes are this many to a base radius,
/// and each finer octave has this part of the size of the one before.
const LOBES: f64 = 0.22;
const LOBE_SIZE: f64 = 2.5;
const LOBE_GAIN: f64 = 0.7;
const OCTAVES: u32 = 6;

/// The submarine flank of an island is this many times as long as the
/// submarine flank of `broken`.
const SUBMARINE: f64 = 2.0;

/// The relief of the lava flows on an island, as a part of the height.
const FLOWS: f64 = 0.01;

/// The cinder cones: their size in base radii and their most height as a
/// part of the height.
const CINDER_SIZE: f64 = 0.03;
const CINDER_HEIGHT: f64 = 0.05;

/// A landslide scar: the width of its headwall in base radii, the height of
/// its floor over the sea at its head as a part of the height, and the fall
/// of the floor for each base radius out from the head.
const SCAR_WALL: f64 = 0.03;
/// The wall of the scar of a drowned volcano is this wide, and the scar has
/// this part of its depth. An island goes from the young scar to this one
/// as it erodes.
const OLD_SCAR_WALL: f64 = 0.12;
const OLD_SCAR: f64 = 0.6;
const SCAR_FLOOR: f64 = 0.03;
const SCAR_FALL: f64 = 1.2;

/// A landslide scar is at most this part of the height deep.
const SCAR_MOST: f64 = 0.2;

/// A landslide scar ends from this many base radii out from the summit
/// to 0.3 base radii farther.
const SCAR_END: f64 = 0.9;

/// The headwall of a landslide scar bends by up to this many base radii.
const SCAR_BEND: f64 = 0.03;

/// The debris of a landslide reaches from this many base radii out from
/// the summit to `APRON`, and its blocks are this part of the height.
const DEBRIS_FROM: f64 = 0.8;
const DEBRIS: f64 = 0.06;

/// The debris of a landslide of an island reaches this many base radii out
/// from the summit, as the debris of the Nuuanu slide of Oahu does. Its
/// field has small blocks and a few giant blocks, as large as the
/// Tuscaloosa Seamount: this many of each to a base radius, and their most
/// height as a part of `DEBRIS`.
const DEBRIS_FAR: f64 = 3.2;
const BLOCK_SIZE: f64 = 9.0;
const BLOCK: f64 = 1.0;
const GIANT_SIZE: f64 = 3.5;
const GIANT: f64 = 3.0;

/// A rift zone of an island goes on under the sea as a ridge, as the Puna
/// Ridge of Kilauea does. The ridge ends at this many times the length of
/// its arm. Its crest is at most this part of the break, and it falls to
/// the end of the ridge with this power. Its half width is this many base
/// radii at the summit, and it grows by `RIFT_RIDGE_SPREAD` for each base
/// radius out. Cones and pit craters change the crest by up to
/// `RIFT_RIDGE_KNOBS` of its height, and it stays under the break. The ridge joins the flank with a
/// rounding of `RIFT_RIDGE_ROUND` of the break.
const RIFT_RIDGE_END: f64 = 1.8;
const RIFT_RIDGE_TOP: f64 = 0.85;
const RIFT_RIDGE_FALL: f64 = 1.6;
const RIFT_RIDGE_WIDTH: f64 = 0.16;
const RIFT_RIDGE_SPREAD: f64 = 0.08;
const RIFT_RIDGE_KNOBS: f64 = 0.4;
const RIFT_RIDGE_ROUND: f64 = 0.04;
/// The rift ridges of a volcano that never rose to the sea are lower by
/// this part.
const SEAMOUNT_RIDGE: f64 = 0.7;

/// The outline of each island volcano, above and under the sea, bends by
/// noise with this many waves to a base radius, by a seeded amount from
/// `WARP_MOST.0` to `WARP_MOST.1` base radii, so no two volcanoes have the
/// same shape.
const WARP_SIZE: f64 = 1.1;
const WARP_MOST: (f64, f64) = (0.08, 0.4);
/// The finest octave of the bend has this size in base radii on each
/// volcano.
const WARP_FINE: f64 = 0.15;

/// A volcano younger than this many millions of years has a summit
/// caldera, and landslides cut scars into a volcano older than
/// `SLIDE_MYR`.
pub(crate) const CALDERA_MYR: f64 = 1.0;
pub(crate) const SLIDE_MYR: f64 = 1.2;

/// Below this coherence, the slopes have no main direction.
pub const FABRIC_COHERENCE: f64 = 0.25;

const SALT_FIELD: u32 = 0x3c6e_f372;
const SALT_SHAPE: u32 = 0xa54f_f53a;

impl Volcano {
    pub(crate) fn get(&self, i: usize) -> f64 {
        f64::from(self.0[i])
    }

    fn v3(&self, i: usize) -> V3 {
        [self.get(i), self.get(i + 1), self.get(i + 2)]
    }

    /// The center, a unit vector.
    pub fn center(&self) -> V3 {
        self.v3(CENTER)
    }

    /// The growth, from 0 to 1.
    pub fn growth(&self) -> f64 {
        self.get(GROWTH)
    }

    /// The height of the edifice at full growth, in 16-bit steps.
    pub fn height(&self) -> f64 {
        self.get(HEIGHT)
    }

    /// The base radius as an angle, in radians.
    pub fn base_radius(&self) -> f64 {
        self.get(RADIUS)
    }

    /// The distance from the center past which the volcano changes
    /// nothing, as an angle in radians.
    pub fn reach(&self) -> f64 {
        self.get(REACH)
    }

    /// The distance from the center past which the edifice is 0, as an
    /// angle in radians.
    pub fn extent(&self) -> f64 {
        self.get(EXTENT)
    }

    /// The number of rift zones.
    pub fn rifts(&self) -> usize {
        self.get(RIFTS) as usize
    }

    /// The number of cones of a ridge, 1 for a single volcano.
    pub fn cones(&self) -> usize {
        self.get(CONES) as usize
    }

    /// Whether the volcano has a flat top.
    pub fn flat_top(&self) -> bool {
        self.get(TOP) < 1.0
    }

    /// Whether the volcano has a summit crater.
    pub fn crater(&self) -> bool {
        self.get(CRATER_DEPTH) > 0.0
    }

    /// Whether the volcano is a shield.
    pub fn shield(&self) -> bool {
        self.get(SHIELD) >= 0.5
    }

    /// The change of the level at a unit direction at full growth, in 16-bit
    /// steps. The moat of the plate is negative.
    pub fn full_levels(&self, p: V3) -> f64 {
        self.edifice(p) - self.moat(p)
    }

    /// The edifice at a unit direction at full growth, in 16-bit steps.
    pub fn edifice(&self, p: V3) -> f64 {
        let c = self.center();
        let reach = self.reach();
        let chord = 2.0 * (0.5 * self.get(EXTENT)).sin();
        let off = sub(p, c);
        if dot(off, off) >= chord * chord {
            return 0.0;
        }
        let a = self.v3(AXIS);
        let b = cross(c, a);
        let (x, y) = (dot(p, a), dot(p, b));
        let d = (x * x + y * y).sqrt();
        let radius = self.get(RADIUS);
        let (u, v) = (x / radius, y / radius);
        let mut edifice: f64 = 0.0;
        let b = self.get(BREAK);
        if b > 0.0 {
            let (u, v) = self.warped(u, v);
            edifice = self.island(u, v, b).max(self.pedestal(u, v, b));
        } else {
            for i in 0..self.cones() {
                let du = (u - self.get(CONE_OFFSET + i)) / self.get(STRETCH);
                let dv = v - self.get(CONE_SIDE + i);
                let r = (du * du + dv * dv).sqrt();
                let theta = dv.atan2(du) + self.get(CONE_TURN + i);
                edifice = edifice.max(self.get(CONE_HEIGHT + i) * self.profile(r, theta, i as u32));
            }
        }
        edifice * self.get(HEIGHT) * (1.0 - smoothstep(0.85 * reach, reach, d))
    }

    /// The place of a unit direction in base radii along the axis and
    /// across it.
    pub(crate) fn local(&self, p: V3) -> (f64, f64) {
        let (c, a) = (self.center(), self.v3(AXIS));
        let radius = self.get(RADIUS);
        (dot(p, a) / radius, dot(p, cross(c, a)) / radius)
    }

    /// Sets the reach of the pedestal along the axis, in base radii. The
    /// volcano reaches farther if it needs to, inside its reach.
    /// Sets the part of the height that erosion took from the top of an
    /// island.
    pub(crate) fn set_lower(&mut self, part: f64) {
        self.0[LOWER] = part as f32;
    }

    pub(crate) fn set_pedestal_reach(&mut self, along: f64) {
        self.0[PEDESTAL_REACH] = along as f32;
        let far = (1.2 * along * self.get(RADIUS)).min(0.95 * self.reach());
        self.0[EXTENT] = self.get(EXTENT).max(far) as f32;
    }

    /// The place `u` base radii along the axis and `v` across it, moved by
    /// the bend of the outline of an island volcano.
    fn warped(&self, u: f64, v: f64) -> (f64, f64) {
        let seed = (self.0[SEED] as u32) ^ 23;
        let (wu, wv) = (u * WARP_SIZE, v * WARP_SIZE);
        let n = noise3([wu, wv, 9.5], seed);
        let fine = noise3([2.3 * wu, 2.3 * wv, 4.5], seed ^ 1);
        // The finest octave breaks the straight sides of the arms.
        let finest = noise3([3.5 * wu, 3.5 * wv, 7.5], seed ^ 2);
        let amount = self.get(WARP);
        (
            u + amount * (n[0] + 0.4 * fine[0]) + WARP_FINE * finest[0],
            v + amount * (n[1] + 0.4 * fine[1]) + WARP_FINE * finest[1],
        )
    }

    /// The pedestal at `u` base radii along the axis and `v` across it, as a
    /// part of the height, with the break `b`.
    fn pedestal(&self, u: f64, v: f64, b: f64) -> f64 {
        let seed = (self.0[SEED] as u32) ^ 3;
        let (lu, lv) = (u * LUMP_SIZE, v * LUMP_SIZE);
        let n = noise3([lu, lv, 0.5], seed);
        let (du, dv) = (u / self.get(PEDESTAL_REACH), v / self.get(PEDESTAL_WIDTH));
        let t = (du * du + dv * dv).sqrt() * (1.0 + 0.15 * n[0]);
        // A volcano that never rose to the sea has no pedestal, so a chain
        // of seamounts is a row of edifices.
        let island = 1.0 - smoothstep(PEDESTAL_SEA, 1.0, b);
        let top = PEDESTAL * b * island * (1.0 + LUMPS * lumps(lu, lv, 7.5, seed));
        top * (1.0 - smoothstep(PEDESTAL_FLAT, 1.0, t))
    }

    /// The volcano with the break `b` at `u` base radii along the axis and
    /// `v` across it, as a part of the height. It is a summit with long,
    /// narrow rift zones, so its island has arms and points. Lava flows
    /// bend its outline, and landslides cut scars into old islands.
    fn island(&self, u: f64, v: f64, b: f64) -> f64 {
        let seed = self.0[SEED] as u32;
        let texel = self.get(TEXEL);
        let su = u / self.get(STRETCH);
        // The distance from the summit and from the crest of each rift
        // zone, as a part of its reach.
        let mut re = su.hypot(v) / self.get(CORE);
        for k in 0..self.rifts() {
            let (s, c) = self.get(RIFT_ANGLE + k).sin_cos();
            let along = su * c + v * s;
            let t = along / self.get(ARM_LENGTH + k);
            let width = self.get(ARM_WIDTH + k) * (1.0 - 0.45 * t.clamp(0.0, 1.0));
            let across = (v * c - su * s - self.get(ARM_BEND + k) * along * along) / width;
            let behind = along.min(0.0) / width;
            let arm = (t.max(0.0) * t.max(0.0) + behind * behind + across * across).sqrt();
            re = smooth_min(re, arm, ARM_BLEND);
        }
        let fade = 1.0 - smoothstep(0.8, 1.1, re);
        re *= 1.0 + LOBES * octaves(su, v, seed ^ 5, texel) * fade;
        // The submarine flank reaches `SUBMARINE` times as far as the
        // shape of `broken` reaches.
        let at = b / (b + BREAK_SLOPES * (1.0 - b));
        let re = re.min(1.0 - at) + (re - 1.0 + at).max(0.0) / SUBMARINE;
        let mut f = broken(foot(1.0 - re, BREAK_FOOT), b);
        // The submarine flank has slumps and debris. The land has lava
        // flows and cinder cones.
        let (lu, lv) = (su * LUMP_SIZE, v * LUMP_SIZE);
        let below = (f / b).min(1.0);
        f += LUMPS * lumps(lu, lv, 2.5, seed ^ 2) * 4.0 * below * (1.0 - below);
        // Each rift zone goes on under the sea as a ridge.
        for k in 0..self.rifts() {
            let (s, c) = self.get(RIFT_ANGLE + k).sin_cos();
            let along = su * c + v * s;
            let length = self.get(ARM_LENGTH + k);
            let t = along / (RIFT_RIDGE_END * length);
            if t <= 0.0 || t >= 1.0 {
                continue;
            }
            let bend = self.get(ARM_BEND + k) * along * along.min(length);
            // A weak ridge is low and broad.
            let part = self.get(RIDGE_PART);
            let width = (RIFT_RIDGE_WIDTH + RIFT_RIDGE_SPREAD * along) * (2.0 - part);
            let x = (v * c - su * s - bend) / width;
            if x.abs() >= 1.0 {
                continue;
            }
            let knobs = 1.0 + RIFT_RIDGE_KNOBS * octaves(su, v, seed ^ 19, texel);
            // The crest stays under the break, so the ridge does not reach
            // the land or the top of a drowned volcano.
            let knobs = knobs.clamp(0.5, 1.0 / RIFT_RIDGE_TOP);
            // A volcano that never rose to the sea has low ridges, so a
            // small seamount has no spikes.
            let low = 1.0 - SEAMOUNT_RIDGE * smoothstep(0.85, 1.0, b);
            let crest = b * RIFT_RIDGE_TOP * part * low * (1.0 - t).powf(RIFT_RIDGE_FALL) * knobs;
            let ridge = crest * (1.0 - x * x).powi(2);
            // The rounding is no larger than the lower of the two, so the
            // floor away from the ridge does not change.
            let k = (RIFT_RIDGE_ROUND * b).min(ridge).min(f);
            f = if k > 0.0 {
                smooth_max(f, ridge, k)
            } else {
                f.max(ridge)
            };
        }
        f += FLOWS * octaves(su, v, seed ^ 9, texel) * smoothstep(0.5 * b, b, f);
        let cinders = self.get(CINDERS);
        if cinders > 0.0 && b < 1.0 {
            let n = noise3([u / CINDER_SIZE, v / CINDER_SIZE, 3.5], seed ^ 11)[0];
            let cone = ((n - 0.55) / 0.45).max(0.0);
            f += cinders * CINDER_HEIGHT * cone * cone * smoothstep(b, 1.0, f);
        }
        // Erosion lowers the top of an old island down to the sea of its
        // growth, so the land shrinks faster than the volcano.
        let lower = self.get(LOWER);
        if lower > 0.0 {
            f -= lower * smoothstep(b - 1.6 * lower, b, f);
        }
        let crater = self.get(CRATER_RADIUS);
        if crater > 0.0 {
            let k = su.hypot(v) / crater;
            f -= self.get(CRATER_DEPTH) * (1.0 - smoothstep(0.7, 1.0, k));
        }
        let mut debris = 0.0;
        for s in 0..3 {
            let at = if s < 2 { SLIDE + 3 * s } else { SLIDE_3 };
            let depth = self.get(at + 2);
            if depth <= 0.0 {
                continue;
            }
            let (sn, cs) = self.get(at).sin_cos();
            let width = self.get(at + 1);
            let along = su * cs + v * sn;
            let across = v * cs - su * sn;
            let out = along - self.get(SLIDE_HEAD + s);
            // The headwall curves around the head of the amphitheater, and
            // the floor falls from the head to the sea and below it.
            let wide = width * (1.0 + 0.6 * out.max(0.0));
            let side = 1.0 - smoothstep(0.6, 1.0, across.abs() / wide);
            let bent = out - across * across / width + SCAR_BEND * octaves(u, v, seed ^ 17, texel);
            let end = 1.0 - smoothstep(SCAR_END, SCAR_END + 0.3, along);
            // The scar of an old island wears down as the island erodes.
            // The scar of a drowned volcano, of a volcano with a reef, or of
            // a volcano that never rose to the sea is worn down most.
            let wear = if self.get(CAP) < f64::from(NO_CAP) || self.get(REEF) > 0.0 {
                1.0
            } else {
                smoothstep(0.05, 0.25, self.get(LOWER)).max(smoothstep(0.85, 0.98, b))
            };
            let wall = SCAR_WALL + (OLD_SCAR_WALL - SCAR_WALL) * wear;
            let keep = 1.0 - (1.0 - OLD_SCAR) * wear;
            let scar = smoothstep(0.0, wall, bent) * side * end;
            let floor = b + SCAR_FLOOR - SCAR_FALL * out;
            f += (f.min(floor) - f).max(-SCAR_MOST) * scar * depth * keep;
            // The debris spreads in a field of blocks out past the foot,
            // and it thins out to its end.
            // The sides of the field are ragged.
            let ragged = 1.0 + 0.4 * noise3([u * 2.5, v * 2.5, 2.5], seed ^ 29)[0];
            let lobe = smoothstep(DEBRIS_FROM, 1.0, along)
                * (1.0 - smoothstep(0.75 * DEBRIS_FAR, DEBRIS_FAR, along))
                * (1.0 - smoothstep(0.4, 1.0, across.abs() / (1.3 * wide * ragged)));
            let thin = 1.0 - 0.5 * smoothstep(1.0, DEBRIS_FAR, along);
            let block = |size: f64, z: f64, salt: u32, above: f64| {
                let n = noise3([u * size, v * size, z], seed ^ salt)[0];
                ((n - above) / (1.0 - above)).max(0.0).powi(2)
            };
            let blocks =
                BLOCK * block(BLOCK_SIZE, 6.5, 13, 0.2) + GIANT * block(GIANT_SIZE, 8.5, 21, 0.3);
            debris += depth * DEBRIS * lobe * thin * (0.3 + blocks);
        }
        // The debris lies at the foot, not on the flank.
        let f = f.max(0.0);
        f + debris * (1.0 - smoothstep(0.05 * b, 0.3 * b, f))
    }

    /// The moat of the plate at a unit direction at full growth, in 16-bit
    /// steps. It is positive down.
    pub fn moat(&self, p: V3) -> f64 {
        let c = self.center();
        let reach = self.reach();
        if dot(p, c) <= reach.cos() {
            return 0.0;
        }
        let a = self.v3(AXIS);
        let b = cross(c, a);
        let (x, y) = (dot(p, a), dot(p, b));
        let d = (x * x + y * y).sqrt();
        let xi = d / self.get(FLEX_LENGTH);
        let moat = self.get(FLEX) * (-xi).exp() * (xi.cos() + xi.sin());
        moat * (1.0 - smoothstep(0.6 * reach, reach, d))
    }

    /// The level at full growth over the ground, as a part of the height,
    /// at a distance `r` from the center of a cone in base radii, at an angle
    /// `theta` from the axis. Each cone of a ridge has its own noise.
    fn profile(&self, r: f64, theta: f64, cone: u32) -> f64 {
        let mut outline = 1.0;
        for k in 0..3 {
            let phase = self.get(OUTLINE_PHASE + k);
            outline += self.get(OUTLINE + k) * ((k + 1) as f64 * theta - phase).cos();
        }
        let shield = self.get(SHIELD);
        let mut star = 0.0;
        for k in 0..self.rifts() {
            let off = wrap(theta - self.get(RIFT_ANGLE + k)) / RIFT_WIDTH;
            star += (-off * off).exp();
        }
        let star = 1.0 + self.get(RIFT_SIZE) * shield * star;
        let re = r / (outline * star);
        // The noise is long down the slope and short around the summit, so
        // its features are lava ridges and gullies.
        let around = self.get(GULLIES) / TAU;
        let seed = (self.0[SEED] as u32).wrapping_add(cone);
        let q = [theta.cos() * around, theta.sin() * around, re * 3.0];
        let n = noise3(q, seed);
        // The fine noise of the outline fades over the foot, so the foot
        // meets the floor in a smooth curve.
        let fade = 1.0 - smoothstep(1.0 - FOOT, 1.0 + FOOT, re);
        let re = re * (1.0 + 0.05 * n[0] * fade);
        let b = self.get(BREAK);
        let x = foot(1.0 - re, if b > 0.0 { BREAK_FOOT } else { FOOT });
        let mut f = if b > 0.0 {
            broken(x, b)
        } else {
            let f = x + (x.powf(1.5) - x) * shield;
            // A convex volcano has steep lower flanks and a gentle top.
            f + (x * (2.0 - x) - f) * self.get(CONVEX)
        };
        f *= 1.0 + self.get(GULLY_SIZE) * n[1] * 4.0 * re.min(1.0) * (1.0 - re).max(0.0);
        if b > 0.0 {
            // The lumps have no direction, and they fade toward the break.
            let (s, c) = theta.sin_cos();
            let k = r * LUMP_SIZE;
            let lump = lumps(k * c, k * s, 2.5, seed ^ 2);
            let below = (f / b).min(1.0);
            f += LUMPS * lump * 4.0 * below * (1.0 - below);
        }
        let top = self.get(TOP);
        f = f.min(top) / top;
        let crater_radius = self.get(CRATER_RADIUS);
        if crater_radius > 0.0 {
            f = f.min(1.0 - crater_radius);
            if re < crater_radius {
                let k = re / crater_radius;
                f -= self.get(CRATER_DEPTH) * (1.0 - k * k);
            }
        }
        let mut apron = 0.0;
        for s in 0..2 {
            let depth = self.get(SLIDE + 3 * s + 2);
            if depth <= 0.0 {
                continue;
            }
            let off = wrap(theta - self.get(SLIDE + 3 * s));
            let width = self.get(SLIDE + 3 * s + 1);
            let k = off / width;
            let scar = smoothstep(0.2, 0.5, re) * (1.0 - smoothstep(0.85, 1.05, re));
            f *= 1.0 - depth * (-k * k).exp() * scar;
            let k = off / (1.3 * width);
            let lobe = smoothstep(0.8, 1.0, re) * (1.0 - smoothstep(1.0, APRON, re));
            let hummocks = noise3([q[0] * 6.0, q[1] * 6.0, re * 8.0], seed ^ 1);
            apron += depth * 0.15 * (-k * k).exp() * lobe * (0.7 + 0.3 * hummocks[2]);
        }
        f.max(0.0) + apron
    }
}

impl SeamountPlan {
    /// The volcanoes as 32-bit numbers, `VOLCANO_FLOATS` for each, then
    /// the moat patch: a header of `MOAT_HEADER` numbers with `x0`, `y0`,
    /// `w`, `h`, and `stride`, and then the nodes.
    pub fn floats(&self) -> Vec<f32> {
        let m = &self.moat;
        let mut floats: Vec<f32> = self.volcanoes.iter().flat_map(|v| v.0).collect();
        let mut header = [0.0; MOAT_HEADER];
        let b = &self.bins;
        header.copy_from_slice(&[
            m.x0 as f32,
            m.y0 as f32,
            m.w as f32,
            m.h as f32,
            m.stride as f32,
            b.x0 as f32,
            b.y0 as f32,
            b.w as f32,
        ]);
        floats.extend(header);
        floats.extend(m.values.iter().map(|&v| v as f32));
        floats.extend(b.starts.iter().chain(&b.numbers).map(|&n| n as f32));
        let most =
            PLAN_VOLCANOES * VOLCANO_FLOATS + MOAT_HEADER + MOAT_SIDE * MOAT_SIDE + BIN_FLOATS;
        assert!(floats.len() <= most, "the plan fits its slot");
        floats
    }

    /// The level of texel `(x, y)` of its face, at unit direction `p`, with
    /// level `start` from before the stroke.
    pub fn level(&self, start: u16, x: usize, y: usize, p: V3) -> u16 {
        self.level_of(&self.volcanoes, start, x, y, p)
    }

    /// `level` with only the edifices of the volcanoes in `near`.
    pub(crate) fn level_of(&self, near: &[Volcano], start: u16, x: usize, y: usize, p: V3) -> u16 {
        let sum: f64 = near.iter().map(|v| v.growth() * v.edifice(p)).sum();
        let start = f64::from(start);
        let new = (start + sum - self.moat.sample(x, y))
            .round()
            .clamp(0.0, 65535.0);
        self.limits.apply(start, new) as u16
    }

    /// Whether the plan changes nothing.
    pub fn is_empty(&self) -> bool {
        self.rects.iter().all(Option::is_none)
    }
}

impl MoatPatch {
    /// The moat at texel `(x, y)` of the face: a Catmull-Rom curve through
    /// the 4 by 4 nodes around it. At a node, it is the value of the node.
    /// A texel with nodes outside the patch has a moat of 0.
    pub fn sample(&self, x: usize, y: usize) -> f64 {
        let s = self.stride;
        if self.values.is_empty() || s < 1 {
            return 0.0;
        }
        let (i, j) = ((x / s) as i64, (y / s) as i64);
        let (w, h) = (self.w as i64, self.h as i64);
        if i - 1 < self.x0 || i + 2 >= self.x0 + w || j - 1 < self.y0 || j + 2 >= self.y0 + h {
            return 0.0;
        }
        let (tx, ty) = (
            (x - (x / s) * s) as f64 / s as f64,
            (y - (y / s) * s) as f64 / s as f64,
        );
        let (wx, wy) = (catmull_rom(tx), catmull_rom(ty));
        let mut sum = 0.0;
        for (b, wy) in wy.iter().enumerate() {
            let row = (j - 1 + b as i64 - self.y0) as usize * self.w;
            let mut across = 0.0;
            for (a, wx) in wx.iter().enumerate() {
                across += wx * self.values[row + (i - 1 + a as i64 - self.x0) as usize];
            }
            sum += wy * across;
        }
        sum
    }
}

/// The weights of the 4 nodes of a Catmull-Rom curve at `t` from 0 to 1
/// between the middle two.
fn catmull_rom(t: f64) -> [f64; 4] {
    let (t2, t3) = (t * t, t * t * t);
    [
        -0.5 * t3 + t2 - 0.5 * t,
        1.5 * t3 - 2.5 * t2 + 1.0,
        -1.5 * t3 + 2.0 * t2 + 0.5 * t,
        0.5 * t3 - 0.5 * t2,
    ]
}

impl MoatGrid {
    fn new(n: usize, stride: usize) -> MoatGrid {
        let last = ((n - 1) / stride) as i64 + 2;
        let flats = (-2..=last)
            .map(|i| unwarp(((i * stride as i64) as f64 + 0.5) / n as f64 * 2.0 - 1.0))
            .collect();
        let table = if stride > 1 {
            let count = (MOAT_TABLE_END / MOAT_TABLE_STEP) as usize + 2;
            (0..count)
                .map(|k| {
                    let xi = k as f64 * MOAT_TABLE_STEP;
                    (-xi).exp() * (xi.cos() + xi.sin())
                })
                .collect()
        } else {
            Vec::new()
        };
        MoatGrid {
            n,
            stride,
            tiles: HashMap::new(),
            flats,
            table,
        }
    }

    /// The last node of a face along one side, past the face edge.
    fn last(&self) -> i64 {
        ((self.n - 1) / self.stride) as i64 + 2
    }

    /// The nodes that cover a rectangle of texels: the first node and the
    /// number of nodes along each side.
    fn nodes(&self, rect: TexelRect) -> (i64, i64, usize, usize) {
        let s = self.stride;
        let (x0, y0) = ((rect.x0 / s) as i64 - 1, (rect.y0 / s) as i64 - 1);
        let (x1, y1) = (
            ((rect.x1 - 1) / s) as i64 + 2,
            ((rect.y1 - 1) / s) as i64 + 2,
        );
        (x0, y0, (x1 - x0 + 1) as usize, (y1 - y0 + 1) as usize)
    }

    /// The moat of a change at a node, before its part. With a stride of 1,
    /// it is `Volcano::moat`.
    fn moat(&self, c: &MoatChange, p: V3) -> f64 {
        if self.table.is_empty() {
            return c.volcano.moat(p);
        }
        let along = dot(p, c.center);
        if along <= c.cos_reach {
            return 0.0;
        }
        let d = (1.0 - along * along).max(0.0).sqrt();
        let k = d / c.flex_length / MOAT_TABLE_STEP;
        if k >= (self.table.len() - 1) as f64 {
            return 0.0;
        }
        let (at, t) = (k as usize, k.fract());
        let kernel = self.table[at] + (self.table[at + 1] - self.table[at]) * t;
        c.flex * kernel * (1.0 - smoothstep(0.6 * c.reach, c.reach, d))
    }

    /// Adds the part of the moat of each change to each node that it
    /// reaches, on at most `threads` threads. Each node adds the changes in
    /// their order.
    fn add(&mut self, changes: &[MoatChange], threads: usize) {
        let (last, s, n) = (self.last(), self.stride, self.n);
        // The nodes of each tile that each change reaches.
        let reached = par_map(threads, changes, |c| {
            let mut reached = Vec::new();
            if c.part == 0.0 {
                return reached;
            }
            for face in 0..FACES {
                let Some(rect) = brush_rect(n, face, c.center, c.reach) else {
                    continue;
                };
                // A rectangle at the face edge reaches the nodes past it.
                let i0 = if rect.x0 == 0 {
                    -2
                } else {
                    (rect.x0 / s) as i64
                };
                let j0 = if rect.y0 == 0 {
                    -2
                } else {
                    (rect.y0 / s) as i64
                };
                let i1 = if rect.x1 == n {
                    last
                } else {
                    ((rect.x1 - 1) / s) as i64 + 1
                };
                let j1 = if rect.y1 == n {
                    last
                } else {
                    ((rect.y1 - 1) / s) as i64 + 1
                };
                for ty in j0.div_euclid(MOAT_TILE)..=j1.div_euclid(MOAT_TILE) {
                    for tx in i0.div_euclid(MOAT_TILE)..=i1.div_euclid(MOAT_TILE) {
                        let range = [
                            i0.max(tx * MOAT_TILE),
                            j0.max(ty * MOAT_TILE),
                            i1.min(tx * MOAT_TILE + MOAT_TILE - 1),
                            j1.min(ty * MOAT_TILE + MOAT_TILE - 1),
                        ];
                        reached.push(((face, tx, ty), range));
                    }
                }
            }
            reached
        });
        let mut jobs: HashMap<TileKey, Vec<(usize, [i64; 4])>> = HashMap::new();
        for (k, reached) in reached.into_iter().enumerate() {
            for (key, range) in reached {
                jobs.entry(key).or_default().push((k, range));
            }
        }
        let mut work: Vec<_> = jobs
            .into_iter()
            .map(|(key, job)| {
                let tile = self.tiles.remove(&key).unwrap_or_else(|| self.tile(key));
                (key, tile, job)
            })
            .collect();
        // Each band of rows of a tile is one task, so that the tiles that
        // many changes reach share the threads.
        let side = MOAT_TILE as usize;
        let mut bands = Vec::new();
        for ((_, tx, ty), tile, job) in &mut work {
            let rows = tile.values.chunks_mut(MOAT_BAND * side);
            for (b, (values, dirs)) in rows.zip(tile.dirs.chunks(MOAT_BAND * side)).enumerate() {
                let first = *ty * MOAT_TILE + (b * MOAT_BAND) as i64;
                bands.push(Mutex::new((*tx, first, &*job, values, dirs)));
            }
        }
        let grid = &*self;
        par_map(threads, &bands, |band| {
            let mut band = band.lock().expect("one thread has each band");
            let (tx, first, job, values, dirs) = &mut *band;
            let end = *first + MOAT_BAND as i64 - 1;
            for &(k, [i0, j0, i1, j1]) in job.iter() {
                let c = &changes[k];
                for j in j0.max(*first)..=j1.min(end) {
                    let row = (j - *first) * MOAT_TILE;
                    for i in i0..=i1 {
                        let at = (row + i - *tx * MOAT_TILE) as usize;
                        let moat = grid.moat(c, dirs[at]);
                        values[at] += c.part * moat;
                    }
                }
            }
        });
        drop(bands);
        for (key, tile, _) in work {
            self.tiles.insert(key, tile);
        }
    }

    /// A new tile with no moat.
    fn tile(&self, (face, tx, ty): (usize, i64, i64)) -> MoatTile {
        let side = MOAT_TILE as usize;
        let mut dirs = Vec::with_capacity(side * side);
        let flat = |i: i64| {
            let k = (i + 2).clamp(0, self.flats.len() as i64 - 1) as usize;
            self.flats[k]
        };
        for j in ty * MOAT_TILE..(ty + 1) * MOAT_TILE {
            for i in tx * MOAT_TILE..(tx + 1) * MOAT_TILE {
                dirs.push(face_dir(face, flat(i), flat(j)));
            }
        }
        MoatTile {
            values: vec![0.0; side * side],
            dirs,
        }
    }

    fn get(&self, face: usize, i: i64, j: i64) -> f64 {
        let tile = (face, i.div_euclid(MOAT_TILE), j.div_euclid(MOAT_TILE));
        let at = (j.rem_euclid(MOAT_TILE) * MOAT_TILE + i.rem_euclid(MOAT_TILE)) as usize;
        self.tiles.get(&tile).map_or(0.0, |t| t.values[at])
    }

    /// The nodes that cover a rectangle of a face.
    fn patch(&self, face: usize, rect: TexelRect) -> MoatPatch {
        let (x0, y0, w, h) = self.nodes(rect);
        let mut values = Vec::with_capacity(w * h);
        for j in y0..y0 + h as i64 {
            values.extend((x0..x0 + w as i64).map(|i| self.get(face, i, j)));
        }
        MoatPatch {
            x0,
            y0,
            w,
            h,
            stride: self.stride,
            values,
        }
    }
}

/// The stride of the moat grid of a stroke with a radius in radians: a cell
/// is at most `MOAT_RADIUS` of the radius and `MOAT_FLEX` of the flexural
/// length.
fn moat_stride(spec: &Seamounts, n: usize, radius: f64) -> usize {
    let step = FRAC_PI_2 / n as f64;
    let cap = (MOAT_RADIUS * radius / step).ceil();
    let te = elastic_km(spec.age_myr) * 1000.0;
    let rigidity = YOUNG * te.powi(3) / (12.0 * (1.0 - POISSON * POISSON));
    let flex_m = (rigidity / ((MANTLE - WATER) * GRAVITY)).powf(0.25);
    let flex = 1.6 * flex_m / (spec.world_km * 1000.0) / step;
    cap.min((MOAT_FLEX * flex).floor()).max(1.0) as usize
}

impl SeamountStroke {
    /// Starts a stroke with no volcanoes on a heightmap with `face_size`
    /// texels along one side of a face.
    pub fn new(spec: Seamounts, face_size: usize) -> SeamountStroke {
        let spec = Seamounts {
            density: spec.density.max(0.0),
            height_m: spec.height_m.max(1.0),
            world_km: spec.world_km.max(1.0),
            ..spec
        };
        SeamountStroke {
            spec,
            face_size,
            floor: None,
            volcanoes: Vec::new(),
            keys: KeyMap::default(),
            moat: None,
            threads: std::thread::available_parallelism().map_or(1, |t| t.get()),
        }
    }

    /// The sea floor of the stroke. The first step sets it.
    pub fn floor(&self) -> Option<SeaFloor> {
        self.floor
    }

    /// The volcanoes that the stroke grew.
    pub fn volcanoes(&self) -> &[Volcano] {
        &self.volcanoes
    }

    /// Grows the volcanoes under the pen places since the last step, for
    /// `seconds` in all. The places share the time. `map` holds the ground
    /// from before the stroke. Returns the plans of the texels that change.
    pub fn step(
        &mut self,
        map: &Heightmap,
        places: &[PenPlace],
        seconds: f64,
    ) -> Vec<SeamountPlan> {
        self.step_most(map, places, seconds, PLAN_VOLCANOES)
    }

    /// `step` with at most `most` volcanoes in a plan.
    fn step_most(
        &mut self,
        map: &Heightmap,
        places: &[PenPlace],
        seconds: f64,
        most: usize,
    ) -> Vec<SeamountPlan> {
        assert_eq!(map.face_size(), self.face_size, "the face size");
        let Some(first) = places.first() else {
            return Vec::new();
        };
        let n = self.face_size;
        let step = FRAC_PI_2 / n as f64;
        let first_radius = first.radius.max(2.0 * step);
        let floor = *self
            .floor
            .get_or_insert_with(|| sea_floor(map, first.center, 3.0 * first_radius));
        let levels_per_m = 1.0 / map.elevation().meters_per_level();
        let spec = self.spec;
        let threads = self.threads;
        let moat = self
            .moat
            .get_or_insert_with(|| MoatGrid::new(n, moat_stride(&spec, n, first_radius)));
        let rate = f64::from(SEAMOUNT_RATE) * seconds.max(0.0) / places.len() as f64;
        // The growth of each volcano that the step touches, from before it.
        let mut before: KeyMap<usize, f64> = KeyMap::default();
        let mut touched = Vec::new();
        // The points of the field under each place, with their weights.
        let points = par_map(threads, places, |place| {
            let flow = place.flow.clamp(0.0, 1.0);
            if rate * flow <= 0.0 {
                return Vec::new();
            }
            let radius = place.radius.max(2.0 * step);
            let hardness = place.hardness.clamp(0.0, 0.999);
            let points = field(&spec, n, place.center, radius).into_iter();
            let weighted = points.filter_map(|(key, p, height_m)| {
                let f = falloff(angle(p, place.center) / radius, hardness);
                let w = 1.0 - (-rate * flow * f).exp();
                if w <= 0.0 {
                    None
                } else {
                    Some((key, p, height_m, w))
                }
            });
            weighted.collect::<Vec<_>>()
        });
        for (place, points) in places.iter().zip(points) {
            let radius = place.radius.max(2.0 * step);
            for (key, p, height_m, w) in points {
                let index = match self.keys.get(&key) {
                    Some(&index) => index,
                    None => {
                        let Some(v) = volcano(
                            &self.spec,
                            &floor,
                            key,
                            p,
                            height_m,
                            radius,
                            n,
                            levels_per_m,
                        ) else {
                            continue;
                        };
                        self.volcanoes.push(v);
                        self.keys.insert(key, self.volcanoes.len() - 1);
                        self.volcanoes.len() - 1
                    }
                };
                let v = &mut self.volcanoes[index];
                let g = v.growth();
                before.entry(index).or_insert_with(|| {
                    touched.push(index);
                    g
                });
                let mut grown = g + w * (1.0 - g);
                if 1.0 - grown < GROWTH_SNAP {
                    grown = 1.0;
                }
                v.0[GROWTH] = grown as f32;
            }
        }
        let mut moats = Vec::new();
        let mut changed = Vec::new();
        for index in touched {
            let v = &self.volcanoes[index];
            let part = v.growth() - before[&index];
            if part != 0.0 {
                moats.push(MoatChange {
                    center: v.center(),
                    cos_reach: v.reach().cos(),
                    reach: v.reach(),
                    flex: v.get(FLEX),
                    flex_length: v.get(FLEX_LENGTH),
                    part,
                    volcano: *v,
                });
                changed.push(index);
            }
        }
        if changed.is_empty() {
            return Vec::new();
        }
        moat.add(&moats, threads);
        // The texels that a changed volcano reaches, on each face.
        let reached = par_map(threads, &changed, |&i| {
            let v = &self.volcanoes[i];
            std::array::from_fn::<_, FACES, _>(|face| brush_rect(n, face, v.center(), v.reach()))
        });
        let mut rects: [Option<TexelRect>; FACES] = [None; FACES];
        for reached in reached {
            for (rect, r) in rects.iter_mut().zip(reached) {
                if let Some(r) = r {
                    *rect = Some(rect.map_or(r, |old| old.union(r)));
                }
            }
        }
        let all: Vec<usize> = (0..self.volcanoes.len()).collect();
        let mut grew = vec![false; self.volcanoes.len()];
        for &i in &changed {
            grew[i] = true;
        }
        let rects: Vec<(usize, TexelRect)> = (rects.into_iter().enumerate())
            .filter_map(|(face, rect)| Some((face, rect?)))
            .collect();
        let plans = par_map(threads, &rects, |&(face, rect)| {
            self.split(map, face, rect, &all, &grew, most)
        });
        plans.into_iter().flatten().collect()
    }

    /// The plans of a rectangle of a face. A rectangle that more than `most`
    /// volcanoes reach splits in four. `near` holds the volcanoes that can
    /// reach the rectangle, and `grew` marks the volcanoes that the step
    /// grew.
    fn split(
        &self,
        map: &Heightmap,
        face: usize,
        rect: TexelRect,
        near: &[usize],
        grew: &[bool],
        most: usize,
    ) -> Vec<SeamountPlan> {
        let (x1, y1) = (rect.x1 - 1, rect.y1 - 1);
        let middle = map.texel_dir(face, (rect.x0 + x1) / 2, (rect.y0 + y1) / 2);
        let corners = [(rect.x0, rect.y0), (x1, y1), (rect.x0, y1), (x1, rect.y0)];
        let size = corners
            .map(|(x, y)| angle(middle, map.texel_dir(face, x, y)))
            .into_iter()
            .fold(0.0, f64::max)
            + 2.0 * FRAC_PI_2 / self.face_size as f64;
        // The volcanoes whose moat reaches the rectangle, and of those, the
        // volcanoes whose edifice reaches it.
        let near: Vec<usize> = near
            .iter()
            .copied()
            .filter(|&i| {
                let v = &self.volcanoes[i];
                angle(v.center(), middle) < size + v.reach()
            })
            .collect();
        if !near.iter().any(|&i| grew[i]) {
            return Vec::new();
        }
        let mut edifices: Vec<usize> = near
            .iter()
            .copied()
            .filter(|&i| {
                let v = &self.volcanoes[i];
                angle(v.center(), middle) < size + v.extent()
            })
            .collect();
        let moat = self
            .moat
            .as_ref()
            .expect("the first step makes the moat grid");
        let (w, h) = (rect.x1 - rect.x0, rect.y1 - rect.y0);
        let nodes = moat.nodes(rect);
        let too_many = edifices.len() > most && w.max(h) > SPLIT_TEXELS;
        let (bw, bh) = bin_count(rect);
        let wide = nodes.2.max(nodes.3) > MOAT_SIDE || bw.max(bh) > PLAN_BINS;
        if !too_many && !wide {
            // The grown volcanoes come first, then the largest.
            let mut chosen = std::mem::take(&mut edifices);
            chosen.sort_by(|&a, &b| {
                let (va, vb) = (&self.volcanoes[a], &self.volcanoes[b]);
                let rank = |i: usize| !grew[i];
                rank(a)
                    .cmp(&rank(b))
                    .then(vb.height().total_cmp(&va.height()))
                    .then(a.cmp(&b))
            });
            chosen.truncate(most);
            let grown = chosen.iter().filter(|&&i| grew[i]).count();
            chosen[..grown].sort_unstable();
            chosen[grown..].sort_unstable();
            let volcanoes: Vec<Volcano> = chosen.into_iter().map(|i| self.volcanoes[i]).collect();
            let bins = PlanBins::new(map, face, rect, &volcanoes);
            if bins.numbers.len() <= BIN_NUMBERS || w.max(h) <= SPLIT_TEXELS {
                let mut rects = [None; FACES];
                rects[face] = Some(rect);
                return vec![SeamountPlan {
                    limits: self.spec.limits,
                    face_size: self.face_size,
                    rects,
                    volcanoes,
                    grown,
                    moat: moat.patch(face, rect),
                    bins,
                }];
            }
        }
        let (xm, ym) = (rect.x0 + w.div_ceil(2), rect.y0 + h.div_ceil(2));
        let mut parts = Vec::with_capacity(4);
        for (x0, x1) in [(rect.x0, xm), (xm, rect.x1)] {
            for (y0, y1) in [(rect.y0, ym), (ym, rect.y1)] {
                if x0 < x1 && y0 < y1 {
                    parts.push(TexelRect { x0, y0, x1, y1 });
                }
            }
        }
        // The parts of a large rectangle split on their own threads.
        let threads = if near.len() < SPLIT_THREADS_NEAR {
            1
        } else {
            self.threads
        };
        let plans = par_map(threads, &parts, |&part| {
            self.split(map, face, part, &near, grew, most)
        });
        plans.into_iter().flatten().collect()
    }
}

/// `f` of each item, in the order of the items, on at most `threads`
/// threads.
pub(crate) fn par_map<T: Sync, R: Send>(
    threads: usize,
    items: &[T],
    f: impl Fn(&T) -> R + Sync,
) -> Vec<R> {
    let threads = threads.min(items.len());
    if threads < 2 {
        return items.iter().map(f).collect();
    }
    let next = AtomicUsize::new(0);
    let work = || {
        let mut mine = Vec::new();
        loop {
            let i = next.fetch_add(1, Ordering::Relaxed);
            let Some(item) = items.get(i) else {
                return mine;
            };
            mine.push((i, f(item)));
        }
    };
    let done: Vec<Vec<(usize, R)>> = std::thread::scope(|scope| {
        let handles: Vec<_> = (0..threads).map(|_| scope.spawn(work)).collect();
        (handles.into_iter())
            .map(|h| h.join().unwrap_or_else(|e| std::panic::resume_unwind(e)))
            .collect()
    });
    let mut out: Vec<Option<R>> = items.iter().map(|_| None).collect();
    for (i, r) in done.into_iter().flatten() {
        out[i] = Some(r);
    }
    out.into_iter().flatten().collect()
}

/// The fabric of the sea floor in a window with a radius in radians around
/// a unit direction. The structure tensor of the slopes gives the fabric:
/// the hills run square to the main direction of the slopes.
pub fn sea_floor(map: &Heightmap, center: V3, radius: f64) -> SeaFloor {
    let step = FRAC_PI_2 / map.face_size() as f64;
    let spacing = (2.0 * step).max(radius / 32.0);
    let half = (radius / spacing).ceil().min(32.0) as i64;
    let (east, north) = tangent_frame(center);
    let side = (2 * half + 1) as usize;
    let elevation = map.elevation();
    let mut grid = vec![0.0; side * side];
    for j in -half..=half {
        for i in -half..=half {
            let (dx, dy) = (i as f64 * spacing, j as f64 * spacing);
            let p = normalize([
                center[0] + east[0] * dx + north[0] * dy,
                center[1] + east[1] * dx + north[1] * dy,
                center[2] + east[2] * dx + north[2] * dy,
            ]);
            let m = elevation.min + map.level_at(p) * elevation.meters_per_level();
            grid[(j + half) as usize * side + (i + half) as usize] = m;
        }
    }
    let (mut jxx, mut jxy, mut jyy) = (0.0, 0.0, 0.0);
    for y in 1..side - 1 {
        for x in 1..side - 1 {
            let gx = grid[y * side + x + 1] - grid[y * side + x - 1];
            let gy = grid[(y + 1) * side + x] - grid[(y - 1) * side + x];
            jxx += gx * gx;
            jxy += gx * gy;
            jyy += gy * gy;
        }
    }
    let trace = jxx + jyy;
    let coherence = if trace > 1e-9 {
        ((jxx - jyy).powi(2) + 4.0 * jxy * jxy).sqrt() / trace
    } else {
        0.0
    };
    let fabric = if coherence < FABRIC_COHERENCE {
        north
    } else {
        // The main direction of the slopes, turned by a right angle.
        let slope = 0.5 * (2.0 * jxy).atan2(jxx - jyy) + FRAC_PI_2;
        let (s, c) = slope.sin_cos();
        normalize([
            east[0] * c + north[0] * s,
            east[1] * c + north[1] * s,
            east[2] * c + north[2] * s,
        ])
    };
    SeaFloor { fabric, coherence }
}

/// The depth of the sea floor at an age in millions of years, in meters, by
/// the GDH1 curve (Stein and Stein 1992).
pub(crate) fn gdh1_depth(age: f64) -> f64 {
    if age < 20.0 {
        2600.0 + 365.0 * age.sqrt()
    } else {
        5651.0 - 2473.0 * (-0.0278 * age).exp()
    }
}

/// The age in millions of years of sea floor at a depth in meters, by the
/// inverse of the GDH1 curve. Floor shallower than the curve at age 0 is
/// new, and floor deeper than its limit is 200 million years old.
pub(crate) fn gdh1_age(depth_m: f64) -> f64 {
    let young = 2600.0 + 365.0 * 20f64.sqrt();
    let age = if depth_m <= 2600.0 {
        0.0
    } else if depth_m < young {
        ((depth_m - 2600.0) / 365.0).powi(2)
    } else if depth_m < 5651.0 {
        -((5651.0 - depth_m) / 2473.0).ln() / 0.0278
    } else {
        200.0
    };
    age.min(200.0)
}

/// The elastic thickness of the plate in kilometers at an age in millions
/// of years.
pub fn elastic_km(age_myr: f64) -> f64 {
    (ELASTIC_FACTOR * age_myr.max(0.0).sqrt()).clamp(ELASTIC_MIN_KM, ELASTIC_MAX_KM)
}

/// Two unit vectors square to `center` and to each other: east and north.
/// At a pole, east is the x axis.
fn tangent_frame(center: V3) -> (V3, V3) {
    let east = cross([0.0, 0.0, 1.0], center);
    let east = if dot(east, east) < 1e-18 {
        [1.0, 0.0, 0.0]
    } else {
        normalize(east)
    };
    (east, cross(center, east))
}

/// The height of a flank at `u` base radii inside the base, as a part of
/// the height: `u` itself, with a curve into the floor from `w` base radii
/// inside the base to `w` outside it.
fn foot(u: f64, w: f64) -> f64 {
    if u >= w {
        u
    } else if u > -w {
        (u + w) * (u + w) / (4.0 * w)
    } else {
        0.0
    }
}

/// The height of the flank of a volcano with the break `b` at `x` base
/// radii inside the base, as a part of the height. Below the break, the
/// flank is straight and steep. Above it, the flank is gentle, and it is
/// gentler near the summit.
fn broken(x: f64, b: f64) -> f64 {
    let at = b / (b + BREAK_SLOPES * (1.0 - b));
    // A volcano with no land is one straight flank. The smooth join of the
    // rift zones can put `x` a little past the summit.
    if x <= at || at >= 1.0 {
        b * x.min(1.0) / at
    } else {
        let t = (x - at) / (1.0 - at);
        b + (1.0 - b) * (t + 0.5 * t * (1.0 - t))
    }
}

/// The lumps of the flank of a volcano with a break at a place in lumps:
/// noise of three octaves.
fn lumps(x: f64, y: f64, z: f64, seed: u32) -> f64 {
    let n = |f: f64, w: f64| noise3([f * x, f * y, z + w], seed)[0];
    n(1.0, 0.0) + 0.8 * n(FINE, 2.0) + 0.5 * n(FINE * FINE, 4.0)
}

/// Noise with no direction at `u` and `v` base radii, from the lobes of
/// `LOBE_SIZE` down to two texels of `texel` base radii. An octave finer
/// than four texels fades out.
fn octaves(u: f64, v: f64, seed: u32, texel: f64) -> f64 {
    let (mut size, mut gain, mut sum) = (LOBE_SIZE, 1.0, 0.0);
    for i in 0..OCTAVES {
        let keep = 1.0 - smoothstep(0.25, 0.5, size * texel);
        if keep <= 0.0 {
            break;
        }
        sum += gain * keep * noise3([u * size, v * size, 1.5 * f64::from(i)], seed)[0];
        size *= 2.0;
        gain *= LOBE_GAIN;
    }
    sum
}

/// An angle in the range from -pi to pi.
fn wrap(a: f64) -> f64 {
    (a + PI).rem_euclid(TAU) - PI
}

/// A number from 0 to 1 from a seed and an index.
pub(crate) fn draw(seed: u32, i: u32) -> f64 {
    unit(hash(seed, i, 0x5eed, SALT_SHAPE))
}

/// The points of the field within `radius` radians of `center` that can
/// show on a heightmap with `n` texels along a face side: the key, the
/// place, and the height in meters of each.
fn field(spec: &Seamounts, n: usize, center: V3, radius: f64) -> Vec<(u64, V3, f64)> {
    let step_m = FRAC_PI_2 / n as f64 * spec.world_km * 1000.0;
    let per_sr = spec.density / 1.0e4 * spec.world_km * spec.world_km;
    let size = spec.height_m;
    let mut points = Vec::new();
    for band in 0..BANDS {
        let low = (-(band as f64)).exp();
        let band_sr = per_sr * low * (1.0 - (-1.0f64).exp());
        if band_sr * 4.0 * PI < 1e-3 {
            break;
        }
        // A cone smaller than a texel does not show.
        let top_m = (band + 1) as f64 * size;
        if top_m / (CONE_RATIO - CONE_RATIO_SPREAD) < step_m {
            continue;
        }
        // About one point in each cell.
        let cells = (FRAC_PI_2 * 4.0 / 3.0 * band_sr).sqrt().ceil();
        let cells = cells.clamp(1.0, f64::from(1u32 << 22)) as usize;
        for face in 0..FACES {
            let Some(rect) = brush_rect(cells, face, center, radius) else {
                continue;
            };
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    let cell_hash = hash(x as u32, y as u32, (face * 64 + band) as u32, spec.seed);
                    let cell_hash = hash(cell_hash, SALT_FIELD, 0, 0);
                    let mean = band_sr * cell_solid_angle(cells, x, y);
                    let count = poisson(mean, unit(cell_hash));
                    for k in 0..count {
                        let h = hash(cell_hash, k, 1, 0);
                        let (s, t, e) = (unit(h), unit(hash(h, 2, 0, 0)), unit(hash(h, 3, 0, 0)));
                        let at =
                            |i: usize, f: f64| unwarp((i as f64 + f) / cells as f64 * 2.0 - 1.0);
                        let place = face_dir(face, at(x, s), at(y, t));
                        if angle(place, center) >= radius {
                            continue;
                        }
                        let height_m =
                            size * (band as f64 - (1.0 - e * (1.0 - (-1.0f64).exp())).ln());
                        let key = (band as u64) << 59
                            | (face as u64) << 56
                            | (x as u64) << 34
                            | (y as u64) << 12
                            | u64::from(k);
                        points.push((key, place, height_m));
                    }
                }
            }
        }
    }
    points
}

/// The solid angle of cell `(x, y)` of a face with `cells` cells along a
/// side, at its center.
fn cell_solid_angle(cells: usize, x: usize, y: usize) -> f64 {
    let size = 2.0 / cells as f64;
    let flat = |i: usize| unwarp((i as f64 + 0.5) * size - 1.0);
    let (fu, fv) = (flat(x), flat(y));
    let d = |f: f64| (1.0 + f * f) * FRAC_PI_4 * size;
    d(fu) * d(fv) / (1.0 + fu * fu + fv * fv).powf(1.5)
}

/// A count from a Poisson distribution with a mean, for a number `u` from
/// 0 to 1.
fn poisson(mean: f64, u: f64) -> u32 {
    let mut p = (-mean).exp();
    let mut sum = p;
    let mut k = 0;
    while u > sum && k < 31 {
        k += 1;
        p *= mean / f64::from(k);
        sum += p;
    }
    k
}

/// The volcano of a point of the field, or `None` if it does not show. The
/// volcano and its moat stay within `reach` radians of its center. A meter
/// is `levels_per_m` 16-bit steps.
#[allow(clippy::too_many_arguments)]
fn volcano(
    spec: &Seamounts,
    floor: &SeaFloor,
    key: u64,
    center: V3,
    height_m: f64,
    reach: f64,
    n: usize,
    levels_per_m: f64,
) -> Option<Volcano> {
    let seed = hash(key as u32, (key >> 32) as u32, spec.seed, SALT_SHAPE);
    let r = |i: u32| draw(seed, i);
    let mut v = [0f32; VOLCANO_FLOATS];
    let shield = smoothstep(SHIELD_FROM_M, SHIELD_TO_M, height_m);
    let cone_ratio = CONE_RATIO + CONE_RATIO_SPREAD * (2.0 * r(0) - 1.0);
    let ratio = cone_ratio + (SHIELD_RATIO - cone_ratio) * shield;
    let km = spec.world_km;
    let mut radius = height_m / ratio / (km * 1000.0);
    let mut height_m = height_m;
    // The fabric at the center.
    let axis = {
        let f = floor.fabric;
        let along = sub(f, scale3(center, dot(f, center)));
        if dot(along, along) < 1e-12 {
            tangent_frame(center).1
        } else {
            normalize(along)
        }
    };
    let cones = if r(1) < RIDGES {
        2 + (r(2) * 3.0) as usize
    } else {
        1
    };
    let stretch = if cones > 1 {
        1.2 + 0.3 * r(3)
    } else {
        1.0 + 0.15 * r(3)
    };
    // The cones of a ridge are apart by uneven steps, off one line, and on
    // a gentle bend. Each cone has its own turn, so no two have the same
    // shape. The end cones are often smaller.
    let mut offsets = [0.0; 4];
    let mut sides = [0.0; 4];
    let mut turns = [0.0; 4];
    let mut heights = [0.0; 4];
    let bend = 0.8 * (r(4) - 0.5);
    for i in 0..cones {
        let k = i as u32;
        if i > 0 {
            offsets[i] = offsets[i - 1] + (0.6 + 0.45 * r(10 + k)) * stretch;
        }
        if cones > 1 {
            sides[i] = 0.6 * (r(44 + k) - 0.5);
        }
        turns[i] = if i == 0 { 0.0 } else { r(48 + k) * TAU };
        let end = i == 0 || i == cones - 1;
        heights[i] = if i == cones / 2 {
            1.0
        } else if end {
            0.5 + 0.4 * r(14 + k)
        } else {
            0.6 + 0.35 * r(14 + k)
        };
    }
    let middle = 0.5 * (offsets[0] + offsets[cones - 1]);
    let half = (0.5 * (offsets[cones - 1] - offsets[0])).max(1e-9);
    for i in 0..cones {
        offsets[i] -= middle;
        if cones > 1 {
            let t = offsets[i] / half;
            sides[i] += bend * half * (t * t - 0.5);
        }
    }
    // A ridge runs near the fabric, not exactly along it.
    let axis = if cones > 1 {
        let (s, c) = (0.7 * (r(52) - 0.5)).sin_cos();
        let across = cross(center, axis);
        normalize([
            axis[0] * c + across[0] * s,
            axis[1] * c + across[1] * s,
            axis[2] * c + across[2] * s,
        ])
    } else {
        axis
    };
    let rifts = if shield > 0.0 {
        2 + (r(5) * 3.0) as usize
    } else {
        0
    };
    let rift_size = 0.6 + 0.4 * r(6);
    let rift_start = r(7) * TAU;
    let outline = [
        0.06 + 0.06 * r(20),
        0.05 + 0.05 * r(21),
        0.03 + 0.04 * r(22),
    ];
    // The farthest place of the volcano, in base radii.
    let along = (0..cones).fold(0.0f64, |m, i| m.max(offsets[i].hypot(sides[i])));
    let slides = shield >= 0.5;
    let foot = if slides { APRON } else { 1.05 + FOOT };
    let outline_max = 1.0 + outline.iter().sum::<f64>() + 0.05;
    let extent = (along + stretch * foot * outline_max * (1.0 + rift_size * shield)) * radius;
    let fit = 0.85 * reach / extent;
    if fit < 1.0 {
        radius *= fit;
        height_m *= fit;
    }
    let extent = extent * fit.min(1.0);
    let step = FRAC_PI_2 / n as f64;
    if radius < step || height_m * levels_per_m < 1.0 {
        return None;
    }
    let flat = shield < 0.5 && r(8) < FLAT_TOPS;
    let crater = shield < 0.5 && !flat && r(8) < FLAT_TOPS + CRATERS;
    let radius_m = radius * km * 1000.0;
    let fill = 1.0 / 3.0 + (0.229 - 1.0 / 3.0) * shield;
    let volume: f64 =
        heights[..cones].iter().sum::<f64>() * PI * radius_m * radius_m * stretch * height_m * fill;
    let (moat_m, flex_m) = flexure(spec.age_myr, MANTLE - WATER, volume, radius_m, height_m);
    let put = |v: &mut [f32; VOLCANO_FLOATS], i: usize, x: f64| v[i] = x as f32;
    for k in 0..3 {
        put(&mut v, CENTER + k, center[k]);
        put(&mut v, AXIS + k, axis[k]);
    }
    put(&mut v, HEIGHT, height_m * levels_per_m);
    put(&mut v, RADIUS, radius);
    put(&mut v, SHIELD, shield);
    put(&mut v, TOP, if flat { 0.6 + 0.25 * r(9) } else { 1.0 });
    put(
        &mut v,
        CRATER_RADIUS,
        if crater { 0.12 + 0.1 * r(9) } else { 0.0 },
    );
    put(
        &mut v,
        CRATER_DEPTH,
        if crater { 0.08 + 0.08 * r(23) } else { 0.0 },
    );
    put(&mut v, CONES, cones as f64);
    for i in 0..4 {
        put(&mut v, CONE_OFFSET + i, offsets[i]);
        put(&mut v, CONE_HEIGHT + i, heights[i]);
        put(&mut v, CONE_SIDE + i, sides[i]);
        put(&mut v, CONE_TURN + i, turns[i]);
    }
    put(&mut v, STRETCH, stretch);
    put(&mut v, RIFTS, rifts as f64);
    for i in 0..rifts {
        let even = rift_start + TAU * i as f64 / rifts as f64;
        put(
            &mut v,
            RIFT_ANGLE + i,
            wrap(even + 0.6 * (r(30 + i as u32) - 0.5)),
        );
    }
    put(&mut v, RIFT_SIZE, rift_size);
    for (k, &size) in outline.iter().enumerate() {
        put(&mut v, OUTLINE + k, size);
        put(&mut v, OUTLINE_PHASE + k, r(24 + k as u32) * TAU);
    }
    if slides {
        let count = 1 + (r(35) * 2.0) as usize;
        for s in 0..count {
            put(&mut v, SLIDE + 3 * s, wrap(r(36 + s as u32) * TAU));
            put(&mut v, SLIDE + 3 * s + 1, 0.25 + 0.2 * r(38 + s as u32));
            put(&mut v, SLIDE + 3 * s + 2, 0.25 + 0.25 * r(40 + s as u32));
        }
    }
    put(&mut v, GULLIES, 24.0 + 16.0 * r(42) + 16.0 * shield);
    put(&mut v, GULLY_SIZE, 0.07 + 0.06 * r(43));
    // A whole number below 2^24 is exact as a 32-bit float.
    put(&mut v, SEED, f64::from(hash(seed, 7, 7, 7) & 0xff_ffff));
    put(&mut v, FLEX, moat_m * levels_per_m);
    put(&mut v, FLEX_LENGTH, 1.6 * flex_m / (km * 1000.0));
    put(&mut v, REACH, reach);
    // The edifice is 0 past its extent. The margin covers the curve of the
    // sphere and the 32-bit numbers of the shader.
    put(&mut v, EXTENT, (EXTENT_MARGIN * extent).min(reach));
    v[CAP] = NO_CAP;
    Some(Volcano(v))
}

/// The moat of a thin elastic plate under the load of an edifice, at its
/// center, and the flexural length, each in meters. The plate has an age in
/// millions of years. Under the plate is mantle, and over it is matter that
/// is lighter than the mantle by `contrast` in kg/m³. The edifice has a
/// volume in m³, a base radius, and a height.
fn flexure(age_myr: f64, contrast: f64, volume: f64, radius_m: f64, height_m: f64) -> (f64, f64) {
    let te = elastic_km(age_myr) * 1000.0;
    let rigidity = YOUNG * te.powi(3) / (12.0 * (1.0 - POISSON * POISSON));
    let flex_m = (rigidity / (contrast * GRAVITY)).powf(0.25);
    let load = (ROCK - WATER) * GRAVITY * volume;
    let spread = 1.0 + 0.25 * (radius_m / flex_m).powi(2);
    let moat_m = (load * flex_m * flex_m / (8.0 * rigidity) / spread).min(FLEX_MAX * height_m);
    (moat_m, flex_m)
}

/// The shield volcano of an island, or `None` if it does not show on a
/// heightmap with `n` texels along a face side. `axis` is a unit vector
/// square to `center`, `height_m` is the height, `ratio` is the height over
/// the base radius, `age` is its age in millions of years, and `load_age`
/// is the age of the plate under it, in a world with a radius of `km`
/// kilometers. Volcanic rock fills its moat. It reaches `reach` radians
/// from its center. A volcano that does not fit in that reach is smaller. A
/// meter is `levels_per_m` 16-bit steps.
#[allow(clippy::too_many_arguments)]
pub(crate) fn shield_volcano(
    seed: u32,
    center: V3,
    axis: V3,
    height_m: f64,
    ratio: f64,
    reach: f64,
    age: f64,
    load_age: f64,
    km: f64,
    n: usize,
    levels_per_m: f64,
) -> Option<Volcano> {
    let r = |i: u32| draw(seed, i);
    let side = |i: u32| if r(i) < 0.5 { -1.0 } else { 1.0 };
    let mut v = [0f32; VOLCANO_FLOATS];
    let mut radius = height_m / ratio / (km * 1000.0);
    let mut height_m = height_m;
    let stretch = 0.85 + 0.8 * r(3) * r(3);
    // A volcano has 1 to 3 rift zones at seeded angles, with lengths and
    // widths that vary widely, so no two volcanoes have the same arms.
    let rifts = (1 + (r(5) * 3.0) as usize).min(3);
    let first = TAU * r(30);
    let angles = [
        first,
        first + side(9) * (1.6 + 1.5 * r(31)),
        first + side(10) * (0.8 + 2.0 * r(32)),
    ];
    let lengths = [0.4 + r(50), 0.4 + r(51), 0.4 + r(52)];
    // The ridge of a rift zone reaches `RIFT_RIDGE_END` times its length,
    // and the debris of a landslide reaches `DEBRIS_FAR`.
    let reach_most =
        (lengths.iter()).fold(APRON.max(DEBRIS_FAR), |a, &b| a.max(RIFT_RIDGE_END * b)) * 1.05;
    let warp = WARP_MOST.0 + (WARP_MOST.1 - WARP_MOST.0) * r(80);
    let mut extent = stretch * (reach_most + 1.5 * warp) * radius;
    if extent > 0.85 * reach {
        let fit = 0.85 * reach / extent;
        radius *= fit;
        height_m *= fit;
        extent *= fit;
    }
    let step = FRAC_PI_2 / n as f64;
    if !(radius >= step && height_m * levels_per_m >= 1.0) {
        return None;
    }
    let radius_m = radius * km * 1000.0;
    let volume = PI * radius_m * radius_m * stretch * height_m * 0.229;
    let (moat_m, flex_m) = flexure(load_age, MANTLE - ROCK, volume, radius_m, height_m);
    let put = |v: &mut [f32; VOLCANO_FLOATS], i: usize, x: f64| v[i] = x as f32;
    for k in 0..3 {
        put(&mut v, CENTER + k, center[k]);
        put(&mut v, AXIS + k, axis[k]);
    }
    put(&mut v, GROWTH, 1.0);
    put(&mut v, HEIGHT, height_m * levels_per_m);
    put(&mut v, RADIUS, radius);
    put(&mut v, SHIELD, 1.0);
    put(&mut v, CONVEX, CONVEX_SHIELD);
    put(&mut v, TOP, 1.0);
    put(&mut v, CONES, 1.0);
    put(&mut v, CONE_HEIGHT, 1.0);
    put(&mut v, STRETCH, stretch);
    let core = 0.4 + 0.12 * r(53);
    put(&mut v, CORE, core);
    put(&mut v, TEXEL, step / radius);
    put(&mut v, RIFTS, rifts as f64);
    for k in 0..rifts {
        let i = k as u32;
        put(&mut v, RIFT_ANGLE + k, wrap(angles[k]));
        put(&mut v, ARM_LENGTH + k, lengths[k]);
        put(&mut v, ARM_WIDTH + k, 0.28 + 0.4 * r(54 + i));
        put(&mut v, ARM_BEND + k, 0.4 * (r(57 + i) - 0.5));
    }
    // A young volcano has a summit caldera. An old one has cinder cones,
    // and landslides cut scars into its sides.
    let radius_km = radius_m / 1000.0;
    if age < CALDERA_MYR {
        put(&mut v, CRATER_RADIUS, (2.0 + 1.5 * r(60)) / radius_km);
        put(&mut v, CRATER_DEPTH, (150.0 + 150.0 * r(61)) / height_m);
    }
    put(&mut v, CINDERS, smoothstep(0.3, 1.5, age));
    let slides = if age < SLIDE_MYR {
        0
    } else {
        1 + (r(62) * r(62) * 3.0) as usize
    };
    let flank = side(63);
    for s in 0..slides {
        let at = if s < 2 { SLIDE + 3 * s } else { SLIDE_3 };
        let i = 3 * s as u32;
        let flank = if s == 1 { -flank } else { flank };
        put(
            &mut v,
            at,
            wrap(flank * FRAC_PI_2 + 2.0 * (r(64 + i) - 0.5)),
        );
        put(&mut v, at + 1, 0.15 + 0.15 * r(65 + i));
        put(&mut v, at + 2, 0.7 + 0.3 * r(66 + i));
        put(
            &mut v,
            SLIDE_HEAD + s,
            core * (0.15 + 0.35 * r(73 + s as u32)),
        );
    }
    put(&mut v, PEDESTAL_REACH, PEDESTAL_ALONG);
    put(
        &mut v,
        PEDESTAL_WIDTH,
        PEDESTAL_ACROSS * (0.65 + 0.8 * r(81)),
    );
    put(&mut v, WARP, warp);
    put(&mut v, RIDGE_PART, 0.15 + 0.85 * r(82));
    put(&mut v, SEED, f64::from(hash(seed, 7, 7, 7) & 0xff_ffff));
    put(&mut v, FLEX, moat_m * levels_per_m);
    put(
        &mut v,
        FLEX_LENGTH,
        LINE_FLEX * 1.6 * flex_m / (km * 1000.0),
    );
    put(&mut v, REACH, reach);
    put(&mut v, EXTENT, extent);
    v[CAP] = NO_CAP;
    Some(Volcano(v))
}

fn sub(a: V3, b: V3) -> V3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn scale3(a: V3, k: f64) -> V3 {
    [a[0] * k, a[1] * k, a[2] * k]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::Elevation;
    use crate::math::lonlat_to_dir;

    const WORLD_KM: f64 = 1000.0;
    const N: usize = 1024;

    /// The 16-bit steps of one meter in the default range.
    const LEVELS_PER_M: f64 = 65535.0 / 12000.0;

    fn test_level(m: f64) -> u16 {
        Elevation::default().level(m)
    }

    fn spec() -> Seamounts {
        Seamounts {
            density: 50.0,
            height_m: 400.0,
            age_myr: 60.0,
            world_km: WORLD_KM,
            seed: 7,
            limits: Limits::default(),
        }
    }

    const FLOOR: SeaFloor = SeaFloor {
        fabric: [0.0, 0.0, 1.0],
        coherence: 1.0,
    };

    /// The volcano of each point of the field near a place.
    fn volcanoes(spec: &Seamounts, reach: f64) -> Vec<Volcano> {
        let center = lonlat_to_dir(10.0, 5.0);
        let field = field(spec, N, center, 0.3);
        field
            .into_iter()
            .filter_map(|(key, p, h)| volcano(spec, &FLOOR, key, p, h, reach, N, LEVELS_PER_M))
            .collect()
    }

    fn meters(levels: f64) -> f64 {
        levels / LEVELS_PER_M
    }

    fn radius_m(v: &Volcano) -> f64 {
        v.base_radius() * WORLD_KM * 1000.0
    }

    /// The level at full growth at a place on the tangent plane of the
    /// center, at a distance in base radii and an angle from the axis.
    fn at(v: &Volcano, r: f64, theta: f64) -> f64 {
        let c = v.center();
        let a = v.v3(AXIS);
        let b = cross(c, a);
        let d = r * v.base_radius();
        let (s, k) = theta.sin_cos();
        let p = normalize([
            c[0] + (a[0] * k + b[0] * s) * d,
            c[1] + (a[1] * k + b[1] * s) * d,
            c[2] + (a[2] * k + b[2] * s) * d,
        ]);
        v.full_levels(p)
    }

    /// The edifice alone, with no moat.
    fn edifice(v: &Volcano, r: f64, theta: f64) -> f64 {
        let mut v = *v;
        v.0[FLEX] = 0.0;
        at(&v, r, theta)
    }

    /// The distance from the center in base radii where the edifice drops
    /// below a part of its height, at an angle.
    fn outline(v: &Volcano, theta: f64, part: f64) -> f64 {
        let h = v.height();
        let mut r = 0.0;
        while r < 4.0 && edifice(v, r, theta) > part * h {
            r += 0.01;
        }
        r
    }

    /// Whether two heightmaps have the same levels.
    fn same(a: &Heightmap, b: &Heightmap) -> bool {
        let n = a.face_size();
        (0..FACES).all(|f| {
            (0..n).all(|y| {
                (0..n).all(|x| a.get(f, x as i64, y as i64) == b.get(f, x as i64, y as i64))
            })
        })
    }

    #[test]
    fn the_number_above_a_height_falls_exponentially() {
        let spec = spec();
        let center = lonlat_to_dir(30.0, 20.0);
        let radius = 0.6;
        let heights: Vec<f64> = field(&spec, 4096, center, radius)
            .into_iter()
            .map(|(_, _, h)| h)
            .collect();
        // The area of the cap in 10,000 km².
        let area = TAU * (1.0 - radius.cos()) * WORLD_KM * WORLD_KM / 1.0e4;
        let above = |h: f64| heights.iter().filter(|&&x| x >= h).count() as f64 / area;
        // Each cone of 100 m or more shows on this map.
        for k in 1..6 {
            let h = 200.0 * k as f64;
            let expected = spec.density * (-h / spec.height_m).exp();
            let got = above(h);
            assert!(
                (got / expected - 1.0).abs() < 0.15,
                "{got} above {h} m for each 10,000 km², not {expected}"
            );
        }
    }

    #[test]
    fn a_small_seamount_is_a_cone() {
        let spec = spec();
        let all = volcanoes(&spec, 0.1);
        let small: Vec<_> = all.iter().filter(|v| meters(v.height()) < 1000.0).collect();
        assert!(small.len() > 100, "{} small cones", small.len());
        for v in &small {
            let ratio = meters(v.height()) / radius_m(v);
            assert!((0.15..=0.25).contains(&ratio), "a ratio of {ratio}");
            assert_eq!(v.rifts(), 0);
        }
        let flat = small.iter().filter(|v| v.flat_top()).count() as f64;
        let crater = small.iter().filter(|v| v.crater()).count() as f64;
        let count = small.len() as f64;
        assert!((0.1..0.3).contains(&(flat / count)), "{flat} flat tops");
        assert!((0.07..0.25).contains(&(crater / count)), "{crater} craters");
        // A flat top is flat, and a crater is lower than its rim.
        let v = small
            .iter()
            .find(|v| v.flat_top() && v.cones() == 1)
            .unwrap();
        let h = v.height();
        assert!((edifice(v, 0.0, 0.0) - edifice(v, 0.1, 1.0)).abs() < 0.02 * h);
        let v = small.iter().find(|v| v.crater() && v.cones() == 1).unwrap();
        let rim = (1..50)
            .map(|i| edifice(v, i as f64 * 0.01, 0.0))
            .fold(0.0, f64::max);
        assert!(edifice(v, 0.0, 0.0) < rim - 0.05 * h);
    }

    #[test]
    fn the_foot_of_a_flank_curves_into_the_floor() {
        // The slope falls with no step from the flank to the floor.
        let step = 0.001;
        let slope = |u: f64| (foot(u + step, FOOT) - foot(u - step, FOOT)) / (2.0 * step);
        let mut last = slope(1.0);
        let mut u = 1.0;
        while u > -1.0 {
            let s = slope(u);
            assert!((s - last).abs() < 0.01, "a step of the slope at {u}");
            last = s;
            u -= step;
        }
        assert_eq!(foot(-FOOT, FOOT), 0.0);
        assert!((slope(0.0) - 0.5).abs() < 0.01);
    }

    #[test]
    fn a_large_seamount_is_a_shield_with_rifts_and_slides() {
        let spec = Seamounts {
            height_m: 2500.0,
            density: 5.0,
            ..spec()
        };
        let all = volcanoes(&spec, 0.2);
        let shields: Vec<_> = all.iter().filter(|v| meters(v.height()) > 3000.0).collect();
        assert!(shields.len() > 5, "{} shields", shields.len());
        for v in shields.into_iter().filter(|v| v.cones() == 1) {
            assert!(v.shield());
            assert!((2..=4).contains(&v.rifts()), "{} rifts", v.rifts());
            let ratio = meters(v.height()) / radius_m(v);
            assert!(ratio < 0.13, "a ratio of {ratio}");
            // The base reaches farther along each rift.
            let mut round = *v;
            round.0[RIFT_SIZE] = 0.0;
            for k in 0..v.rifts() {
                let rift = v.get(RIFT_ANGLE + k);
                let (a, b) = (outline(v, rift, 0.05), outline(&round, rift, 0.05));
                assert!(a > 1.25 * b, "{a} along a rift, {b} with no rift");
            }
            // A slide cuts the flank and leaves an apron past the base.
            let slide = v.get(SLIDE);
            let mut bare = *v;
            bare.0[SLIDE + 2] = 0.0;
            bare.0[SLIDE + 5] = 0.0;
            assert!(edifice(v, 0.6, slide) < 0.9 * edifice(&bare, 0.6, slide));
            let past = 1.1 * outline(&bare, slide, 0.0);
            assert!(edifice(v, past, slide) > 0.005 * v.height());
        }
    }

    #[test]
    fn no_seamount_is_a_circle() {
        let all = volcanoes(&spec(), 0.1);
        for v in all.iter().filter(|v| v.cones() == 1) {
            let radii: Vec<f64> = (0..72)
                .map(|i| outline(v, i as f64 / 72.0 * TAU, 0.1))
                .collect();
            let (low, high) = radii
                .iter()
                .fold((f64::MAX, 0.0f64), |(l, h), &r| (l.min(r), h.max(r)));
            assert!(high > 1.1 * low, "radii from {low} to {high}");
            // Ridges and gullies run down the flank: the level around the
            // middle of the flank goes up and down many times.
            let ring: Vec<f64> = (0..360)
                .map(|i| edifice(v, 0.75 * low, i as f64 / 360.0 * TAU))
                .collect();
            let turns = (0..360)
                .filter(|&i| {
                    let (a, b, c) = (ring[i], ring[(i + 1) % 360], ring[(i + 2) % 360]);
                    (b - a) * (c - b) < 0.0
                })
                .count();
            assert!(turns >= 8, "{turns} turns around the flank");
        }
    }

    #[test]
    fn close_seamounts_merge_into_a_ridge_along_the_fabric() {
        let all = volcanoes(&spec(), 0.1);
        let ridges: Vec<_> = all.iter().filter(|v| v.cones() > 1).collect();
        assert!(ridges.len() > 20, "{} ridges", ridges.len());
        for v in ridges {
            let h = v.height();
            // The ridge is longer along the axis than across it: the second
            // moments of the edifice above a tenth of its height.
            let (mut w, mut mu, mut mv) = (0.0, 0.0, 0.0);
            let (mut uu, mut vv) = (0.0, 0.0);
            for j in -60..=60 {
                for i in -60..=60 {
                    let (x, y) = (f64::from(i) * 0.05, f64::from(j) * 0.05);
                    if edifice(v, x.hypot(y), y.atan2(x)) > 0.1 * h {
                        w += 1.0;
                        mu += x;
                        mv += y;
                        uu += x * x;
                        vv += y * y;
                    }
                }
            }
            let along = uu / w - (mu / w).powi(2);
            let across = vv / w - (mv / w).powi(2);
            assert!(along > 1.5 * across, "{along} along, {across} across");
            // The ground between two cones stays high.
            let mu = 0.5 * (v.get(CONE_OFFSET) + v.get(CONE_OFFSET + 1));
            let mv = 0.5 * (v.get(CONE_SIDE) + v.get(CONE_SIDE + 1));
            let saddle = edifice(v, mu.hypot(mv), mv.atan2(mu));
            let low = v.get(CONE_HEIGHT).min(v.get(CONE_HEIGHT + 1));
            assert!(saddle > 0.2 * low * h, "a saddle at {saddle} of {h}");
        }
    }

    #[test]
    fn the_cones_of_a_ridge_are_uneven() {
        let all = volcanoes(&spec(), 0.1);
        let ridges: Vec<_> = all.iter().filter(|v| v.cones() > 2).collect();
        assert!(
            ridges.len() > 10,
            "{} ridges of 3 cones or more",
            ridges.len()
        );
        let mut off_line = 0;
        let mut turns = Vec::new();
        for v in &ridges {
            let k = v.cones();
            // The distance of the middle cones from the line between the end
            // cones, in base radii.
            let (a, b) = ((0, k - 1), (CONE_OFFSET, CONE_SIDE));
            let p = |i: usize| [v.get(b.0 + i), v.get(b.1 + i)];
            let (p0, p1) = (p(a.0), p(a.1));
            let (dx, dy) = (p1[0] - p0[0], p1[1] - p0[1]);
            let far = (1..k - 1)
                .map(|i| ((p(i)[0] - p0[0]) * dy - (p(i)[1] - p0[1]) * dx).abs() / dx.hypot(dy))
                .fold(0.0, f64::max);
            if far > 0.05 {
                off_line += 1;
            }
            // The steps between the cones are uneven.
            let steps: Vec<f64> = (1..k).map(|i| p(i)[0] - p(i - 1)[0]).collect();
            assert!(steps.iter().all(|&s| s > 0.0));
            turns.extend((1..k).map(|i| v.get(CONE_TURN + i)));
        }
        assert!(
            off_line * 10 > ridges.len() * 8,
            "{off_line} ridges off one line"
        );
        // Each cone after the first has its own turn, so its own shape.
        let distinct = turns
            .windows(2)
            .filter(|w| (w[0] - w[1]).abs() > 0.1)
            .count();
        assert!(distinct * 10 > turns.len() * 8);
        // The ridges do not all run along the fabric.
        let fabric = [0.0, 0.0, 1.0];
        let tilted = ridges
            .iter()
            .filter(|v| dot(v.v3(AXIS), fabric).abs() < 0.995)
            .count();
        assert!(tilted * 2 > ridges.len(), "{tilted} ridges off the fabric");
    }

    #[test]
    fn a_large_seamount_bends_the_plate() {
        let spec = Seamounts {
            height_m: 2500.0,
            density: 5.0,
            ..spec()
        };
        let all = volcanoes(&spec, 0.25);
        let v = all
            .iter()
            .filter(|v| v.cones() == 1)
            .max_by(|a, b| a.height().total_cmp(&b.height()))
            .unwrap();
        // A moat around the edifice, and a low arch outside it.
        let ring = |r: f64| {
            (0..36)
                .map(|i| at(v, r, i as f64 / 36.0 * TAU))
                .sum::<f64>()
                / 36.0
        };
        let length = v.get(FLEX_LENGTH) / v.base_radius();
        let moat = ring(1.6f64.max(0.4 * length + 1.0));
        let arch = ring(PI * length);
        assert!(moat < -1.0, "a moat at {moat}");
        assert!(arch > 0.0, "an arch at {arch}");
        assert!(arch < -0.2 * moat);
        // An older plate is stiffer, so its moat is wider and shallower.
        let aged = |age_myr| {
            let spec = Seamounts { age_myr, ..spec };
            volcano(&spec, &FLOOR, 1, v.center(), 6000.0, 0.25, N, LEVELS_PER_M).unwrap()
        };
        let (older, young) = (aged(150.0), aged(5.0));
        assert!(older.get(FLEX_LENGTH) > 2.0 * young.get(FLEX_LENGTH));
        assert!(older.get(FLEX) < young.get(FLEX));
        assert!(elastic_km(100.0) > 25.0 && elastic_km(100.0) < 30.0);
    }

    #[test]
    fn the_age_sets_the_moat_and_the_depth_does_not() {
        // The change of the level at points along the stroke, on flat
        // floor at a depth.
        let centers = line((8.0, 4.0), (12.0, 6.0), 30);
        let probes: Vec<V3> = line((7.0, 3.0), (13.0, 7.0), 400);
        let change = |depth_m: f64, age_myr: f64| -> Vec<f64> {
            let base = test_level(-depth_m);
            let mut map = Heightmap::new(N, base);
            let spec = Seamounts {
                height_m: 2000.0,
                age_myr,
                ..spec()
            };
            paint(&mut map, spec, &centers, 0.02);
            probes
                .iter()
                .map(|&p| map.level_at(p) - f64::from(base))
                .collect()
        };
        let most = |a: &[f64], b: &[f64]| {
            a.iter()
                .zip(b)
                .map(|(a, b)| (a - b).abs())
                .fold(0.0, f64::max)
        };
        let shallow = change(3000.0, 60.0);
        assert!(shallow.iter().any(|&d| d < -1.0), "a moat");
        assert!(most(&shallow, &change(5500.0, 60.0)) < 1e-6);
        assert!(most(&shallow, &change(3000.0, 5.0)) > 1.0);
    }

    /// A heightmap with abyssal hills at a depth, along a direction at an
    /// angle from north toward east, near `center`.
    fn hills(depth_m: f64, azimuth: f64, center: V3) -> Heightmap {
        let n = 256;
        let mut map = Heightmap::new(n, test_level(-depth_m));
        let (east, north) = tangent_frame(center);
        let (s, c) = azimuth.sin_cos();
        // Square to the hills.
        let across = [
            east[0] * c - north[0] * s,
            east[1] * c - north[1] * s,
            east[2] * c - north[2] * s,
        ];
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    let p = map.texel_dir(face, x, y);
                    if angle(p, center) > 0.3 {
                        continue;
                    }
                    let wave = (dot(p, across) * 60.0).sin() * 150.0;
                    map.set(face, x, y, test_level(-depth_m + wave));
                }
            }
        }
        map
    }

    #[test]
    fn the_fabric_comes_from_the_slopes() {
        let center = lonlat_to_dir(20.0, 10.0);
        let (east, north) = tangent_frame(center);
        for azimuth in [0.0, 0.5, 1.2, 2.5] {
            let map = hills(4500.0, azimuth, center);
            let floor = sea_floor(&map, center, 0.15);
            assert!(floor.coherence > 0.8, "{}", floor.coherence);
            let (s, c) = azimuth.sin_cos();
            let along = [
                east[0] * s + north[0] * c,
                east[1] * s + north[1] * c,
                east[2] * s + north[2] * c,
            ];
            assert!(dot(floor.fabric, along).abs() > 0.99);
        }
        // Flat ground has no main direction, so the fabric points north.
        let flat = Heightmap::new(256, test_level(-3000.0));
        let floor = sea_floor(&flat, center, 0.1);
        assert!(dot(floor.fabric, north) > 0.999);
    }

    /// A place with a hardness of 0.5.
    fn place(center: V3, radius: f64, flow: f64) -> PenPlace {
        PenPlace {
            center,
            radius,
            hardness: 0.5,
            flow,
            joined: false,
        }
    }

    /// The seconds of each step of `paint`.
    const SECONDS: f64 = 0.5;

    /// A stroke with one step at each center.
    fn paint(map: &mut Heightmap, spec: Seamounts, centers: &[V3], radius: f64) -> SeamountStroke {
        let mut stroke = SeamountStroke::new(spec, map.face_size());
        map.begin_stroke();
        for &c in centers {
            for plan in stroke.step(map, &[place(c, radius, 0.6)], SECONDS) {
                map.seamounts(&plan);
            }
        }
        map.end_stroke();
        stroke
    }

    /// The levels of `slope` after the steps of `steps`, each with its
    /// places and seconds, and the stroke.
    fn run(spec: Seamounts, steps: &[(Vec<PenPlace>, f64)]) -> (Heightmap, SeamountStroke) {
        let mut map = slope();
        let start = slope();
        let mut stroke = SeamountStroke::new(spec, N);
        map.begin_stroke();
        for (places, seconds) in steps {
            for plan in stroke.step(&start, places, *seconds) {
                map.seamounts(&plan);
            }
        }
        map.end_stroke();
        (map, stroke)
    }

    /// The largest difference of level between two heightmaps.
    fn worst(a: &Heightmap, b: &Heightmap) -> i32 {
        let mut worst = 0;
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let (p, q) = (a.texel(face, x, y), b.texel(face, x, y));
                    worst = worst.max((i32::from(p) - i32::from(q)).abs());
                }
            }
        }
        worst
    }

    fn line(from: (f64, f64), to: (f64, f64), count: usize) -> Vec<V3> {
        (0..count)
            .map(|i| {
                let t = i as f64 / (count - 1) as f64;
                lonlat_to_dir(from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t)
            })
            .collect()
    }

    /// A heightmap on a slope, as on a ridge flank.
    fn slope() -> Heightmap {
        let mut map = Heightmap::with_tile_size(N, 64, test_level(-4000.0));
        for face in [0, 2, 4] {
            for y in 0..N {
                for x in 0..N {
                    let p = map.texel_dir(face, x, y);
                    if angle(p, lonlat_to_dir(10.0, 5.0)) < 0.25 {
                        let m = -4000.0 + 3000.0 * (p[1] - 0.17);
                        map.set(face, x, y, test_level(m));
                    }
                }
            }
        }
        map
    }

    #[test]
    fn a_stroke_grows_seamounts_on_the_ground_and_stays_near_the_brush() {
        let spec = Seamounts {
            height_m: 800.0,
            ..spec()
        };
        let mut map = slope();
        let before = map.snapshot();
        let centers = line((8.0, 4.0), (12.0, 6.0), 40);
        let radius = 0.02;
        let stroke = paint(&mut map, spec, &centers, radius);
        assert!(stroke.volcanoes().len() > 5);
        let mut changed = 0;
        for face in 0..FACES {
            for y in 0..N {
                for x in 0..N {
                    let (old, new) = (
                        before.get(face, x as i64, y as i64),
                        map.get(face, x as i64, y as i64),
                    );
                    if old == new {
                        continue;
                    }
                    changed += 1;
                    // The moat and the arch reach past the brush by 1 brush
                    // radius at most.
                    let p = map.texel_dir(face, x, y);
                    let near = centers
                        .iter()
                        .map(|&c| angle(p, c))
                        .fold(f64::MAX, f64::min);
                    assert!(near < 2.0 * radius, "a change at {near}");
                    // A seamount rises from the ground without a step.
                    if near > 1.9 * radius {
                        assert!((f64::from(new) - f64::from(old)).abs() <= 2.0);
                    }
                }
            }
        }
        assert!(changed > 1000, "{changed} texels changed");
    }

    #[test]
    fn equal_strokes_give_equal_results_and_a_second_stroke_adds_no_seamounts() {
        let centers = line((8.0, 4.0), (12.0, 6.0), 30);
        let mut a = slope();
        let mut b = slope();
        let first = paint(&mut a, spec(), &centers, 0.02);
        paint(&mut b, spec(), &centers, 0.02);
        assert!(same(&a, &b));
        let again = paint(&mut a, spec(), &centers, 0.02);
        let keys = |s: &SeamountStroke| {
            let mut k: Vec<_> = s.keys.keys().copied().collect();
            k.sort_unstable();
            k
        };
        assert_eq!(keys(&first), keys(&again));
        assert!(!same(&a, &b), "the second stroke grows them");
    }

    /// For each texel near a place: its level after a stroke, the level of
    /// the sum of growth times edifice and moat of each volcano of the
    /// stroke, that sum before it rounds, and the level from before the
    /// stroke.
    fn levels_of_all(
        map: &Heightmap,
        stroke: &SeamountStroke,
        center: V3,
        within: f64,
    ) -> Vec<(u16, u16, f64, u16)> {
        let before = slope();
        let mut out = Vec::new();
        for face in 0..FACES {
            let Some(r) = brush_rect(N, face, center, within) else {
                continue;
            };
            for y in r.y0..r.y1 {
                for x in r.x0..r.x1 {
                    let p = map.texel_dir(face, x, y);
                    let start = f64::from(before.texel(face, x, y));
                    let sum: f64 = stroke
                        .volcanoes
                        .iter()
                        .map(|v| v.growth() * v.full_levels(p))
                        .sum();
                    let want = stroke
                        .spec
                        .limits
                        .apply(start, (start + sum).round().clamp(0.0, 65535.0));
                    out.push((
                        map.texel(face, x, y),
                        want as u16,
                        start + sum,
                        start as u16,
                    ));
                }
            }
        }
        out
    }

    /// With a small radius, the moat grid has a node at each texel, and each
    /// texel gets the level of all the volcanoes of the stroke.
    #[test]
    fn a_small_stroke_gives_the_levels_of_all_its_volcanoes() {
        let spec = Seamounts {
            density: 200.0,
            height_m: 900.0,
            ..spec()
        };
        let radius = 0.012;
        assert_eq!(moat_stride(&spec, N, radius), 1);
        let centers = line((8.0, 4.0), (12.0, 6.0), 24);
        let mut map = slope();
        let stroke = paint(&mut map, spec, &centers, radius);
        let levels = levels_of_all(&map, &stroke, lonlat_to_dir(10.0, 5.0), 0.1);
        let mut changed = 0;
        for (got, want, sum, start) in levels {
            changed += usize::from(want != start);
            // A sum at a half level can round either way.
            if (sum - sum.floor() - 0.5).abs() > 1e-6 {
                assert_eq!(got, want, "the sum {sum}");
            }
        }
        assert!(changed > 1000, "{changed} texels changed");
    }

    /// With a coarse moat grid, each texel stays within 4 m of the level of
    /// all the volcanoes of the stroke.
    #[test]
    fn a_coarse_moat_grid_stays_near_the_moat_of_each_volcano() {
        let spec = Seamounts {
            height_m: 1500.0,
            ..spec()
        };
        let radius = 0.12;
        assert!(moat_stride(&spec, N, radius) > 1);
        let centers = line((8.0, 4.0), (12.0, 6.0), 12);
        let mut map = slope();
        let stroke = paint(&mut map, spec, &centers, radius);
        let levels = levels_of_all(&map, &stroke, lonlat_to_dir(10.0, 5.0), 0.25);
        let worst = levels
            .iter()
            .map(|&(got, want, _, _)| (i32::from(got) - i32::from(want)).abs())
            .max()
            .unwrap();
        assert!(f64::from(worst) <= 4.0 * LEVELS_PER_M, "{worst} levels");
    }

    /// A volcano changes nothing past its extent, so each texel has the
    /// level that it has with an extent of the full reach.
    #[test]
    fn the_extent_of_a_volcano_keeps_each_texel() {
        let map = slope();
        let spec = Seamounts {
            height_m: 900.0,
            ..spec()
        };
        let mut stroke = SeamountStroke::new(spec, N);
        let mut tighter = 0;
        for c in line((8.0, 4.0), (12.0, 6.0), 6) {
            for plan in stroke.step(&map, &[place(c, 0.06, 0.7)], SECONDS) {
                let full: Vec<Volcano> = plan
                    .volcanoes
                    .iter()
                    .map(|v| {
                        let mut full = *v;
                        full.0[EXTENT] = full.0[REACH];
                        full
                    })
                    .collect();
                tighter += plan
                    .volcanoes
                    .iter()
                    .filter(|v| v.get(EXTENT) < v.reach())
                    .count();
                for (face, rect) in plan.rects.iter().enumerate() {
                    let Some(r) = rect else { continue };
                    for y in r.y0..r.y1 {
                        for x in r.x0..r.x1 {
                            let p = map.texel_dir(face, x, y);
                            let start = map.texel(face, x, y);
                            assert_eq!(
                                plan.level_of(&plan.volcanoes, start, x, y, p),
                                plan.level_of(&full, start, x, y, p),
                                "texel {x}, {y} of face {face}"
                            );
                        }
                    }
                }
            }
        }
        assert!(tighter > 0, "no volcano has a tighter extent");
    }

    /// The level of each texel of `texels` after a stroke whose plans hold
    /// `most` volcanoes at most and change each texel of their rectangles,
    /// as the GPU stamp does. Also returns the most plans of one step.
    fn gpu_levels(
        spec: Seamounts,
        centers: &[V3],
        most: usize,
        texels: &[(usize, usize, usize)],
    ) -> (Vec<u16>, usize) {
        let map = slope();
        let mut stroke = SeamountStroke::new(spec, N);
        let mut levels: Vec<u16> = texels
            .iter()
            .map(|&(f, x, y)| map.get(f, x as i64, y as i64))
            .collect();
        let mut most_plans = 0;
        for &c in centers {
            let plans = stroke.step_most(&map, &[place(c, 0.08, 0.6)], SECONDS, most);
            most_plans = most_plans.max(plans.len());
            for plan in plans {
                for (level, &(f, x, y)) in levels.iter_mut().zip(texels) {
                    let inside = plan.rects[f]
                        .is_some_and(|r| (r.x0..r.x1).contains(&x) && (r.y0..r.y1).contains(&y));
                    if inside {
                        let start = map.get(f, x as i64, y as i64);
                        *level = plan.level(start, x, y, map.texel_dir(f, x, y));
                    }
                }
            }
        }
        (levels, most_plans)
    }

    /// Makes sure that the center of each volcano of a stroke with plans of
    /// `most` volcanoes has the level of the edifices of all the volcanoes
    /// of the stroke and its moat grid, on the ground from before the
    /// stroke. Returns the most plans of one step.
    fn keeps_each_volcano(spec: Seamounts, centers: &[V3], most: usize) -> usize {
        let map = slope();
        let stroke = paint(&mut slope(), spec, centers, 0.08);
        let all = &stroke.volcanoes;
        let texels: Vec<_> = all.iter().map(|v| map.texel_of(v.center())).collect();
        let (levels, most_plans) = gpu_levels(spec, centers, most, &texels);
        let grid = stroke.moat.as_ref().unwrap();
        for (&(face, x, y), level) in texels.iter().zip(levels) {
            let p = map.texel_dir(face, x, y);
            let rect = TexelRect {
                x0: x,
                y0: y,
                x1: x + 1,
                y1: y + 1,
            };
            let plan = SeamountPlan {
                limits: spec.limits,
                face_size: N,
                rects: [None; FACES],
                volcanoes: Vec::new(),
                grown: 0,
                moat: grid.patch(face, rect),
                bins: PlanBins::default(),
            };
            let start = map.get(face, x as i64, y as i64);
            assert_eq!(level, plan.level_of(all, start, x, y, p), "{face} {x} {y}");
        }
        most_plans
    }

    #[test]
    fn a_step_with_more_volcanoes_than_a_plan_keeps_each_volcano() {
        let spec = Seamounts {
            density: 100.0,
            ..spec()
        };
        let centers = line((8.0, 4.0), (11.0, 6.0), 8);
        let most_plans = keeps_each_volcano(spec, &centers, 16);
        assert!(most_plans > FACES, "{most_plans} plans");
    }

    #[test]
    fn a_step_keeps_the_volcanoes_in_the_corners_of_its_rectangles() {
        let spec = Seamounts {
            density: 100.0,
            ..spec()
        };
        let centers = line((6.0, 2.0), (14.0, 8.0), 12);
        keeps_each_volcano(spec, &centers, PLAN_VOLCANOES);
    }

    #[test]
    fn one_undo_puts_back_the_ground() {
        let mut map = slope();
        let before = map.snapshot();
        paint(&mut map, spec(), &line((8.0, 4.0), (12.0, 6.0), 30), 0.02);
        assert!(!same(&map, &before));
        assert!(map.undo());
        assert!(same(&map, &before));
    }

    #[test]
    fn a_step_over_many_places_equals_a_step_at_each_place() {
        let places: Vec<_> = line((8.0, 4.0), (12.0, 6.0), 12)
            .into_iter()
            .map(|c| place(c, 0.03, 0.8))
            .collect();
        let (one, _) = run(spec(), &[(places.clone(), 1.2)]);
        let each: Vec<_> = places.iter().map(|&p| (vec![p], 0.1)).collect();
        let (many, _) = run(spec(), &each);
        assert!(!same(&one, &slope()));
        assert!(worst(&one, &many) <= 1, "{} levels", worst(&one, &many));
    }

    #[test]
    fn two_half_steps_equal_one_step() {
        let places: Vec<_> = line((8.0, 4.0), (12.0, 6.0), 6)
            .into_iter()
            .map(|c| place(c, 0.03, 0.7))
            .collect();
        let (one, _) = run(spec(), &[(places.clone(), 0.4)]);
        let (two, _) = run(spec(), &[(places.clone(), 0.2), (places, 0.2)]);
        assert!(!same(&one, &slope()));
        assert!(worst(&one, &two) <= 1, "{} levels", worst(&one, &two));
    }

    #[test]
    fn zero_flow_or_zero_seconds_changes_nothing() {
        let map = slope();
        let c = lonlat_to_dir(10.0, 5.0);
        let mut stroke = SeamountStroke::new(spec(), N);
        assert!(stroke.step(&map, &[place(c, 0.03, 0.0)], 1.0).is_empty());
        assert!(stroke.step(&map, &[place(c, 0.03, 1.0)], 0.0).is_empty());
        assert!(stroke.step(&map, &[], 1.0).is_empty());
        assert!(stroke.volcanoes().iter().all(|v| v.growth() == 0.0));
    }

    #[test]
    fn a_long_hold_grows_the_volcanoes_fully_and_then_changes_nothing() {
        let map = slope();
        let at = [PenPlace {
            hardness: 1.0,
            ..place(lonlat_to_dir(10.0, 5.0), 0.03, 1.0)
        }];
        let mut stroke = SeamountStroke::new(spec(), N);
        assert!(!stroke.step(&map, &at, 5.0).is_empty());
        assert!(!stroke.volcanoes().is_empty());
        assert!(stroke.volcanoes().iter().all(|v| v.growth() == 1.0));
        assert!(stroke.step(&map, &at, 1.0).is_empty());
    }

    #[test]
    fn equal_steps_give_equal_plans() {
        let places: Vec<_> = line((8.0, 4.0), (12.0, 6.0), 8)
            .into_iter()
            .map(|c| place(c, 0.03, 0.9))
            .collect();
        let map = slope();
        let floats = || {
            let mut stroke = SeamountStroke::new(spec(), N);
            let plans = stroke.step(&map, &places, 0.3);
            plans.iter().flat_map(|p| p.floats()).collect::<Vec<_>>()
        };
        let a = floats();
        assert!(!a.is_empty());
        assert_eq!(a, floats());
    }

    #[test]
    fn the_plans_do_not_depend_on_the_number_of_threads() {
        let spec = Seamounts {
            density: 1000.0,
            ..spec()
        };
        let places: Vec<_> = line((5.0, 2.0), (15.0, 8.0), 24)
            .into_iter()
            .map(|c| place(c, 0.08, 0.9))
            .collect();
        let map = slope();
        let plans = |threads: usize| {
            let mut stroke = SeamountStroke::new(spec, N);
            stroke.threads = threads;
            let mut plans = Vec::new();
            for part in places.chunks(5) {
                plans.extend(stroke.step_most(&map, part, 0.4, 64));
            }
            let bits = |f: &[f32]| f.iter().map(|f| f.to_bits()).collect::<Vec<_>>();
            let floats: Vec<_> = plans.iter().map(|p| bits(&p.floats())).collect();
            let volcanoes: Vec<_> = stroke.volcanoes.iter().map(|v| bits(&v.0)).collect();
            (floats, volcanoes)
        };
        let one = plans(1);
        assert!(
            one.1.len() > SPLIT_THREADS_NEAR,
            "{} volcanoes",
            one.1.len()
        );
        assert!(one.0.len() > FACES, "{} plans", one.0.len());
        assert_eq!(plans(4), one);
    }
}
