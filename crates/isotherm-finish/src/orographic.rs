//! The orographic rain of the linear model of Smith and Barstad (2004).

use crate::fft::{Complex, Fft};

/// The gas constant of water vapor, in J/(kg K).
const R_V: f64 = 461.5;
/// The latent heat of condensation, in J/kg.
const LATENT: f64 = 2.5e6;
/// The ratio of the gas constants of water vapor and of dry air.
const EPSILON: f64 = 0.622;

/// The times of condensation and of fallout, in s, from Smith and Barstad
/// (2004), who give 200 to 2,000 s.
pub const TAU_S: f64 = 1000.0;

/// The moist buoyancy frequency, in 1/s, from Smith and Barstad (2004).
pub const N_M: f64 = 0.005;

/// The constants of the model for one tile.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Moist {
    /// The coefficient of the uplift sensitivity, `C_w = ρ_v Γ_m / γ`, in
    /// kg/m³.
    pub cw: f64,
    /// The depth of the moist layer, `H_w = R_v T² / (L γ)`, in m.
    pub hw: f64,
    /// The moist buoyancy frequency, in 1/s.
    pub nm: f64,
    /// The time of condensation, in s.
    pub tau_c: f64,
    /// The time of fallout, in s.
    pub tau_f: f64,
}

/// The air of one tile: the planet and the surface air.
#[derive(Clone, Copy, Debug)]
pub struct Air {
    /// The surface air temperature at sea level, in K.
    pub temperature_k: f64,
    pub pressure_pa: f64,
    /// The lapse rate of the environment, in K/m.
    pub lapse: f64,
    pub gravity: f64,
    /// The gas constant of the air, in J/(kg K).
    pub gas_constant: f64,
    pub cp: f64,
    /// The specific humidity of the surface air, in kg/kg. `None`: the air
    /// is saturated.
    pub humidity: Option<f64>,
}

/// The saturation vapor pressure at `t`, in K, after Bolton (1980), in Pa.
fn vapor_pressure(t: f64) -> f64 {
    611.2 * (17.67 * (t - 273.15) / (t - 29.65)).exp()
}

/// The moist adiabatic lapse rate, in K/m:
/// `Γ_m = g (1 + L r_s / (R_d T)) / (c_p + L² r_s ε / (R_d T²))`.
pub fn moist_lapse(air: &Air) -> f64 {
    let t = air.temperature_k.max(150.0);
    let es = vapor_pressure(t).min(0.5 * air.pressure_pa);
    let rs = EPSILON * es / (air.pressure_pa - es);
    let rd = air.gas_constant;
    air.gravity * (1.0 + LATENT * rs / (rd * t))
        / (air.cp + LATENT * LATENT * rs * EPSILON / (rd * t * t))
}

impl Moist {
    /// The constants of the air of a tile. `C_w` and `H_w` are those of
    /// Smith and Barstad (2004), with the density of the water vapor of the
    /// air `ρ_v = ρ_vs min(q / q_s, 1)` in place of its density at
    /// saturation `ρ_vs`.
    pub fn new(air: &Air) -> Moist {
        let t = air.temperature_k.max(150.0);
        let gamma = air.lapse.max(1e-4);
        let gm = moist_lapse(air);
        let es = vapor_pressure(t).min(0.5 * air.pressure_pa);
        let qs = EPSILON * es / (air.pressure_pa - (1.0 - EPSILON) * es);
        let share = air.humidity.map_or(1.0, |q| (q / qs).clamp(0.0, 1.0));
        let rho_v = share * es / (R_V * t);
        Moist {
            cw: rho_v * gm / gamma,
            hw: R_V * t * t / (LATENT * gamma),
            nm: N_M,
            tau_c: TAU_S,
            tau_f: TAU_S,
        }
    }
}

/// The work arrays of a tile.
#[derive(Default)]
pub struct Scratch {
    grid: Vec<Complex>,
    column: Vec<Complex>,
}

impl Scratch {
    pub fn heap_bytes(&self) -> u64 {
        ((self.grid.capacity() + self.column.capacity()) * 8) as u64
    }
}

