//! The wind-driven currents of the sea of tier 2, from the surface wind of
//! the air.

use isotherm_fields::{Means, Output, Period};

use crate::grid::{Grid, Vector, add, cross, dot, normalize, scale, sub};
use crate::gyre::Gyres;
use crate::ocean::Water;
use crate::{STEPS_PER_MONTH, Setup};

/// The drag coefficient of the wind on the sea.
const DRAG: f64 = 1.3e-3;
/// The speed of the gusts about the mean wind of a month, in m/s.
const GUST: f64 = 5.0;
const WATER_DENSITY: f64 = 1025.0;
/// The specific heat of sea water, in J/(kg K).
const WATER_HEAT: f64 = 3990.0;
/// The depth of the thermocline, in m.
const THERMOCLINE_M: f64 = 500.0;
/// The rate of the linear drag of the Ekman layer, ε, in 1/s, of Codron
/// (2012, Sect. 5.1). It limits the Ekman transport near the equator.
const EKMAN_DAMPING_DEFAULT: f64 = 1e-5;

/// R6 loop: ISOTHERM_EKD=ε overrides the drag of the Ekman layer, in 1/s.
/// Zebiak and Cane (1987) use (2 days)⁻¹ in the surface layer.
fn ekman_damping() -> f64 {
    static V: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *V.get_or_init(|| {
        std::env::var("ISOTHERM_EKD")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(EKMAN_DAMPING_DEFAULT)
    })
}
/// The factor β of the Ekman current at the depth of the drogues of 15 m,
/// in 1/√s, and its angle to the stress, of Ralph and Niiler (1999).
const DROGUE_FACTOR: f64 = 0.065;
const DROGUE_ANGLE_DEG: f64 = 55.0;
const MAX_SUBSTEPS: usize = 128;
/// The f64 buffers of the circulation for each cell.
pub const F64_PER_CELL: usize = 30;

/// The currents of a run.
pub struct Circulation {
    /// The density of the air at the surface, in kg/m³.
    density: f64,
    scratch: Vec<Vector>,
    gyres: Gyres,
    current: Vec<Vector>,
    /// The transport of the gyres out of each cell through each edge, in
    /// m³/s.
    transport: Vec<[f64; 4]>,
    /// The rate of the inflow of the heat of each edge of a sea cell, in
    /// 1/s.
    inflow: Vec<[f64; 4]>,
    /// The rate of the upwelling into the surface layer of each sea cell,
    /// in 1/s of the surface layer. It acts on the deep temperature minus
    /// the surface temperature.
    upwelling: Vec<f64>,
    /// The rate of the inflow of the return flow into the deep layer of
    /// each sea cell through each edge, in 1/s of the deep layer.
    deep_inflow: Vec<[f64; 4]>,
    /// The rate of the downwelling into the deep layer of each sea cell, in
    /// 1/s of the deep layer. It acts on the surface temperature minus the
    /// deep temperature.
    downwelling: Vec<f64>,
    /// The heat capacity of the deep layer, in J/(m² K).
    deep_capacity: f64,
    /// The Ekman transport of each cell, in m²/s.
    ekman: Vec<Vector>,
    /// The Ekman transport out of each cell through each edge, as a rate of
    /// the mixed layer in 1/s.
    ekman_flow: Vec<[f64; 4]>,
    /// The rate of the change of the own temperature of each cell, in 1/s,
    /// whose product with a sub-step must stay at most 1.
    stability: Vec<f64>,
    substeps: usize,
    /// The temperatures before a sub-step of the advection.
    old: Vec<f64>,
    old_deep: Vec<f64>,
    /// O1 loop: the sum of the surface temperature of each cell in the
    /// month, the monthly means of the last 12 months, and their lowest.
    month_sum: Vec<f64>,
    month_count: usize,
    monthly: Vec<[f64; 12]>,
    month_index: usize,
    winter: Vec<f64>,
    demon: bool,
    deep_gyre: bool,
    stable_sink: bool,
    /// O1 loop: the sea-level temperature of the last month, in K.
    sea_t: Vec<f64>,
    /// O1 loop: the friction ε of the thermal overturning, in 1/s.
    moc: Option<f64>,
    /// O1 loop: whether the latitude band of each cell holds land, which
    /// carries the zonal pressure gradient of the overturning.
    walled: Vec<f64>,
    /// R4 loop: the overturning part of the Ekman transport of each cell.
    moc_part: Vec<Vector>,
    /// R4 loop: the latitude in degrees within which the overturning
    /// upwells (ISOTHERM_MOC_UP).
    moc_up: Option<f64>,
    /// R4 loop: the potential of the flow that moves the upwelling of the
    /// overturning, in m³/s.
    moc_phi: Vec<f64>,
    /// R4 loop: the connected sea of each cell.
    basin: Vec<usize>,
    /// R6 loop (ISOTHERM_THERMO=delta_m,c0[,z_e_m]): the sharpness δ of the
    /// thermocline, in m, and the Kelvin wave speed c0, in m/s.
    thermo: Option<(f64, f64, Option<f64>)>,
    /// R6 loop: the anomaly of the depth of the thermocline, in m.
    thermo_h: Vec<f64>,
    /// R6 loop: the weight of the surface temperature in the upwelled water.
    thermo_w: Vec<f64>,
    /// R8 loop: the connected part of the equatorial band of each cell, or
    /// `usize::MAX` outside the band.
    thermo_part: Vec<usize>,
    /// R9 loop (ISOTHERM_OFLUX=1): the flux form of the advection. Each
    /// edge moves the upwind temperature out of one cell into the other,
    /// and the vertical flow moves the temperature of the layer that it
    /// leaves, so the transport keeps the heat.
    oflux: bool,
    /// R9 loop: the volume flux out of each sea cell through each edge in
    /// the surface layer and in the deep layer, and the net upward flux of
    /// each sea cell, as rates of the surface layer of the cell in 1/s.
    flux_top: Vec<[f64; 4]>,
    flux_deep: Vec<[f64; 4]>,
    rise: Vec<f64>,
    /// R9 loop: the heat capacity of the water of the surface layer, in
    /// J/(m² K).
    mixed_capacity: f64,
}

