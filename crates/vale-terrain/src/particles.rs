//! Erosion with particles of water.
//!
//! A particle starts at a random place with the rain of its share of the
//! ground, and it goes downhill. It takes up and leaves sediment on its way.
//! The particles of a step share the maps of the step before them: the
//! discharge and the mean direction of the water (McDonald 2023).
//!
//! Each length of the model is a length on the ground: the width of a river,
//! the distance in which the water turns, and the distance in which it takes
//! up or leaves its sediment. Thus the rivers do not follow the size of the
//! cells. The discharge at a place is the sum over the width of the river, so
//! it is also equal for all sizes of the cells. A river gets wider with the
//! square root of its discharge (Leopold and Maddock 1953).

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering::Relaxed};

use crate::exact::{exp2, flush, log2};
use crate::flow::mix;
use crate::par;
use crate::queue::BandQueue;

/// How a particle keeps its direction.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Momentum {
    /// A particle always goes down the steepest slope.
    None,
    /// A particle keeps a part of its own direction.
    Local,
    /// The mean direction of the water also pushes the particle.
    Shared,
}

/// The water that sets the sediment that a particle can carry.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Water {
    /// The rain on the path of the particle.
    Own,
    /// The discharge of the river, with its tributaries.
    River,
}

/// The settings of `Particles`. The lengths are in kilometers on the ground.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ParticleSettings {
    pub momentum: Momentum,
    pub water: Water,
    /// The width of the bed of the reference river.
    pub width_km: f32,
    /// The distance in which the water of the reference river turns into the
    /// slope.
    pub turn_km: f32,
    /// The push of the mean direction of the water against the slope.
    pub push: f32,
    /// The speed at which the reference river cuts its bed upstream, in
    /// kilometers for each million years (the stream power law).
    pub cut: f32,
    /// The sediment that the reference river carries on a slope of 1, as a
    /// part of its water.
    pub capacity: f32,
    /// The distance in which water leaves its excess sediment.
    pub settle_km: f32,
    /// The drained area up to which the drainage tree of the ground cuts the
    /// valleys, in square kilometers. The particles cut the larger rivers. 0:
    /// the particles cut all of them.
    pub tree_km2: f32,
    /// How much of the edge of a river does not cut. 0: the whole width of
    /// the river cuts its bed.
    pub core: f32,
    /// The slope at which a valley of 25 square kilometers stops cutting, in
    /// meters for each kilometer. A larger river stops at a smaller slope, and
    /// a smaller valley at a steeper one.
    pub grade: f32,
    /// The same as a part of the steepness of the valleys around it before the
    /// stroke. The smaller of the two counts.
    pub ease: f32,
    /// The side slope that halves the push of the bends, in meters for each
    /// kilometer. 0: the slopes do not hold the river.
    pub confine: f32,
    /// The lowest steepness of the valleys of land that rises is its rise
    /// divided by this length, in kilometers.
    pub rise_km: f32,
    /// How much deeper the large valleys of land that rises are than the small
    /// ones. The lowest slope of a valley of more than 25 square kilometers
    /// falls with this power of its drained area, in addition to `grade`.
    pub deep: f32,
    /// How much steeper hard rock stays than soft rock. The lowest slope
    /// grows with this power of the time that the rock takes to wear down.
    /// 0: the rock does not change the lowest slope.
    pub hold: f32,
    /// The creep of the slopes, in square kilometers for each million years.
    pub creep: f32,
    /// The time of a step, in million years.
    pub time: f32,
}

/// The drainage area of the reference river, in square kilometers.
const REFERENCE_KM2: f32 = 100_000.0;

impl Default for ParticleSettings {
    fn default() -> ParticleSettings {
        ParticleSettings {
            momentum: Momentum::Shared,
            water: Water::River,
            width_km: 2.5,
            turn_km: 60.0,
            push: 3.0,
            cut: 800.0,
            capacity: 2.0,
            settle_km: 10.0,
            tree_km2: 1000.0,
            core: 1.5,
            grade: 10.0,
            ease: 1.0,
            confine: 30.0,
            rise_km: 75.0,
            deep: 0.0,
            hold: 0.0,
            creep: 0.03,
            time: 0.1,
        }
    }
}

/// The smallest width of a river, in cells.
const LEAST_CELLS: f32 = 0.8;

/// How much wider each blur of the water is than the one before it, and the
/// most of these blurs.
const WIDER: f32 = 2.0;
pub(crate) const WIDTHS: usize = 14;

/// The cells along one side of the square that one particle rains on.
const BLOCK: usize = 5;

/// The part of the way through a cell that a particle goes at one time.
const STRIDE: f32 = 0.75;

/// The share of the newest step in the maps of the water.
const BLEND: f32 = 0.2;

/// The number of moves without a new lowest level after which a particle
/// follows the outlet of its pit.
const LOST: u32 = 6;

/// The largest part of the way up to the next cell upstream that a deposit
/// fills in a step.
const MOST: f32 = 0.5;

/// The drained area of a valley with the lowest slope `grade`, in square
/// kilometers.
const GRADED_KM2: f32 = 25.0;

/// The smallest drained area that has its own lowest slope, in square
/// kilometers. The steep heads of the valleys keep the ridges sharp.
const HEAD_KM2: f32 = 2.0;

/// The fine pass gives back all the height to ground that drains less than the
/// first area, and none to a valley that drains more than the second one, in
/// square kilometers.
const GIVEN_KM2: (f32, f32) = (3.0, 100.0);

/// The deviation of the bell that gives the steepness of the valleys around a
/// cell, in kilometers.
const AROUND_KM: f32 = 12.0;

/// The largest part of the slope to a neighbor that a small valley ignores.
const UNEVEN: f32 = 0.7;

/// The least cost of one cell of flat water in the flood, in meters.
const FLAT_COST: f64 = 1e-4;

/// The number of cells that a particle looks ahead on standing water.
const AHEAD: usize = 4;

/// The surface of a cell where the water ends, for the particles. All other
/// surfaces are at sea level or above it.
const SINK_FILL: f32 = -1.0;

/// The cells of a receiver that is outside of the grid.
pub(crate) const EDGE: u32 = u32::MAX;

/// The fixed point of the sums. The sums of whole numbers do not follow the
/// order of the threads.
const WATER_SCALE: f32 = 65536.0;

/// What a move of a particle reads at a cell. The values are equal for all
/// the particles of a run.
#[derive(Clone, Copy, Debug, Default)]
#[repr(align(32))]
struct Place {
    /// The gradient of the steering surface at the middle of the cell, in
    /// meters for each cell.
    slope: [f32; 2],
    /// The level of the ground and the surface of the water.
    level: f32,
    fill: f32,
    /// The drained area and the direction of the water.
    area: f32,
    along: [f32; 2],
    /// The part of its direction that a particle with the rain of one block
    /// keeps, before the walls of the valley hold it.
    keep: f32,
}

/// The sums of a run at a cell: the water, its direction to the east and to
/// the south, and the rain on the paths of the particles.
#[derive(Default)]
#[repr(align(32))]
struct Sums([AtomicI64; 4]);

/// How the water cuts a cell in one step.
#[derive(Clone, Copy, Default)]
struct Bed {
    cell: u32,
    /// The next cell, or `EDGE` for a cell that the water does not cut.
    to: u32,
    /// The part of the way to the goal, before the division by `1 + part`.
    part: f32,
    /// The least height above the next cell.
    rest: f32,
    /// The surface of the next cell.
    floor: f32,
}

/// What a cell does with the sediment that comes in.
#[derive(Clone, Copy, Default)]
struct Way {
    cell: u32,
    to: u32,
    /// The number of the lake, or 0.
    lake: u32,
    /// The levels before and after the cut.
    before: f32,
    level: f32,
    weight: f32,
    /// The sediment that the water can carry.
    can: f32,
}

/// A piece of a stream that is known before the first run.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Stream {
    /// The place, in cells from the corner of cell 0.
    pub at: [f32; 2],
    /// The way of the water through this piece, in cells.
    pub way: [f32; 2],
    /// The drained area, in square kilometers.
    pub area: f32,
}

