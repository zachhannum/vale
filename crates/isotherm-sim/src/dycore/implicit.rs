//! The linear gravity-wave operator of the semi-implicit step about a
//! resting isothermal atmosphere, and its split into vertical modes.
//!
//! `G = Γ T + R T_r ps / p_r` is the geopotential of the linear terms, with
//! `Γ = R γ`. The matrix `B = Γ τ + (R T_r / p_r) 1 δp_rᵀ` takes the divergence of the
//! levels to the change of `G`. `B = E Λ E⁻¹`, and each mode `m` has one
//! Helmholtz problem `g - (βΔt)² λ_m 𝓛 g = r`.

use crate::dycore::vertical::{KAPPA, Levels, R};

/// The surface pressure of the reference state as a share of the reference
/// pressure of the levels, over ground that rises above [`HIGH_GROUND`].
/// There the surface pressure is far below the reference, and a reference at
/// the mean sea level pressure makes the step unstable, at any step length;
/// the IFS takes 800 hPa (Simmons, Hoskins and Burridge 1978).
pub const SURFACE_SHARE: f64 = 0.8;

/// The geopotential of the ground, in m²/s², above which the reference
/// surface pressure is [`SURFACE_SHARE`] of the reference pressure.
pub const HIGH_GROUND: f64 = 1.0e4;

/// The matrices of the reference state.
#[derive(Clone, Debug)]
pub struct Implicit {
    pub l: usize,
    pub t_ref: f64,
    pub p_ref: f64,
    /// The mass of the levels at `ps = p_r`.
    pub dp_ref: Vec<f64>,
    /// `Γ = R γ`: the geopotential of level `k` for a unit temperature at
    /// level `j`.
    pub gamma: Vec<f64>,
    /// `τ`: the heating of level `k` for a unit divergence at level `j`.
    pub tau: Vec<f64>,
    /// `B`.
    pub b: Vec<f64>,
    /// The eigenvalues `λ_m` of `B`, from the largest.
    pub lambda: Vec<f64>,
    /// `E` and `E⁻¹`, row major. Column `m` of `E` is the mode `m`.
    pub e: Vec<f64>,
    pub e_inv: Vec<f64>,
    /// The largest difference of `W^{1/2} B W^{-1/2}` from its transpose,
    /// relative to its largest entry.
    pub asymmetry: f64,
}

impl Implicit {
    /// The reference state of a core over the ground with the geopotentials
    /// `phis`: `T_r` and the surface pressure [`SURFACE_SHARE`] of `p_ref` of
    /// the levels over high ground, else `p_ref`.
    pub fn new(levels: &Levels, t_ref: f64, phis: &[f64]) -> Implicit {
        let high = phis.iter().any(|&p| p > HIGH_GROUND);
        let share = if high { SURFACE_SHARE } else { 1.0 };
        Implicit::with_surface(levels, t_ref, share * levels.p_ref)
    }