/// R6 loop: the mean depth of the equatorial thermocline H, in m, of Jin
/// (1997, Sect. 2).
const THERMO_H: f64 = 150.0;

/// R4 loop: the connected sea of each cell, by a flood fill over the sea
/// edges. Land cells get `usize::MAX`.
fn basins(grid: &Grid, setup: &Setup) -> Vec<usize> {
    let n = grid.len();
    let mut basin = vec![usize::MAX; n];
    let mut next = 0;
    for start in 0..n {
        if setup.land[start] || basin[start] != usize::MAX {
            continue;
        }
        basin[start] = next;
        let mut stack = vec![start];
        while let Some(i) = stack.pop() {
            for e in grid.edges(i) {
                let j = e.neighbor as usize;
                if !setup.land[j] && basin[j] == usize::MAX {
                    basin[j] = next;
                    stack.push(j);
                }
            }
        }
        next += 1;
    }
    basin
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

/// The part of `v` in the plane that touches the sphere at `c`.
fn tangent(v: Vector, c: Vector) -> Vector {
    sub(v, scale(c, dot(v, c)))
}

/// `x` with `(friction + f k×) x = g`, at the unit vector `c`.
fn balance(g: Vector, c: Vector, friction: f64, f: f64) -> Vector {
    let d = friction * friction + f * f;
    scale(sub(scale(g, friction), scale(cross(c, g), f)), 1.0 / d)
}

/// The Ekman current at the depth of the drogues, in m/s, from the
/// kinematic stress `tau`, in m²/s², at the unit vector `c` with the
/// Coriolis parameter `f`: β u* / √|f| at an angle θ to the right of the
/// stress in the north (Ralph and Niiler 1999). Near the equator, |f| is
/// √(f² + ε²) with the drag ε of the Ekman transport, and the angle shrinks
/// with |f| / √(f² + ε²), so the current runs with the stress at the equator.
pub fn drogue_current(tau: Vector, c: Vector, f: f64) -> Vector {
    let size = dot(tau, tau).sqrt();
    if size == 0.0 {
        return [0.0; 3];
    }
    let eps = ekman_damping();
    let reach = (f * f + eps * eps).sqrt();
    let speed = DROGUE_FACTOR * size.sqrt() / reach.sqrt();
    let angle = DROGUE_ANGLE_DEG.to_radians() * f.abs() / reach;
    let unit = scale(tau, 1.0 / size);
    let turned = sub(
        scale(unit, angle.cos()),
        scale(cross(c, unit), angle.sin() * f.signum()),
    );
    scale(turned, speed)
}

impl Circulation {
    /// The circulation of a run whose first month starts from the
    /// sea-level temperature `temperature`, in K.
    pub fn new(grid: &Grid, setup: &Setup, temperature: &[f64]) -> Circulation {
        let n = grid.len();
        let zeros = || vec![0.0; n];
        let mut circulation = Circulation {
            density: 0.0,
            scratch: vec![[0.0; 3]; n],
            gyres: Gyres::new(grid, setup),
            current: vec![[0.0; 3]; n],
            transport: vec![[0.0; 4]; n],
            inflow: vec![[0.0; 4]; n],
            upwelling: zeros(),
            deep_inflow: vec![[0.0; 4]; n],
            downwelling: zeros(),
            deep_capacity: WATER_DENSITY * WATER_HEAT * setup.params.ocean_deep_m,
            ekman: vec![[0.0; 3]; n],
            ekman_flow: vec![[0.0; 4]; n],
            stability: zeros(),
            substeps: 1,
            old: zeros(),
            old_deep: zeros(),
            month_sum: zeros(),
            month_count: 0,
            monthly: temperature.iter().map(|&t| [t; 12]).collect(),
            month_index: 0,
            winter: temperature.to_vec(),
            demon: std::env::var("ISOTHERM_DEMON").is_ok_and(|v| v == "1"),
            deep_gyre: std::env::var("ISOTHERM_DEEP_GYRE").is_ok_and(|v| v == "1"),
            stable_sink: std::env::var("ISOTHERM_SINK_STABLE").is_ok_and(|v| v == "1"),
            sea_t: temperature.to_vec(),
            moc: std::env::var("ISOTHERM_MOC")
                .ok()
                .and_then(|v| v.parse().ok()),
            walled: walled_bands(grid, setup),
            moc_part: vec![[0.0; 3]; grid.len()],
            moc_up: std::env::var("ISOTHERM_MOC_UP")
                .ok()
                .and_then(|v| v.parse().ok()),
            moc_phi: vec![0.0; grid.len()],
            basin: basins(grid, setup),
            thermo: std::env::var("ISOTHERM_THERMO").ok().map(|v| {
                let p: Vec<f64> = v.split(',').filter_map(|x| x.parse().ok()).collect();
                (
                    p.first().copied().unwrap_or(25.0),
                    p.get(1).copied().unwrap_or(2.9),
                    p.get(2).copied(),
                )
            }),
            thermo_h: vec![0.0; grid.len()],
            thermo_w: vec![0.0; grid.len()],
            thermo_part: vec![usize::MAX; grid.len()],
            oflux: std::env::var("ISOTHERM_OFLUX").is_ok_and(|v| v == "1"),
            flux_top: vec![[0.0; 4]; n],
            flux_deep: vec![[0.0; 4]; n],
            rise: zeros(),
            mixed_capacity: setup.params.ocean_capacity,
        };
        circulation.set_density(grid, setup, temperature);
        circulation
    }

    /// The circulation of a run that continues `means`, with the
    /// streamfunction `psi` that the last month that ended solved. In the
    /// first month of the run, the density of the air comes from the
    /// sea-level temperature `start` of the start of the run.
    pub fn resume(
        grid: &Grid,
        setup: &Setup,
        start: &[f64],
        means: &Means,
        psi: &[f64],
    ) -> Circulation {
        let mut circulation = Circulation::new(grid, setup, start);
        if let Some([t, east, north]) = last_month(means) {
            circulation.set_density(grid, setup, &sea_level(setup, &t));
            let fits = circulation.gyres.set_streamfunction(psi);
            circulation.update_currents(grid, setup, &east, &north, !fits);
        }
        circulation
    }

    /// Ends a month: sets the density of the air from the mean surface
    /// air temperature `t_c` of the month, in °C, and the currents from the
    /// mean wind of the month.
    pub fn month_end(
        &mut self,
        grid: &Grid,
        setup: &Setup,
        t_c: &[f64],
        east: &[f64],
        north: &[f64],
    ) {
        self.set_density(grid, setup, &sea_level(setup, t_c));
        self.update_currents(grid, setup, east, north, true);
    }

    /// Ends a month from the sums of the month in `means`, which must hold
    /// all of its steps.
    pub fn month_end_from(&mut self, grid: &Grid, setup: &Setup, means: &Means) {
        if let Some([t, east, north]) = partial_month(means) {
            self.month_end(grid, setup, &t, &east, &north);
        }
    }

    /// Ends a month from the sums of the month in `means`, with the mean
    /// stress of the air on the surface in `stress`, in N/m², as a tangent
    /// vector in each cell. The stress replaces the bulk formula of the mean
    /// wind.
    pub fn month_end_from_stress(
        &mut self,
        grid: &Grid,
        setup: &Setup,
        means: &Means,
        stress: &[Vector],
    ) {
        if let Some([t, _, _]) = partial_month(means) {
            self.set_density(grid, setup, &sea_level(setup, &t));
            self.scratch.copy_from_slice(stress);
            self.apply_stress(grid, setup, true);
        }
    }

    /// The circulation of a run that continues `means`, as
    /// [`Circulation::resume`], with the stress of the last month in
    /// `stress`.
    pub fn resume_stress(
        grid: &Grid,
        setup: &Setup,
        start: &[f64],
        means: &Means,
        psi: &[f64],
        stress: &[Vector],
    ) -> Circulation {
        let mut circulation = Circulation::new(grid, setup, start);
        if let Some([t, _, _]) = last_month(means) {
            circulation.set_density(grid, setup, &sea_level(setup, &t));
            // A streamfunction of another grid of the gyres is solved again.
            let fits = circulation.gyres.set_streamfunction(psi);
            circulation.scratch.copy_from_slice(stress);
            circulation.apply_stress(grid, setup, !fits);
        }
        circulation
    }

    /// Sets the currents from the stress of the air on the surface, in
    /// N/m², as a tangent vector in each cell, and solves the
    /// streamfunction.
    pub fn set_stress(&mut self, grid: &Grid, setup: &Setup, stress: &[Vector]) {
        self.scratch.copy_from_slice(stress);
        self.apply_stress(grid, setup, true);
    }

    /// The stress of the air on the surface that the last month ended with,
    /// in N/m².
    pub fn stress(&self) -> &[Vector] {
        &self.scratch
    }

    /// Sets the density of the air at the surface from the sea-level
    /// temperature of each cell, in K.
    fn set_density(&mut self, grid: &Grid, setup: &Setup, temperature: &[f64]) {
        let (mut sum, mut area) = (0.0, 0.0);
        for (i, &t) in temperature.iter().enumerate().take(grid.len()) {
            sum += t * grid.area(i);
            area += grid.area(i);
        }
        let mean = sum / area;
        self.sea_t.clear();
        self.sea_t.extend_from_slice(&temperature[..grid.len()]);
        self.density = setup.atmosphere.surface_pressure_pa / (setup.params.gas_constant * mean);
    }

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
        // The wind stress, in N/m², in `scratch`.
        for i in 0..grid.len() {
            let c = grid.center(i);
            let (e, nn) = east_north(c);
            let u = add(scale(e, east[i]), scale(nn, north[i]));
            let speed = (dot(u, u) + GUST * GUST).sqrt();
            self.scratch[i] = scale(u, self.density * DRAG * speed);
        }
        self.apply_stress(grid, setup, solve);
    }

    /// Sets the currents from the stress in `scratch`. With `solve`, first
    /// solves the streamfunction from the one of the month before.
    #[allow(clippy::needless_range_loop)]
    fn apply_stress(&mut self, grid: &Grid, setup: &Setup, solve: bool) {
        let n = grid.len();
        let a = setup.radius_m;
        let omega = setup.omega;
        if self.month_count > 0 {
            let k = self.month_index;
            for i in 0..n {
                self.monthly[i][k] = self.month_sum[i] / self.month_count as f64;
                self.winter[i] = self.monthly[i]
                    .iter()
                    .copied()
                    .fold(f64::INFINITY, f64::min);
            }
            self.month_sum.fill(0.0);
            self.month_count = 0;
            self.month_index = (k + 1) % 12;
        }
        if solve {
            self.gyres.solve(grid, setup, &self.scratch);
        }
        self.gyres.edge_transport(grid, setup, &mut self.transport);
        let depth = setup.params.ocean_capacity / (WATER_DENSITY * WATER_HEAT);
        for i in 0..n {
            if setup.land[i] {
                self.current[i] = [0.0; 3];
                self.ekman[i] = [0.0; 3];
                continue;
            }
            let c = grid.center(i);
            // The geostrophic current from the normal speed of each edge:
            // for the four edges of a cell, u = Σ (u · n) n / 2.
            let mut geostrophic = [0.0; 3];
            for (e, &flux) in grid.edges(i).iter().zip(&self.transport[i]) {
                let speed = flux / (a * e.length * THERMOCLINE_M);
                geostrophic = add(geostrophic, scale(e.normal, speed / 2.0));
            }
            let tau = scale(self.scratch[i], 1.0 / WATER_DENSITY);
            let mut ekman = balance(tau, c, ekman_damping(), 2.0 * omega * c[2]);
            self.moc_part[i] = [0.0; 3];
            if let Some(eps) = self.moc {
                // O1 loop: the thermal overturning of the frictional
                // zonal-momentum balance (Wright and Stocker 1991): the
                // surface layer of depth H flows toward the cold side with
                // the transport g α H² / (4 ε) (-∂T/∂y), from the
                // meridional gradient of the sea-level temperature over
                // the sea neighbors.
                const ALPHA: f64 = 2e-4;
                const H: f64 = 400.0;
                let (_, north) = east_north(c);
                let (mut num, mut den) = (0.0, 0.0);
                for e in grid.edges(i) {
                    let j = e.neighbor as usize;
                    if setup.land[j] {
                        continue;
                    }
                    let d = dot(c, grid.center(j)).clamp(-1.0, 1.0).acos() * a;
                    let slope = (self.sea_t[j] - self.sea_t[i]) / d;
                    let nn = dot(e.normal, north);
                    num += slope * nn;
                    den += nn * nn;
                }
                if den > 0.25 && self.walled[i] > 0.0 {
                    let h: f64 = std::env::var("ISOTHERM_MOC_H")
                        .ok()
                        .and_then(|v| v.parse().ok())
                        .unwrap_or(H);
                    let k = self.walled[i] * setup.gravity * ALPHA * h * h / (4.0 * eps);
                    let part = scale(north, -k * num / den);
                    self.moc_part[i] = part;
                    ekman = add(ekman, part);
                }
            }
            self.ekman[i] = ekman;
            let f = 2.0 * omega * c[2];
            self.current[i] = add(tangent(geostrophic, c), drogue_current(tau, c, f));
        }
        // The Ekman transport out of each cell through each edge, as a rate
        // of the surface layer in 1/s.
        let ekman_heat = setup.params.current_heat;
        let deep_share = depth / setup.params.ocean_deep_m;
        for i in 0..n {
            self.ekman_flow[i] = [0.0; 4];
            if setup.land[i] {
                continue;
            }
            for (k, e) in grid.edges(i).iter().enumerate() {
                let j = e.neighbor as usize;
                if setup.land[j] {
                    continue;
                }
                let width = e.length / (grid.area(i) * a);
                let flow = dot(scale(add(self.ekman[i], self.ekman[j]), 0.5), e.normal);
                self.ekman_flow[i][k] = ekman_heat * flow * width / depth;
            }
        }
        if let Some(lat) = self.moc_up {
            self.move_upwelling(grid, setup, lat, ekman_heat, depth);
        }
        if let Some((delta, c0, source)) = self.thermo {
            // The depth z_e that the upwelled water comes from: the base of
            // the mixed layer, or the depth H1.5 of Jin (1997, Sect. 2).
            self.thermocline(grid, setup, delta, c0, source.unwrap_or(depth));
        }
        // The two layers of Codron (2012, Sect. 2.3). The Ekman flow in the
        // surface layer carries the upstream surface temperature, and the
        // return flow in the deep layer carries the upstream deep
        // temperature. The divergence of the Ekman flow is a vertical flow
        // that carries the temperature of the layer that it leaves: deep
        // water up where the flow diverges, and surface water down where it
        // converges.
        let mut worst: f64 = 0.0;
        for i in 0..n {
            self.inflow[i] = [0.0; 4];
            self.deep_inflow[i] = [0.0; 4];
            self.upwelling[i] = 0.0;
            self.downwelling[i] = 0.0;
            self.stability[i] = 0.0;
            self.flux_top[i] = [0.0; 4];
            self.flux_deep[i] = [0.0; 4];
            self.rise[i] = 0.0;
            if setup.land[i] {
                continue;
            }
            let volume = grid.area(i) * a * a;
            for k in 0..4 {
                let gyre = self.transport[i][k] * setup.params.current_heat / (volume * depth);
                let flow = self.ekman_flow[i][k];
                self.flux_top[i][k] = gyre + flow;
                self.flux_deep[i][k] = -flow;
                if self.deep_gyre {
                    self.flux_deep[i][k] += gyre * setup.params.ocean_deep_m / THERMOCLINE_M;
                }
                self.rise[i] += flow;
            }
            let (mut inflow, mut outflow) = (0.0, 0.0);
            let mut total = 0.0;
            for k in 0..4 {
                let gyre =
                    (-self.transport[i][k]).max(0.0) * setup.params.current_heat / (volume * depth);
                let flow = self.ekman_flow[i][k];
                self.inflow[i][k] = gyre + (-flow).max(0.0);
                self.deep_inflow[i][k] = flow.max(0.0) * deep_share;
                if self.deep_gyre {
                    // The geostrophic flow fills the thermocline, so the deep
                    // layer moves with it at transport / (volume H_t).
                    self.deep_inflow[i][k] += (-self.transport[i][k]).max(0.0)
                        * setup.params.current_heat
                        / (volume * THERMOCLINE_M);
                }
                inflow += (-flow).max(0.0);
                outflow += flow.max(0.0);
                total += self.inflow[i][k];
            }
            self.upwelling[i] = (outflow - inflow).max(0.0);
            self.downwelling[i] = (inflow - outflow).max(0.0) * deep_share;
            total += self.upwelling[i];
            let deep_total = self.deep_inflow[i]
                .iter()
                .sum::<f64>()
                .max(outflow * deep_share)
                + self.downwelling[i];
            self.stability[i] = total.max(deep_total);
            worst = worst.max(self.stability[i] * setup.dt);
        }
        self.substeps = (worst.ceil() as usize).clamp(1, MAX_SUBSTEPS);
        let dt = setup.dt / self.substeps as f64;
        for i in 0..n {
            let sum = self.stability[i] * dt;
            if sum > 1.0 {
                for k in 0..4 {
                    self.inflow[i][k] /= sum;
                    self.deep_inflow[i][k] /= sum;
                }
                self.upwelling[i] /= sum;
                self.downwelling[i] /= sum;
            }
        }
    }

    /// R4 loop: moves the upwelling of the overturning to the sea within
    /// `lat_deg` of the equator. The low-latitude upwelling through the
    /// thermocline of Gnanadesikan (1999) closes the overturning: in each
    /// connected sea, the overturning sinks where it converges, and its
    /// total upwelling rises evenly over the low-latitude area. A potential
    /// flow φ with Σ_k (φ_i - φ_j) = R_i, where R is the change of the
    /// divergence, carries the water there, so each cell keeps its
    /// continuity and the heat stays conserved.
    fn move_upwelling(&mut self, grid: &Grid, setup: &Setup, lat_deg: f64, heat: f64, depth: f64) {
        let n = grid.len();
        let a = setup.radius_m;
        let count = self
            .basin
            .iter()
            .filter(|&&b| b != usize::MAX)
            .map(|&b| b + 1)
            .max()
            .unwrap_or(0);
        let mut div = vec![0.0; n];
        let mut up = vec![0.0; count];
        let mut area = vec![0.0; count];
        for i in 0..n {
            if setup.land[i] {
                continue;
            }
            for e in grid.edges(i) {
                let j = e.neighbor as usize;
                if setup.land[j] {
                    continue;
                }
                let flow = dot(
                    scale(add(self.moc_part[i], self.moc_part[j]), 0.5),
                    e.normal,
                );
                div[i] += heat * flow * e.length * a;
            }
            let b = self.basin[i];
            up[b] += div[i].max(0.0);
            if grid.lat_lon(i).0.to_degrees().abs() < lat_deg {
                area[b] += grid.area(i);
            }
        }
        let mut rhs = vec![0.0; n];
        let mut norm: f64 = 0.0;
        for i in 0..n {
            if setup.land[i] {
                continue;
            }
            let b = self.basin[i];
            if area[b] <= 0.0 {
                continue;
            }
            let low = grid.lat_lon(i).0.to_degrees().abs() < lat_deg;
            let target = div[i].min(0.0)
                + if low {
                    up[b] * grid.area(i) / area[b]
                } else {
                    0.0
                };
            rhs[i] = target - div[i];
            norm = norm.max(rhs[i].abs());
        }
        // Successive over-relaxation from the potential of the month before.
        let phi = &mut self.moc_phi;
        let mut sweeps = 0;
        while sweeps < 20_000 {
            sweeps += 1;
            let mut worst: f64 = 0.0;
            for i in 0..n {
                if setup.land[i] || area[self.basin[i]] <= 0.0 {
                    continue;
                }
                let (mut sum, mut k) = (0.0, 0.0);
                for e in grid.edges(i) {
                    let j = e.neighbor as usize;
                    if !setup.land[j] {
                        sum += phi[j];
                        k += 1.0;
                    }
                }
                if k == 0.0 {
                    continue;
                }
                let new = (rhs[i] + sum) / k;
                worst = worst.max((k * (new - phi[i])).abs());
                phi[i] += 1.9 * (new - phi[i]);
            }
            if worst <= 1e-4 * norm {
                break;
            }
        }
        static ONCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if ONCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 120 == 0 {
            eprintln!(
                "dbg moc_up sweeps {sweeps} norm {:.3e} Sv-units",
                norm / 1e6
            );
        }
        for i in 0..n {
            if setup.land[i] || area[self.basin[i]] <= 0.0 {
                continue;
            }
            for (k, e) in grid.edges(i).iter().enumerate() {
                let j = e.neighbor as usize;
                if setup.land[j] {
                    continue;
                }
                self.ekman_flow[i][k] += (phi[i] - phi[j]) / (grid.area(i) * a * a * depth);
            }
        }
    }

    /// R6 loop: the depth of the thermocline in the equatorial wave guide.
    /// In the steady zonal momentum balance of the upper layer, the slope
    /// of the thermocline balances the zonal stress:
    /// g' ∂h/∂x = τx / (ρ H) (Cane and Sarachik 1981; Jin 1997, Eq. 2.1),
    /// with g' = c0² / H. A least-squares fit of h to that slope over the
    /// sea edges of the band within 3 L of the equator, with
    /// L = √(c0 / β) the oceanic Rossby radius, gives h with a zero mean in
    /// each connected part of the band. The upwelled water at the base of
    /// the mixed layer z_e has the temperature
    /// T_d + (T_s - T_d) (1 + tanh((H + h - z_e) / δ)) / 2, bounded by the
    /// surface water and the deep water and centered at the thermocline
    /// (Yuan, Jin and Zhang 2020), so the upwelling cools the surface by
    /// w (T_s - T_d) less. The weight of the equatorial Kelvin
    /// wave, exp(-y² / (2 L²)) (Gill 1980), blends it into the deep
    /// temperature away from the equator.
    fn thermocline(&mut self, grid: &Grid, setup: &Setup, delta: f64, c0: f64, depth: f64) {
        let n = grid.len();
        let a = setup.radius_m;
        let beta = 2.0 * setup.omega / a;
        let reach = (c0 / beta).sqrt();
        let g_red = c0 * c0 / THERMO_H;
        let band = |i: usize| !setup.land[i] && (grid.lat_lon(i).0 * a).abs() < 3.0 * reach;
        // The slope of h along each edge, from the zonal stress of both cells.
        let slope = |i: usize| {
            let c = grid.center(i);
            let (east, _) = east_north(c);
            scale(
                east,
                dot(self.scratch[i], east) / (WATER_DENSITY * g_red * THERMO_H),
            )
        };
        let h = &mut self.thermo_h;
        let mut norm: f64 = 0.0;
        let mut sweeps = 0;
        while sweeps < 5000 {
            sweeps += 1;
            let mut worst: f64 = 0.0;
            for i in 0..n {
                if !band(i) {
                    h[i] = 0.0;
                    continue;
                }
                let (mut sum, mut k) = (0.0, 0.0);
                for e in grid.edges(i) {
                    let j = e.neighbor as usize;
                    if !band(j) {
                        continue;
                    }
                    let d = scale(sub(grid.center(j), grid.center(i)), a);
                    let g = dot(scale(add(slope(i), slope(j)), 0.5), d);
                    sum += h[j] - g;
                    k += 1.0;
                    if sweeps == 1 {
                        norm = norm.max(g.abs());
                    }
                }
                if k == 0.0 {
                    continue;
                }
                let new = sum / k;
                worst = worst.max((new - h[i]).abs());
                h[i] += 1.8 * (new - h[i]);
            }
            if worst <= 1e-4 * norm.max(1e-9) {
                break;
            }
        }
        // A zero mean in each connected part of the band.
        let mut part = vec![usize::MAX; n];
        let mut next = 0;
        for start in 0..n {
            if !band(start) || part[start] != usize::MAX {
                continue;
            }
            part[start] = next;
            let mut stack = vec![start];
            let mut members = vec![start];
            while let Some(i) = stack.pop() {
                for e in grid.edges(i) {
                    let j = e.neighbor as usize;
                    if band(j) && part[j] == usize::MAX {
                        part[j] = next;
                        stack.push(j);
                        members.push(j);
                    }
                }
            }
            let (s, w) = members.iter().fold((0.0, 0.0), |(s, w), &i| {
                (s + h[i] * grid.area(i), w + grid.area(i))
            });
            for &i in &members {
                self.thermo_part[i] = next;
            }
            for &i in &members {
                h[i] -= s / w;
            }
            next += 1;
        }
        for i in 0..n {
            let y = grid.lat_lon(i).0 * a;
            let kelvin = (-(y * y) / (2.0 * reach * reach)).exp();
            let total = (THERMO_H + h[i]).max(0.0);
            self.thermo_w[i] = if band(i) {
                kelvin * (1.0 + ((total - depth) / delta).tanh()) / 2.0
            } else {
                0.0
            };
        }
        static ONCE: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        if ONCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed) % 120 == 0 {
            eprintln!(
                "dbg thermo sweeps {sweeps} L {:.0} km g' {g_red:.3}",
                reach / 1e3
            );
        }
    }

    /// The anomaly of the depth of the thermocline, in m (R6 loop).
    pub fn thermo_h(&self) -> &[f64] {
        &self.thermo_h
    }

    /// Carries the surface temperature `t` of the open water and the deep
    /// temperature `deep` of each sea cell with the currents for one step,
    /// and then mixes a deep layer that is warmer than the surface into it
    /// (the convective adjustment of Codron 2012, Sect. 2.3). `capacity`
    /// is the heat capacity of the open water, in J/(m² K). Adds the heat
    /// that flows into each frozen cell to `heat`, in W/m².
    #[allow(clippy::too_many_arguments)]
    pub fn advect(
        &mut self,
        grid: &Grid,
        water: &[Water],
        freezing_k: f64,
        capacity: f64,
        dt: f64,
        t: &mut [f64],
        deep: &mut [f64],
        heat: &mut [f64],
    ) {
        let n = grid.len();
        let h = dt / self.substeps as f64;
        let deep_share = capacity / self.deep_capacity;
        // R8 loop: the warm upwelled water of a deep thermocline comes from
        // the warm layer that the tilt of the thermocline moves to the west,
        // so the mean depth anomaly is zero (Jin 1997). Its extra heat,
        // `w (T − T_d)` of the upwelling, is taken back from the upwelling
        // of the same connected part of the band, in proportion to the
        // upwelling, so the transport keeps the heat.
        // ISOTHERM_THERMO_CONS=0 turns it off.
        let conserve = std::env::var("ISOTHERM_THERMO_CONS").map_or(true, |v| v != "0");
        let parts = self
            .thermo_part
            .iter()
            .filter(|&&p| p != usize::MAX)
            .max()
            .map_or(0, |p| p + 1);
        let mut payback = vec![0.0f64; parts];
        for _ in 0..self.substeps {
            self.old.copy_from_slice(t);
            self.old_deep.copy_from_slice(deep);
            if self.oflux {
                self.flux_step(
                    grid, water, freezing_k, capacity, h, conserve, parts, t, deep, heat,
                );
                continue;
            }
            if conserve && parts > 0 {
                let mut sums = vec![[0.0f64; 2]; parts];
                for i in 0..n {
                    let p = self.thermo_part[i];
                    if p == usize::MAX || water[i] == Water::Land {
                        continue;
                    }
                    let own = if water[i] == Water::Open {
                        self.old[i]
                    } else {
                        freezing_k
                    };
                    let a = grid.area(i);
                    sums[p][0] +=
                        a * self.upwelling[i] * self.thermo_w[i] * (own - self.old_deep[i]);
                    sums[p][1] += a * self.upwelling[i];
                }
                for (b, s) in payback.iter_mut().zip(&sums) {
                    *b = if s[1] > 0.0 { s[0] / s[1] } else { 0.0 };
                }
            }
            for i in 0..n {
                if water[i] == Water::Land {
                    continue;
                }
                let own = match water[i] {
                    Water::Open => self.old[i],
                    _ => freezing_k,
                };
                let own_deep = self.old_deep[i];
                let (mut sum, mut deep_sum) = (0.0, 0.0);
                for (k, e) in grid.edges(i).iter().enumerate() {
                    let j = e.neighbor as usize;
                    let value = match water[j] {
                        Water::Open => self.old[j],
                        Water::Frozen => freezing_k,
                        Water::Land => continue,
                    };
                    sum += self.inflow[i][k] * (value - own);
                    deep_sum += self.deep_inflow[i][k] * (self.old_deep[j] - own_deep);
                }
                // R6 loop: where the thermocline is deep, the share w of the
                // upwelled water is warm water from above the thermocline,
                // which circulates within the warm layer and leaves the deep
                // layer as it is.
                let up_t = own_deep + self.thermo_w[i] * (own - own_deep);
                sum += self.upwelling[i] * (up_t - own);
                if conserve && self.thermo_part[i] != usize::MAX {
                    sum -= self.upwelling[i] * payback[self.thermo_part[i]];
                }
                // O1 loop: the downwelled water has the temperature of the
                // late-winter mixed layer (Stommel 1979).
                // The heat of the warmer surface water stays in the surface.
                let mut sinking = if self.demon {
                    own.min(self.winter[i])
                } else {
                    own
                };
                // O1 loop: water lighter than the deep layer stays on top.
                if self.stable_sink {
                    sinking = sinking.min(own_deep);
                }
                deep_sum += self.downwelling[i] * (sinking - own_deep);
                sum += self.downwelling[i] / deep_share * (own - sinking);
                deep[i] = own_deep + h * deep_sum;
                if water[i] == Water::Open {
                    t[i] = own + h * sum;
                } else {
                    heat[i] += sum * capacity / self.substeps as f64;
                }
            }
        }
        let deep_capacity = self.deep_capacity;
        if self.demon {
            for i in 0..n {
                self.month_sum[i] += if water[i] == Water::Open {
                    t[i]
                } else {
                    freezing_k
                };
            }
            self.month_count += 1;
        }
        for i in 0..n {
            match water[i] {
                Water::Open if deep[i] > t[i] => {
                    let mixed =
                        (capacity * t[i] + deep_capacity * deep[i]) / (capacity + deep_capacity);
                    t[i] = mixed;
                    deep[i] = mixed;
                }
                Water::Frozen if deep[i] > freezing_k => {
                    heat[i] += deep_capacity * (deep[i] - freezing_k) / dt;
                    deep[i] = freezing_k;
                }
                _ => {}
            }
        }
    }

    /// R9 loop: one sub-step `h` of the flux form of the advection. The
    /// rates of a cell whose sum exceeds 1 / h shrink, and each edge takes
    /// the smaller shrink of its two cells, so the fluxes stay equal and
    /// opposite.
    #[allow(clippy::too_many_arguments)]
    fn flux_step(
        &self,
        grid: &Grid,
        water: &[Water],
        freezing_k: f64,
        capacity: f64,
        h: f64,
        conserve: bool,
        parts: usize,
        t: &mut [f64],
        deep: &mut [f64],
        heat: &mut [f64],
    ) {
        let n = grid.len();
        let shrink = |i: usize| {
            let sum = self.stability[i] * h;
            if sum > 1.0 { 1.0 / sum } else { 1.0 }
        };
        let own = |i: usize| match water[i] {
            Water::Open => self.old[i],
            _ => freezing_k,
        };
        // The warm share of the upwelling of a deep thermocline, taken back
        // from the upwelling of the same part of the band.
        let mut payback = vec![0.0f64; parts];
        if conserve && parts > 0 {
            let mut sums = vec![[0.0f64; 2]; parts];
            for i in 0..n {
                let p = self.thermo_part[i];
                if p == usize::MAX || water[i] == Water::Land {
                    continue;
                }
                let up = grid.area(i) * self.rise[i].max(0.0) * shrink(i);
                sums[p][0] += up * self.thermo_w[i] * (own(i) - self.old_deep[i]);
                sums[p][1] += up;
            }
            for (b, s) in payback.iter_mut().zip(&sums) {
                *b = if s[1] > 0.0 { s[0] / s[1] } else { 0.0 };
            }
        }
        let top_scale = self.mixed_capacity / capacity;
        let deep_scale = self.mixed_capacity / self.deep_capacity;
        for i in 0..n {
            if water[i] == Water::Land {
                continue;
            }
            let area = grid.area(i);
            let f = shrink(i);
            let (t_i, d_i) = (own(i), self.old_deep[i]);
            // The heat out of the cell, as the volume flux of the surface
            // layer times the temperature, per unit area of the sphere.
            let (mut top, mut bottom) = (0.0, 0.0);
            for (k, e) in grid.edges(i).iter().enumerate() {
                let j = e.neighbor as usize;
                if water[j] == Water::Land {
                    continue;
                }
                let g = f.min(shrink(j)) * area;
                let flux = self.flux_top[i][k] * g;
                top -= flux * if flux > 0.0 { t_i } else { own(j) };
                let flux = self.flux_deep[i][k] * g;
                bottom -= flux * if flux > 0.0 { d_i } else { self.old_deep[j] };
            }
            let rise = self.rise[i] * f * area;
            if rise > 0.0 {
                // R6 loop: the share w of the upwelled water is warm water
                // from above the thermocline.
                let up_t = d_i + self.thermo_w[i] * (t_i - d_i);
                top += rise * up_t;
                if conserve && self.thermo_part[i] != usize::MAX {
                    top -= rise * payback[self.thermo_part[i]];
                }
                bottom -= rise * d_i;
            } else {
                let mut sinking = if self.demon {
                    t_i.min(self.winter[i])
                } else {
                    t_i
                };
                if self.stable_sink {
                    sinking = sinking.min(d_i);
                }
                top += rise * sinking;
                bottom -= rise * sinking;
            }
            deep[i] = d_i + h * deep_scale * bottom / area;
            let sum = top_scale * top / area;
            if water[i] == Water::Open {
                t[i] = t_i + h * sum;
            } else {
                heat[i] += sum * capacity / self.substeps as f64;
            }
        }
    }

    /// The surface current of each cell, as a tangent vector in m/s.
    pub fn current(&self) -> &[Vector] {
        &self.current
    }

    /// The solver of the gyres.
    pub fn gyres(&self) -> &Gyres {
        &self.gyres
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

    /// The rate of the upwelling into the surface layer of each cell, in
    /// 1/s of the surface layer.
    pub fn upwelling(&self) -> &[f64] {
        &self.upwelling
    }

    /// The rate of the inflow of the return flow into the deep layer of
    /// each cell through each edge, in 1/s of the deep layer, and the rate
    /// of the downwelling into it.
    pub fn deep_inflow(&self) -> (&[[f64; 4]], &[f64]) {
        (&self.deep_inflow, &self.downwelling)
    }

    /// The heat capacity of the deep layer, in J/(m² K).
    pub fn deep_capacity(&self) -> f64 {
        self.deep_capacity
    }

    /// The transport of the gyres out of each cell through each edge, in
    /// m³/s.
    pub fn transport(&self) -> &[[f64; 4]] {
        &self.transport
    }

    /// The Ekman transport of each cell, as a tangent vector in m²/s.
    pub fn ekman(&self) -> &[Vector] {
        &self.ekman
    }

    pub fn iterations(&self) -> usize {
        self.gyres.iterations()
    }

    pub fn heap_bytes(&self) -> u64 {
        let f64s = [
            &self.old,
            &self.old_deep,
            &self.upwelling,
            &self.downwelling,
            &self.stability,
        ]
        .iter()
        .map(|v| v.capacity())
        .sum::<usize>();
        let vectors = self.scratch.capacity() + self.current.capacity() + self.ekman.capacity();
        let rows = self.inflow.capacity()
            + self.transport.capacity()
            + self.ekman_flow.capacity()
            + self.deep_inflow.capacity();
        ((f64s + 3 * vectors + 4 * rows) * 8) as u64 + self.gyres.heap_bytes()
    }
}

