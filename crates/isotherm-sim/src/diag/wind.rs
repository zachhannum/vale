//! The sea-level pressure and the surface wind of each month, from the
//! temperature. The tropical trough lies at the warmest latitude of each
//! longitude (Kang et al. 2008). The subtropical highs lie at the edge of
//! the Hadley cell of Held (2000), and move with the seasonal shift of
//! the zonal-mean heating (Lindzen and Hou 1988). Air that is warm for its latitude has low
//! pressure (Lindzen and Nigam 1987). The wind balances the pressure
//! gradient, the Coriolis force, and a linear friction.

use super::{Planet, Tune};
use crate::grid::{Vector, add, dot, scale};
use crate::solver::Solver;

/// The gas constant of dry air, in J/(kg K).
const DRY_GAS: f64 = 287.0;

/// Smooths fields on the sphere with `(1 − L² ∇²) x = b`.
pub struct Smoother {
    solver: Solver,
    ones: Vec<f64>,
}

impl Smoother {
    pub fn new(p: &Planet) -> Smoother {
        Smoother {
            solver: Solver::new(&p.grid),
            ones: vec![1.0; p.len()],
        }
    }

    /// `b` smoothed over the length `length_m`.
    pub fn smooth(&mut self, p: &Planet, b: &[f64], length_m: f64) -> Vec<f64> {
        let c = (length_m / p.setup.radius_m).powi(2);
        let mut x = vec![0.0; b.len()];
        self.solver
            .solve(&p.grid, &self.ones, c, &self.ones, b, &mut x);
        x
    }
}

/// The pressure and the wind of one month.
pub struct Month {
    /// The sea-level pressure, in hPa.
    pub pressure: Vec<f64>,
    /// The surface wind, in m/s, east and north.
    pub east: Vec<f64>,
    pub north: Vec<f64>,
    /// The part of the surface wind across the isobars, in m/s.
    pub cross_east: Vec<f64>,
    pub cross_north: Vec<f64>,
    /// The part across the isobars of the inflow of the dry heat lows, in
    /// m/s.
    pub shallow_east: Vec<f64>,
    pub shallow_north: Vec<f64>,
    /// The latitude of the tropical trough of each cell, in radians.
    pub trough: Vec<f64>,
    /// The latitudes of the northern and southern subtropical highs, in
    /// radians.
    pub highs: [f64; 2],
}

const LON_BINS: usize = 72;
const LAT_BINS: usize = 40;
/// The tropical trough lies within this latitude, in degrees.
const TROUGH_MAX_DEG: f64 = 40.0;

fn lon_bin(lon: f64) -> usize {
    let x = (lon + std::f64::consts::PI) / std::f64::consts::TAU;
    ((x * LON_BINS as f64) as usize).min(LON_BINS - 1)
}

/// The latitude of the warmest air of each band of longitude, smoothed
/// along the longitude, in radians.
fn trough_latitudes(p: &Planet, t: &[f64]) -> [f64; LON_BINS] {
    let mut sum = vec![[0.0f64; 2]; LON_BINS * LAT_BINS];
    let areas = p.grid.areas();
    for i in 0..p.len() {
        let (lat, lon) = p.grid.lat_lon(i);
        let d = lat.to_degrees();
        if d.abs() >= TROUGH_MAX_DEG {
            continue;
        }
        let row = (((d + TROUGH_MAX_DEG) / (2.0 * TROUGH_MAX_DEG)) * LAT_BINS as f64) as usize;
        let k = lon_bin(lon) * LAT_BINS + row.min(LAT_BINS - 1);
        sum[k][0] += t[i] * areas[i];
        sum[k][1] += areas[i];
    }
    let mut raw = [0.0; LON_BINS];
    for (b, r) in raw.iter_mut().enumerate() {
        let col = &sum[b * LAT_BINS..(b + 1) * LAT_BINS];
        let mut best = (f64::MIN, 0.0);
        for (row, s) in col.iter().enumerate() {
            if s[1] > 0.0 {
                let v = s[0] / s[1];
                if v > best.0 {
                    let lat = -TROUGH_MAX_DEG
                        + (row as f64 + 0.5) * 2.0 * TROUGH_MAX_DEG / LAT_BINS as f64;
                    best = (v, lat);
                }
            }
        }
        *r = best.1.to_radians();
    }
    // A running mean over 30° of longitude.
    const HALF: isize = 3;
    std::array::from_fn(|b| {
        let mut s = 0.0;
        for k in -HALF..=HALF {
            s += raw[(b as isize + k).rem_euclid(LON_BINS as isize) as usize];
        }
        s / (2 * HALF + 1) as f64
    })
}

/// The zonal means of `x` in bands of 2° of latitude, linear in the
/// latitude between the centers of the bands, so that the gradient of the
/// result has no steps.
pub fn zonal(p: &Planet, x: &[f64]) -> Vec<f64> {
    zonal_smooth(p, x, 0.0)
}

/// The zonal means of `x` as in [`zonal`], with a running mean over
/// `half_m` to each side, in m.
pub fn zonal_smooth(p: &Planet, x: &[f64], half_m: f64) -> Vec<f64> {
    let profile = Profile::new(p, x, half_m);
    (0..p.len()).map(|i| profile.at(p.lat[i])).collect()
}

