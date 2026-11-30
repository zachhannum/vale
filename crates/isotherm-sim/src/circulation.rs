//! The circulation of tier 2: the sea-level pressure and the surface wind
//! from the temperature, and the wind-driven currents of the sea.

use std::f64::consts::PI;

use isotherm_fields::{Means, Output, Period};

use crate::grid::{Grid, Vector, add, cross, dot, normalize, scale, sub};
use crate::gyre::Gyres;
use crate::ocean::Water;
use crate::ops::{gradient, tangent_part};
use crate::{STEPS_PER_MONTH, Setup};

/// The bands of latitude of the zonal mean temperature, 5° each.
const BINS: usize = 36;
/// The sectors of longitude of the rising branch.
const SECTORS: usize = 36;
const SECTOR_DEG: f64 = 360.0 / SECTORS as f64;
/// The depth of the boundary layer of Lindzen and Nigam (1987), in m.
const BOUNDARY_LAYER_M: f64 = 1500.0;
/// The height of the tropopause of the Earth, in m.
const TROPOPAUSE_M: f64 = 15_000.0;
/// The scale height of the air of the Earth, `R T₀ / g₀`, in m.
const EARTH_SCALE_HEIGHT_M: f64 = 287.053 * 288.15 / 9.80665;
/// The amplitude of the pressure of the cells, as a share of the surface
/// pressure for each unit of `Δ_h`.
const AMPLITUDE: f64 = 0.03;
/// The friction rate of the surface wind over the sea, in 1/s. Land has
/// twice this rate.
pub const FRICTION_SEA: f64 = 1.5e-5;
/// The drag coefficient of the wind on the sea.
const DRAG: f64 = 1.3e-3;
/// The speed of the gusts about the mean wind of a month, in m/s.
const GUST: f64 = 5.0;
const WATER_DENSITY: f64 = 1025.0;
/// The specific heat of sea water, in J/(kg K).
const WATER_HEAT: f64 = 3990.0;
/// The depth of the thermocline, in m.
const THERMOCLINE_M: f64 = 500.0;
/// The latitude of the rate that limits the Ekman transport.
const EKMAN_LATITUDE_DEG: f64 = 5.0;
const MAX_SUBSTEPS: usize = 32;
/// The edge of the Hadley cell above which a planet is a slow rotator.
const SLOW_LATITUDE_DEG: f64 = 60.0;

/// The regime of the circulation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Regime {
    /// Three cells in each hemisphere: trade winds and westerlies.
    Fast,
    /// One Hadley cell from the equator to each pole.
    Slow,
    /// The same side always faces the star: a day-night circulation.
    Locked,
}

/// The f64 buffers of the circulation for each cell.
pub const F64_PER_CELL: usize = 19;

/// The pressure, the winds, and the currents of a run.
pub struct Circulation {
    regime: Regime,
    /// The edge of the Hadley cell and the latitude of the rising branch,
    /// in degrees.
    hadley_deg: f64,
    /// The latitude of the rising branch in each sector of longitude, in
    /// degrees.
    rising: [f64; SECTORS],
    /// `Δ_h`, the fractional difference of the temperature from the
    /// equator to the poles.
    contrast: f64,
    /// The amplitude `A` of the pressure of the cells, in Pa.
    amplitude: f64,
    /// The pressure for each kelvin of the sea-level temperature, in Pa/K.
    kappa: f64,
    /// The density of the air at the surface, in kg/m³.
    density: f64,
    /// `p_s + p_cell + κ T_ref − mean` of each cell, in Pa.
    base: Vec<f64>,
    pressure: Vec<f64>,
    wind: Vec<Vector>,
    scratch: Vec<Vector>,
    gyres: Gyres,
    current: Vec<Vector>,
    /// The velocity that carries the heat of the mixed layer, in m/s.
    heat: Vec<Vector>,
    /// The rate of the inflow of the heat of each edge of a sea cell, in
    /// 1/s.
    inflow: Vec<[f64; 4]>,
    substeps: usize,
    /// The temperature before a sub-step of the advection.
    old: Vec<f64>,
}

/// The unit vectors east and north at the unit vector `c`.
pub fn east_north(c: Vector) -> (Vector, Vector) {
    let e = cross([0.0, 0.0, 1.0], c);
    let east = if dot(e, e) > 1e-24 {
        normalize(e)
    } else {
        [0.0, 1.0, 0.0]
    };
    (east, cross(c, east))
}

