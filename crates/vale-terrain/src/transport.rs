//! A prototype of the stochastic geomorphological transport of McDonald and
//! Cordonnier (2026), "Stochastic geomorphological transport for terrain
//! erosion simulation", ACM Transactions on Graphics 45(4), article 78.
//!
//! Water, sediment, and the velocity of the water move across a square
//! window as Monte Carlo samples along streamlines (Algorithm 1 of the
//! paper). Fluvial erosion grows with the square of the shear stress, and
//! the sediment deposits in proportion to its share of the water column.
//!
//! The samples add their contributions to each cell as 64-bit fixed-point
//! integers, so the sums do not depend on the order of the samples. The
//! floating-point math uses only addition, subtraction, multiplication,
//! `floor`, and comparisons, which IEEE 754 rounds the same way on the CPU and
//! on the GPU. The shader puts a fence after each product, so that the GPU
//! compiler does not fuse a product and a sum. The reciprocal, the square
//! root, and the exponential are in `exact`, from these operations only.
//! Thus the CPU code here gives the same bits as the shader.

/// The seconds of one year.
const YEAR_S: f32 = 31_557_600.0;

/// The settings of the model. The defaults are a starting point for a window
/// of 512 cells of 30 m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TransportParams {
    /// The side of a cell in meters.
    pub cell_m: f32,
    /// The geological time step in years.
    pub dt_years: f32,
    /// The Darcy-Weisbach friction factor.
    pub friction: f32,
    /// The kinematic viscosity of the flow in m²/s. It is an eddy viscosity,
    /// much more than that of still water.
    pub viscosity: f32,
    /// The rain in meters per year.
    pub rain_m_per_year: f32,
    /// The evapotranspiration rate in 1/s.
    pub evaporation: f32,
    /// The fluvial erosion coefficient in m/s per Pa². The erosion is this
    /// times the square of the shear stress.
    pub erosion: f32,
    /// The fluvial deposition coefficient in m/s. The deposition is this times
    /// the sediment thickness over the water thickness.
    pub deposition: f32,
    /// The uplift in meters per year.
    pub uplift_m_per_year: f32,
    /// The weight of the new estimate in the temporal filter.
    pub filter: f32,
    /// The samples of one transport, per cell of the window.
    pub samples_per_cell: f32,
    /// The least water thickness in a division, in meters.
    pub min_depth_m: f32,
    /// The least speed in a division, in m/s.
    pub min_speed: f32,
    /// The most that a cell can rise or fall in one step, in meters.
    pub max_change_m: f32,
    /// The water thickness at the start, in meters.
    pub start_depth_m: f32,
    /// The most speed of the water, in m/s.
    pub max_speed: f32,
    /// The diffusivity of the soil creep in m²/year. It must be less than
    /// a quarter of the cell area over the time step.
    pub creep_m2_per_year: f32,
}

impl Default for TransportParams {
    fn default() -> Self {
        Self {
            cell_m: 30.0,
            dt_years: 250.0,
            friction: 0.06,
            viscosity: 1000.0,
            rain_m_per_year: 40.0,
            evaporation: 1.0e-5,
            erosion: 4.0e-14,
            deposition: 1.0e-4,
            uplift_m_per_year: 0.0,
            filter: 0.1,
            samples_per_cell: 0.5,
            min_depth_m: 1.0e-4,
            min_speed: 1.0e-3,
            max_change_m: 2.0,
            start_depth_m: 0.01,
            max_speed: 8.0,
            creep_m2_per_year: 0.1,
        }
    }
}

const GRAVITY: f32 = 9.81;
const WATER_DENSITY: f32 = 1000.0;

/// The values below this size, 2^-100, become zero, so that no value is subnormal. A
/// GPU can flush a subnormal to zero.
pub(crate) const TINY: f32 = f32::from_bits(27 << 23);

/// The attenuation below which a sample stops.
pub(crate) const MIN_ATTENUATION: f32 = 1.0 / 131_072.0;

/// The fixed-point units of a sum, per unit of the reference value of the
/// quantity.
const FIXED_UNITS: f32 = 16_777_216.0;