/// Whether the latitude band of each cell, one cell wide, holds a land
/// cell. A band with no land is a channel around the planet, which carries
/// no zonal pressure gradient.
fn walled_bands(grid: &Grid, setup: &Setup) -> Vec<f64> {
    let n = grid.len();
    let width = (4.0 * std::f64::consts::PI / n as f64).sqrt();
    let wall: f64 = std::env::var("ISOTHERM_MOC_WALL")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(0.0);
    let band = |i: usize| (grid.center(i)[2].clamp(-1.0, 1.0).asin() / width).floor() as i64;
    let mut count = std::collections::HashMap::new();
    for i in 0..n {
        let c = count.entry(band(i)).or_insert((0.0, 0.0));
        c.0 += 1.0;
        if setup.land[i] {
            c.1 += 1.0;
        }
    }
    (0..n)
        .map(|i| {
            let (all, land) = count[&band(i)];
            let share: f64 = land / all;
            if share == 0.0 {
                0.0
            } else if wall > 0.0 {
                (share / wall).min(1.0)
            } else {
                1.0
            }
        })
        .collect()
}

/// The sea-level temperature, in K, from the surface air temperature, in
/// °C.
fn sea_level(setup: &Setup, t_c: &[f64]) -> Vec<f64> {
    t_c.iter()
        .zip(&setup.height_m)
        .map(|(t, z)| t + 273.15 + setup.lapse * z)
        .collect()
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