/// `x` with `(friction + f k×) x = g`, at the unit vector `c`.
fn balance(g: Vector, c: Vector, friction: f64, f: f64) -> Vector {
    let d = friction * friction + f * f;
    scale(sub(scale(g, friction), scale(cross(c, g), f)), 1.0 / d)
}

/// A cosine step from `a` at `x = 0` to `b` at `x = 1`.
fn cosine(a: f64, b: f64, x: f64) -> f64 {
    a + (b - a) * 0.5 * (1.0 - (PI * x.clamp(0.0, 1.0)).cos())
}

/// The value at `x` of a profile of nodes in order of their position.
fn profile(nodes: &[(f64, f64)], x: f64) -> f64 {
    if x <= nodes[0].0 {
        return nodes[0].1;
    }
    for w in nodes.windows(2) {
        let ((x0, a), (x1, b)) = (w[0], w[1]);
        if x <= x1 {
            return cosine(a, b, (x - x0) / (x1 - x0).max(1e-9));
        }
    }
    nodes[nodes.len() - 1].1
}

impl Circulation {
    /// The circulation of a run whose first month starts from the
    /// sea-level temperature `temperature`, in K.
    pub fn new(grid: &Grid, setup: &Setup, temperature: &[f64]) -> Circulation {
        let n = grid.len();
        let zeros = || vec![0.0; n];
        let mut circulation = Circulation {
            regime: Regime::Fast,
            hadley_deg: 0.0,
            rising: [0.0; SECTORS],
            contrast: 0.0,
            amplitude: 0.0,
            kappa: 0.0,
            density: 0.0,
            base: zeros(),
            pressure: zeros(),
            wind: vec![[0.0; 3]; n],
            scratch: vec![[0.0; 3]; n],
            gyres: Gyres::new(grid, setup),
            current: vec![[0.0; 3]; n],
            heat: vec![[0.0; 3]; n],
            inflow: vec![[0.0; 4]; n],
            substeps: 1,
            old: zeros(),
        };
        circulation.set_pattern(grid, setup, temperature);
        circulation
    }

    /// The circulation of a run that continues `means`, with the
    /// streamfunction `psi` that the last month that ended solved. In the
    /// first month of the run, the pattern comes from the sea-level
    /// temperature `start` of the start of the run.
    pub fn resume(
        grid: &Grid,
        setup: &Setup,
        start: &[f64],
        means: &Means,
        psi: &[f64],
    ) -> Circulation {
        let mut circulation = Circulation::new(grid, setup, start);
        if let Some([t, east, north]) = last_month(means) {
            circulation.set_pattern(grid, setup, &sea_level(setup, &t));
            circulation.gyres.set_streamfunction(psi);
            circulation.update_currents(grid, setup, &east, &north, false);
        }
        circulation
    }

    /// Ends a month: sets the pattern of the pressure from the mean
    /// surface air temperature `t_c` of the month, in °C, and the currents
    /// from the mean wind of the month.
    pub fn month_end(
        &mut self,
        grid: &Grid,
        setup: &Setup,
        t_c: &[f64],
        east: &[f64],
        north: &[f64],
    ) {
        self.set_pattern(grid, setup, &sea_level(setup, t_c));
        self.update_currents(grid, setup, east, north, true);
    }

    /// Ends a month from the sums of the month in `means`, which must hold
    /// all of its steps.
    pub fn month_end_from(&mut self, grid: &Grid, setup: &Setup, means: &Means) {
        if let Some([t, east, north]) = partial_month(means) {
            self.month_end(grid, setup, &t, &east, &north);
        }
    }