/// The zonal means of a field in bands of 2° of latitude.
pub struct Profile {
    means: Vec<f64>,
}

impl Profile {
    const BANDS: usize = 90;
    const WIDTH: f64 = 180.0 / Self::BANDS as f64;

    /// The zonal means of `x`, with a running mean over `half_m` to each
    /// side, in m.
    pub fn new(p: &Planet, x: &[f64], half_m: f64) -> Profile {
        let bands = Self::BANDS;
        let mut s = vec![[0.0f64; 2]; bands];
        let areas = p.grid.areas();
        for i in 0..p.len() {
            let b = (((p.lat[i].to_degrees() + 90.0) / Self::WIDTH) as usize).min(bands - 1);
            s[b][0] += x[i] * areas[i];
            s[b][1] += areas[i];
        }
        // Fill the bands with no cell from their nearest neighbors.
        let mut means: Vec<Option<f64>> = s
            .iter()
            .map(|v| (v[1] > 0.0).then(|| v[0] / v[1]))
            .collect();
        while means.iter().any(Option::is_none) && means.iter().any(Option::is_some) {
            let last = means.clone();
            for b in 0..bands {
                if last[b].is_none() {
                    let below = b.checked_sub(1).and_then(|k| last[k]);
                    let above = last.get(b + 1).copied().flatten();
                    means[b] = below.or(above);
                }
            }
        }
        let mut means: Vec<f64> = means.into_iter().map(|v| v.unwrap_or(0.0)).collect();
        // A band narrower than a cell holds the cells of only some
        // longitudes, so the mean runs over at least half a cell to each
        // side.
        let spacing = (4.0 * std::f64::consts::PI / p.len() as f64).sqrt();
        let half = (half_m / p.setup.radius_m).max(0.5 * spacing).to_degrees() / Self::WIDTH;
        if half >= 0.5 {
            let k = half.round() as isize;
            let raw = means.clone();
            for (b, m) in means.iter_mut().enumerate() {
                let (mut sum, mut n) = (0.0, 0.0);
                for d in -k..=k {
                    let j = b as isize + d;
                    if (0..bands as isize).contains(&j) {
                        sum += raw[j as usize];
                        n += 1.0;
                    }
                }
                *m = sum / n;
            }
        }
        Profile { means }
    }

    /// The value at the latitude `lat`, in radians, linear between the
    /// centers of the bands.
    pub fn at(&self, lat: f64) -> f64 {
        let last = Self::BANDS - 1;
        let y = (lat.to_degrees() + 90.0) / Self::WIDTH - 0.5;
        let b0 = (y.floor().max(0.0) as usize).min(last);
        let b1 = (b0 + 1).min(last);
        let s = (y - b0 as f64).clamp(0.0, 1.0);
        self.means[b0] + s * (self.means[b1] - self.means[b0])
    }

    /// The latitude of the warm crest between `lo` and `hi`: the mean
    /// latitude of the bands within `band` of the largest value, weighted
    /// by their excess over that level, in radians.
    pub fn crest_between(&self, lo: f64, hi: f64, band: f64) -> f64 {
        let top = self.max_between(lo, hi);
        let (mut sum, mut weight) = (0.0, 0.0);
        for b in 0..Self::BANDS {
            let lat = (-90.0 + (b as f64 + 0.5) * Self::WIDTH).to_radians();
            if lat > lo && lat < hi {
                let w = (self.means[b] - (top - band)).max(0.0);
                sum += w * lat;
                weight += w;
            }
        }
        if weight > 0.0 {
            sum / weight
        } else {
            0.5 * (lo + hi)
        }
    }

    /// The largest value between the latitudes `lo` and `hi`.
    pub fn max_between(&self, lo: f64, hi: f64) -> f64 {
        (0..Self::BANDS)
            .filter(|&b| {
                let lat = (-90.0 + (b as f64 + 0.5) * Self::WIDTH).to_radians();
                lat > lo && lat < hi
            })
            .map(|b| self.means[b])
            .fold(f64::MIN, f64::max)
    }
}

/// A smooth curve through the knots `(latitude, value)`, sorted by
/// latitude, with a cosine between each pair.
fn knots(x: f64, k: &[(f64, f64)]) -> f64 {
    if x <= k[0].0 {
        return k[0].1;
    }
    for w in k.windows(2) {
        let ((x0, y0), (x1, y1)) = (w[0], w[1]);
        if x <= x1 {
            let s = if x1 > x0 { (x - x0) / (x1 - x0) } else { 1.0 };
            let s = 0.5 - 0.5 * (std::f64::consts::PI * s).cos();
            return y0 + s * (y1 - y0);
        }
    }
    k[k.len() - 1].1
}

/// The yearly latitude of the edge of the Hadley cells, in radians: where
/// the wind of a ring that keeps its angular momentum becomes
/// baroclinically unstable (Held 2000).
pub fn hadley_edge(p: &Planet, tune: &Tune) -> f64 {
    let s = &p.setup;
    let dry = s.gravity / s.params.cp;
    let (omega, a) = (s.omega, s.radius_m);
    let stability = (dry - s.lapse) * tune.tropopause_m / tune.scale_temperature_k;
    (tune.hadley_scale
        * (s.gravity * tune.tropopause_m * stability / (omega * omega * a * a)).powf(0.25))
    .min(1.2)
}