    /// The reference state with the surface pressure `p_ref`.
    pub fn with_surface(levels: &Levels, t_ref: f64, p_ref: f64) -> Implicit {
        let l = levels.count();
        let terms: Vec<_> = (0..l).map(|k| levels.terms(k, p_ref)).collect();
        let dp_ref: Vec<f64> = terms.iter().map(|t| t.dp).collect();
        let mut gamma = vec![0.0; l * l];
        let mut tau = vec![0.0; l * l];
        let mut phi = vec![0.0; l];
        for j in 0..l {
            let mut t = vec![0.0; l];
            t[j] = 1.0;
            levels.geopotential(&terms, &t, 0.0, &mut phi);
            for k in 0..l {
                gamma[k * l + j] = phi[k];
            }
            // A unit divergence at level `j` has the mass divergence `δp_j`.
            for k in 0..l {
                let above = if j < k { dp_ref[j] } else { 0.0 };
                let m_k = if j == k { dp_ref[j] } else { 0.0 };
                let w = levels.omega_over_p(k, &terms[k], above, m_k, 0.0);
                tau[k * l + j] = -KAPPA * t_ref * w;
            }
        }
        let mut b = vec![0.0; l * l];
        for k in 0..l {
            for j in 0..l {
                let mut s = 0.0;
                for m in 0..l {
                    s += gamma[k * l + m] * tau[m * l + j];
                }
                b[k * l + j] = s + R * t_ref / p_ref * dp_ref[j];
            }
        }
        // S = W^{1/2} B W^{-1/2} is symmetric.
        let w: Vec<f64> = dp_ref.iter().map(|d| d.sqrt()).collect();
        let mut s = vec![0.0; l * l];
        for k in 0..l {
            for j in 0..l {
                s[k * l + j] = w[k] * b[k * l + j] / w[j];
            }
        }
        let scale = s.iter().fold(0.0_f64, |m, x| m.max(x.abs()));
        let mut asymmetry = 0.0_f64;
        for k in 0..l {
            for j in 0..l {
                asymmetry = asymmetry.max((s[k * l + j] - s[j * l + k]).abs() / scale);
            }
        }
        for k in 0..l {
            for j in 0..k {
                let m = 0.5 * (s[k * l + j] + s[j * l + k]);
                s[k * l + j] = m;
                s[j * l + k] = m;
            }
        }
        let (values, vectors) = jacobi(&mut s, l);
        let mut order: Vec<usize> = (0..l).collect();
        order.sort_by(|&a, &b| values[b].total_cmp(&values[a]));
        let lambda: Vec<f64> = order.iter().map(|&m| values[m]).collect();
        let mut e = vec![0.0; l * l];
        let mut e_inv = vec![0.0; l * l];
        for (m, &src) in order.iter().enumerate() {
            for k in 0..l {
                let q = vectors[k * l + src];
                e[k * l + m] = q / w[k];
                e_inv[m * l + k] = q * w[k];
            }
        }
        Implicit {
            l,
            t_ref,
            p_ref,
            dp_ref,
            gamma,
            tau,
            b,
            lambda,
            e,
            e_inv,
            asymmetry,
        }
    }

    /// The speeds `√λ_m` of the gravity waves of the modes, in m/s, from
    /// the fastest.
    pub fn speeds(&self) -> Vec<f64> {
        self.lambda.iter().map(|l| l.max(0.0).sqrt()).collect()
    }
}

/// The eigenvalues and the eigenvectors (in the columns, row major) of a
/// symmetric matrix by the cyclic Jacobi method (Golub and Van Loan 2013,
/// section 8.5). The input is destroyed.
pub fn jacobi(a: &mut [f64], n: usize) -> (Vec<f64>, Vec<f64>) {
    let mut v = vec![0.0; n * n];
    for i in 0..n {
        v[i * n + i] = 1.0;
    }
    for _sweep in 0..100 {
        let mut off = 0.0;
        for p in 0..n {
            for q in p + 1..n {
                off += a[p * n + q] * a[p * n + q];
            }
        }
        let diag: f64 = (0..n).map(|i| a[i * n + i] * a[i * n + i]).sum();
        if off <= 1e-30 * diag {
            break;
        }
        for p in 0..n {
            for q in p + 1..n {
                let apq = a[p * n + q];
                if apq == 0.0 {
                    continue;
                }
                let theta = (a[q * n + q] - a[p * n + p]) / (2.0 * apq);
                let t = theta.signum() / (theta.abs() + (theta * theta + 1.0).sqrt());
                let t = if theta == 0.0 { 1.0 } else { t };
                let c = 1.0 / (t * t + 1.0).sqrt();
                let s = t * c;
                for k in 0..n {
                    let (akp, akq) = (a[k * n + p], a[k * n + q]);
                    a[k * n + p] = c * akp - s * akq;
                    a[k * n + q] = s * akp + c * akq;
                }
                for k in 0..n {
                    let (apk, aqk) = (a[p * n + k], a[q * n + k]);
                    a[p * n + k] = c * apk - s * aqk;
                    a[q * n + k] = s * apk + c * aqk;
                }
                for k in 0..n {
                    let (vkp, vkq) = (v[k * n + p], v[k * n + q]);
                    v[k * n + p] = c * vkp - s * vkq;
                    v[k * n + q] = s * vkp + c * vkq;
                }
            }
        }
    }
    ((0..n).map(|i| a[i * n + i]).collect(), v)
}