    /// Sets the regime, the cells, and the base of the pressure from the
    /// sea-level temperature of each cell, in K.
    #[allow(clippy::needless_range_loop)]
    fn set_pattern(&mut self, grid: &Grid, setup: &Setup, temperature: &[f64]) {
        let n = grid.len();
        let ps = setup.atmosphere.surface_pressure_pa;
        let gas = setup.params.gas_constant;
        let g = setup.gravity;
        // Sums of the temperature and the area in bands of latitude, for
        // the whole circle and for each sector of longitude.
        let mut all = [[0.0; 2]; BINS];
        let mut sectors = vec![[[0.0; 2]; BINS]; SECTORS];
        let (mut eq, mut pole, mut total) = ([0.0; 2], [0.0; 2], [0.0; 2]);
        for (i, &t) in temperature.iter().enumerate().take(n) {
            let (lat, lon) = grid.lat_lon(i);
            let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
            let w = grid.area(i);
            let b = bin(lat);
            let k = sector(lon);
            for sums in [&mut all[b], &mut sectors[k][b], &mut total] {
                sums[0] += t * w;
                sums[1] += w;
            }
            if lat.abs() < 10.0 {
                eq[0] += t * w;
                eq[1] += w;
            } else if lat.abs() > 70.0 {
                pole[0] += t * w;
                pole[1] += w;
            }
        }
        let mean_t = total[0] / total[1];
        let zonal = fill(&all);
        // The rising branch of each sector: the warmest band, smoothed,
        // with a parabola through the three bands about it.
        let limit = setup.tilt_rad.to_degrees().abs().min(30.0);
        let rising: Vec<f64> = sectors
            .iter()
            .map(|sums| warmest(&fill(sums)).clamp(-limit, limit))
            .collect();
        for k in 0..SECTORS {
            let before = rising[(k + SECTORS - 1) % SECTORS];
            let after = rising[(k + 1) % SECTORS];
            self.rising[k] = (before + 2.0 * rising[k] + after) / 4.0;
        }
        let t_eq = if eq[1] > 0.0 { eq[0] / eq[1] } else { mean_t };
        let t_pole = if pole[1] > 0.0 {
            pole[0] / pole[1]
        } else {
            mean_t
        };
        self.contrast = ((t_eq - t_pole) / t_eq).max(0.01);
        let tropopause = TROPOPAUSE_M * gas * mean_t / g / EARTH_SCALE_HEIGHT_M;
        let rossby = g * tropopause * self.contrast / (setup.omega * setup.radius_m).powi(2);
        self.hadley_deg = (5.0 / 3.0 * rossby).sqrt().to_degrees();
        self.regime = if setup.locked {
            Regime::Locked
        } else if self.hadley_deg >= SLOW_LATITUDE_DEG {
            Regime::Slow
        } else {
            Regime::Fast
        };
        self.density = ps / (gas * mean_t);
        self.kappa = self.density * g * BOUNDARY_LAYER_M / mean_t;
        let amplitude = AMPLITUDE * ps * self.contrast;
        self.amplitude = amplitude;
        let mut sum = 0.0;
        for i in 0..n {
            let (lat, lon) = grid.lat_lon(i);
            let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
            let (cell, reference) = match self.regime {
                Regime::Locked => (0.0, mean_t),
                _ => {
                    let e = self.rising_at(lon);
                    (self.cell_pressure(lat, e, amplitude), zonal_at(&zonal, lat))
                }
            };
            self.base[i] = ps + cell + self.kappa * reference;
            sum += (self.base[i] - self.kappa * temperature[i] - ps) * grid.area(i);
        }
        let mean = sum / (4.0 * PI);
        for b in &mut self.base {
            *b -= mean;
        }
    }

    /// The latitude of the rising branch at a longitude, in degrees, linear
    /// between the centers of the sectors.
    fn rising_at(&self, lon: f64) -> f64 {
        let x = (lon + 180.0) / SECTOR_DEG - 0.5;
        let k = x.floor();
        let w = x - k;
        let k = k.rem_euclid(SECTORS as f64) as usize;
        self.rising[k] * (1.0 - w) + self.rising[(k + 1) % SECTORS] * w
    }

    /// The pressure of the cells at a latitude, with the rising branch at
    /// `e`, in degrees.
    fn cell_pressure(&self, lat: f64, e: f64, amplitude: f64) -> f64 {
        // The nodes of one hemisphere, in degrees from the equator toward
        // its pole. Each node moves toward the pole of the rising branch.
        let sign = if lat >= e { 1.0 } else { -1.0 };
        let at = |phi: f64| phi + sign * e * (1.0 - phi / 90.0);
        let x = sign * lat;
        match self.regime {
            Regime::Locked => 0.0,
            Regime::Slow => profile(&[(at(0.0), -amplitude), (90.0, amplitude)], x),
            Regime::Fast => {
                let h = self.hadley_deg.min(SLOW_LATITUDE_DEG);
                let f = (h + 90.0) / 2.0;
                let nodes = [
                    (at(0.0), -0.25 * amplitude),
                    (at(h), amplitude),
                    (at(f), -1.2 * amplitude),
                    (90.0, 0.3 * amplitude),
                ];
                profile(&nodes, x)
            }
        }
    }

