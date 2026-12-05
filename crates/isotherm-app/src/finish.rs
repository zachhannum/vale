//! Experiment: a diagnostic finishing step on a finer grid. It brings the
//! monthly temperature and precipitation of a coarse run to the grid `n`,
//! with the lapse-rate correction of `Fine`, and adds the orographic rain
//! of the linear model of Smith and Barstad (2004), on tiles with the mean
//! wind of each tile.

use std::time::Instant;

use isotherm_fields::{Field, Output};
use isotherm_sim::circulation::east_north;
use isotherm_sim::grid::dot;
use isotherm_sim::observations::{Reference, RunMeans, koppen, koppen_report, regions_report};
use isotherm_sim::{Fine, Grid, Params};
use isotherm_world::World;

/// The cells of the core of a tile, and of its margin on each side.
const CORE: usize = 32;
const PAD: usize = 16;
const TILE: usize = CORE + 2 * PAD;

/// The constants of the linear model: the times of conversion and of fall
/// (Smith and Barstad 2004 use 200 to 2000 s), the moist buoyancy frequency
/// (Smith and Barstad 2004, 0.005 to 0.01 1/s), and the environmental lapse
/// rate.
const TAU_S: f64 = 1000.0;
const N_MOIST: f64 = 0.005;
const GAMMA_ENV: f64 = 0.0065;

#[derive(Clone, Copy, Default)]
struct C {
    re: f64,
    im: f64,
}

impl C {
    fn mul(self, o: C) -> C {
        C {
            re: self.re * o.re - self.im * o.im,
            im: self.re * o.im + self.im * o.re,
        }
    }
    fn div(self, o: C) -> C {
        let d = o.re * o.re + o.im * o.im;
        C {
            re: (self.re * o.re + self.im * o.im) / d,
            im: (self.im * o.re - self.re * o.im) / d,
        }
    }
}

/// An in-place radix-2 FFT of `a`, inverse if `inverse`.
fn fft(a: &mut [C], inverse: bool) {
    let n = a.len();
    let mut j = 0;
    for i in 1..n {
        let mut bit = n >> 1;
        while j & bit != 0 {
            j ^= bit;
            bit >>= 1;
        }
        j |= bit;
        if i < j {
            a.swap(i, j);
        }
    }
    let mut len = 2;
    while len <= n {
        let ang = std::f64::consts::TAU / len as f64 * if inverse { 1.0 } else { -1.0 };
        let w = C {
            re: ang.cos(),
            im: ang.sin(),
        };
        for i in (0..n).step_by(len) {
            let mut wk = C { re: 1.0, im: 0.0 };
            for k in 0..len / 2 {
                let u = a[i + k];
                let v = a[i + k + len / 2].mul(wk);
                a[i + k] = C {
                    re: u.re + v.re,
                    im: u.im + v.im,
                };
                a[i + k + len / 2] = C {
                    re: u.re - v.re,
                    im: u.im - v.im,
                };
                wk = wk.mul(w);
            }
        }
        len <<= 1;
    }
    if inverse {
        for x in a.iter_mut() {
            x.re /= n as f64;
            x.im /= n as f64;
        }
    }
}

fn fft2(a: &mut [C], n: usize, inverse: bool) {
    for r in 0..n {
        fft(&mut a[r * n..(r + 1) * n], inverse);
    }
    let mut col = vec![C::default(); n];
    for c in 0..n {
        for r in 0..n {
            col[r] = a[r * n + c];
        }
        fft(&mut col, inverse);
        for r in 0..n {
            a[r * n + c] = col[r];
        }
    }
}

/// The saturation vapor density at `t_k`, in kg/m³ (Bolton 1980 for the
/// pressure).
fn vapor_density(t_k: f64) -> f64 {
    let tc = t_k - 273.15;
    let e = 611.2 * (17.67 * tc / (tc + 243.5)).exp();
    e / (461.5 * t_k)
}

/// The moist adiabatic lapse rate at `t_k` near the surface, in K/m.
fn moist_lapse(t_k: f64) -> f64 {
    let (g, cp, l, rd, eps) = (9.81, 1004.0, 2.5e6, 287.0, 0.622);
    let es = 611.2 * (17.67 * (t_k - 273.15) / (t_k - 29.65)).exp();
    let r = eps * es / (101325.0 - es);
    g * (1.0 + l * r / (rd * t_k)) / (cp + l * l * r * eps / (rd * t_k * t_k))
}