/// The share of the wave of index `i` of `n` that the rain keeps: a
/// Gaussian of one cell, `exp(−(k Δx)² / 2)`, which is 0.007 at the
/// Nyquist wave. Its kernel has no negative lobes, so the step of a coast
/// at the scale of a cell does not ring. The width of one cell is a
/// numerical choice.
pub fn filter(i: usize, n: usize) -> f64 {
    let f = if i < n / 2 { i } else { n - i };
    let kdx = 2.0 * std::f64::consts::PI * f as f64 / n as f64;
    (-0.5 * kdx * kdx).exp()
}

/// The orographic rain over a square tile of heights `h`, in m, row by
/// row, with the spacing `dx` along a row and `dy` across the rows, in m,
/// and the wind `(u, v)` along those axes, in m/s. The answer goes to `out`,
/// in kg/(m² s), and has the mean 0 over the tile. It is the transfer
/// function of Smith and Barstad (2004):
///
/// `P̂(k, l) = C_w i σ ĥ / ((1 − i m H_w)(1 + i σ τ_c)(1 + i σ τ_f))`,
///
/// with `σ = U k + V l` and `m² = (N_m² − σ²) (k² + l²) / σ²`. Where `m²`
/// is positive, the waves propagate and `m` has the sign of `σ`. Elsewhere
/// they decay and `m` is positive imaginary.
///
/// The Gaussian filter [`filter`] damps the waves near the Nyquist wave,
/// so a step of the terrain at the scale of a cell does not ring.
#[allow(clippy::too_many_arguments)]
pub fn rain(
    fft: &Fft,
    h: &[f32],
    dx: f64,
    dy: f64,
    wind: (f64, f64),
    moist: &Moist,
    scratch: &mut Scratch,
    out: &mut [f32],
) {
    let n = fft.len();
    debug_assert_eq!(h.len(), n * n);
    let grid = &mut scratch.grid;
    grid.clear();
    grid.extend(h.iter().map(|&v| Complex::new(v, 0.0)));
    fft.transform_2d(grid, &mut scratch.column, false);
    let wave = |i: usize, d: f64| {
        let f = if i < n / 2 {
            i as f64
        } else {
            i as f64 - n as f64
        };
        2.0 * std::f64::consts::PI * f / (n as f64 * d)
    };
    let (u, v) = wind;
    let damp: Vec<f64> = (0..n).map(|i| filter(i, n)).collect();
    let nm2 = moist.nm * moist.nm;
    let scale = 1.0 / (n * n) as f64;
    for j in 0..n {
        let l = wave(j, dy);
        for i in 0..n {
            let k = wave(i, dx);
            let sigma = u * k + v * l;
            let c = &mut grid[j * n + i];
            if sigma == 0.0 {
                *c = Complex::ZERO;
                continue;
            }
            let k2 = k * k + l * l;
            let m2 = (nm2 - sigma * sigma) * k2 / (sigma * sigma);
            let layer = if m2 >= 0.0 {
                Complex::new(1.0, (-sigma.signum() * m2.sqrt() * moist.hw) as f32)
            } else {
                Complex::new((1.0 + (-m2).sqrt() * moist.hw) as f32, 0.0)
            };
            let delay = |tau: f64| Complex::new(1.0, (sigma * tau) as f32);
            let top = Complex::new(0.0, (moist.cw * sigma * scale * damp[i] * damp[j]) as f32);
            let bottom = layer * delay(moist.tau_c) * delay(moist.tau_f);
            *c = (top * *c).over(bottom);
        }
    }
    fft.transform_2d(grid, &mut scratch.column, true);
    for (o, c) in out.iter_mut().zip(grid.iter()) {
        *o = c.re;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const N: usize = 256;
    const DX: f64 = 2000.0;
    const A: f64 = 20_000.0;
    const H0: f64 = 1000.0;

    fn hill() -> Vec<f32> {
        let mut h = vec![0.0; N * N];
        for j in 0..N {
            for i in 0..N {
                let x = (i as f64 - N as f64 / 2.0) * DX;
                let y = (j as f64 - N as f64 / 2.0) * DX;
                h[j * N + i] = (H0 * (-(x * x + y * y) / (A * A)).exp()) as f32;
            }
        }
        h
    }

    /// A Gaussian ridge along the rows, `h0 exp(−x²/a²)`.
    fn ridge() -> Vec<f32> {
        let mut h = vec![0.0; N * N];
        for j in 0..N {
            for i in 0..N {
                let x = (i as f64 - N as f64 / 2.0) * DX;
                h[j * N + i] = (H0 * (-(x * x) / (A * A)).exp()) as f32;
            }
        }
        h
    }

    fn solve(h: &[f32], wind: (f64, f64), moist: &Moist) -> Vec<f32> {
        let fft = Fft::new(N);
        let mut out = vec![0.0; N * N];
        rain(
            &fft,
            h,
            DX,
            DX,
            wind,
            moist,
            &mut Scratch::default(),
            &mut out,
        );
        out
    }

    /// With no delay and no moist layer, the model of Smith and Barstad
    /// (2004) is the upslope model `P = C_w U·∇h`, which has a closed form
    /// on a Gaussian hill. The filter of one cell makes the hill a Gaussian
    /// of `a² + 2 Δx²` with the same volume.
    #[test]
    fn gives_the_upslope_rain_of_a_gaussian_hill() {
        let moist = Moist {
            cw: 0.01,
            hw: 0.0,
            nm: 0.0,
            tau_c: 0.0,
            tau_f: 0.0,
        };
        let (u, v) = (10.0, 5.0);
        let p = solve(&hill(), (u, v), &moist);
        let a2 = A * A + 2.0 * DX * DX;
        let h0 = H0 * A * A / a2;
        let peak =
            moist.cw * (u * u + v * v).sqrt() * h0 * 2.0f64.sqrt() / a2.sqrt() * (-0.5f64).exp();
        let mut worst = 0.0f64;
        for j in 0..N {
            for i in 0..N {
                let x = (i as f64 - N as f64 / 2.0) * DX;
                let y = (j as f64 - N as f64 / 2.0) * DX;
                let h = h0 * (-(x * x + y * y) / a2).exp();
                let exact = moist.cw * (u * -2.0 * x / a2 + v * -2.0 * y / a2) * h;
                worst = worst.max((p[j * N + i] as f64 - exact).abs());
            }
        }
        assert!(worst < 0.01 * peak, "error {worst} of the peak {peak}");
    }

    /// With one delay `τ`, the model across a ridge is the lag of the upslope
    /// rain: `P(x) = ∫₀^∞ C_w U h′(x − s) e^{−s/(Uτ)} ds / (Uτ)`, as in Smith
    /// and Barstad (2004), Sect. 2.
    #[test]
    fn delays_the_rain_over_a_gaussian_ridge() {
        let tau = 1000.0;
        let moist = Moist {
            cw: 0.01,
            hw: 0.0,
            nm: 0.0,
            tau_c: tau,
            tau_f: 0.0,
        };
        let u = 10.0;
        let p = solve(&ridge(), (u, 0.0), &moist);
        let d = u * tau;
        let slope = |x: f64| -2.0 * x / (A * A) * H0 * (-(x * x) / (A * A)).exp();
        let mut worst = 0.0f64;
        let mut peak = 0.0f64;
        for i in 0..N {
            let x = (i as f64 - N as f64 / 2.0) * DX;
            let ds = 50.0;
            let exact: f64 = (0..4000)
                .map(|s| {
                    let s = (s as f64 + 0.5) * ds;
                    moist.cw * u * slope(x - s) * (-s / d).exp() * ds / d
                })
                .sum();
            peak = peak.max(exact.abs());
            worst = worst.max((p[N / 2 * N + i] as f64 - exact).abs());
        }
        assert!(worst < 0.02 * peak, "error {worst} of the peak {peak}");
    }

    /// The rain falls on the slope that faces the wind, and the rain of
    /// the lee side is negative, so the sum with the background rain makes
    /// the rain shadow.
    #[test]
    fn rains_on_the_windward_side() {
        let air = Air {
            temperature_k: 283.0,
            pressure_pa: 101_325.0,
            lapse: 0.0065,
            gravity: 9.81,
            gas_constant: 287.0,
            cp: 1004.0,
            humidity: None,
        };
        let moist = Moist::new(&air);
        let p = solve(&hill(), (10.0, 0.0), &moist);
        let row = N / 2 * N;
        let west = p[row + N / 2 - 10];
        let east = p[row + N / 2 + 10];
        assert!(west > 0.0 && east < 0.0, "west {west}, east {east}");
    }

    fn air(humidity: Option<f64>) -> Air {
        Air {
            temperature_k: 288.0,
            pressure_pa: 101_325.0,
            lapse: 0.0065,
            gravity: 9.81,
            gas_constant: 287.0,
            cp: 1004.0,
            humidity,
        }
    }

    /// `C_w` scales with the humidity of the air up to saturation, and the
    /// other constants do not depend on it.
    #[test]
    fn the_uplift_sensitivity_takes_the_humidity_of_the_air() {
        let saturated = Moist::new(&air(None));
        let es = vapor_pressure(288.0);
        let qs = EPSILON * es / (101_325.0 - (1.0 - EPSILON) * es);
        let half = Moist::new(&air(Some(0.5 * qs)));
        assert!((half.cw / saturated.cw - 0.5).abs() < 1e-9, "{half:?}");
        assert_eq!((half.hw, half.nm), (saturated.hw, saturated.nm));
        assert_eq!(Moist::new(&air(Some(2.0 * qs))), saturated);
        assert_eq!(Moist::new(&air(Some(0.0))).cw, 0.0);
    }

    /// Over a sinusoidal ridge `h0 cos(k x)` in a wind `U` across it, the
    /// rain is one wave: `P = Re[C_w i U k h0 e^{ikx} / ((1 − i m H_w)
    /// (1 + i U k τ_c)(1 + i U k τ_f))]`, with `m = N_m / U` in the
    /// hydrostatic limit `U k ≪ N_m` (Smith and Barstad 2004, Sect. 2).
    #[test]
    fn gives_the_rain_of_a_sinusoidal_ridge() {
        let moist = Moist {
            cw: 0.004,
            hw: 2500.0,
            nm: 0.005,
            tau_c: 1000.0,
            tau_f: 1500.0,
        };
        let u = 10.0;
        let k = 2.0 * std::f64::consts::PI / (N as f64 * DX);
        let mut h = vec![0.0; N * N];
        for j in 0..N {
            for i in 0..N {
                h[j * N + i] = (H0 * (k * i as f64 * DX).cos()) as f32;
            }
        }
        let p = solve(&h, (u, 0.0), &moist);
        let sigma = u * k;
        assert!(sigma / moist.nm < 0.03, "hydrostatic");
        let m = moist.nm / u;
        // The transfer function as (re, im) pairs.
        let mul = |a: (f64, f64), b: (f64, f64)| (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0);
        let bottom = mul(
            mul((1.0, -m * moist.hw), (1.0, sigma * moist.tau_c)),
            (1.0, sigma * moist.tau_f),
        );
        let norm = bottom.0 * bottom.0 + bottom.1 * bottom.1;
        let top = (0.0, moist.cw * sigma * H0);
        let t = mul(top, (bottom.0 / norm, -bottom.1 / norm));
        let amplitude = (t.0 * t.0 + t.1 * t.1).sqrt();
        let mut worst = 0.0f64;
        for i in 0..N {
            let phase = k * i as f64 * DX;
            let exact = t.0 * phase.cos() - t.1 * phase.sin();
            worst = worst.max((f64::from(p[N / 3 * N + i]) - exact).abs());
        }
        assert!(worst < 0.01 * amplitude, "error {worst} of {amplitude}");
    }

    /// Upwind of a step of the coast at the scale of a cell, the rain does
    /// not ring: on the sea, the change of sign from one cell to the next
    /// is small next to the peak of the rain on the slope.
    #[test]
    fn a_step_of_the_coast_does_not_ring() {
        let moist = Moist::new(&air(None));
        let n = 256;
        let dx = 78_000.0;
        let mut h = vec![0.0f32; n * n];
        for j in 0..n {
            for i in n / 2..n {
                h[j * n + i] = 1500.0;
            }
        }
        let fft = Fft::new(n);
        let mut p = vec![0.0; n * n];
        rain(
            &fft,
            &h,
            dx,
            dx,
            (10.0, 0.0),
            &moist,
            &mut Scratch::default(),
            &mut p,
        );
        let row = &p[n / 2 * n..n / 2 * n + n];
        let peak = row.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
        // Over the sea up to the coast, the size of each alternation: two
        // changes from cell to cell of opposite sign.
        let ring = (n / 2 - 40..n / 2 - 2)
            .map(|i| {
                let (a, b) = (row[i + 1] - row[i], row[i + 2] - row[i + 1]);
                if a * b < 0.0 {
                    a.abs().min(b.abs())
                } else {
                    0.0
                }
            })
            .fold(0.0f32, f32::max);
        assert!(ring < 0.02 * peak, "ringing {ring} of the peak {peak}");
    }
}