/// The Rossby radius of deformation at 45°, `N H / f`, in m.
pub fn rossby_radius(p: &Planet, tune: &Tune) -> f64 {
    let s = &p.setup;
    let scale_height = DRY_GAS * tune.scale_temperature_k / s.gravity;
    tune.buoyancy * scale_height / (2.0 * s.omega.abs() * (45f64).to_radians().sin())
}

/// The pressure and the wind of month `m` from the surface air temperature
/// `t`, in K, at sea level, the yearly mean `t_year`, and the dryness of
/// the ground, `1 − E/E_p`.
pub fn month(
    p: &Planet,
    tune: &Tune,
    smoother: &mut Smoother,
    sea_share: &[f64],
    friction: &[f64],
    drag: &[f64],
    barrier: &[Barrier],
    t: &[f64],
    t_year: &[f64],
    dryness: &[f64],
    surface_t: &[f64],
    surface_q: &[f64],
) -> Month {
    let s = &p.setup;
    let cells = p.len();
    // The warmth of the air above each cell at the dry lapse rate.
    let dry = s.gravity / s.params.cp;
    let theta: Vec<f64> = (0..cells)
        .map(|i| t[i] + (dry - tune.surface_lapse) * s.height_m[i])
        .collect();
    let rossby = rossby_radius(p, tune);
    let smooth_t = smoother.smooth(p, &theta, rossby);
    let troughs = trough_latitudes(p, &smooth_t);
    let profile_t = Profile::new(p, &smooth_t, 0.0);
    let zonal_t: Vec<f64> = (0..cells).map(|i| profile_t.at(p.lat[i])).collect();
    let theta_year: Vec<f64> = (0..cells)
        .map(|i| t_year[i] + (dry - tune.surface_lapse) * s.height_m[i])
        .collect();
    let profile_year = Profile::new(p, &smoother.smooth(p, &theta_year, rossby), 0.0);
    // The contrast of each hemisphere from the warmest band to the pole.
    let contrast = |z: &[f64]| -> [f64; 2] {
        let mut warm = f64::MIN;
        let mut pole = [[0.0f64; 2]; 2];
        let areas = p.grid.areas();
        for i in 0..cells {
            warm = warm.max(z[i]);
            if p.lat[i].abs() > 60f64.to_radians() {
                let h = usize::from(p.lat[i] < 0.0);
                pole[h][0] += z[i] * areas[i];
                pole[h][1] += areas[i];
            }
        }
        [0, 1].map(|h| ((warm - pole[h][0] / pole[h][1]) / warm).max(0.0))
    };
    let month_c = contrast(&zonal_t);
    // The edge of a Hadley cell is where the wind of a ring that keeps its
    // angular momentum becomes baroclinically unstable (Held 2000):
    // `φ = (g H Δv / (Ω a)²)^(1/4)`, with the gross static stability
    // `Δv = (g/c_p − Γ) H / θ0`. The edge depends on the stability, not on
    // the contrast to the pole, so both hemispheres have the same width.
    let edge = hadley_edge(p, tune);
    // The edges move with the seasonal shift of the crest of the zonal-mean
    // heating (Lindzen and Hou 1988). The yearly offset of the crest comes
    // from the heat transport of the sea and leaves the yearly edges
    // symmetric (Marshall et al. 2014).
    let crest = |pr: &Profile| pr.crest_between(-0.7, 0.7, 1.0);
    let shift = tune.hadley_shift * (crest(&profile_t) - crest(&profile_year));
    let max_lat = 80f64.to_radians();
    let highs = [(shift + edge).min(max_lat), (shift - edge).max(-max_lat)];
    // The subpolar lows stay at the yearly latitude: the storm tracks move
    // little through the year (Trenberth 1991).
    let ferrel = tune.ferrel_deg.to_radians();
    let lows = [
        (edge + ferrel).min(max_lat + 0.1),
        (-edge - ferrel).max(-max_lat - 0.1),
    ];
    // The depth of the subpolar lows grows with the share of sea in their
    // belt.
    let belt_sea = |h: usize| -> f64 {
        let (lo, hi) = if h == 0 {
            (lows[0] - 0.15, lows[0] + 0.15)
        } else {
            (lows[1] - 0.15, lows[1] + 0.15)
        };
        let mut sum = [0.0; 2];
        for i in 0..cells {
            if p.lat[i] > lo && p.lat[i] < hi {
                sum[0] += if s.land[i] { 0.0 } else { p.grid.area(i) };
                sum[1] += p.grid.area(i);
            }
        }
        if sum[1] > 0.0 { sum[0] / sum[1] } else { 1.0 }
    };
    let low_depth = [0, 1].map(|h| tune.low_hpa * belt_sea(h).powf(tune.low_sea_power));
    // The belts follow the contrast of each hemisphere in proportion. So
    // the summer hemisphere gives air to the winter one: the zonal-mean
    // pressure north of the equator less that south of it is about 5 hPa in
    // January and −1 hPa in July (ERA5).
    let strength = [0, 1].map(|h| (month_c[h] / tune.reference_contrast).max(0.0));
    // The storm tracks keep most of their strength through the year
    // (Trenberth 1991), so the depth of a subpolar low follows a blend of
    // the contrast of the month and of the year.
    let year_c = contrast(
        &(0..cells)
            .map(|i| profile_year.at(p.lat[i]))
            .collect::<Vec<_>>(),
    );
    let low_strength = [0, 1].map(|h| {
        let c = (1.0 - tune.low_year_share) * month_c[h] + tune.low_year_share * year_c[h];
        (c / tune.reference_contrast)
            .max(0.0)
            .powf(tune.low_contrast_power)
    });
    let gamma = tune.thermal_hpa_per_k;
    let edge_t = highs.map(|h| profile_t.at(h));
    let warmest = profile_t.max_between(highs[1], highs[0]);
    let mut pressure = vec![0.0; cells];
    let mut trough = vec![0.0; cells];
    let sea_mean = zonal(p, sea_share);
    for i in 0..cells {
        let (lat, lon) = p.grid.lat_lon(i);
        trough[i] = troughs[lon_bin(lon)];
        // The storm tracks and their mean lows lie over the sea (Hoskins
        // and Valdes 1990): the low keeps its zonal mean and follows the
        // share of sea.
        let over_sea = if sea_mean[i] > 0.05 {
            sea_share[i] / sea_mean[i]
        } else {
            1.0
        };
        let k = [
            (-std::f64::consts::FRAC_PI_2, tune.polar_hpa * strength[1]),
            (lows[1], -low_depth[1] * low_strength[1] * over_sea),
            (highs[1], tune.high_hpa * strength[1]),
            (highs[0], tune.high_hpa * strength[0]),
            (lows[0], -low_depth[0] * low_strength[0] * over_sea),
            (std::f64::consts::FRAC_PI_2, tune.polar_hpa * strength[0]),
        ];
        let mut v = if lat > highs[1] && lat < highs[0] {
            // Between the highs, the pressure follows the temperature of
            // the boundary layer (Lindzen and Nigam 1987), with a linear
            // part that meets the highs.
            let s = (lat - highs[1]) / (highs[0] - highs[1]);
            let edge = |h: usize| tune.high_hpa * strength[h] + gamma * (edge_t[h] - warmest);
            edge(1) + s * (edge(0) - edge(1)) - gamma * (zonal_t[i] - warmest)
        } else {
            knots(lat, &k)
        };
        // The subtropical highs over the sea.
        let h = usize::from(lat < 0.0);
        let d = (lat - highs[h]) / tune.high_width_deg.to_radians();
        if d.abs() < 1.0 {
            let shape = (std::f64::consts::FRAC_PI_2 * d).cos().powi(2);
            v += tune.ocean_high_hpa * shape * (sea_share[i] - sea_mean[i]) * strength[h];
        }
        pressure[i] = v;
    }
    // Thermal lows and highs.
    let raw = std::env::var("DIAG_RAWT").is_ok();
    let base: Vec<f64> = if std::env::var("DIAG_RAWT").as_deref() == Ok("t") {
        t.to_vec()
    } else {
        theta.clone()
    };
    let zonal_raw = zonal(p, &base);
    let mut thermal = vec![0.0; cells];
    let mut dry_low = vec![0.0; cells];
    for i in 0..cells {
        let anomaly = if raw {
            base[i] - zonal_raw[i]
        } else {
            smooth_t[i] - zonal_t[i]
        };
        let tc = t[i] - tune.surface_lapse * s.height_m[i] - 273.15;
        let mut k = tune.thermal_hpa_per_k;
        if s.land[i] {
            if anomaly > 0.0 {
                let heat = ((tc - 15.0) / 20.0).clamp(0.0, 1.0);
                k *= heat * (1.0 + tune.heat_low_boost);
                // The heat low of hot ground is the deep dry mixed layer.
                dry_low[i] = -k * dryness[i] * anomaly;
            } else if tc < -25.0 {
                k *= 1.0 + tune.cold_high_boost;
            }
        }
        thermal[i] = -k * anomaly;
    }
    // Deep convection holds the troposphere on the moist adiabat of the
    // surface air (convective quasi-equilibrium: Arakawa and Schubert 1974;
    // Emanuel et al. 1994). Where the air of a cell rises warmer than the
    // free air of the tropics, the warmth fills the troposphere above it.
    // This holds in the tropics, between the subtropical highs. Poleward
    // of them the eddies set the temperature of the free air.
    // The warmth projects onto the lowest baroclinic mode, `T' = T_m
    // sin(π z / H)`, whose surface pressure is `−ρ g H T_m / (π T0)`
    // (Gill 1982, section 6.11).
    if surface_q[0].is_finite() && std::env::var("DIAG_NODEEP").is_err() {
        let mode: Vec<f64> = (0..cells)
            .map(|i| {
                parcel_mode(
                    surface_t[i],
                    surface_q[i],
                    s.height_m[i],
                    s.atmosphere.surface_pressure_pa * s.air_mass[i],
                    tune.tropopause_m,
                    s.gravity,
                )
            })
            .collect();
        // Weak temperature gradients hold the free troposphere of the
        // tropics at the moist adiabat of the convecting sea (Sobel and
        // Bretherton 2000), where the sea is warmer than 27.5 °C (Graham and
        // Barnett 1987). A parcel warmer than that warms the air above it.
        let mut sum = [0.0f64; 2];
        let mut warmest = f64::MIN;
        for i in 0..cells {
            if s.land[i] || p.lat[i] <= highs[1] || p.lat[i] >= highs[0] {
                continue;
            }
            warmest = warmest.max(mode[i]);
            if t[i] > 273.15 + 27.5 {
                sum[0] += mode[i] * p.grid.area(i);
                sum[1] += p.grid.area(i);
            }
        }
        let reference = if sum[1] > 0.0 {
            sum[0] / sum[1]
        } else {
            warmest
        };
        let warm: Vec<f64> = (0..cells)
            .map(|i| {
                if p.lat[i] > highs[1] && p.lat[i] < highs[0] {
                    (mode[i] - reference).max(0.0)
                } else {
                    0.0
                }
            })
            .collect();
        // Gravity waves spread the warmth of the free air over the Rossby
        // radius (Bretherton and Smolarkiewicz 1989).
        let warm = if std::env::var("DIAG_DEEPLOCAL").is_ok() {
            warm
        } else {
            smoother.smooth(p, &warm, rossby)
        };
        // The mass of the air stays: the whole planet makes up the low.
        let areas = p.grid.areas();
        let mean = (0..cells).map(|i| warm[i] * areas[i]).sum::<f64>() / areas.iter().sum::<f64>();
        let zw = if std::env::var("DIAG_DEEPZ").is_ok() {
            zonal(p, &warm)
        } else {
            vec![mean; cells]
        };
        let per_k = s.air_density * s.gravity * tune.tropopause_m
            / (std::f64::consts::PI * tune.scale_temperature_k)
            / 100.0;
        let shallow = std::env::var("DIAG_NODEEPDRY").is_err();
        for i in 0..cells {
            thermal[i] -= per_k * (warm[i] - zw[i]);
            // Over dry ground the inflow of the deep low also rises and
            // returns within the deep dry mixed layer, as that of the heat
            // low does, and converges no water.
            if shallow && s.land[i] {
                dry_low[i] -= dryness[i] * per_k * warm[i];
            }
        }
    }
    let old = std::env::var("DIAG_OLDP").is_ok();
    let thermal = if old {
        smoother.smooth(p, &thermal, rossby)
    } else {
        gill(p, tune, friction, &thermal)
    };
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let call = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if let Ok(b) = std::env::var("DIAG_PCOMP") {
        let v: Vec<f64> = b.split(',').map(|x| x.parse().unwrap()).collect();
        if call == v[0] as usize || v[0] < 0.0 {
            let mut lat = v[1];
            while lat < v[2] {
                let mut sum = [0.0f64; 7];
                for i in 0..cells {
                    let (la, lo) = p.grid.lat_lon(i);
                    let (la, lo) = (la.to_degrees(), lo.to_degrees());
                    if !s.land[i] || la < lat || la >= lat + 3.0 || lo < v[3] || lo > v[4] {
                        continue;
                    }
                    let tc = t[i] - tune.surface_lapse * s.height_m[i] - 273.15;
                    for (a, b) in sum.iter_mut().zip([
                        pressure[i],
                        thermal[i],
                        smooth_t[i] - zonal_t[i],
                        theta[i] - zonal_t[i],
                        tc,
                        dryness[i],
                        1.0,
                    ]) {
                        *a += b;
                    }
                }
                let n = sum[6].max(1.0);
                eprintln!(
                    "pcomp {call} {lat:.0}: zonal {:.2} thermal {:.2} anom {:.2} raw {:.2} tc {:.1} dry {:.2} n {n}",
                    sum[0] / n,
                    sum[1] / n,
                    sum[2] / n,
                    sum[3] / n,
                    sum[4] / n,
                    sum[5] / n
                );
                lat += 3.0;
            }
        }
    }
    for i in 0..cells {
        pressure[i] += thermal[i];
    }
    let friction = &drag_friction(p, tune, &pressure, friction, drag);
    let (east, north, cross_east, cross_north) = winds(p, tune, &pressure, friction, barrier);
    // The inflow of a dry heat low rises and returns within the mixed layer,
    // which is well mixed in its humidity, so it converges no water (Rácz
    // and Smith 1999; Parker et al. 2005).
    let dry_low = if old {
        smoother.smooth(p, &dry_low, rossby)
    } else {
        gill(p, tune, friction, &dry_low)
    };
    let (_, _, shallow_east, shallow_north) = winds(p, tune, &dry_low, friction, barrier);
    if std::env::var("DIAG_HIGHS").is_ok() {
        eprintln!(
            "highs crest {:.1} trough {:.1} highs {:.1} {:.1} lows {:.1} {:.1} width {:.1} {:.1}",
            crest(&profile_t).to_degrees(),
            crest(&profile_year).to_degrees(),
            highs[0].to_degrees(),
            highs[1].to_degrees(),
            lows[0].to_degrees(),
            lows[1].to_degrees(),
            edge.to_degrees(),
            shift.to_degrees()
        );
    }
    Month {
        pressure: pressure
            .iter()
            .map(|v| v + s.atmosphere.surface_pressure_pa / 100.0)
            .collect(),
        east,
        north,
        cross_east,
        cross_north,
        shallow_east,
        shallow_north,
        trough,
        highs,
    }
}