/// The maps of the water after a run.
pub struct WaterMaps {
    area: Vec<f32>,
    along: [Vec<f32>; 2],
    id: u64,
}

#[cfg(feature = "gpu")]
impl WaterMaps {
    pub(crate) fn new(area: Vec<f32>, along: [Vec<f32>; 2]) -> WaterMaps {
        use std::sync::atomic::AtomicU64;
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Relaxed);
        WaterMaps { area, along, id }
    }

    /// The number of this result. No two results have one number.
    pub(crate) fn id(&self) -> u64 {
        self.id
    }
}

/// A device that runs the water in place of the CPU. Its maps have the same
/// bits as those of the CPU.
pub trait RunWater: Send + Sync {
    /// The maps after one run for each blend, or `None` if the CPU must do
    /// the runs.
    fn run(&self, water: &Particles, blends: &[f32]) -> Option<WaterMaps>;

    /// Frees the memory of the runs.
    fn release(&self);
}

/// A square of ground with its rivers.
pub struct Particles {
    side: usize,
    cell_km: f32,
    /// The levels of the ground, in meters above the sea.
    level: Vec<f32>,
    /// The part of the effect on each cell, from 0 to 1.
    weight: Vec<f32>,
    /// The water that comes in at a cell, in square kilometers.
    inflow: Vec<(u32, f32)>,
    /// Levels that only turn the water, in meters. Empty: none.
    noise: Vec<f32>,
    /// How fast the rock of each cell erodes. 1 is plain rock. Empty: all the
    /// rock is plain.
    rock: Vec<f32>,
    /// The cells where the water ends. Empty: it ends at the sea and at the
    /// border.
    sinks: Vec<bool>,
    settings: ParticleSettings,
    seed: u32,
    steps: usize,
    /// The surface of the lakes and the sea, or the ground.
    fill: Vec<f32>,
    /// The next cell on the way out of the grid.
    to: Vec<u32>,
    /// The drained area and the direction of the water at each cell.
    area: Vec<f32>,
    along: [Vec<f32>; 2],
    /// The steepness of the valleys around each cell before the first step:
    /// the slope of a valley of `GRADED_KM2`, in meters for each kilometer.
    /// `NAN`: not known yet.
    around: Vec<f32>,
    /// The least steepness of the valleys around each cell, from the rise of
    /// the land. Empty: the land does not rise.
    risen: Vec<f32>,
    /// The cells in the order of the flood, from the outlets.
    order: Vec<u32>,
    /// The place of each cell in `order`.
    rank: Vec<u32>,
    sums: Vec<Sums>,
    device: Option<Arc<dyn RunWater>>,
    /// The number of the result of the device that the maps have.
    maps_id: Option<u64>,
}

/// The weights of a bell of the standard deviation `sigma`, in cells.
pub(crate) fn bell(sigma: f32) -> Vec<f32> {
    let square = sigma * sigma;
    let bell: Vec<f32> = if square < 0.5 {
        // The samples of a bell this narrow spread less than the bell. These
        // three have its deviation.
        vec![square / 2.0, 1.0 - square, square / 2.0]
    } else {
        let reach = (3.0 * sigma).ceil() as i64;
        (-reach..=reach)
            .map(|d| (-(d * d) as f32 / (2.0 * square)).exp())
            .collect()
    };
    let sum: f32 = bell.iter().sum();
    bell.iter().map(|b| b / sum).collect()
}

/// Adds a row for each weight of `bell` to `out`, in the order of the weights.
fn add_rows<'a>(out: &mut [f32], bell: &[f32], row: impl Fn(usize) -> &'a [f32]) {
    let count = out.len();
    let (fours, rest) = bell.as_chunks::<4>();
    let mut k = 0;
    for part in fours {
        let [a, b, c, d]: [&[f32]; 4] = std::array::from_fn(|j| &row(k + j)[..count]);
        for x in 0..count {
            out[x] = out[x] + a[x] * part[0] + b[x] * part[1] + c[x] * part[2] + d[x] * part[3];
        }
        k += 4;
    }
    for weight in rest {
        for (out, v) in out.iter_mut().zip(row(k)) {
            *out += v * weight;
        }
        k += 1;
    }
}

/// Blurs `data` with a bell of the standard deviation `sigma`, in cells.
pub(crate) fn blur(data: &[f32], side: usize, sigma: f32) -> Vec<f32> {
    if sigma <= 0.0 {
        return data.to_vec();
    }
    let bell = bell(sigma);
    let reach = bell.len() as i64 / 2;
    let last = side as i64 - 1;
    let r = reach as usize;
    let mut across = vec![0.0; data.len()];
    par::rows(&mut across, side, |y, out| {
        // The row with the cells of its ends repeated.
        let row = &data[y * side..(y + 1) * side];
        let mut wide = vec![row[0]; side + 2 * r];
        wide[r..r + side].copy_from_slice(row);
        wide[r + side..].fill(row[side - 1]);
        add_rows(out, &bell, |k| &wide[k..k + side]);
    });
    let mut out = vec![0.0; data.len()];
    par::rows(&mut out, side, |y, out| {
        add_rows(out, &bell, |k| {
            let from = (y as i64 + k as i64 - reach).clamp(0, last) as usize;
            &across[from * side..(from + 1) * side]
        });
        out.iter_mut().for_each(|out| *out = flush(*out));
    });
    out
}

/// A random number from 0 to 1.
fn draw(key: &mut u32) -> f32 {
    *key = mix(key.wrapping_add(0x9e37_79b9));
    (*key >> 8) as f32 / 16_777_216.0
}

fn unit(v: [f32; 2]) -> Option<[f32; 2]> {
    let length = (v[0] * v[0] + v[1] * v[1]).sqrt();
    if length <= 1e-9 {
        return None;
    }
    let scale = 1.0 / length;
    Some([flush(v[0] * scale), flush(v[1] * scale)])
}

impl Particles {
    /// Ground with the levels `level`, in meters above the sea, on `side`
    /// cells along each side.
    pub fn new(level: Vec<f32>, side: usize, cell_km: f32, seed: u32) -> Particles {
        let count = side * side;
        assert_eq!(level.len(), count, "the number of cells");
        Particles {
            side,
            cell_km,
            weight: vec![1.0; count],
            inflow: Vec::new(),
            noise: Vec::new(),
            rock: Vec::new(),
            sinks: Vec::new(),
            settings: ParticleSettings::default(),
            seed,
            steps: 0,
            fill: Vec::new(),
            to: Vec::new(),
            area: vec![0.0; count],
            along: [vec![0.0; count], vec![0.0; count]],
            around: vec![f32::NAN; count],
            risen: Vec::new(),
            order: Vec::new(),
            rank: Vec::new(),
            sums: std::iter::repeat_with(Sums::default).take(count).collect(),
            device: None,
            maps_id: None,
            level,
        }
    }

    /// The same rivers on `side` cells of other ground. Cell 0 of the new
    /// cells is the cell `from` of the old ones. The new ground has no levels
    /// yet.
    pub(crate) fn moved(&self, side: usize, from: [i64; 2]) -> Particles {
        let mut new = Particles::new(vec![0.0; side * side], side, self.cell_km, self.seed);
        let old = self.side as i64;
        let map = |data: &[f32], or: f32| {
            par::cells(side * side, |i| {
                let (x, y) = ((i % side) as i64 + from[0], (i / side) as i64 + from[1]);
                if x < 0 || y < 0 || x >= old || y >= old {
                    return or;
                }
                data[(y * old + x) as usize]
            })
        };
        new.area = map(&self.area, 0.0);
        new.around = map(&self.around, f32::NAN);
        new.along = [map(&self.along[0], 0.0), map(&self.along[1], 0.0)];
        new.settings = self.settings;
        new.steps = self.steps;
        new.device = self.device.clone();
        new
    }