    /// Sets the pressure and the wind of each cell from the surface air
    /// temperature, in K, brought to sea level with the lapse rate.
    #[allow(clippy::needless_range_loop)]
    pub fn diagnose(&mut self, grid: &Grid, setup: &Setup, temperature: &[f64]) {
        let a = setup.radius_m;
        for ((p, b), t) in self.pressure.iter_mut().zip(&self.base).zip(temperature) {
            *p = b - self.kappa * t;
        }
        gradient(grid, &self.pressure, &mut self.scratch);
        let ps = setup.atmosphere.surface_pressure_pa;
        let gas = setup.params.gas_constant;
        for i in 0..grid.len() {
            let c = grid.center(i);
            let grad = scale(tangent_part(self.scratch[i], c), 1.0 / a);
            let density = ps / (gas * temperature[i]);
            let friction = if setup.land[i] {
                2.0 * FRICTION_SEA
            } else {
                FRICTION_SEA
            };
            let f = 2.0 * setup.omega * c[2];
            self.wind[i] = balance(scale(grad, -1.0 / density), c, friction, f);
        }
    }

    /// Solves the currents of the sea from the mean wind of a month, east
    /// and north, in m/s.
    /// Sets the currents from the mean wind of a month, east and north,
    /// in m/s. With `solve`, first solves the streamfunction from the one
    /// of the month before.
    #[allow(clippy::needless_range_loop)]
    fn update_currents(
        &mut self,
        grid: &Grid,
        setup: &Setup,
        east: &[f64],
        north: &[f64],
        solve: bool,
    ) {
        let n = grid.len();
        let a = setup.radius_m;
        let omega = setup.omega;
        // The wind stress, in N/m², in `scratch`.
        for i in 0..n {
            let c = grid.center(i);
            let (e, nn) = east_north(c);
            let u = add(scale(e, east[i]), scale(nn, north[i]));
            let speed = (dot(u, u) + GUST * GUST).sqrt();
            self.scratch[i] = scale(u, self.density * DRAG * speed);
        }
        if solve {
            self.gyres.solve(grid, setup, &self.scratch);
        }
        // The transport of the gyres, then the velocity of the heat, in
        // `heat`.
        let heat = &mut self.heat;
        self.gyres.transport(grid, setup, heat);
        let depth = setup.params.ocean_capacity / (WATER_DENSITY * WATER_HEAT);
        let ekman_rate = 2.0 * omega.abs() * EKMAN_LATITUDE_DEG.to_radians().sin();
        for i in 0..n {
            if setup.land[i] {
                self.current[i] = [0.0; 3];
                heat[i] = [0.0; 3];
                continue;
            }
            let c = grid.center(i);
            let transport = heat[i];
            let tau = scale(self.scratch[i], 1.0 / WATER_DENSITY);
            let ekman = balance(tau, c, ekman_rate, 2.0 * omega * c[2]);
            self.current[i] = add(
                scale(transport, 1.0 / THERMOCLINE_M),
                scale(ekman, 1.0 / depth),
            );
            heat[i] = scale(transport, setup.params.current_heat / depth);
        }
        // The rates of the inflow through each edge.
        let mut worst: f64 = 0.0;
        for i in 0..n {
            self.inflow[i] = [0.0; 4];
            if setup.land[i] {
                continue;
            }
            let mut sum = 0.0;
            for (k, e) in grid.edges(i).iter().enumerate() {
                let j = e.neighbor as usize;
                if setup.land[j] {
                    continue;
                }
                let speed = dot(scale(add(heat[i], heat[j]), 0.5), e.normal);
                let rate = (-speed).max(0.0) * e.length / (grid.area(i) * a);
                self.inflow[i][k] = rate;
                sum += rate;
            }
            worst = worst.max(sum * setup.dt);
        }
        self.substeps = (worst.ceil() as usize).clamp(1, MAX_SUBSTEPS);
        let dt = setup.dt / self.substeps as f64;
        for row in &mut self.inflow {
            let sum: f64 = row.iter().sum::<f64>() * dt;
            if sum > 1.0 {
                for r in row.iter_mut() {
                    *r /= sum;
                }
            }
        }
    }