/// The amplitude `T_m` of the lowest baroclinic mode, `(2/H) ∫ T' sin(π z
/// / H) dz`, of the temperature of a parcel of surface air at the
/// temperature `t`, in K, and the humidity `q`, at the height `h` and the
/// pressure `pa`, that rises along the dry adiabat to its condensation
/// level and along the pseudo-adiabat above it. `T'` is the departure from
/// a fixed profile, so only the differences between cells have meaning.
pub fn parcel_mode(t: f64, q: f64, h: f64, pa: f64, top: f64, g: f64) -> f64 {
    const CP: f64 = 1004.0;
    const RD: f64 = 287.0;
    const L: f64 = 2.5e6;
    let reference = |z: f64| 288.15 - 6.5e-3 * z;
    let steps = 60;
    let dz = (top - h).max(0.0) / steps as f64;
    let (mut temp, mut pres) = (t, pa);
    let mut sum = 0.0;
    let below = t - reference(h);
    // The column below the surface keeps the departure of the surface.
    let n = 40;
    for k in 0..n {
        let z = h * (k as f64 + 0.5) / n as f64;
        sum += below * (std::f64::consts::PI * z / top).sin() * h / n as f64;
    }
    for k in 0..steps {
        let z = h + (k as f64 + 0.5) * dz;
        let (qs, _) = crate::model::saturation(temp, pres);
        let lapse = if q >= qs {
            g * (1.0 + L * qs / (RD * temp)) / (CP + L * L * qs * 0.622 / (RD * temp * temp))
        } else {
            g / CP
        };
        let half = temp - 0.5 * lapse * dz;
        sum += (half - reference(z)) * (std::f64::consts::PI * z / top).sin() * dz;
        temp -= lapse * dz;
        pres *= (-g * dz / (RD * half)).exp();
    }
    2.0 * sum / top
}