    /// Whether the maps have the water of a run.
    pub(crate) fn has_water(&self) -> bool {
        self.steps > 0
    }

    /// Sets the levels of the ground, in meters above the sea.
    pub fn set_level(&mut self, level: Vec<f32>) {
        assert_eq!(level.len(), self.level.len(), "the number of cells");
        self.level = level;
    }

    pub fn set_settings(&mut self, settings: ParticleSettings) {
        self.settings = settings;
    }

    /// Sets the part of the effect on each cell, from 0 to 1.
    pub fn set_weight(&mut self, weight: Vec<f32>) {
        assert_eq!(weight.len(), self.level.len(), "the number of cells");
        self.weight = weight;
    }

    /// Sets the water that comes in from outside: a cell and a drained area
    /// in square kilometers.
    pub fn set_inflow(&mut self, inflow: Vec<(u32, f32)>) {
        self.inflow = inflow;
    }

    /// Sets levels that turn the water and do not change the ground, in meters.
    pub fn set_noise(&mut self, noise: Vec<f32>) {
        self.noise = noise;
        self.maps_id = None;
    }

    /// Sets how fast the rock of each cell erodes. 1 is plain rock, and an
    /// empty `rock` is plain rock everywhere.
    pub(crate) fn set_rock(&mut self, rock: Vec<f32>) {
        self.rock = rock;
    }

    /// Sets how far the stroke raised each cell, in meters. The valleys of
    /// land that rises are steeper, so its peaks stay high.
    pub(crate) fn set_risen(&mut self, risen: &[f32]) {
        self.risen = if risen.is_empty() {
            Vec::new()
        } else {
            blur(risen, self.side, AROUND_KM / self.cell_km)
        };
    }

    /// Sets the cells where the water ends, besides the sea and the border. The
    /// ground of these cells must have a weight of 0.
    pub(crate) fn set_sinks(&mut self, sinks: Vec<bool>) {
        assert_eq!(sinks.len(), self.level.len(), "the number of cells");
        self.sinks = sinks;
    }

    fn is_sink(&self, i: usize) -> bool {
        self.sinks.get(i).is_some_and(|&sink| sink)
    }

    /// The surface of a cell for the particles: `SINK_FILL` where the water
    /// ends.
    pub(crate) fn walked(&self, i: usize) -> f32 {
        if self.is_sink(i) {
            SINK_FILL
        } else {
            self.fill[i]
        }
    }

    /// Sets the device that runs the water. `None`: the CPU.
    pub fn set_device(&mut self, device: Option<Arc<dyn RunWater>>) {
        self.device = device;
    }

    /// The levels of the ground, in meters above the sea.
    pub fn level(&self) -> &[f32] {
        &self.level
    }

    /// The drained area at each cell, in square kilometers.
    pub fn area(&self) -> &[f32] {
        &self.area
    }

    /// The surface of the lakes and the sea, or the ground.
    pub fn surface(&self) -> &[f32] {
        &self.fill
    }

    /// The deviation of the bell for a river of this width, in cells. The
    /// bell has the height of a box with the width of the river.
    fn sigma(&self, width_km: f32) -> f32 {
        width_km / (2.0 * std::f32::consts::PI).sqrt() / self.cell_km
    }

    /// The smallest width of a river, in kilometers.
    pub(crate) fn least_km(&self) -> f32 {
        LEAST_CELLS * self.cell_km
    }

    /// The width of the bed of a river that drains `area` square kilometers,
    /// in kilometers.
    fn width(&self, area: f32) -> f32 {
        let width = self.settings.width_km * (area.max(0.0) / REFERENCE_KM2).sqrt();
        width.max(self.least_km())
    }

    /// The deviation of the bell that smooths the ground under the water, in
    /// cells.
    pub(crate) fn smooth(&self) -> f32 {
        self.sigma(self.settings.width_km.max(self.least_km()))
    }

    /// The width of the river at each cell, from the flow across a length of
    /// the front.
    ///
    /// The flow times the width of a river is the discharge of the river. A
    /// narrow bell sees only a part of a wide river, so the width of a cell is
    /// the one that agrees with the discharge that its bell sees. That width
    /// is the only one, because the discharge of a bell grows at most as fast
    /// as its width, and the width of a river grows only with the square root
    /// of the discharge.
    fn widths(&self, flow: &[f32]) -> Vec<f32> {
        let count = flow.len();
        let mut width = self.least_km();
        let mut flow = blur(flow, self.side, self.flow_sigma(0));
        // How much wider the river of each cell is than the bell.
        let more = |flow: &[f32], width: f32| {
            par::cells(count, |i| self.width(flow[i] * self.across(width)) - width)
        };
        let mut old = more(&flow, width);
        let mut out = vec![width; count];
        for k in 1..=WIDTHS {
            if !old.iter().any(|&old| old > 0.0) {
                break;
            }
            let wider = width * WIDER;
            flow = blur(&flow, self.side, self.flow_sigma(k));
            let mut now = more(&flow, wider);
            for i in 0..count {
                if old[i] <= 0.0 {
                    // The width of this cell is known.
                    now[i] = 0.0;
                } else if now[i] > 0.0 {
                    out[i] = wider;
                } else {
                    out[i] = width + (wider - width) * old[i] / (old[i] - now[i]);
                }
            }
            (old, width) = (now, wider);
        }
        out
    }

    /// The deviation of the blur `k` of the flow. Two bells in turn are one
    /// wider bell.
    pub(crate) fn flow_sigma(&self, k: usize) -> f32 {
        let sigma = |k: usize| self.sigma(self.least_km() * WIDER.powi(k as i32));
        if k == 0 {
            return sigma(0);
        }
        let (old, next) = (sigma(k - 1), sigma(k));
        (next * next - old * old).sqrt()
    }

    /// The cells across a river, as a width in kilometers. The water of a
    /// narrow river is still in one whole cell.
    fn across(&self, width: f32) -> f32 {
        width.max(self.cell_km)
    }

    /// The deviation of the blur `k` of `lay`. The blurs from the widest one
    /// down to 0 add up to the bells of the widths.
    pub(crate) fn lay_sigma(&self, k: usize) -> f32 {
        let least = self.least_km();
        let square = |k: usize| self.sigma(least * WIDER.powi(k as i32)).powi(2);
        let below = if k > 0 { square(k - 1) } else { 0.0 };
        (square(k) - below).sqrt()
    }

    /// Spreads what each cell has over the width of its river. The sum stays.
    fn lay(&self, data: &[f32], widths: &[f32]) -> Vec<f32> {
        let n = self.side;
        let least = self.least_km();
        // Each cell shares what it has between the two nearest bells.
        let place = par::cells(n * n, |i| log2(widths[i] / least));
        let last = place.iter().fold(0.0f32, |a, &b| a.max(b)).ceil() as usize;
        let mut out = vec![0.0f32; n * n];
        for k in (0..=last).rev() {
            let all = par::cells(n * n, |i| {
                out[i] + data[i] * (1.0 - (place[i] - k as f32).abs()).max(0.0)
            });
            out = blur(&all, n, self.lay_sigma(k));
        }
        out
    }

    /// The discharge at each cell, and the direction of the water times the
    /// discharge, from the sums of a step.
    fn spread(&self, sums: [Vec<f32>; 3]) -> [Vec<f32>; 3] {
        let widths = self.widths(&sums[0]);
        sums.map(|sum| {
            let sum = par::cells(sum.len(), |i| sum[i] * self.across(widths[i]));
            self.lay(&sum, &widths)
        })
    }