    /// Carries the temperature `t` of the open water with the currents for
    /// one step. `capacity` is the heat capacity of the open water, in
    /// J/(m² K). Adds the heat that flows into each frozen cell to `heat`,
    /// in W/m².
    #[allow(clippy::too_many_arguments)]
    pub fn advect(
        &mut self,
        grid: &Grid,
        water: &[Water],
        freezing_k: f64,
        capacity: f64,
        dt: f64,
        t: &mut [f64],
        heat: &mut [f64],
    ) {
        let n = grid.len();
        let h = dt / self.substeps as f64;
        for _ in 0..self.substeps {
            self.old.copy_from_slice(t);
            for i in 0..n {
                if water[i] == Water::Land {
                    continue;
                }
                let mut sum = 0.0;
                for (e, rate) in grid.edges(i).iter().zip(self.inflow[i]) {
                    if rate == 0.0 {
                        continue;
                    }
                    let j = e.neighbor as usize;
                    let value = match water[j] {
                        Water::Open => self.old[j],
                        Water::Frozen => freezing_k,
                        Water::Land => continue,
                    };
                    match water[i] {
                        Water::Open => sum += rate * (value - self.old[i]),
                        _ => sum += rate * (value - freezing_k),
                    }
                }
                if water[i] == Water::Open {
                    t[i] = self.old[i] + h * sum;
                } else {
                    heat[i] += sum * capacity / self.substeps as f64;
                }
            }
        }
    }

    pub fn regime(&self) -> Regime {
        self.regime
    }

    /// The pressure of the cells of the circulation at a latitude and a
    /// longitude, in degrees: the part of the pressure that does not come
    /// from the temperature, in Pa.
    pub fn cell_pressure_at(&self, lat_deg: f64, lon_deg: f64) -> f64 {
        self.cell_pressure(lat_deg, self.rising_at(lon_deg), self.amplitude)
    }

    /// The edge of the Hadley cell, in degrees.
    pub fn hadley_deg(&self) -> f64 {
        self.hadley_deg
    }

    /// The latitude of the rising branch at a longitude, in degrees.
    pub fn rising_deg(&self, lon_deg: f64) -> f64 {
        self.rising_at(lon_deg)
    }

    /// The sea-level pressure of each cell, in Pa.
    pub fn pressure(&self) -> &[f64] {
        &self.pressure
    }

    /// The surface wind of each cell, as a tangent vector in m/s.
    pub fn wind(&self) -> &[Vector] {
        &self.wind
    }

    /// The surface current of each cell, as a tangent vector in m/s.
    pub fn current(&self) -> &[Vector] {
        &self.current
    }

    /// The streamfunction of the transport, in m³/s.
    pub fn streamfunction(&self) -> &[f64] {
        self.gyres.streamfunction()
    }

    /// The rate of the inflow of heat through each edge of each cell, in
    /// 1/s, and the sub-steps of the advection.
    pub fn inflow(&self) -> (&[[f64; 4]], usize) {
        (&self.inflow, self.substeps)
    }

    /// The base of the pressure of each cell and the pressure for each
    /// kelvin: the pressure is `base − κ T`.
    pub fn base(&self) -> (&[f64], f64) {
        (&self.base, self.kappa)
    }

    /// The iterations of the last solve of the currents.
    pub fn iterations(&self) -> usize {
        self.gyres.iterations()
    }

    pub fn heap_bytes(&self) -> u64 {
        let f64s = [&self.base, &self.pressure, &self.old]
            .iter()
            .map(|v| v.capacity())
            .sum::<usize>();
        let vectors = self.wind.capacity()
            + self.scratch.capacity()
            + self.current.capacity()
            + self.heat.capacity();
        let rows = self.inflow.capacity();
        ((f64s + 3 * vectors + 4 * rows) * 8) as u64 + self.gyres.heap_bytes()
    }
}

/// The sea-level temperature, in K, from the surface air temperature, in
/// °C.
fn sea_level(setup: &Setup, t_c: &[f64]) -> Vec<f64> {
    t_c.iter()
        .zip(&setup.height_m)
        .map(|(t, z)| t + 273.15 + setup.lapse * z)
        .collect()
}