/// The steady response of the lowest baroclinic mode to the pressure
/// `p_eq`, in hPa, that the heating of each cell would give alone (Gill
/// 1980). The layer relaxes to `p_eq` at the rate `ε` and moves with the
/// winds of friction and rotation of `winds`, `u = (−r ∇p + f k × ∇p) /
/// (ρ (r² + f²))`. Its mass converges at the speed of gravity waves `c`:
/// `ε (p − p_eq) = −ρ c² ∇·u`. As Gill, `ε = r`. The mode of a troposphere
/// of uniform stability moves at `c = N H / π` (Gill 1982, section 6.11).
/// The response spreads over `c / √(r² + f²)`, and the change of `f`
/// with latitude moves it west.
pub fn gill(p: &Planet, tune: &Tune, friction: &[f64], p_eq: &[f64]) -> Vec<f64> {
    use std::sync::Mutex;
    static CACHE: Mutex<Option<(usize, u64, crate::sparse_lu::SparseLu)>> = Mutex::new(None);
    let s = &p.setup;
    let cells = p.len();
    let key = friction
        .iter()
        .map(|v| v.to_bits())
        .fold(0u64, |a, b| a.rotate_left(5) ^ b);
    let mut cache = CACHE.lock().unwrap();
    if !matches!(&*cache, Some((n, k, _)) if *n == cells && *k == key) {
        let c = tune.buoyancy * tune.tropopause_m / std::f64::consts::PI;
        let r2 = s.radius_m * s.radius_m;
        let coef = |i: usize| {
            let f = 2.0 * s.omega * p.lat[i].sin();
            let r = friction[i];
            (r / (r * r + f * f), f, r)
        };
        let rows: Vec<Vec<(u32, f64)>> = (0..cells)
            .map(|i| {
                let (bi, f, r) = coef(i);
                let scale = c * c / r;
                // The change of `f / (r² + f²)` to the north, per m.
                let beta = 2.0 * s.omega * p.lat[i].cos() / s.radius_m;
                let ay = (r * r - f * f) / (r * r + f * f).powi(2) * beta;
                let area = p.grid.area(i);
                let mut row = vec![(i as u32, 1.0)];
                for (e, w) in p.grid.edges(i).iter().zip(p.grid.lsq(i)) {
                    let j = e.neighbor as usize;
                    let b = 0.5 * (bi + coef(j).0);
                    let d = scale * b * e.length / (e.distance * area * r2);
                    // −∇·(b ∇p) and + a_y ∂p/∂x.
                    let x = scale * ay * dot(*w, p.east[i]) / s.radius_m;
                    row[0].1 += d - x;
                    row.push((j as u32, -d + x));
                }
                row
            })
            .collect();
        let points: Vec<[f64; 3]> = (0..cells).map(|i| p.grid.center(i)).collect();
        let lu = crate::sparse_lu::SparseLu::new(rows, points, u64::MAX).expect("gill");
        *cache = Some((cells, key, lu));
    }
    let lu = &cache.as_ref().unwrap().2;
    let mut x = p_eq.to_vec();
    let mut work = vec![0.0; cells];
    lu.solve(&mut x, &mut work);
    x
}