/// The values that the CPU and the shader both use, computed one time on the
/// CPU so that both have the same bits.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Derived {
    pub n: u32,
    pub samples: u32,
    pub max_steps: u32,
    pub cell_m: f32,
    pub half_cell: f32,
    pub inv_cell: f32,
    pub dt_s: f32,
    pub gravity: f32,
    /// fD ρ / 8, the shear stress per speed squared.
    pub tau_per_v2: f32,
    /// fD / 8.
    pub friction_8: f32,
    /// ν / Δx².
    pub viscosity_dx2: f32,
    /// 4 ν / Δx².
    pub viscosity_center: f32,
    pub rain: f32,
    pub evaporation: f32,
    pub erosion: f32,
    pub deposition: f32,
    pub uplift: f32,
    pub filter: f32,
    pub keep: f32,
    /// The cells of the window over the samples.
    pub weight: f32,
    pub min_depth: f32,
    pub min_speed: f32,
    pub min_speed2: f32,
    pub max_change: f32,
    pub max_speed: f32,
    pub max_speed2: f32,
    /// κ Δt / Δx², the creep of one step.
    pub creep: f32,
    /// The fixed-point scales of the momentum and of the mass transport, and
    /// their inverses.
    pub scale_momentum: [f32; 2],
    pub scale_mass: [f32; 2],
    pub inv_momentum: [f32; 2],
    pub inv_mass: [f32; 2],
}

/// A power of two near `FIXED_UNITS / reference`.
fn fixed_scale(reference: f32) -> f32 {
    let exp = ((reference.to_bits() >> 23) & 0xff) as i32 - 127;
    2f32.powi(24 - exp.clamp(-100, 100))
}

impl Derived {
    pub fn new(n: usize, p: &TransportParams) -> Self {
        let cells = (n * n) as f32;
        let samples = ((cells * p.samples_per_cell).round() as u32).max(1);
        let rain = p.rain_m_per_year / YEAR_S;
        let tau_per_v2 = p.friction * WATER_DENSITY / 8.0;
        // The erosion at 1 m/s is the reference of the sediment sums.
        let erosion_ref = (p.erosion * tau_per_v2 * tau_per_v2).max(1.0e-32);
        // A sum is a source times a time. The time to cross a cell at 1 m/s
        // sets the reference.
        let t = p.cell_m;
        let scale_momentum = [fixed_scale(GRAVITY * t); 2];
        let scale_mass = [
            fixed_scale((rain * t).max(1.0e-30)),
            fixed_scale(erosion_ref * t),
        ];
        Self {
            n: n as u32,
            samples,
            max_steps: 4 * n as u32,
            cell_m: p.cell_m,
            half_cell: 0.5 * p.cell_m,
            inv_cell: 1.0 / p.cell_m,
            dt_s: p.dt_years * YEAR_S,
            gravity: GRAVITY,
            tau_per_v2,
            friction_8: p.friction / 8.0,
            viscosity_dx2: p.viscosity / (p.cell_m * p.cell_m),
            viscosity_center: 4.0 * p.viscosity / (p.cell_m * p.cell_m),
            rain,
            evaporation: p.evaporation,
            erosion: p.erosion,
            deposition: p.deposition,
            uplift: p.uplift_m_per_year / YEAR_S,
            filter: p.filter,
            keep: 1.0 - p.filter,
            weight: cells / samples as f32,
            min_depth: p.min_depth_m,
            min_speed: p.min_speed,
            min_speed2: 1.0e-12,
            max_change: p.max_change_m,
            max_speed: p.max_speed,
            max_speed2: p.max_speed * p.max_speed,
            creep: p.creep_m2_per_year * p.dt_years / (p.cell_m * p.cell_m),
            scale_momentum,
            scale_mass,
            inv_momentum: scale_momentum.map(|s| 1.0 / s),
            inv_mass: scale_mass.map(|s| 1.0 / s),
        }
    }
}

/// The math of the model from the operations that IEEE 754 rounds exactly.
/// The shader has the same functions in the same order.
pub(crate) mod exact {
    /// The bits of the constants.
    pub const LOG2E: u32 = 0x3fb8_aa3b;
    pub const LN2: u32 = 0x3f31_7218;
    pub const SQRT_HALF: u32 = 0x3f35_04f3;
    /// 1/k! for k from 0 to 8.
    pub const EXP_COEFFS: [u32; 9] = [
        0x3f80_0000,
        0x3f80_0000,
        0x3f00_0000,
        0x3e2a_aaab,
        0x3d2a_aaab,
        0x3c08_8889,
        0x3ab6_0b61,
        0x3950_0d01,
        0x37d0_0d01,
    ];

    fn c(bits: u32) -> f32 {
        f32::from_bits(bits)
    }