/// The orographic precipitation of Smith and Barstad (2004), Eq. 49, in
/// kg/(m² s), on a tile of `TILE`² cells of the spacing `dx` m with the
/// heights `h`, the wind `(u, v)` along the tile axes, and the surface
/// temperature `t_k`.
fn linear_rain(h: &[f64], dx: f64, u: f64, v: f64, t_k: f64) -> Vec<f64> {
    let n = TILE;
    let mut a: Vec<C> = h.iter().map(|&re| C { re, im: 0.0 }).collect();
    fft2(&mut a, n, false);
    let gm = moist_lapse(t_k);
    let cw = vapor_density(t_k) * gm / GAMMA_ENV;
    let hw = 461.5 * t_k * t_k / (2.5e6 * GAMMA_ENV);
    for r in 0..n {
        for c in 0..n {
            let fk = |i: usize| {
                let i = if i <= n / 2 {
                    i as f64
                } else {
                    i as f64 - n as f64
                };
                std::f64::consts::TAU * i / (n as f64 * dx)
            };
            let (k, l) = (fk(c), fk(r));
            let sigma = u * k + v * l;
            let idx = r * n + c;
            if sigma.abs() < 1e-12 {
                a[idx] = C::default();
                continue;
            }
            let k2 = k * k + l * l;
            let ratio = (N_MOIST * N_MOIST - sigma * sigma) / (sigma * sigma);
            // The vertical wavenumber: real and with the sign of sigma for
            // waves that propagate, imaginary for evanescent waves.
            let m = if ratio > 0.0 {
                C {
                    re: sigma.signum() * (ratio * k2).sqrt(),
                    im: 0.0,
                }
            } else {
                C {
                    re: 0.0,
                    im: (-ratio * k2).sqrt(),
                }
            };
            let num = C {
                re: 0.0,
                im: cw * sigma,
            }
            .mul(a[idx]);
            let d1 = C {
                re: 1.0 + m.im * hw,
                im: -m.re * hw,
            };
            let d2 = C {
                re: 1.0,
                im: sigma * TAU_S,
            };
            a[idx] = num.div(d1.mul(d2).mul(d2));
        }
    }
    fft2(&mut a, n, true);
    a.iter().map(|x| x.re).collect()
}

/// A field on the grid `n` from twelve monthly planes.
fn field(n: usize, months: [Vec<f32>; 12]) -> Field {
    let mut f = Field::new(n);
    let len = months[0].len();
    f.year = (0..len)
        .map(|i| months.iter().map(|m| m[i]).sum::<f32>() / 12.0)
        .collect();
    f.months = months;
    f.filled = [true; 12];
    f
}