/// The friction of each cell, in 1/s. A change of the friction converges
/// or diverges the air, and the pressure adjusts to spread the convergence
/// over the Rossby radius (Gill 1982, chapter 7). So the friction follows
/// the share of land within the Rossby radius.
pub fn friction(p: &Planet, tune: &Tune, smoother: &mut Smoother) -> Vec<f64> {
    let land: Vec<f64> = p
        .setup
        .land
        .iter()
        .map(|&l| if l { 1.0 } else { 0.0 })
        .collect();
    let share = smoother.smooth(p, &land, rossby_radius(p, tune));
    share
        .iter()
        .map(|l| tune.friction_sea + l * (tune.friction_land - tune.friction_sea))
        .collect()
}

/// The mountain step that blocks the low air of a cell.
#[derive(Clone, Copy, Default)]
pub struct Barrier {
    /// The unit normal from the cell toward the step, east and north.
    pub normal: [f64; 2],
    /// The height of the step, in m.
    pub step_m: f64,
    /// The share of the full blocking that reaches the cell.
    pub weight: f64,
}

/// The mountain step that blocks the low air of each cell. Stable air below
/// the dividing streamline at `Δh − U/N` cannot climb a step of height `Δh`
/// (Sheppard 1956; Smith 1979). The blocking reaches upstream over the
/// deformation radius `N Δh / f` (Pierrehumbert and Wyman 1985), here
/// `N Δh / √(f² + r²)` with the friction `r`, as the spread of the Gill
/// response. Each cell takes the face of the step nearest in units of that
/// radius, on the low side of the face.
pub fn barriers(p: &Planet, tune: &Tune, friction: &[f64]) -> Vec<Barrier> {
    let s = &p.setup;
    let cells = p.len();
    let mut out = vec![Barrier::default(); cells];
    if tune.barrier_reach <= 0.0 {
        return out;
    }
    // The faces of the steps: the midpoint, the normal uphill and the height.
    let mut faces = Vec::new();
    for i in 0..cells {
        for e in p.grid.edges(i) {
            let j = e.neighbor as usize;
            let step = s.height_m[j] - s.height_m[i];
            if step > 100.0 {
                let c = add(p.grid.center(i), p.grid.center(j));
                let c = scale(c, 1.0 / dot(c, c).sqrt());
                let f = 2.0 * s.omega * p.lat[i].sin();
                let reach = tune.barrier_reach * tune.buoyancy * step / friction[i].hypot(f);
                faces.push((c, e.normal, step, reach));
            }
        }
    }
    for i in 0..cells {
        let ci = p.grid.center(i);
        let mut best = 0.0;
        for &(c, n, step, reach) in &faces {
            let d = add(ci, scale(c, -1.0));
            // The cell must lie on the low side of the face.
            if dot(d, n) >= 0.0 {
                continue;
            }
            let dist = dot(ci, c).clamp(-1.0, 1.0).acos() * s.radius_m;
            let w = (-dist / reach).exp();
            if w > best {
                let (nx, ny) = (dot(n, p.east[i]), dot(n, p.north[i]));
                let len = nx.hypot(ny);
                if len > 0.0 {
                    best = w;
                    out[i] = Barrier {
                        normal: [nx / len, ny / len],
                        step_m: step,
                        weight: w,
                    };
                }
            }
        }
    }
    out
}