    #[cfg(feature = "gpu")]
    /// The constants that the shader gets in its uniforms: log2 e, ln 2, √½,
    /// ½, 3/2, 1, 2, 4, and the coefficients of the exponential.
    pub fn constants() -> [f32; 20] {
        let mut k = [0.0; 20];
        k[..8].copy_from_slice(&[c(LOG2E), c(LN2), c(SQRT_HALF), 0.5, 1.5, 1.0, 2.0, 4.0]);
        for (i, &bits) in EXP_COEFFS.iter().enumerate() {
            k[8 + i] = c(bits);
        }
        k
    }

    /// 1/x for a positive normal x.
    pub fn recip(x: f32) -> f32 {
        let mut y = f32::from_bits(0x7ef3_11c3u32.wrapping_sub(x.to_bits()));
        for _ in 0..3 {
            y = y * (2.0 - x * y);
        }
        y
    }

    /// 1/√x for a positive normal x.
    pub fn rsqrt(x: f32) -> f32 {
        let half = 0.5 * x;
        let mut y = f32::from_bits(0x5f37_59dfu32.wrapping_sub(x.to_bits() >> 1));
        for _ in 0..3 {
            y = y * (1.5 - half * y * y);
        }
        y
    }

    /// e^-x for x ≥ 0.
    pub fn exp_neg(x: f32) -> f32 {
        if x >= 87.0 {
            return 0.0;
        }
        let t = x * c(LOG2E);
        let k = t.floor();
        // e^-x = 2^-k 2^-f, and 2^-f = √½ e^y with y = (½ - f) ln 2.
        let y = (0.5 - (t - k)) * c(LN2);
        let mut p = c(EXP_COEFFS[8]);
        for i in (0..8).rev() {
            p = p * y + c(EXP_COEFFS[i]);
        }
        let two_k = f32::from_bits((127 - k as u32) << 23);
        p * c(SQRT_HALF) * two_k
    }

    /// (1 - e^-x) / x for x ≥ 0: the mean attenuation over a path from 0 to x.
    pub fn mean_attenuation(x: f32) -> f32 {
        if x < 1.0 / 1024.0 {
            1.0 - 0.5 * x
        } else {
            (1.0 - exp_neg(x)) * recip(x)
        }
    }

    pub fn flush(x: f32) -> f32 {
        if x.abs() < super::TINY { 0.0 } else { x }
    }

    /// A 32-bit hash (PCG).
    pub fn hash(v: u32) -> u32 {
        let state = v.wrapping_mul(747_796_405).wrapping_add(2_891_336_453);
        let word = ((state >> ((state >> 28) + 4)) ^ state).wrapping_mul(277_803_737);
        (word >> 22) ^ word
    }

    /// A number in [0, 1) from the high 24 bits of a hash.
    pub fn unit(h: u32) -> f32 {
        (h >> 8) as f32 * (1.0 / 16_777_216.0)
    }

    /// The low and the high word of the nearest 64-bit integer of `x`.
    pub fn to_fixed(x: f32) -> (u32, u32) {
        let r = (x + 0.5).floor();
        if r.abs() < 2_147_483_648.0 {
            let i = r as i32;
            (i as u32, if i < 0 { u32::MAX } else { 0 })
        } else {
            let hi = (r * (1.0 / 4_294_967_296.0)).floor();
            let lo = r - hi * 4_294_967_296.0;
            (lo as u32, hi as i32 as u32)
        }
    }

    /// The value of a 64-bit integer as f32.
    pub fn from_fixed(lo: u32, hi: u32) -> f32 {
        let negative = (hi as i32) < 0;
        let (mlo, mhi) = if negative {
            let nlo = (!lo).wrapping_add(1);
            (nlo, (!hi).wrapping_add(u32::from(nlo == 0)))
        } else {
            (lo, hi)
        };
        // Each conversion is exact: the high word is small, and the low word
        // goes in two halves of 16 bits.
        let m =
            (mhi as f32 * 4_294_967_296.0 + (mlo >> 16) as f32 * 65_536.0) + (mlo & 0xffff) as f32;
        if negative { -m } else { m }
    }
}

/// One transport of two quantities along a velocity field: the source and
/// the decay of each quantity per cell, and the velocity per cell.
pub struct Transport<'a> {
    pub n: usize,
    pub velocity: &'a [[f32; 2]],
    pub source: &'a [[f32; 2]],
    pub decay: &'a [[f32; 2]],
}