    /// Fills the pits and finds the way out of each cell. `surface` then
    /// belongs to the ground after the last step.
    #[tracing::instrument(name = "particles.flood", skip_all, fields(side = self.side))]
    pub fn flood(&mut self) {
        let n = self.side;
        let (level, count) = (&self.level, self.level.len());
        let mut fill = vec![f32::NAN; count];
        let mut to = vec![EDGE; count];
        let mut rank = vec![u32::MAX; count];
        let mut order: Vec<u32> = Vec::with_capacity(count);
        let top = level.iter().fold(0.0f32, |a, &b| a.max(b));
        let mut queue = BandQueue::new(count, f64::from(top));
        for i in 0..count {
            let (x, y) = (i % n, i / n);
            let border = x == 0 || y == 0 || x == n - 1 || y == n - 1;
            if level[i] <= 0.0 || border || self.is_sink(i) {
                fill[i] = level[i].max(0.0);
                queue.push(f64::from(fill[i]), i as u32);
            }
        }
        // On flat water, a small random cost of each cell gives the way out
        // bends. Without it, the way follows the 8 directions of the cells.
        let cost = |i: usize| FLAT_COST * f64::from(1 + (mix(i as u32 ^ self.seed) & 7));
        // 1 for each cell that the flood did not reach, with a border of 0.
        let wide = n + 2;
        let mut dry = vec![0u8; wide * wide + 1];
        for y in 0..n {
            let row = &mut dry[(y + 1) * wide + 1..][..n];
            for (dry, fill) in row.iter_mut().zip(&fill[y * n..]) {
                *dry = u8::from(fill.is_nan());
            }
        }
        while let Some((at, i)) = queue.pop() {
            let i = i as usize;
            rank[i] = order.len() as u32;
            order.push(i as u32);
            // The dry cells around the cell, one bit for each. Most cells have
            // none, and a branch for each neighbor takes longer.
            let corner = i / n * wide + i % n;
            let bits = |row: usize| {
                let at = corner + row * wide;
                let cells: [u8; 4] = std::array::from_fn(|k| dry[at..at + 4][k]);
                let cells = u32::from_le_bytes(cells);
                (cells | cells >> 7 | cells >> 14) & 7
            };
            let mut around = bits(0) | bits(1) << 3 | bits(2) << 6;
            while around != 0 {
                let k = around.trailing_zeros() as usize;
                around &= around - 1;
                dry[corner + k / 3 * wide + k % 3] = 0;
                let next = i + k / 3 * n + k % 3 - n - 1;
                fill[next] = level[next].max(fill[i]);
                to[next] = i as u32;
                let far = if k.is_multiple_of(2) { 1.414 } else { 1.0 };
                let at = at + cost(next) * far;
                queue.push(at.max(f64::from(level[next])), next as u32);
            }
        }
        // Outside of the pits, the water goes to the lowest neighbor.
        let uneven = self.settings.tree_km2 > 0.0;
        let to = par::cells(count, |i| {
            if to[i] == EDGE || fill[i] > level[i] {
                return to[i];
            }
            let (x, y) = (i % n, i / n);
            let mut best = (0.0, to[i]);
            for b in y - 1..=y + 1 {
                for a in x - 1..=x + 1 {
                    let next = b * n + a;
                    let far = if a != x && b != y { 1.414 } else { 1.0 };
                    let mut drop = (fill[i] - fill[next]) / far;
                    if uneven {
                        // Without this, the small valleys of an even slope
                        // are straight and parallel.
                        let mut key = mix(i as u32 ^ self.seed) ^ next as u32;
                        drop *= 1.0 - UNEVEN * draw(&mut key);
                    }
                    if rank[next] < rank[i] && drop > best.0 {
                        best = (drop, next as u32);
                    }
                }
            }
            best.1
        });
        (self.fill, self.to, self.order, self.rank) = (fill, to, order, rank);
    }

    /// Runs the water with no change of the ground, so that the first step
    /// has the rivers.
    pub fn settle(&mut self, steps: usize) {
        let known = self.has_water();
        self.flood();
        // Without a run before, the maps are the mean of these runs.
        let blend = |k: usize| if known { 0.5 } else { 1.0 / (k + 1) as f32 };
        self.run(&(0..steps).map(blend).collect::<Vec<_>>());
    }

    /// Puts the water of known streams into the maps, as after a run that
    /// follows these streams. It takes the place of `settle`. The sediment
    /// must follow `Water::River`.
    pub(crate) fn start_on(&mut self, streams: &[Stream]) {
        let n = self.side as f32;
        for stream in streams {
            let [x, y] = stream.at;
            if x < 0.0 || y < 0.0 || x >= n || y >= n {
                continue;
            }
            let [east, south] = stream.way;
            let water = stream.area / self.cell_km;
            let sums = &self.sums[y as usize * self.side + x as usize].0;
            let parts = [(east * east + south * south).sqrt(), east, south];
            for (sum, part) in sums.iter().zip(parts) {
                sum.fetch_add((water * part * WATER_SCALE) as i64, Relaxed);
            }
        }
        self.maps_id = None;
        self.finish(1.0);
        self.steps += 1;
    }

    /// One step of the erosion.
    pub fn step(&mut self) {
        self.flood();
        self.run(&[BLEND]);
        self.erode();
    }

    /// Raises the ground between the valleys by the heights `given`, in
    /// meters. A valley gets less where more land drains through it. The rivers
    /// of the last run stay in their valleys.
    pub(crate) fn give_back(&mut self, given: &[f32]) {
        self.flood();
        let tree = self.tree();
        let most = (GIVEN_KM2.1 / GIVEN_KM2.0).ln();
        for ((level, given), tree) in self.level.iter_mut().zip(given).zip(tree) {
            let down = (tree / GIVEN_KM2.0).max(1.0).ln() / most;
            *level += given * (1.0 - down).max(0.0);
        }
    }

    /// One step of the erosion with the water of the last run.
    pub(crate) fn step_still(&mut self) {
        self.flood();
        self.erode();
    }

    /// How much steeper a valley of `GRADED_KM2` is than a valley of the
    /// drained area `area`, for equal steepness.
    fn steeper(area: f32) -> f32 {
        (area.max(HEAD_KM2) / GRADED_KM2).sqrt()
    }

    /// The length of the way from a cell to its neighbor, in kilometers.
    fn far(&self, i: usize, to: usize) -> f32 {
        let n = self.side;
        if i % n != to % n && i / n != to / n {
            self.cell_km * std::f32::consts::SQRT_2
        } else {
            self.cell_km
        }
    }

    /// Finds the steepness of the valleys around each cell that has none yet.
    /// `flow` is the drained area that cuts each cell.
    ///
    /// Valleys that a stroke cut to their lowest slope have that same
    /// steepness, so one more stroke does not make them flatter.
    fn find_steepness(&mut self, flow: &[f32]) {
        if !self.around.iter().any(|steep| steep.is_nan()) {
            return;
        }
        let n = self.side;
        let steep = par::cells(n * n, |i| {
            let (level, to) = (self.level[i], self.to[i]);
            // The sea and the lakes have no valleys.
            if level <= 0.0 || to == EDGE || self.fill[i] > level + 0.01 {
                return 0.0;
            }
            let to = to as usize;
            let fall = (level - self.fill[to]).max(0.0);
            fall / self.far(i, to) * Self::steeper(flow[i])
        });
        let sigma = AROUND_KM / self.cell_km;
        // The steepness is its own weight in the mean. Without this, the flat
        // beds of the rivers make the land flatter with each stroke.
        let square: Vec<f32> = steep.iter().map(|s| s * s).collect();
        let (sum, weight) = (blur(&square, n, sigma), blur(&steep, n, sigma));
        let known = &self.around;
        self.around = par::cells(n * n, |i| {
            if known[i].is_nan() {
                sum[i] / weight[i].max(1e-6)
            } else {
                known[i]
            }
        });
    }

    /// The rain on the block of one particle, in square kilometers.
    pub(crate) fn rain(&self) -> f32 {
        (BLOCK * BLOCK) as f32 * self.cell_km * self.cell_km
    }

    /// The logarithm of the kept part of a direction, times the distance in
    /// which the water turns.
    pub(crate) fn keep_scale(&self) -> f32 {
        -STRIDE * self.cell_km * std::f32::consts::LOG2_E
    }