/// The zonal means of the bands, with an empty band filled from the
/// nearest bands that have cells.
fn fill(sums: &[[f64; 2]; BINS]) -> [f64; BINS] {
    let value = |b: usize| (sums[b][1] > 0.0).then(|| sums[b][0] / sums[b][1]);
    std::array::from_fn(|b| {
        value(b).unwrap_or_else(|| {
            (1..BINS)
                .find_map(|d| {
                    let lo = b.checked_sub(d).and_then(value);
                    let hi = (b + d < BINS).then(|| value(b + d)).flatten();
                    match (lo, hi) {
                        (Some(x), Some(y)) => Some((x + y) / 2.0),
                        (x, y) => x.or(y),
                    }
                })
                .unwrap_or(0.0)
        })
    })
}

/// The band of latitude of a latitude in degrees.
fn bin(lat: f64) -> usize {
    (((lat + 90.0) / 5.0) as usize).min(BINS - 1)
}

/// The sector of a longitude in degrees.
fn sector(lon: f64) -> usize {
    (((lon + 180.0) / SECTOR_DEG) as usize).min(SECTORS - 1)
}

/// The latitude of the warmest band, in degrees, after a 1-2-1 smoothing,
/// with a parabola through the three bands about it.
fn warmest(zonal: &[f64; BINS]) -> f64 {
    let smooth: [f64; BINS] = std::array::from_fn(|b| {
        let lo = zonal[b.saturating_sub(1)];
        let hi = zonal[(b + 1).min(BINS - 1)];
        (lo + 2.0 * zonal[b] + hi) / 4.0
    });
    let k = (0..BINS)
        .max_by(|&a, &b| smooth[a].total_cmp(&smooth[b]))
        .unwrap_or(BINS / 2);
    let mut lat = -87.5 + 5.0 * k as f64;
    if k > 0 && k + 1 < BINS {
        let (a, b, c) = (smooth[k - 1], smooth[k], smooth[k + 1]);
        let d = a - 2.0 * b + c;
        if d < 0.0 {
            lat += 5.0 * 0.5 * (a - c) / d;
        }
    }
    lat
}

/// The zonal mean at a latitude in degrees, linear between the centers of
/// the bands.
fn zonal_at(zonal: &[f64; BINS], lat: f64) -> f64 {
    let x = ((lat + 90.0) / 5.0 - 0.5).clamp(0.0, (BINS - 1) as f64);
    let k = (x as usize).min(BINS - 2);
    let w = x - k as f64;
    zonal[k] * (1.0 - w) + zonal[k + 1] * w
}

/// The temperature and the wind of the sums of `means`, if they hold a
/// whole month.
pub(crate) fn partial_month(means: &Means) -> Option<[Vec<f64>; 3]> {
    let p = means.partial();
    if p.count != STEPS_PER_MONTH {
        return None;
    }
    let k = f64::from(p.count);
    let at = |o: Output| -> Option<Vec<f64>> {
        let i = means.outputs().iter().position(|&x| x == o)?;
        // The f32 of the mean of a month, so a restored run, which reads
        // the closed month, gets the same values.
        Some(
            p.sums[i]
                .iter()
                .map(|s| f64::from((s / k) as f32))
                .collect(),
        )
    };
    Some([
        at(Output::Temperature)?,
        at(Output::WindEast)?,
        at(Output::WindNorth)?,
    ])
}

/// The temperature and the wind of the last month that ended in `means`.
pub(crate) fn last_month(means: &Means) -> Option<[Vec<f64>; 3]> {
    if let Some(month) = partial_month(means) {
        return Some(month);
    }
    // Empty sums are those of the month that the last step closed.
    let p = means.partial();
    let month = if p.count == 0 {
        p.month
    } else {
        (p.month + 11) % 12
    };
    let at = |o: Output| -> Option<Vec<f64>> {
        means.outputs().iter().position(|&x| x == o)?;
        let values = means.field(o).get(Period::Month(month))?;
        Some(values.iter().map(|&v| f64::from(v)).collect())
    };
    Some([
        at(Output::Temperature)?,
        at(Output::WindEast)?,
        at(Output::WindNorth)?,
    ])
}