/// The surface wind of the pressure anomaly `p_hpa` with the friction of
/// each cell. Where a mountain step blocks the air that flows toward it,
/// the flow along the step balances the pressure gradient along the step
/// with the friction, and the pressure that piles up against the step
/// balances the Coriolis force: `u_s = −(∂p/∂s) / (ρ r)`.
pub fn winds(
    p: &Planet,
    tune: &Tune,
    p_hpa: &[f64],
    friction: &[f64],
    barrier: &[Barrier],
) -> (Vec<f64>, Vec<f64>, Vec<f64>, Vec<f64>) {
    let s = &p.setup;
    let cells = p.len();
    let pa: Vec<f64> = p_hpa.iter().map(|v| v * 100.0).collect();
    let mut grad = vec![[0.0; 3]; cells];
    crate::ops::gradient(&p.grid, &pa, &mut grad);
    let rho = s.air_density;
    let mut east = vec![0.0; cells];
    let mut north = vec![0.0; cells];
    let mut cross_east = vec![0.0; cells];
    let mut cross_north = vec![0.0; cells];
    for i in 0..cells {
        let g: Vector = grad[i];
        let px = dot(g, p.east[i]) / s.radius_m;
        let py = dot(g, p.north[i]) / s.radius_m;
        let f = 2.0 * s.omega * p.lat[i].sin();
        let r = friction[i];
        let det = rho * (r * r + f * f);
        east[i] = tune.surface_wind * (-r * px - f * py) / det;
        north[i] = tune.surface_wind * (f * px - r * py) / det;
        // The part across the isobars, toward low pressure.
        cross_east[i] = tune.surface_wind * (-r * px) / det;
        cross_north[i] = tune.surface_wind * (-r * py) / det;
        let b = barrier[i];
        let speed = east[i].hypot(north[i]);
        let toward = east[i] * b.normal[0] + north[i] * b.normal[1];
        if b.weight > 0.0 && toward > 0.0 {
            // The share of the air below the dividing streamline, times the
            // share of the flow that heads into the step.
            let froude = toward / (tune.buoyancy * b.step_m);
            let share = b.weight * (1.0 - froude).max(0.0) * toward / speed;
            let (sx, sy) = (-b.normal[1], b.normal[0]);
            let along = tune.surface_wind * -(px * sx + py * sy) / (rho * r);
            let (we, wn) = (along * sx, along * sy);
            east[i] += share * (we - east[i]);
            north[i] += share * (wn - north[i]);
            cross_east[i] += share * (we - cross_east[i]);
            cross_north[i] += share * (wn - cross_north[i]);
        }
    }
    (east, north, cross_east, cross_north)
}