    /// The part of its direction that a particle keeps in one move, in a
    /// river that drains `river` square kilometers.
    fn keep(&self, river: f32) -> f32 {
        if self.settings.momentum == Momentum::None {
            return 0.0;
        }
        let turn = self.settings.turn_km * exp2(0.4 * log2(river / REFERENCE_KM2));
        exp2(self.keep_scale() / turn.max(1e-3))
    }

    /// What the particles read at each cell. `steer` is the surface that
    /// steers the water.
    fn places(&self, steer: &[f32]) -> Vec<Place> {
        let (n, rain) = (self.side, self.rain());
        par::cells(n * n, |i| {
            let (x, y) = (i % n, i / n);
            let z = |x: usize, y: usize| steer[y * n + x];
            let (x0, x1) = (x.saturating_sub(1), (x + 1).min(n - 1));
            let (y0, y1) = (y.saturating_sub(1), (y + 1).min(n - 1));
            Place {
                slope: [
                    (z(x1, y) - z(x0, y)) / (x1 - x0) as f32,
                    (z(x, y1) - z(x, y0)) / (y1 - y0) as f32,
                ],
                level: self.level[i],
                fill: self.walked(i),
                area: self.area[i],
                along: [self.along[0][i], self.along[1][i]],
                keep: self.keep(self.area[i].max(rain)),
            }
        })
    }

    /// The place of each particle of a later run at its start, in cells, and
    /// the area that its water drains, in square kilometers.
    /// `after` is the number of runs before that run.
    pub(crate) fn starts(&self, after: usize) -> Vec<[f32; 3]> {
        let n = self.side;
        let blocks = n.div_ceil(BLOCK);
        let key = mix(self.seed ^ mix((self.steps + after) as u32));
        let rain = self.rain();
        let mut starts = par::cells(blocks * blocks, |k| {
            let mut key = mix(key ^ k as u32);
            let (x, y) = (draw(&mut key), draw(&mut key));
            let block = BLOCK as f32;
            let x = ((k % blocks) as f32 + x) * block;
            let y = ((k / blocks) as f32 + y) * block;
            [x, y, rain]
        });
        // A river that comes in has one particle for each block that it
        // drains, up to a limit.
        for &(cell, area) in &self.inflow {
            // The water of the sea floor is no river.
            if self.level[cell as usize] <= 0.0 {
                continue;
            }
            let count = (area / rain).ceil().clamp(1.0, 64.0);
            let (x, y) = (cell as usize % n, cell as usize / n);
            starts.extend((0..count as u32).map(|part| {
                let mut key = mix(key ^ mix(cell) ^ part.wrapping_mul(0x85eb_ca6b));
                let (a, b) = (draw(&mut key), draw(&mut key));
                [x as f32 + a, y as f32 + b, area / count]
            }));
        }
        starts
    }

    /// Runs the water after a flood of the ground, one time for each blend.
    fn run(&mut self, blends: &[f32]) {
        if blends.is_empty() {
            return;
        }
        let span = tracing::info_span!(
            "particles.water",
            side = self.side,
            runs = blends.len(),
            gpu = tracing::field::Empty,
        );
        let _span = span.enter();
        let device = self.device.clone();
        if let Some(maps) = device.and_then(|device| device.run(self, blends)) {
            (self.area, self.along) = (maps.area, maps.along);
            self.maps_id = Some(maps.id);
            self.steps += blends.len();
            span.record("gpu", true);
            return;
        }
        span.record("gpu", false);
        for &blend in blends {
            self.run_on_cpu(blend);
        }
    }

    fn run_on_cpu(&mut self, blend: f32) {
        self.maps_id = None;
        let (level, fill) = (&self.level, &self.fill);
        let surface = par::cells(level.len(), |i| {
            level[i].max(fill[i]) + self.noise.get(i).copied().unwrap_or(0.0)
        });
        let places = self.places(&blur(&surface, self.side, self.smooth()));

        let starts = self.starts(0);
        const TASK: usize = 1024;
        let this = &*self;
        par::tasks(starts.len().div_ceil(TASK), |task| {
            for &[x, y, area] in starts.iter().skip(task * TASK).take(TASK) {
                this.trace(&places, [x, y], area);
            }
        });
        self.finish(blend);
        self.steps += 1;
    }

    /// The last place between two cells along one side, from the middle of
    /// the first cell.
    pub(crate) fn far_edge(&self) -> f32 {
        (self.side - 1) as f32 - 0.001
    }

    /// The way of a particle on the sea before it stops, in kilometers.
    pub(crate) fn sea_km(&self) -> f32 {
        8.0 * self.settings.width_km
    }

    /// The gradient of the steering surface at a place, in meters for each
    /// cell.
    fn gradient(&self, places: &[Place], x: f32, y: f32) -> [f32; 2] {
        let n = self.side;
        let (u, v) = (
            (x - 0.5).clamp(0.0, self.far_edge()),
            (y - 0.5).clamp(0.0, self.far_edge()),
        );
        let (a, b) = (u as usize, v as usize);
        let (fu, fv) = (u - a as f32, v - b as f32);
        let at = |x: usize, y: usize| places[y * n + x].slope;
        let (p, q, r, s) = (at(a, b), at(a + 1, b), at(a, b + 1), at(a + 1, b + 1));
        std::array::from_fn(|k| {
            (p[k] * (1.0 - fu) + q[k] * fu) * (1.0 - fv) + (r[k] * (1.0 - fu) + s[k] * fu) * fv
        })
    }

    /// The factor from a side slope, in meters for each cell, to the part of
    /// `confine`. 0: the slopes do not hold the river.
    pub(crate) fn confine_scale(&self) -> f32 {
        if self.settings.confine > 0.0 {
            1.0 / (self.cell_km * self.settings.confine)
        } else {
            0.0
        }
    }

    /// Follows one particle that carries the water of `area` square
    /// kilometers.
    fn trace(&self, places: &[Place], at: [f32; 2], area: f32) {
        let (n, set) = (self.side, &self.settings);
        let confine = self.confine_scale();
        let (rain, own_rain) = (self.rain(), area * STRIDE);
        let sums_own = set.water == Water::Own;
        let [mut x, mut y] = at;
        let mut d = [0.0f32; 2];
        let water = area / self.cell_km;
        let mut own = area;
        let (mut low, mut lost) = (f32::MAX, 0);
        let mut lead = false;
        // The cell nearest to the outlet on the way out, and the number of
        // moves since then.
        let (mut nearest, mut idle) = (u32::MAX, 0);
        let mut sea = 0.0f32;
        for _ in 0..16 * n {
            if x < 0.0 || y < 0.0 || x >= n as f32 || y >= n as f32 {
                return;
            }
            let i = y as usize * n + x as usize;
            let place = &places[i];
            let (ground, fill) = (place.level, place.fill);
            if fill == SINK_FILL {
                return;
            }
            let pool = fill > ground + 0.01;
            // A lake, a pit, or a dam that has grown after the flood.
            if ground.max(fill) < low - 1e-4 {
                low = ground.max(fill);
                lost = 0;
                lead = false;
                (nearest, idle) = (u32::MAX, 0);
            } else {
                lost += 1;
                lead |= lost > LOST;
            }
            let slope = self.gradient(places, x, y);
            let in_sea = ground <= 0.0;
            let mut step = STRIDE;
            if (pool || lead) && !in_sea {
                let to = self.to[i];
                if to == EDGE {
                    return;
                }
                if self.rank[i] < nearest {
                    (nearest, idle) = (self.rank[i], 0);
                } else {
                    idle += 1;
                }
                // The particle heads for a cell some way ahead. Where that
                // makes it circle, it goes from cell to cell.
                let circles = idle > AHEAD;
                let ahead = if circles { 1 } else { AHEAD };
                let mut goal = to;
                for _ in 1..ahead {
                    match self.to[goal as usize] {
                        EDGE => break,
                        next => goal = next,
                    }
                }
                let goal = [goal as usize % n, goal as usize / n].map(|c| c as f32 + 0.5);
                let way = [goal[0] - x, goal[1] - y];
                step = (way[0] * way[0] + way[1] * way[1]).sqrt();
                if !circles {
                    step = step.min(STRIDE);
                }
                d = unit(way).unwrap_or(d);
            } else {
                let down = unit([-slope[0], -slope[1]]);
                let Some(down) = down.or(unit(d)) else {
                    return;
                };
                // A particle that comes in from outside can have more or less
                // water than the rain of one block.
                let river = place.area.max(area);
                let keep = if river == place.area.max(rain) {
                    place.keep
                } else {
                    self.keep(river)
                };
                // The walls of a valley hold the river.
                let hold = if confine > 0.0 {
                    let side = (slope[0] * d[1] - slope[1] * d[0]).abs();
                    1.0 / (1.0 + side * confine)
                } else {
                    1.0
                };
                let keep = keep * hold;
                let mut goal = down;
                if set.momentum == Momentum::Shared {
                    let m = place.along;
                    let same = (m[0] * d[0] + m[1] * d[1]).max(0.0) * hold;
                    goal = [
                        goal[0] + set.push * same * m[0],
                        goal[1] + set.push * same * m[1],
                    ];
                }
                d = unit([
                    keep * d[0] + (1.0 - keep) * goal[0],
                    keep * d[1] + (1.0 - keep) * goal[1],
                ])
                .unwrap_or(down);
            }

            let way_km = step * self.cell_km;
            let sums = &self.sums[i].0;
            let add = |sum: usize, value: f32| {
                sums[sum].fetch_add((value * WATER_SCALE) as i64, Relaxed);
            };
            let water = water * step;
            add(0, water);
            add(1, water * d[0]);
            add(2, water * d[1]);
            if sums_own {
                own += own_rain;
                add(3, water * own / REFERENCE_KM2);
            }
            if in_sea {
                sea += way_km;
                if sea > self.sea_km() {
                    return;
                }
            }
            x += d[0] * step;
            y += d[1] * step;
        }
    }