/// The sums of the samples of a transport, as 64-bit integers per cell and
/// quantity.
fn trace_samples(
    t: &Transport,
    d: &Derived,
    scale: [f32; 2],
    seed: u32,
    key: u32,
) -> Vec<[u64; 2]> {
    let n = t.n;
    let mut acc = vec![[0u64; 2]; n * n];
    for i in 0..d.samples {
        trace_one(t, d, scale, sample_hash(seed, key, i), &mut acc);
    }
    acc
}

pub(crate) fn sample_hash(seed: u32, key: u32, i: u32) -> u32 {
    use exact::hash;
    hash(i ^ hash(seed ^ hash(key)))
}

/// The velocity at a position in cells, bilinear between the cell centers.
fn velocity_at(v: &[[f32; 2]], n: usize, px: f32, py: f32) -> [f32; 2] {
    let x = px - 0.5;
    let y = py - 0.5;
    let fx = x.floor();
    let fy = y.floor();
    let wx = x - fx;
    let wy = y - fy;
    let last = n as i32 - 1;
    let x0 = (fx as i32).clamp(0, last) as usize;
    let y0 = (fy as i32).clamp(0, last) as usize;
    let x1 = (fx as i32 + 1).clamp(0, last) as usize;
    let y1 = (fy as i32 + 1).clamp(0, last) as usize;
    let a = v[y0 * n + x0];
    let b = v[y0 * n + x1];
    let c = v[y1 * n + x0];
    let e = v[y1 * n + x1];
    let mut out = [0.0; 2];
    for k in 0..2 {
        let low = a[k] + wx * (b[k] - a[k]);
        let high = c[k] + wx * (e[k] - c[k]);
        out[k] = low + wy * (high - low);
    }
    out
}

/// How far past a cell edge a step of a sample ends, in cells.
const EDGE_NUDGE: f32 = 1.0 / 1024.0;

/// The distance in cells along one axis to the next cell edge, over the
/// direction on that axis, at most 1.
fn to_edge(p: f32, d: f32) -> f32 {
    let f = p - p.floor();
    if d > 1.0 / 1_048_576.0 {
        ((1.0 - f) * exact::recip(d)).min(1.0)
    } else if d < -1.0 / 1_048_576.0 {
        (f * exact::recip(-d)).min(1.0)
    } else {
        1.0
    }
}

fn trace_one(t: &Transport, d: &Derived, scale: [f32; 2], h: u32, acc: &mut [[u64; 2]]) {
    use exact::{exp_neg, hash, mean_attenuation, rsqrt, to_fixed, unit};
    let n = t.n;
    let h1 = hash(h);
    let h2 = hash(h1);
    let h3 = hash(h2);
    let cell = (h1 % (d.n * d.n)) as usize;
    let mut px = (cell % n) as f32 + unit(h2);
    let mut py = (cell / n) as f32 + unit(h3);
    let src = t.source[cell];
    let s = [src[0] * d.weight, src[1] * d.weight];
    if s[0] == 0.0 && s[1] == 0.0 {
        return;
    }
    let mut att = [1.0f32; 2];
    // The attenuation where the sample entered the cell, and the optical
    // depth and the time of its path in the cell since then.
    let mut entry = [1.0f32; 2];
    let mut depth = [0.0f32; 2];
    let mut stay = 0.0f32;
    let mut cur = cell;
    let mut prev = usize::MAX;
    let size = n as f32;
    for _ in 0..d.max_steps {
        let v = velocity_at(t.velocity, n, px, py);
        let q = v[0] * v[0] + v[1] * v[1];
        if q < d.min_speed2 {
            break;
        }
        let r = rsqrt(q);
        let dir = [v[0] * r, v[1] * r];
        let step = to_edge(px, dir[0]).min(to_edge(py, dir[1])) + EDGE_NUDGE;
        let time = step * d.cell_m * r;
        let dec = t.decay[cur];
        stay += time;
        for k in 0..2 {
            let x = dec[k] * time;
            depth[k] += x;
            att[k] *= exp_neg(x);
        }
        px += step * dir[0];
        py += step * dir[1];
        let inside = px >= 0.0 && py >= 0.0 && px < size && py < size;
        let next = if inside {
            py.floor() as usize * n + px.floor() as usize
        } else {
            usize::MAX
        };
        if next != cur {
            // The sample adds its value times its time in the cell. The source
            // of the start cell is in `finish`.
            if cur != cell {
                for k in 0..2 {
                    let mean = entry[k] * mean_attenuation(depth[k]);
                    let (lo, hi) = to_fixed(s[k] * mean * stay * scale[k]);
                    let add = (u64::from(hi) << 32) | u64::from(lo);
                    acc[cur][k] = acc[cur][k].wrapping_add(add);
                }
            }
            // A sample that goes back into the cell that it left is in a pit.
            if !inside || next == prev {
                break;
            }
            prev = cur;
            cur = next;
            entry = att;
            depth = [0.0; 2];
            stay = 0.0;
        }
        if att[0] < MIN_ATTENUATION && att[1] < MIN_ATTENUATION {
            break;
        }
    }
}

