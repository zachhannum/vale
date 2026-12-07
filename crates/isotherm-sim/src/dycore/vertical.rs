//! The levels of the core and the vertical terms of Simmons and Burridge
//! (1981). Level `k` (0 at the top) lies between the half levels `k` and
//! `k + 1`, with `p = A + B ps` at a half level.

/// The gas constant and the specific heat of the air.
pub const R: f64 = 287.04;
pub const CP: f64 = 1004.64;
pub const KAPPA: f64 = R / CP;

/// The hybrid coefficients of the half levels.
#[derive(Clone, Debug)]
pub struct Levels {
    /// `A` at the half levels, in Pa.
    pub a: Vec<f64>,
    /// `B` at the half levels.
    pub b: Vec<f64>,
    /// The reference pressure of the levels.
    pub p_ref: f64,
}

/// The terms of one level of one column.
#[derive(Clone, Copy, Debug, Default)]
pub struct Terms {
    /// The pressure difference of the level.
    pub dp: f64,
    /// `ln(p_{k+1/2} / p_{k-1/2})`, and 0 at the top.
    pub lam: f64,
    /// `α_k`, and `ln 2` at the top.
    pub alpha: f64,
    /// The pressure of the upper half level.
    pub up: f64,
}

impl Levels {
    /// Levels `η` with `B = η^s` and `A = p_ref (η - η^s)`. `s = 1` is the
    /// pure σ coordinate.
    pub fn hybrid(eta: &[f64], p_ref: f64, s: f64) -> Levels {
        Levels {
            a: eta.iter().map(|&e| p_ref * (e - e.powf(s))).collect(),
            b: eta.iter().map(|&e| e.powf(s)).collect(),
            p_ref,
        }
    }

    pub fn sigma(eta: &[f64], p_ref: f64) -> Levels {
        Levels::hybrid(eta, p_ref, 1.0)
    }

    /// `l` levels of equal σ.
    pub fn equal_sigma(l: usize, p_ref: f64) -> Levels {
        let eta: Vec<f64> = (0..=l).map(|k| k as f64 / l as f64).collect();
        Levels::sigma(&eta, p_ref)
    }

    /// The half levels of the plan for 12 or 16 levels, as hybrid levels
    /// with `B = η^1.3`.
    pub fn plan(l: usize, p_ref: f64) -> Levels {
        Levels::hybrid(Levels::plan_eta(l), p_ref, 1.3)
    }

    /// The half levels `η` of the plan for 12 or 16 levels.
    pub fn plan_eta(l: usize) -> &'static [f64] {
        match l {
            12 => &[
                0.0, 0.015, 0.05, 0.10, 0.17, 0.26, 0.37, 0.50, 0.63, 0.76, 0.87, 0.95, 1.0,
            ],
            16 => &[
                0.0, 0.01, 0.03, 0.06, 0.10, 0.15, 0.21, 0.28, 0.36, 0.45, 0.55, 0.65, 0.74, 0.82,
                0.89, 0.95, 1.0,
            ],
            _ => panic!("no plan levels for {l} levels"),
        }
    }

    pub fn count(&self) -> usize {
        self.a.len() - 1
    }

    /// The pressure of the half level `k` (0 at the top, `L` at the ground).
    pub fn half(&self, k: usize, ps: f64) -> f64 {
        self.a[k] + self.b[k] * ps
    }

    /// `B_{k+1/2} - B_{k-1/2}`.
    pub fn delta_b(&self, k: usize) -> f64 {
        self.b[k + 1] - self.b[k]
    }

    /// `A_{k+1/2} B_{k-1/2} - A_{k-1/2} B_{k+1/2}`.
    pub fn c_coef(&self, k: usize) -> f64 {
        self.a[k + 1] * self.b[k] - self.a[k] * self.b[k + 1]
    }

    /// The terms of level `k` at the surface pressure `ps`.
    pub fn terms(&self, k: usize, ps: f64) -> Terms {
        let up = self.half(k, ps);
        let down = self.half(k + 1, ps);
        let dp = down - up;
        if k == 0 {
            return Terms {
                dp,
                lam: 0.0,
                alpha: std::f64::consts::LN_2,
                up,
            };
        }
        let lam = (down / up).ln();
        Terms {
            dp,
            lam,
            alpha: 1.0 - up / dp * lam,
            up,
        }
    }

    /// The lowest surface pressure for which every level has a positive
    /// mass. Below `p_ref (1 - 1/s)` the hybrid levels fold.
    pub fn minimum_surface_pressure(&self) -> f64 {
        let mut lowest: f64 = 0.0;
        for k in 0..self.count() {
            let (da, db) = (self.a[k + 1] - self.a[k], self.delta_b(k));
            if db > 0.0 {
                lowest = lowest.max(-da / db);
            }
        }
        lowest
    }

    /// The geopotential of the full levels of a column with the surface
    /// geopotential `phis` and the temperatures `t`, and the pressure terms.
    pub fn geopotential(&self, terms: &[Terms], t: &[f64], phis: f64, out: &mut [f64]) {
        let mut half = phis;
        for k in (0..self.count()).rev() {
            out[k] = half + terms[k].alpha * R * t[k];
            half += R * t[k] * terms[k].lam;
        }
    }

    /// `ω/p` of level `k`, from the mass divergences `m` of the levels, the
    /// sum of those above it, and `V·∇ps`.
    pub fn omega_over_p(&self, k: usize, tm: &Terms, above: f64, m_k: f64, vgs: f64) -> f64 {
        -(tm.lam * above + tm.alpha * m_k) / tm.dp
            + (self.delta_b(k) + self.c_coef(k) / tm.dp * tm.lam) / tm.dp * vgs
    }
}