    /// Puts the sums of a run into the maps.
    fn finish(&mut self, blend: f32) {
        let set = self.settings;
        let n = self.side;
        let map = |k: usize| {
            let sums = &self.sums;
            par::cells(n * n, |i| {
                sums[i].0[k].swap(0, Relaxed) as f32 / WATER_SCALE
            })
        };
        let [water, east, south] = std::array::from_fn(map);
        let raw = (set.water == Water::Own).then(|| (water.clone(), map(3)));
        let [mut now, east, south] = self.spread([water, east, south]);
        let water = now.clone();
        if let Some((raw, own)) = raw {
            let sigma = self.smooth();
            let (own, water) = (blur(&own, n, sigma), blur(&raw, n, sigma));
            now = par::cells(n * n, |i| own[i] / water[i].max(1e-6) * REFERENCE_KM2);
        }
        par::rows(&mut self.area, n, |y, row| {
            for (x, area) in row.iter_mut().enumerate() {
                *area = flush(*area + blend * (now[y * n + x] - *area));
            }
        });
        for (along, sum) in self.along.iter_mut().zip([&east, &south]) {
            par::rows(along, n, |y, row| {
                for (x, along) in row.iter_mut().enumerate() {
                    let i = y * n + x;
                    *along = flush(*along + blend * (sum[i] / water[i].max(1e-6) - *along));
                }
            });
        }
    }

    /// The drained area of each cell in the drainage tree of the ground, in
    /// square kilometers.
    fn tree(&self) -> Vec<f32> {
        let mut tree = vec![self.cell_km * self.cell_km; self.area.len()];
        for &(cell, area) in &self.inflow {
            tree[cell as usize] += area;
        }
        for &i in self.order.iter().rev() {
            let to = self.to[i as usize];
            if to != EDGE {
                tree[to as usize] += tree[i as usize];
            }
        }
        tree
    }

    /// The drained area that cuts each cell, in square kilometers. A valley
    /// of the drainage tree is one cell wide, and the particles place the
    /// rivers that are larger than `tree_km2`.
    fn discharge(&self) -> Vec<f32> {
        let most = self.settings.tree_km2;
        if most <= 0.0 {
            return self.area.clone();
        }
        let tree = self.tree();
        let n = self.side;
        let core = self.settings.core;
        par::cells(tree.len(), |i| {
            let mut river = self.area[i];
            if core > 0.0 && river > 0.5 * most {
                let (x, y) = (i % n, i / n);
                let reach = (1.5 * self.sigma(self.width(river))).ceil() as usize;
                let mut top = river;
                for b in y.saturating_sub(reach)..(y + reach + 1).min(n) {
                    for a in x.saturating_sub(reach)..(x + reach + 1).min(n) {
                        top = top.max(self.area[b * n + a]);
                    }
                }
                river *= (river / top).powf(core);
            }
            let part = (river / most - 0.5).clamp(0.0, 1.0);
            tree[i].min(most) * (1.0 - part) + river * part
        })
    }