/// The transported quantity of each cell: the mean amount in the cell, from
/// the sums of the samples and the source of the cell itself (a track-length
/// estimate). The source of the cell flows for half the time that the water
/// takes to cross the cell, on average. The decay of a cell is thus the mass
/// that the samples lose in the cell, even if the decay is fast.
pub(crate) fn finish(
    source: [f32; 2],
    decay: [f32; 2],
    velocity: [f32; 2],
    sums: [f32; 2],
    d: &Derived,
) -> [f32; 2] {
    use exact::{mean_attenuation, recip};
    let speed = (velocity[0].abs() + velocity[1].abs()).max(d.min_speed);
    let time = d.half_cell * recip(speed);
    let mut out = [0.0; 2];
    for k in 0..2 {
        let own = source[k] * time * mean_attenuation(decay[k] * time);
        out[k] = own + sums[k];
    }
    out
}

fn sums_of(acc: [u64; 2], inv: [f32; 2]) -> [f32; 2] {
    let f = |v: u64, s: f32| exact::from_fixed(v as u32, (v >> 32) as u32) * s;
    [f(acc[0], inv[0]), f(acc[1], inv[1])]
}

/// Solves one transport: Algorithm 1 for each of the two quantities.
pub fn solve(t: &Transport, p: &TransportParams, seed: u32) -> Vec<[f32; 2]> {
    let d = Derived::new(t.n, p);
    let scale = [FIXED_UNITS; 2];
    let inv = scale.map(|s| 1.0 / s);
    let acc = trace_samples(t, &d, scale, seed, 0);
    (0..t.n * t.n)
        .map(|i| {
            finish(
                t.source[i],
                t.decay[i],
                t.velocity[i],
                sums_of(acc[i], inv),
                &d,
            )
        })
        .collect()
}

/// The state of a window.
#[derive(Clone, Debug, PartialEq)]
pub struct TransportState {
    pub n: usize,
    /// The elevation of each cell in meters, by rows.
    pub z: Vec<f32>,
    /// The velocity of the water in m/s.
    pub velocity: Vec<[f32; 2]>,
    /// The thickness of the water and of the suspended sediment in meters.
    pub mass: Vec<[f32; 2]>,
}

impl TransportState {
    /// A window with the elevations `z`, with water of the start thickness
    /// that flows down the slope at the speed of the balance of gravity and
    /// friction.
    pub fn new(n: usize, z: Vec<f32>, p: &TransportParams) -> Self {
        assert_eq!(z.len(), n * n);
        let mut velocity = vec![[0.0; 2]; n * n];
        let h = p.start_depth_m;
        for y in 0..n {
            for x in 0..n {
                let at = |xx: usize, yy: usize| z[yy * n + xx];
                let gx = (at((x + 1).min(n - 1), y) - at(x.saturating_sub(1), y))
                    / (((x + 1).min(n - 1) - x.saturating_sub(1)) as f32 * p.cell_m);
                let gy = (at(x, (y + 1).min(n - 1)) - at(x, y.saturating_sub(1)))
                    / (((y + 1).min(n - 1) - y.saturating_sub(1)) as f32 * p.cell_m);
                let slope = (gx * gx + gy * gy).sqrt();
                if slope > 0.0 {
                    let speed = (8.0 * GRAVITY * h * slope / p.friction).sqrt();
                    velocity[y * n + x] = [-gx / slope * speed, -gy / slope * speed];
                }
            }
        }
        Self {
            n,
            z,
            velocity,
            mass: vec![[h, 0.0]; n * n],
        }
    }
}

/// The erosion rate of a cell in m/s, and a zero for the deposition.
fn rates(velocity: [f32; 2], d: &Derived) -> [f32; 2] {
    let q = velocity[0] * velocity[0] + velocity[1] * velocity[1];
    let tau = d.tau_per_v2 * q;
    [d.erosion * tau * tau, 0.0]
}