/// The report of the finishing step at the grid `n` for the monthly fields
/// of a coarse run on `world`.
pub fn report(
    world: &World,
    coarse_n: usize,
    t: &Field,
    p: &Field,
    wind_east: &Field,
    wind_north: &Field,
    n: usize,
) -> Result<String, String> {
    let coarse = Grid::new(coarse_n);
    let fine_grid = Grid::new(n);
    let land = isotherm_sim::land_cells(world, &fine_grid);
    let height = isotherm_sim::cell_heights(world, &fine_grid);
    let lapse = Params::earth().lapse(world.planet.gravity);
    let reference = Reference::earth(n)?;
    let flat = Fine::new(world, &coarse, 0.0);
    let lapsed = Fine::new(world, &coarse, lapse);
    let len = fine_grid.len();
    // The nearest coarse cell of each fine cell.
    let parent: Vec<usize> = (0..len)
        .map(|i| {
            let d = fine_grid.center(i);
            (0..coarse.len())
                .max_by(|&a, &b| dot(coarse.center(a), d).total_cmp(&dot(coarse.center(b), d)))
                .unwrap()
        })
        .collect();
    let interp = |fine: &Fine, plane: &[f32], i: usize, h: f32| {
        fine.temperature_at_height(plane, fine_grid.center(i), h, land[i])
    };
    let start = Instant::now();
    let t_plain: [Vec<f32>; 12] = std::array::from_fn(|m| {
        (0..len)
            .map(|i| interp(&flat, &t.months[m], i, 0.0))
            .collect()
    });
    let t_lapse: [Vec<f32>; 12] = std::array::from_fn(|m| {
        (0..len)
            .map(|i| interp(&lapsed, &t.months[m], i, height[i] as f32))
            .collect()
    });
    let p_plain: [Vec<f32>; 12] = std::array::from_fn(|m| {
        (0..len)
            .map(|i| interp(&flat, &p.months[m], i, 0.0).max(0.0))
            .collect()
    });
    let interp_ms = start.elapsed().as_secs_f64() * 1000.0 / 12.0;
    // The orographic rain of each month, added to the plain rain.
    let start = Instant::now();
    let m_face = n;
    let tiles = m_face / CORE;
    let mut p_oro: [Vec<f32>; 12] = std::array::from_fn(|_| vec![0.0; len]);
    let mut p_oro_shift: [Vec<f32>; 12] = std::array::from_fn(|_| vec![0.0; len]);
    let we: [Vec<f32>; 12] = std::array::from_fn(|m| {
        (0..len)
            .map(|i| interp(&flat, &wind_east.months[m], i, 0.0))
            .collect()
    });
    let wn: [Vec<f32>; 12] = std::array::from_fn(|m| {
        (0..len)
            .map(|i| interp(&flat, &wind_north.months[m], i, 0.0))
            .collect()
    });
    let radius = world.planet.radius_m;
    for m in 0..12 {
        let mut lt = vec![0.0f64; len];
        for face in 0..6 {
            for ty in 0..tiles {
                for tx in 0..tiles {
                    let clamp = |v: isize| v.clamp(0, m_face as isize - 1) as usize;
                    let at = |x: usize, y: usize| {
                        let gx = clamp((tx * CORE) as isize + x as isize - PAD as isize);
                        let gy = clamp((ty * CORE) as isize + y as isize - PAD as isize);
                        fine_grid.index(face, gx, gy)
                    };
                    // The mean wind along the axes of the tile, the
                    // spacing, and the mean temperature of its core.
                    let (mut u, mut v, mut dx, mut tk, mut k) = (0.0, 0.0, 0.0, 0.0, 0.0);
                    for y in PAD..PAD + CORE {
                        for x in PAD..PAD + CORE {
                            let i = at(x, y);
                            let (ax, ay) = (at(x + 1, y), at(x, y + 1));
                            let (bx, by) = (at(x - 1, y), at(x, y - 1));
                            let sub = |a: usize, b: usize| {
                                let (ca, cb) = (fine_grid.center(a), fine_grid.center(b));
                                [ca[0] - cb[0], ca[1] - cb[1], ca[2] - cb[2]]
                            };
                            let norm = |w: [f64; 3]| {
                                let l = dot(w, w).sqrt().max(1e-12);
                                ([w[0] / l, w[1] / l, w[2] / l], l)
                            };
                            let (ex, lx) = norm(sub(ax, bx));
                            let (ey, _) = norm(sub(ay, by));
                            let (east, north) = east_north(fine_grid.center(i));
                            let w = [
                                f64::from(we[m][i]) * east[0] + f64::from(wn[m][i]) * north[0],
                                f64::from(we[m][i]) * east[1] + f64::from(wn[m][i]) * north[1],
                                f64::from(we[m][i]) * east[2] + f64::from(wn[m][i]) * north[2],
                            ];
                            u += dot(w, ex);
                            v += dot(w, ey);
                            dx += lx * radius / 2.0;
                            tk += f64::from(t.months[m][parent[i]]) + 273.15;
                            k += 1.0;
                        }
                    }
                    let (u, v, dx, tk) = (u / k, v / k, dx / k, tk / k);
                    let mut h = vec![0.0; TILE * TILE];
                    for y in 0..TILE {
                        for x in 0..TILE {
                            let i = at(x, y);
                            let taper = |q: usize| {
                                let e = q.min(TILE - 1 - q) as f64;
                                if e >= PAD as f64 {
                                    1.0
                                } else {
                                    0.5 - 0.5
                                        * (std::f64::consts::PI * (e + 0.5) / PAD as f64).cos()
                                }
                            };
                            let hh = if land[i] { height[i].max(0.0) } else { 0.0 };
                            h[y * TILE + x] = hh * taper(x) * taper(y);
                        }
                    }
                    let rain = linear_rain(&h, dx, u, v, tk);
                    for y in PAD..PAD + CORE {
                        for x in PAD..PAD + CORE {
                            lt[at(x, y)] = rain[y * TILE + x] * 86400.0;
                        }
                    }
                }
            }
        }
        // The mean of the linear rain over the fine cells of each coarse
        // cell, to keep the budget of the coarse cell in the shifted form.
        let mut sum = vec![0.0; coarse.len()];
        let mut cnt = vec![0.0; coarse.len()];
        for i in 0..len {
            sum[parent[i]] += lt[i];
            cnt[parent[i]] += 1.0;
        }
        for i in 0..len {
            let base = f64::from(p_plain[m][i]);
            p_oro[m][i] = (base + lt[i]).max(0.0) as f32;
            let mean = sum[parent[i]] / cnt[parent[i]];
            p_oro_shift[m][i] = (base + lt[i] - mean).max(0.0) as f32;
        }
    }
    let oro_ms = start.elapsed().as_secs_f64() * 1000.0 / 12.0;
    let variants = [
        ("plain", &t_plain, &p_plain),
        ("lapse", &t_lapse, &p_plain),
        ("lapse + LT rain", &t_lapse, &p_oro),
        ("lapse + LT rain, coarse mean kept", &t_lapse, &p_oro_shift),
    ];
    let mut out = vec![format!(
        "Finishing step at {n}: interpolation {interp_ms:.0} ms per month, linear rain {oro_ms:.0} ms per month"
    )];
    let fine = Fine::new(world, &fine_grid, lapse);
    for (name, tm, pm) in variants {
        let tf = field(n, tm.clone());
        let pf = field(n, pm.clone());
        let run = RunMeans {
            grid: &fine_grid,
            land: &land,
            height_m: &height,
            fields: vec![(Output::Temperature, &tf), (Output::Precipitation, &pf)],
            radius_m: radius,
            fine: Some(&fine),
        };
        out.push(format!("== {name}"));
        let score = koppen(&run, &reference)?;
        out.push(
            koppen_report(&score)
                .lines()
                .take(2)
                .collect::<Vec<_>>()
                .join("\n"),
        );
        out.push(regions_report(&run, &reference)?);
    }
    Ok(out.join("\n"))
}