    /// Cuts the beds with the stream power law, and then puts down the
    /// sediment that the water cannot carry.
    #[tracing::instrument(name = "particles.cut", skip_all, fields(side = self.side))]
    fn erode(&mut self) {
        let (n, set) = (self.side, self.settings);
        let cell = self.cell_km;
        let least = cell * cell;
        let flow = self.discharge();
        self.find_steepness(&flow);
        let root = |i: usize| (flow[i].max(least) / REFERENCE_KM2).sqrt();
        // The cells are in the order of the flood, so the loop reads the memory
        // from one end to the other.
        let beds = par::cells(self.order.len(), |k| {
            let i = self.order[k] as usize;
            let mut bed = Bed {
                cell: i as u32,
                to: self.to[i],
                ..Bed::default()
            };
            // The bed of a lake does not go down, and its outlet does.
            if bed.to == EDGE || self.weight[i] <= 0.0 || self.fill[i] > self.level[i] + 0.01 {
                bed.to = EDGE;
                return bed;
            }
            let to = bed.to as usize;
            bed.part = set.cut * set.time * root(i) * self.weight[i] / self.far(i, to);
            if let Some(rock) = self.rock.get(i) {
                bed.part *= rock;
            }
            let mut steepness = set.grade.min(set.ease * self.around[i]);
            if let Some(&risen) = self.risen.get(i) {
                let large = (flow[i] / GRADED_KM2).max(1.0);
                let deep = exp2(-set.deep * log2(large));
                steepness = steepness.max(risen / set.rise_km * deep);
            }
            let mut least_slope = steepness / Self::steeper(flow[i]);
            if let Some(&rock) = self.rock.get(i).filter(|_| set.hold > 0.0) {
                least_slope *= exp2(-set.hold * log2(rock));
            }
            bed.rest = least_slope * self.far(i, to);
            // Land that rises falls behind its rivers if a valley grows only one
            // cell in a step. Only standing water holds the bed there.
            let dry = self.fill[to] <= self.level[to] + 0.01;
            bed.floor = if dry && !self.risen.is_empty() {
                f32::MIN
            } else {
                self.fill[to]
            };
            bed
        });
        let before = self.level.clone();
        let mut level = std::mem::take(&mut self.level);
        for bed in &beds {
            if bed.to == EDGE {
                continue;
            }
            let z = level[bed.cell as usize];
            let goal = (level[bed.to as usize] + bed.rest).max(bed.floor.min(z));
            if goal < z {
                level[bed.cell as usize] = (z + bed.part * goal) / (1.0 + bed.part);
            }
        }

        // Each lake is one body: its sediment fills each place by the same part
        // of its depth.
        let standing = |i: usize| before[i] > 0.0 && self.fill[i] > before[i] + 0.01;
        let mut lake = vec![0u32; n * n];
        // The room and the filled part of each lake. Number 0 is no lake.
        let mut lakes = vec![(0.0f32, 0.0f32)];
        for &i in &self.order {
            let i = i as usize;
            if !standing(i) {
                continue;
            }
            let to = self.to[i] as usize;
            if self.to[i] == EDGE || lake[to] == 0 {
                lakes.push((0.0, 0.0));
                lake[i] = lakes.len() as u32 - 1;
            } else {
                lake[i] = lake[to];
            }
            lakes[lake[i] as usize].0 += (self.fill[i] - before[i]) * self.weight[i];
        }

        // The water of a step, as a height on one square kilometer: 1 m each
        // year.
        let water = set.time * 1e6 / (cell * cell);
        let settle = 1.0 - (-cell / set.settle_km).exp();
        let widths = par::cells(n * n, |i| self.width(self.area[i]));
        let ways = par::cells(self.order.len(), |k| {
            let i = self.order[self.order.len() - 1 - k] as usize;
            let to = self.to[i];
            let mut fall = 0.0;
            if to != EDGE {
                fall =
                    (level[i] - level[to as usize]).max(0.0) / (self.far(i, to as usize) * 1000.0);
            }
            let share = (cell / widths[i]).min(1.0);
            Way {
                cell: i as u32,
                to,
                lake: lake[i],
                before: before[i],
                level: level[i],
                weight: self.weight[i],
                can: set.capacity * root(i) * fall * flow[i].max(least) * water * share,
            }
        });
        // The load of a cell is a height of ground on one cell. With it is the
        // lowest cell that flows to the cell.
        let mut loads = vec![(0.0f32, f32::MAX); n * n];
        let mut rise = vec![0.0f32; n * n];
        for way in &ways {
            let (load, above) = loads[way.cell as usize];
            let (to, level) = (way.to, way.level);
            let mut have = load + way.before - level;
            if way.lake > 0 {
                if to == EDGE || lake[to as usize] != way.lake {
                    // All the water of the lake is here, at its outlet.
                    let (room, part) = &mut lakes[way.lake as usize];
                    let put = have.min(*room);
                    *part = put / room.max(1e-6);
                    have -= put;
                }
                if to != EDGE {
                    loads[to as usize].0 += have;
                }
                continue;
            }
            let excess = (have - way.can).max(0.0);
            let put = if level <= 0.0 {
                excess.min(-level)
            } else {
                let room = if above == f32::MAX {
                    0.0
                } else {
                    above - level
                };
                (excess * settle).min(MOST * room.max(0.0))
            };
            let put = put * way.weight;
            rise[way.cell as usize] = put;
            have -= put;
            if to != EDGE {
                let (load, above) = &mut loads[to as usize];
                *load += have;
                *above = above.min(level);
            }
        }
        let rise = self.lay(&rise, &widths);
        let creep = (set.creep * set.time / (cell * cell)).min(0.2);
        let weight = &self.weight;
        self.level = par::cells(n * n, |i| {
            let (x, y) = (i % n, i / n);
            let z = level[i];
            if weight[i] <= 0.0 {
                return z;
            }
            let near = [
                y * n + (x + 1).min(n - 1),
                y * n + x.saturating_sub(1),
                (y + 1).min(n - 1) * n + x,
                y.saturating_sub(1) * n + x,
            ];
            // The slopes of the land creep down to the sea and not to its floor.
            let least = if z > 0.0 { 0.0 } else { f32::MIN };
            let bend: f32 = near.iter().map(|&k| level[k].max(least) - z).sum();
            let filled = lakes[lake[i] as usize].1 * (self.fill[i] - z).max(0.0);
            z + rise[i] + weight[i] * filled + weight[i] * creep * bend
        });
    }
}

/// What a device needs of the water.
#[cfg(feature = "gpu")]
impl Particles {
    pub(crate) fn side(&self) -> usize {
        self.side
    }

    pub(crate) fn cell_km(&self) -> f32 {
        self.cell_km
    }

    pub(crate) fn settings(&self) -> &ParticleSettings {
        &self.settings
    }

    pub(crate) fn noise(&self) -> &[f32] {
        &self.noise
    }

    pub(crate) fn along(&self) -> &[Vec<f32>; 2] {
        &self.along
    }

    pub(crate) fn to(&self) -> &[u32] {
        &self.to
    }

    pub(crate) fn rank(&self) -> &[u32] {
        &self.rank
    }

    pub(crate) fn maps_id(&self) -> Option<u64> {
        self.maps_id
    }