/// The share of the wind at the height `top` that the neutral log profile
/// over the roughness length `z0` has at the height `z` (Stull 1988,
/// section 9.7).
fn log_share(z: f64, top: f64, z0: f64) -> f64 {
    ((z / z0).ln() / (top / z0).ln()).clamp(0.0, 1.0)
}

/// The ratio of the 10 m wind of a land cell to the 10 m wind of the sea
/// for the same wind of the friction layer. The layer wind falls on the
/// log profile of the land roughness to the blending height, and the 10 m
/// wind is the open-terrain wind below it, as ERA5 defines it (ECMWF IFS
/// Cy41r2, part IV, section 3.10). The sea follows the same profile from
/// the top of the layer.
pub fn land_ratio(tune: &Tune) -> f64 {
    let land = log_share(tune.blend_m, tune.layer_m, tune.roughness_land_m)
        * log_share(10.0, tune.blend_m, tune.roughness_open_m);
    land / log_share(10.0, tune.layer_m, tune.roughness_sea_m)
}

/// The turbulent orographic form drag of each land cell, as the
/// dimensionless coefficient `C` of the drag `C |U| U / h` on the friction
/// layer of depth `h` and wind `U` (Beljaars, Brown, and Wood 2004; ECMWF
/// IFS Cy41r2, part IV, equations 3.57 to 3.59). The drag of each height is
/// `α β C_md C_corr 2.109 exp(−(z/1500)^1.5) a₂ z^−1.2 |U(z)| U(z)`, with
/// the wind of the log profile. The spectrum of the heights below the grid
/// is `a₁ k^n₁` between 2 and 10 km, and its structure function at the lag
/// `L` of adjacent texels is `D(L) = 2 a₁ L^(−n₁−1) J`, with
/// `J = ∫ x^n₁ (1 − cos x) dx = −Γ(n₁ + 1) cos(π (−n₁ − 1) / 2)`.
pub fn form_drag(p: &Planet, tune: &Tune) -> Vec<f64> {
    // The constants of IFS Cy41r2, equation 3.58. α = 35 is tuned in that
    // model (12 from large-eddy simulations).
    const ALPHA: f64 = 35.0;
    const C_MD: f64 = 0.005;
    const C_CORR: f64 = 0.6;
    const N1: f64 = -1.9;
    const N2: f64 = -2.8;
    const K1: f64 = 0.003;
    // −Γ(−0.9) cos(0.45 π), with Γ(−0.9) = Γ(0.1) / (−0.9).
    const J: f64 = 9.513_507_7 / 0.9 * 0.156_434_5;
    let s = &p.setup;
    // ∫ exp(−(z/1500)^1.5) z^−1.2 (U(z)/U)² dz from z₀, on a log scale.
    let z0 = tune.roughness_land_m;
    let steps = 400;
    let (lo, hi) = (z0.ln(), 2e4f64.ln());
    let integral: f64 = (0..steps)
        .map(|k| {
            let z = (lo + (k as f64 + 0.5) * (hi - lo) / steps as f64).exp();
            let u = log_share(z, tune.layer_m, z0);
            (-(z / 1500.0).powf(1.5)).exp() * z.powf(-1.2) * u * u * z * (hi - lo) / steps as f64
        })
        .sum();
    let lag = s.texel_m;
    (0..p.len())
        .map(|i| {
            if !s.land[i] {
                return 0.0;
            }
            let a1 = s.texel_diff2_m2[i] / (2.0 * lag.powf(-N1 - 1.0) * J);
            let a2 = a1 * K1.powf(N1 - N2);
            ALPHA * C_MD * C_CORR * 2.109 * a2 * integral
        })
        .collect()
}

/// The friction of each cell, in 1/s, with the form drag `drag` of the
/// wind of the pressure anomaly `p_hpa`. The layer speed `U` solves
/// `U = |∇p| / (ρ √(r² + f²))` with `r = r₀ + C U / h`, by bisection.
pub fn drag_friction(
    p: &Planet,
    tune: &Tune,
    p_hpa: &[f64],
    friction: &[f64],
    drag: &[f64],
) -> Vec<f64> {
    let s = &p.setup;
    let pa: Vec<f64> = p_hpa.iter().map(|v| v * 100.0).collect();
    let mut grad = vec![[0.0; 3]; p.len()];
    crate::ops::gradient(&p.grid, &pa, &mut grad);
    (0..p.len())
        .map(|i| {
            let r0 = friction[i];
            if drag[i] <= 0.0 {
                return r0;
            }
            let force = dot(grad[i], grad[i]).sqrt() / s.radius_m / s.air_density;
            let f = 2.0 * s.omega * p.lat[i].sin();
            let c = drag[i] / tune.layer_m;
            let (mut lo, mut hi) = (0.0, force / r0.hypot(f));
            for _ in 0..40 {
                let u = 0.5 * (lo + hi);
                if force / (r0 + c * u).hypot(f) > u {
                    lo = u;
                } else {
                    hi = u;
                }
            }
            r0 + c * 0.5 * (lo + hi)
        })
        .collect()
}