/// The slope of one axis, from the cell to the next cell downstream. A lower
/// cell thus has a smaller slope, which damps the erosion of single cells.
/// `w` and `e` are the elevations before and after the cell on the axis, if
/// they are in the window.
fn downwind(c: f32, w: Option<f32>, e: Option<f32>, v: f32, inv_cell: f32) -> f32 {
    let diff = match (w, e) {
        (Some(w), Some(e)) => {
            if v > 0.0 {
                e - c
            } else if v < 0.0 {
                c - w
            } else {
                0.5 * (e - w)
            }
        }
        (None, Some(e)) => e - c,
        (Some(w), None) => c - w,
        (None, None) => 0.0,
    };
    diff * inv_cell
}

/// The source and the decay of the momentum of a cell.
fn momentum_terms(s: &TransportState, x: usize, y: usize, d: &Derived) -> [[f32; 2]; 2] {
    let n = s.n;
    let i = y * n + x;
    let v = s.velocity[i];
    let z = &s.z;
    let gx = downwind(
        z[i],
        (x > 0).then(|| z[i - 1]),
        (x + 1 < n).then(|| z[i + 1]),
        v[0],
        d.inv_cell,
    );
    let gy = downwind(
        z[i],
        (y > 0).then(|| z[i - n]),
        (y + 1 < n).then(|| z[i + n]),
        v[1],
        d.inv_cell,
    );
    let at = |xx: usize, yy: usize| s.velocity[yy * n + xx];
    let l = at(x.saturating_sub(1), y);
    let r = at((x + 1).min(n - 1), y);
    let dn = at(x, y.saturating_sub(1));
    let up = at(x, (y + 1).min(n - 1));
    let g = [gx, gy];
    let mut source = [0.0; 2];
    for k in 0..2 {
        let around = ((l[k] + r[k]) + dn[k]) + up[k];
        source[k] = d.viscosity_dx2 * around - d.gravity * g[k];
    }
    let q = v[0] * v[0] + v[1] * v[1];
    let speed = if q > 0.0 { q * exact::rsqrt(q) } else { 0.0 };
    let depth = s.mass[i][0].max(d.min_depth);
    let decay = d.friction_8 * speed * exact::recip(depth) + d.viscosity_center;
    [source, [decay, decay]]
}

/// The ground of the prototype: a range across the north of the window,
/// above a plain that falls gently to the south edge. Rows go from north to
/// south.
pub fn range_window(n: usize, cell_m: f32) -> Vec<f32> {
    let side_km = n as f32 * cell_m / 1000.0;
    let mut z = vec![0.0; n * n];
    for y in 0..n {
        for x in 0..n {
            let u = x as f32 / n as f32;
            let v = y as f32 / n as f32;
            let crest = 0.22 + 0.04 * (u * 9.0).sin() + 0.02 * (u * 23.0 + 1.0).sin();
            let along = 0.75 + 0.15 * (u * 13.0 + 2.0).sin() + 0.1 * (u * 31.0).sin();
            let across = ((v - crest) * side_km / 2.5).powi(2);
            let rough = 1.0 + 0.15 * value_noise(x as f32 / 24.0, y as f32 / 24.0, 3);
            let range = 1500.0 * along * (-across).exp() * rough;
            let plain = 60.0 * (1.0 - v) + 0.5 * value_noise(x as f32 / 8.0, y as f32 / 8.0, 2);
            z[y * n + x] = range.max(0.0) + plain;
        }
    }
    z
}

/// Value noise in [-1, 1] with `octaves` octaves.
fn value_noise(x: f32, y: f32, octaves: u32) -> f32 {
    let mut sum = 0.0;
    let mut amp = 0.5;
    let mut f = 1.0;
    for o in 0..octaves {
        let (px, py) = (x * f, y * f);
        let (ix, iy) = (px.floor(), py.floor());
        let (fx, fy) = (px - ix, py - iy);
        let corner = |dx: f32, dy: f32| {
            let h = exact::hash(
                ((ix + dx) as i32 as u32).wrapping_mul(73_856_093)
                    ^ ((iy + dy) as i32 as u32).wrapping_mul(19_349_663)
                    ^ o.wrapping_mul(83_492_791),
            );
            h as f32 / u32::MAX as f32 * 2.0 - 1.0
        };
        let sx = fx * fx * (3.0 - 2.0 * fx);
        let sy = fy * fy * (3.0 - 2.0 * fy);
        let a = corner(0.0, 0.0) + sx * (corner(1.0, 0.0) - corner(0.0, 0.0));
        let b = corner(0.0, 1.0) + sx * (corner(1.0, 1.0) - corner(0.0, 1.0));
        sum += amp * (a + sy * (b - a));
        amp *= 0.5;
        f *= 2.0;
    }
    sum
}