/// The reference temperature of the pressure force, a function of the
/// pressure: `t0` at `p0`, then `T = t0 (p / p0)^c` up to the pressure
/// where it reaches `t_top`, then `t_top`. The core takes the geopotential
/// `Φ_r(p)` of the profile out of the geopotential of each level and
/// computes it exactly (Simmons and Chen 1991), so that a resting
/// atmosphere with this profile has no pressure force over orography.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Reference {
    pub t0: f64,
    pub p0: f64,
    /// `c = R Γ / g` for the lapse rate `Γ`.
    pub c: f64,
    pub t_top: f64,
}

impl Reference {
    pub fn isothermal(t: f64, p0: f64) -> Reference {
        Reference {
            t0: t,
            p0,
            c: 0.0,
            t_top: t,
        }
    }

    /// The profile with the lapse rate `lapse` in K/m up to `t_top`.
    pub fn lapse(t0: f64, p0: f64, lapse: f64, gravity: f64, t_top: f64) -> Reference {
        Reference {
            t0,
            p0,
            c: R * lapse / gravity,
            t_top: t_top.min(t0),
        }
    }

    /// `ln(p / p0)` at the top of the lapse, or `-∞`.
    fn x_top(&self) -> f64 {
        if self.c > 0.0 {
            (self.t_top / self.t0).ln() / self.c
        } else {
            f64::NEG_INFINITY
        }
    }

    /// The temperature at `ln p`.
    pub fn t(&self, ln_p: f64) -> f64 {
        let x = ln_p - self.p0.ln();
        if x <= self.x_top() {
            self.t_top
        } else {
            self.t0 * (self.c * x).exp()
        }
    }

    /// The geopotential above `p0` at `ln p`.
    pub fn phi(&self, ln_p: f64) -> f64 {
        let x = ln_p - self.p0.ln();
        let lapse = |x: f64| {
            if self.c > 0.0 {
                -R * self.t0 * (self.c * x).exp_m1() / self.c
            } else {
                -R * self.t0 * x
            }
        };
        let top = self.x_top();
        if x >= top {
            lapse(x)
        } else {
            lapse(top) - R * self.t_top * (x - top)
        }
    }
}

/// `ln p` of a full level from its terms: `ln p_{k+1/2} - α_k`, the pressure
/// at which the geopotential of [`Levels::geopotential`] is that of an
/// isothermal column.
pub fn ln_full(t: &Terms) -> f64 {
    (t.up + t.dp).ln() - t.alpha
}

/// The pressure force along an edge between the cells 1 and 2 of level `k`
/// without the geopotential, `-R T̄ δ(ln p)`, for the mean temperature and
/// the terms at the two cells, without the factor `1 / (d a)`. With the
/// difference of the geopotential of [`Levels::geopotential`], it cancels to
/// rounding in an isothermal column at rest.
pub fn pressure_force(t_mean: f64, a: &Terms, b: &Terms) -> f64 {
    -R * t_mean * (ln_full(b) - ln_full(a))
}