    /// The width of the bell after one of the width `width`.
    pub(crate) fn wider(&self, width: f32) -> f32 {
        width * WIDER
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Many steps on even land that goes down to the right. The result is the
    /// highest level.
    #[test]
    fn many_steps_leave_higher_land_where_the_stroke_raised_it_more() {
        const SIDE: usize = 96;
        let run = |rise: f32| {
            let level = (0..SIDE * SIDE).map(|i| 1000.0 - 10.0 * (i % SIDE) as f32);
            let mut water = Particles::new(level.collect(), SIDE, 1.2, 1);
            // The land was flat before the stroke.
            water.around = vec![0.0; SIDE * SIDE];
            water.set_risen(&vec![rise; SIDE * SIDE]);
            water.settle(3);
            (0..60).for_each(|_| water.step());
            let middle = |i: &usize| (20..SIDE - 20).contains(&(i / SIDE)) && i % SIDE > 8;
            let cells = (0..SIDE * SIDE).filter(middle);
            cells.map(|i| water.level()[i]).fold(0.0, f32::max)
        };
        let (low, high) = (run(400.0), run(4000.0));
        assert!(low < high, "{low} {high}");
    }

    #[test]
    fn the_water_starts_on_the_known_streams() {
        const SIDE: usize = 64;
        let mut water = Particles::new(vec![100.0; SIDE * SIDE], SIDE, 1.2, 1);
        let streams: Vec<Stream> = (0..SIDE)
            .map(|x| Stream {
                at: [x as f32 + 0.5, 32.5],
                way: [1.0, 0.0],
                area: 50_000.0,
            })
            .collect();
        water.start_on(&streams);
        let on = 32 * SIDE + 32;
        let area = water.area()[on];
        assert!((area / 50_000.0 - 1.0).abs() < 0.2, "{area}");
        assert!(water.along[0][on] > 0.9, "{}", water.along[0][on]);
        assert!(water.along[1][on].abs() < 0.01);
        assert!(water.area()[10 * SIDE + 32] < 1.0);
    }

    /// A slope down to the right with a round pit in the middle.
    #[test]
    fn a_river_leaves_its_sediment_in_a_pit_and_goes_on_at_the_outlet() {
        const SIDE: usize = 96;
        let level: Vec<f32> = (0..SIDE * SIDE)
            .map(|i| {
                let (x, y) = ((i % SIDE) as f32, (i / SIDE) as f32);
                let valley = 4.0 * (y - 48.0).abs();
                let pit = (15.0 - (x - 60.0).hypot(y - 48.0)).max(0.0);
                2000.0 - 10.0 * x + valley - 40.0 * pit
            })
            .collect();
        let pit = 48 * SIDE + 60;
        let mut sim = Particles::new(level.clone(), SIDE, 1.2, 5);
        sim.settle(10);
        // The water of the river leaves the pit at its outlet.
        let area = |x: usize| {
            let across = (44..=52).map(|y| sim.area()[y * SIDE + x]);
            across.fold(0.0, f32::max)
        };
        assert!(area(84) > area(40), "{} {}", area(84), area(40));
        for _ in 0..5 {
            sim.step();
        }
        assert!(sim.level()[pit] > level[pit] + 1.0);
        sim.flood();
        assert!(sim.level()[pit] <= sim.surface()[pit] + 1.0);
    }

    /// A slope of 4 m for each kilometer, with a flat side.
    #[test]
    fn flat_ground_does_not_lower_the_steepness_of_the_valleys_beside_it() {
        const SIDE: usize = 96;
        let steepness = |flat: usize| {
            let level = (0..SIDE * SIDE)
                .map(|i| 1000.0 - 4.0 * (i % SIDE).max(flat) as f32)
                .collect();
            let mut sim = Particles::new(level, SIDE, 1.0, 5);
            sim.flood();
            sim.find_steepness(&vec![4.0 * GRADED_KM2; SIDE * SIDE]);
            sim.around[48 * SIDE + 48]
        };
        assert!((steepness(0) - 8.0).abs() < 1.0, "{}", steepness(0));
        assert!((steepness(44) - steepness(0)).abs() < 0.5);
    }

    /// Rough ground that goes down to the right.
    fn rough(side: usize) -> Particles {
        let level = (0..side * side)
            .map(|i| 500.0 - 3.0 * (i % side) as f32 + (mix(i as u32) % 100) as f32)
            .collect();
        Particles::new(level, side, 1.2, 5)
    }

    #[test]
    fn each_cell_has_the_slope_and_the_kept_part_of_its_particles() {
        const SIDE: usize = 48;
        for momentum in [Momentum::None, Momentum::Local, Momentum::Shared] {
            let mut sim = rough(SIDE);
            sim.settings.momentum = momentum;
            sim.settle(3);
            let steer = sim.level.clone();
            let places = sim.places(&steer);
            for y in 1..SIDE - 1 {
                for x in 1..SIDE - 1 {
                    let i = y * SIDE + x;
                    let slope = [
                        (steer[i + 1] - steer[i - 1]) / 2.0,
                        (steer[i + SIDE] - steer[i - SIDE]) / 2.0,
                    ];
                    assert_eq!(places[i].slope, slope);
                    let middle = sim.gradient(&places, x as f32 + 0.5, y as f32 + 0.5);
                    assert_eq!(middle, slope);
                    assert_eq!(places[i].keep, sim.keep(sim.area[i].max(sim.rain())));
                }
            }
        }
    }

    #[test]
    fn only_the_water_of_the_paths_needs_the_sum_of_the_rain() {
        const SIDE: usize = 48;
        for water in [Water::River, Water::Own] {
            let mut sim = rough(SIDE);
            sim.settings.water = water;
            sim.flood();
            let places = sim.places(&sim.level);
            sim.trace(&places, [24.5, 24.5], sim.rain());
            let sum = |k: usize| -> i64 { sim.sums.iter().map(|s| s.0[k].load(Relaxed)).sum() };
            assert!(sum(0) > 0);
            assert_eq!(sum(3) > 0, water == Water::Own);
        }
    }

    /// A device that fails after its first call.
    #[test]
    fn the_cpu_runs_the_water_that_a_device_does_not_run() {
        use std::sync::atomic::AtomicU64;
        struct Failing(AtomicU64);
        impl RunWater for Failing {
            fn run(&self, _: &Particles, _: &[f32]) -> Option<WaterMaps> {
                self.0.fetch_add(1, Relaxed);
                None
            }
            fn release(&self) {}
        }
        let device = Arc::new(Failing(AtomicU64::new(0)));
        let run = |device: Option<Arc<dyn RunWater>>| {
            let mut sim = rough(48);
            sim.set_device(device);
            sim.settle(3);
            sim.step();
            (sim.level().to_vec(), sim.area().to_vec())
        };
        assert!(run(Some(device.clone())) == run(None));
        assert_eq!(device.0.load(Relaxed), 2);
    }

    #[test]
    fn a_river_with_four_times_the_water_is_two_times_wider() {
        let mut sim = Particles::new(vec![1.0; 64], 8, 1.0, 5);
        let near = |a: f32, b: f32| (a / b - 1.0).abs() < 1e-3;
        assert!(near(sim.width(REFERENCE_KM2), sim.settings.width_km));
        assert!(near(sim.width(4e5), 2.0 * sim.width(1e5)));
        // The size changes the width of all the rivers by one factor.
        let old = [sim.width(1e5), sim.width(4e5)];
        sim.settings.width_km *= 3.0;
        assert!(near(sim.width(1e5), 3.0 * old[0]));
        assert!(near(sim.width(4e5), 3.0 * old[1]));
        // The cells cannot show a narrower river.
        assert_eq!(sim.width(1.0), LEAST_CELLS);
    }

    /// Straight rivers of one cell, each with its own discharge.
    #[test]
    fn the_map_of_the_water_gives_the_discharge_of_a_narrow_and_a_wide_river() {
        const SIDE: usize = 192;
        let sim = Particles::new(vec![1.0; SIDE * SIDE], SIDE, 1.0, 5);
        for discharge in [2e3f32, 5e4, 1e6, 5e6] {
            let water = (0..SIDE * SIDE)
                .map(|i| if i % SIDE == 96 { discharge } else { 0.0 })
                .collect();
            let none = vec![0.0; SIDE * SIDE];
            let [area, ..] = sim.spread([water, none.clone(), none]);
            let row = &area[96 * SIDE..97 * SIDE];
            assert!((row[96] / discharge - 1.0).abs() < 0.15, "{}", row[96]);
            // The bed is the part with more than half of the discharge.
            let bed = row.iter().filter(|&&a| a > 0.5 * discharge).count() as f32;
            assert!(
                (bed - sim.width(discharge)).abs() < 0.2 * bed + 1.0,
                "{bed}"
            );
        }
    }

    #[test]
    fn water_that_comes_in_below_the_sea_makes_no_river() {
        const SIDE: usize = 64;
        let level = (0..SIDE * SIDE)
            .map(|i| 10.0 * (i / SIDE) as f32 - 100.0)
            .collect();
        let mut sim = Particles::new(level, SIDE, 1.2, 5);
        sim.settle(3);
        let area = sim.area().to_vec();
        let mut sim = Particles::new(sim.level().to_vec(), SIDE, 1.2, 5);
        sim.set_inflow(vec![(5 * SIDE as u32, 1e8)]);
        sim.settle(3);
        assert!(sim.area() == area);
    }

    /// A lake with a bent shore, which can turn the particles back.
    #[test]
    fn no_particle_circles_on_a_lake() {
        const SIDE: usize = 96;
        for seed in 0..20 {
            let level = (0..SIDE * SIDE)
                .map(|i| {
                    let (x, y) = ((i % SIDE) as f32, (i / SIDE) as f32);
                    let shore = if (x - 48.0).hypot(y - 48.0) < 30.0 {
                        -300.0
                    } else {
                        0.0
                    };
                    let hills = (mix(i as u32 ^ (seed << 16)) % 100) as f32;
                    1000.0 - 2.0 * x + shore + 4.0 * hills
                })
                .collect();
            let mut sim = Particles::new(level, SIDE, 1.2, seed);
            sim.settle(5);
            // A particle that circles adds its water to one place many times.
            let rain = (SIDE * SIDE) as f32 * 1.2 * 1.2;
            let most = sim.area().iter().copied().fold(0.0, f32::max);
            assert!(most < 3.0 * rain, "{seed}: {most} of {rain}");
        }
    }

    #[test]
    fn the_sediment_that_a_river_puts_down_keeps_its_sum() {
        const SIDE: usize = 128;
        let sim = Particles::new(vec![1.0; SIDE * SIDE], SIDE, 1.0, 5);
        let mut rise = vec![0.0; SIDE * SIDE];
        let mut widths = vec![sim.least_km(); SIDE * SIDE];
        for (y, width) in [(40, 1.0), (64, 3.5), (88, 11.0)] {
            widths[y * SIDE + 64] = width;
            rise[y * SIDE + 64] = 1.0;
        }
        let sum: f32 = sim.lay(&rise, &widths).iter().sum();
        assert!((sum - 3.0).abs() < 1e-3, "{sum}");
    }

    /// Low land beside a deep sea.
    #[test]
    fn land_beside_a_deep_sea_stays_above_the_sea() {
        const SIDE: usize = 64;
        let level: Vec<f32> = (0..SIDE * SIDE)
            .map(|i| if i % SIDE < 20 { -4000.0 } else { 2.0 })
            .collect();
        let mut sim = Particles::new(level.clone(), SIDE, 1.2, 5);
        sim.settle(5);
        for _ in 0..50 {
            sim.step();
        }
        for (&new, &old) in sim.level().iter().zip(&level) {
            assert!(old < 0.0 || new > 0.0, "{new}");
        }
    }
}