/// One step of the model on the CPU, the reference of the shader.
pub fn step(s: &mut TransportState, p: &TransportParams, seed: u32, step: u32) {
    let n = s.n;
    let d = Derived::new(n, p);
    let cells = n * n;

    // 1. The erosion at time t.
    let mut rate: Vec<[f32; 2]> = (0..cells).map(|i| rates(s.velocity[i], &d)).collect();

    // 2. The velocity at t + Δt, along the streamlines of t.
    let mut source = vec![[0.0; 2]; cells];
    let mut decay = vec![[0.0; 2]; cells];
    for y in 0..n {
        for x in 0..n {
            let [a, b] = momentum_terms(s, x, y, &d);
            source[y * n + x] = a;
            decay[y * n + x] = b;
        }
    }
    let t = Transport {
        n,
        velocity: &s.velocity,
        source: &source,
        decay: &decay,
    };
    let acc = trace_samples(&t, &d, d.scale_momentum, seed, 2 * step);
    let velocity: Vec<[f32; 2]> = (0..cells)
        .map(|i| {
            let phi = finish(
                source[i],
                decay[i],
                s.velocity[i],
                sums_of(acc[i], d.inv_momentum),
                &d,
            );
            capped(filtered(phi, s.velocity[i], &d), &d)
        })
        .collect();

    // 3. The water and the sediment at t + Δt, along the streamlines of t + Δt.
    for i in 0..cells {
        let depth = s.mass[i][0].max(d.min_depth);
        source[i] = [d.rain, rate[i][0]];
        decay[i] = [d.evaporation, d.deposition * exact::recip(depth)];
    }
    let t = Transport {
        n,
        velocity: &velocity,
        source: &source,
        decay: &decay,
    };
    let acc = trace_samples(&t, &d, d.scale_mass, seed, 2 * step + 1);
    for i in 0..cells {
        let phi = finish(
            source[i],
            decay[i],
            velocity[i],
            sums_of(acc[i], d.inv_mass),
            &d,
        );
        s.mass[i] = filtered(phi, s.mass[i], &d);
        // The sediment that the transport lost in the cell deposits.
        rate[i][1] = exact::flush(decay[i][1] * s.mass[i][1]);
    }
    s.velocity = velocity;

    // 4. The elevation. The cells on the edge keep their elevation.
    for y in 1..n.saturating_sub(1) {
        for x in 1..n - 1 {
            let i = y * n + x;
            s.z[i] += elevation_change(rate[i], &d);
        }
    }

    // 5. The soil creep.
    let z = s.z.clone();
    for y in 1..n.saturating_sub(1) {
        for x in 1..n - 1 {
            let i = y * n + x;
            let around = ((z[i - 1] + z[i + 1]) + z[i - n]) + z[i + n];
            s.z[i] = z[i] + d.creep * (around - 4.0 * z[i]);
        }
    }
}

pub(crate) fn elevation_change(rate: [f32; 2], d: &Derived) -> f32 {
    let change = d.dt_s * ((d.uplift - rate[0]) + rate[1]);
    change.clamp(-d.max_change, d.max_change)
}

/// The velocity at most at the most speed.
fn capped(v: [f32; 2], d: &Derived) -> [f32; 2] {
    let q = v[0] * v[0] + v[1] * v[1];
    if q > d.max_speed2 {
        let f = d.max_speed * exact::rsqrt(q);
        [v[0] * f, v[1] * f]
    } else {
        v
    }
}

fn filtered(new: [f32; 2], old: [f32; 2], d: &Derived) -> [f32; 2] {
    [
        exact::flush(d.filter * new[0] + d.keep * old[0]),
        exact::flush(d.filter * new[1] + d.keep * old[1]),
    ]
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn exact_math_is_close_to_the_standard_library() {
        for i in 1..2000 {
            let x = i as f32 * 0.037;
            assert!((exact::recip(x) * x - 1.0).abs() < 1.0e-6, "recip {x}");
            assert!(
                (exact::rsqrt(x) * x.sqrt() - 1.0).abs() < 1.0e-6,
                "rsqrt {x}"
            );
            let e = (-x).exp();
            assert!(
                (exact::exp_neg(x) - e).abs() <= 1.0e-5 * e + 1.0e-37,
                "exp {x}"
            );
        }
    }

    #[test]
    fn exact_constants_are_the_nearest_f32() {
        let mut f = 1.0f64;
        for (k, bits) in exact::EXP_COEFFS.iter().enumerate() {
            if k > 0 {
                f *= k as f64;
            }
            assert_eq!(*bits, ((1.0 / f) as f32).to_bits(), "1/{k}!");
        }
        assert_eq!(exact::LOG2E, std::f32::consts::LOG2_E.to_bits());
        assert_eq!(exact::LN2, std::f32::consts::LN_2.to_bits());
        assert_eq!(exact::SQRT_HALF, std::f32::consts::FRAC_1_SQRT_2.to_bits());
    }

    #[test]
    fn fixed_point_round_trips() {
        for x in [0.0f32, 1.0, -1.0, -5.0, 123456.0, -3.0e9, 7.0e12, -7.0e12] {
            let (lo, hi) = exact::to_fixed(x);
            assert_eq!(exact::from_fixed(lo, hi), x.round(), "{x}");
        }
        // A sum of a positive and a negative value.
        let (alo, ahi) = exact::to_fixed(-5.0);
        let (blo, bhi) = exact::to_fixed(3.0);
        let s = ((u64::from(ahi) << 32) | u64::from(alo))
            .wrapping_add((u64::from(bhi) << 32) | u64::from(blo));
        assert_eq!(exact::from_fixed(s as u32, (s >> 32) as u32), -2.0);
    }

    /// The mean squared relative error of the water on a cone of radius 64
    /// cells, against the analytical solution φ = S (R² - r²) / (2 r |v|).
    fn cone_error(samples_per_cell: f32) -> f64 {
        let n = 128;
        let radius = 64.0f32;
        let slope = 0.5f32;
        let center = n as f32 / 2.0;
        let mut velocity = vec![[0.0; 2]; n * n];
        let mut source = vec![[0.0; 2]; n * n];
        let decay = vec![[0.0; 2]; n * n];
        for y in 0..n {
            for x in 0..n {
                let dx = x as f32 + 0.5 - center;
                let dy = y as f32 + 0.5 - center;
                let r = (dx * dx + dy * dy).sqrt();
                velocity[y * n + x] = [-slope * dx / r, -slope * dy / r];
                if r < radius {
                    source[y * n + x] = [1.0, 0.0];
                }
            }
        }
        let p = TransportParams {
            cell_m: 1.0,
            samples_per_cell,
            min_speed: 1.0e-6,
            ..TransportParams::default()
        };
        let t = Transport {
            n,
            velocity: &velocity,
            source: &source,
            decay: &decay,
        };
        let phi = solve(&t, &p, 7);
        let (mut sum, mut count) = (0.0f64, 0);
        for y in 0..n {
            for x in 0..n {
                let dx = (x as f32 + 0.5 - center) as f64;
                let dy = (y as f32 + 0.5 - center) as f64;
                let r = (dx * dx + dy * dy).sqrt();
                if r > 4.0 && r < radius as f64 - 4.0 {
                    let exact = (radius as f64 * radius as f64 - r * r) / (2.0 * r * slope as f64);
                    let rel = (phi[y * n + x][0] as f64 - exact) / exact;
                    sum += rel * rel;
                    count += 1;
                }
            }
        }
        sum / count as f64
    }

    #[test]
    fn the_transport_of_a_cone_converges_to_the_analytical_discharge() {
        let errors: Vec<f64> = [0.01, 0.1, 1.0, 10.0].map(cone_error).to_vec();
        eprintln!("cone errors {errors:?}");
        for w in errors.windows(2) {
            assert!(w[1] < w[0], "{errors:?}");
        }
        assert!(errors[3] < 0.01, "{errors:?}");
    }

    fn small_window(seed: u32, steps: u32) -> TransportState {
        let n = 64;
        let p = TransportParams::default();
        let mut s = TransportState::new(n, range_window(n, 240.0), &p);
        for k in 0..steps {
            step(&mut s, &p, seed, k);
        }
        s
    }

    #[test]
    fn equal_input_and_seed_give_an_equal_step() {
        let a = small_window(3, 3);
        assert_eq!(a, small_window(3, 3));
        assert_ne!(a, small_window(4, 3));
    }
}
