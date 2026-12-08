//! The wind-driven currents of the sea of tier 2, from the surface wind of
//! the air.

use isotherm_fields::{Means, Output, Period};

use crate::grid::{Grid, Vector, add, cross, dot, normalize, scale, sub};
use crate::gyre::Gyres;
use crate::ocean::Water;
use crate::overturning::{Overturning, Rates};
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
const EKMAN_DAMPING: f64 = 1e-5;

/// The factor β of the Ekman current at the depth of the drogues of 15 m,
/// in 1/√s, and its angle to the stress, of Ralph and Niiler (1999).
const DROGUE_FACTOR: f64 = 0.065;
const DROGUE_ANGLE_DEG: f64 = 55.0;
const MAX_SUBSTEPS: usize = 128;
/// The f64 buffers of the circulation for each cell. The part of the
/// equatorial band of each cell is a `usize` of 8 bytes.
pub const F64_PER_CELL: usize = 42;

/// The currents of a run.
pub struct Circulation {
    /// The density of the air at the surface, in kg/m³.
    density: f64,
    /// The bands of latitude of the zonal model at each cell.
    bands: crate::air::Bands,
    /// The sum of the square of the speed of the synoptic eddies of each
    /// cell over the steps of the month, in m²/s², and the steps.
    eddy_sum: Vec<f64>,
    eddy_steps: f64,
    /// The mean of the square of the eddy speed of the last month.
    eddy_mean: Vec<f64>,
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
    /// The anomaly of the depth of the thermocline, in m.
    thermo_h: Vec<f64>,
    /// The weight of the surface temperature in the upwelled water.
    thermo_w: Vec<f64>,
    /// The connected part of the equatorial band of each cell, or
    /// `usize::MAX` outside the band.
    thermo_part: Vec<usize>,
    /// The volume flux out of each sea cell through each edge in
    /// the surface layer and in the deep layer, and the net upward flux of
    /// each sea cell, as rates of the surface layer of the cell in 1/s.
    flux_top: Vec<[f64; 4]>,
    flux_deep: Vec<[f64; 4]>,
    rise: Vec<f64>,
    /// R22 loop (MOC_ABYSS=1): the overturning part of `flux_top` and of
    /// `rise`. Its deep branch carries the heat in an abyss below the deep
    /// layer.
    flux_o: Vec<[f64; 4]>,
    rise_o: Vec<f64>,
    /// The heat capacity of the water of the surface layer, in
    /// J/(m² K).
    mixed_capacity: f64,
    overturning: Overturning,
}

/// The mean depth of the equatorial thermocline H, in m, of Jin (1997b,
/// Sect. 2).
const THERMO_H: f64 = 150.0;
/// The sharpness δ of the equatorial thermocline, in m. Tuned.
const THERMO_DELTA_M: f64 = 25.0;
/// The speed c0 of the first baroclinic Kelvin wave of the equatorial
/// ocean, in m/s: the gravity wave speed of the first baroclinic mode is
/// 2.5 to 3 m/s near the equator (Chelton et al. 1998).
const KELVIN_SPEED: f64 = 2.9;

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
    let eps = EKMAN_DAMPING;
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
            bands: crate::air::Bands::new(grid),
            eddy_sum: zeros(),
            eddy_steps: 0.0,
            eddy_mean: zeros(),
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
            thermo_h: vec![0.0; grid.len()],
            thermo_w: vec![0.0; grid.len()],
            thermo_part: vec![usize::MAX; grid.len()],
            flux_top: vec![[0.0; 4]; n],
            flux_deep: vec![[0.0; 4]; n],
            rise: zeros(),
            flux_o: vec![[0.0; 4]; n],
            rise_o: zeros(),
            mixed_capacity: setup.params.ocean_capacity,
            overturning: Overturning::new(grid, setup),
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
        if self.eddy_steps > 0.0 {
            for (m, s) in self.eddy_mean.iter_mut().zip(&mut self.eddy_sum) {
                *m = *s / self.eddy_steps;
                *s = 0.0;
            }
            self.eddy_steps = 0.0;
        }
        // The wind stress, in N/m², in `scratch`. The speed adds the
        // synoptic eddies, as the speed of the surface fluxes does.
        for i in 0..grid.len() {
            let c = grid.center(i);
            let (e, nn) = east_north(c);
            let u = add(scale(e, east[i]), scale(nn, north[i]));
            let speed = (dot(u, u) + self.eddy_mean[i] + GUST * GUST).sqrt();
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
            let ekman = balance(tau, c, EKMAN_DAMPING, 2.0 * omega * c[2]);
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
                // The surface layer carries the opposite of the deep flow of
                // the overturning.
                let volume = grid.area(i) * a * a * depth;
                self.ekman_flow[i][k] -= self.overturning.flow()[i][k] / volume;
            }
        }
        // The upwelled water comes from the base of the mixed layer.
        self.thermocline(grid, setup, THERMO_DELTA_M, KELVIN_SPEED, depth);
        // The two layers of Codron (2012, Sect. 2.3). The Ekman flow in the
        // surface layer carries the upstream surface temperature, and the
        // return flow in the deep layer carries the upstream deep
        // temperature. The divergence of the Ekman flow is a vertical flow
        // that carries the temperature of the layer that it leaves: deep
        // water up where the flow diverges, and surface water down where it
        // converges.
        let mut worst: f64 = 0.0;
        let abyss = std::env::var_os("ISOTHERM_MOC_ABYSS").is_some();
        for i in 0..n {
            self.inflow[i] = [0.0; 4];
            self.deep_inflow[i] = [0.0; 4];
            self.upwelling[i] = 0.0;
            self.downwelling[i] = 0.0;
            self.stability[i] = 0.0;
            self.flux_top[i] = [0.0; 4];
            self.flux_deep[i] = [0.0; 4];
            self.rise[i] = 0.0;
            self.flux_o[i] = [0.0; 4];
            self.rise_o[i] = 0.0;
            if setup.land[i] {
                continue;
            }
            let volume = grid.area(i) * a * a;
            for k in 0..4 {
                let gyre = self.transport[i][k] * setup.params.current_heat / (volume * depth);
                let flow = self.ekman_flow[i][k];
                self.flux_top[i][k] = gyre + flow;
                self.flux_deep[i][k] = -flow;
                // The geostrophic flow fills the thermocline, so the deep
                // layer moves with it.
                self.flux_deep[i][k] += gyre * setup.params.ocean_deep_m / THERMOCLINE_M;
                self.rise[i] += flow;
                if abyss && !setup.land[grid.edges(i)[k].neighbor as usize] {
                    let o = -self.overturning.flow()[i][k] / (volume * depth);
                    self.flux_o[i][k] = o;
                    self.rise_o[i] += o;
                }
            }
            let (mut inflow, mut outflow) = (0.0, 0.0);
            let mut total = 0.0;
            for k in 0..4 {
                let gyre =
                    (-self.transport[i][k]).max(0.0) * setup.params.current_heat / (volume * depth);
                let flow = self.ekman_flow[i][k];
                self.inflow[i][k] = gyre + (-flow).max(0.0);
                self.deep_inflow[i][k] = flow.max(0.0) * deep_share;
                // The deep layer moves with the geostrophic flow at
                // transport / (volume H_t).
                self.deep_inflow[i][k] += (-self.transport[i][k]).max(0.0)
                    * setup.params.current_heat
                    / (volume * THERMOCLINE_M);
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

    /// Sets the depth of the thermocline in the equatorial wave guide.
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
    /// (after Jin 1997), so the upwelling cools the surface by
    /// w (T_s - T_d) less. The weight of the equatorial Kelvin
    /// wave, exp(-y² / (2 L²)) (Gill 1980), blends it into the deep
    /// temperature away from the equator.
    #[allow(clippy::needless_range_loop)]
    fn thermocline(&mut self, grid: &Grid, setup: &Setup, delta: f64, c0: f64, depth: f64) {
        let n = grid.len();
        let a = setup.radius_m;
        let beta = 2.0 * setup.omega.abs() / a;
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
        // The solve starts from a flat thermocline each month, so a restored
        // run, which solves the month again, gives the same depth.
        let h = &mut self.thermo_h;
        h.fill(0.0);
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
    }

    /// The anomaly of the depth of the thermocline, in m.
    pub fn thermo_h(&self) -> &[f64] {
        &self.thermo_h
    }

    /// The volume flux out of each sea cell through each edge in the
    /// surface layer and in the deep layer, as rates of the surface layer of
    /// the cell in 1/s.
    pub fn flux(&self) -> (&[[f64; 4]], &[[f64; 4]]) {
        (&self.flux_top, &self.flux_deep)
    }

    /// The net upward flux of each sea cell, as a rate of its surface layer
    /// in 1/s, and the sum of the rates of the cell in the advection.
    pub fn vertical(&self) -> (&[f64], &[f64]) {
        (&self.rise, &self.stability)
    }

    /// The weight of the surface temperature in the upwelled water of each
    /// cell, and the connected part of the equatorial band of each cell, or
    /// `usize::MAX` outside the band.
    pub fn thermo_mix(&self) -> (&[f64], &[usize]) {
        (&self.thermo_w, &self.thermo_part)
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
        // The warm upwelled water of a deep thermocline comes from the warm
        // layer that the tilt of the thermocline moves to the west, so the
        // mean depth anomaly is zero (Jin 1997). Its extra heat,
        // `w (T − T_d)` of the upwelling, is taken back from the upwelling
        // of the same connected part of the band, in proportion to the
        // upwelling, so the transport keeps the heat.
        let parts = self
            .thermo_part
            .iter()
            .filter(|&&p| p != usize::MAX)
            .max()
            .map_or(0, |p| p + 1);
        for _ in 0..self.substeps {
            self.old.copy_from_slice(t);
            self.old_deep.copy_from_slice(deep);
            self.flux_step(grid, water, freezing_k, capacity, h, parts, t, deep, heat);
        }
        let deep_capacity = self.deep_capacity;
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

    /// One sub-step `h` of the flux form of the advection. Each edge moves
    /// the upwind temperature out of one cell into the other, and the
    /// vertical flow moves the temperature of the layer that it leaves, so
    /// the transport keeps the heat. The rates of a cell whose sum exceeds 1 / h shrink, and each edge takes
    /// the smaller shrink of its two cells, so the fluxes stay equal and
    /// opposite.
    #[allow(clippy::too_many_arguments, clippy::needless_range_loop)]
    fn flux_step(
        &self,
        grid: &Grid,
        water: &[Water],
        freezing_k: f64,
        capacity: f64,
        h: f64,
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
        if parts > 0 {
            let mut sums = vec![[0.0f64; 2]; parts];
            for i in 0..n {
                let p = self.thermo_part[i];
                if p == usize::MAX || water[i] == Water::Land {
                    continue;
                }
                let up = grid.area(i) * (self.rise[i] - self.rise_o[i]).max(0.0) * shrink(i);
                sums[p][0] += up * self.thermo_w[i] * (own(i) - self.old_deep[i]);
                sums[p][1] += up;
            }
            for (b, s) in payback.iter_mut().zip(&sums) {
                *b = if s[1] > 0.0 { s[0] / s[1] } else { 0.0 };
            }
        }
        // The abyss takes the sinking water and gives it back where it
        // rises, at the mean temperature of the sinking water.
        let abyss_t = {
            let (mut sum, mut w) = (0.0, 0.0);
            for i in 0..n {
                if water[i] != Water::Land && self.rise_o[i] < 0.0 {
                    let a = -self.rise_o[i] * grid.area(i) * shrink(i);
                    sum += a * own(i);
                    w += a;
                }
            }
            if w > 0.0 { sum / w } else { 0.0 }
        };
        // R22 loop (MOC_THERMO=1): the upper branch of the overturning
        // flows in the deep layer, the warm water path (Gordon 1986).
        let thermo = std::env::var_os("ISOTHERM_MOC_THERMO").is_some();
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
                let o = self.flux_o[i][k] * if thermo { 1.0 } else { 0.0 };
                let flux = (self.flux_top[i][k] - o) * g;
                top -= flux * if flux > 0.0 { t_i } else { own(j) };
                let flux = (self.flux_deep[i][k] + self.flux_o[i][k] + o) * g;
                bottom -= flux * if flux > 0.0 { d_i } else { self.old_deep[j] };
            }
            let rise_o = self.rise_o[i] * f * area;
            if !thermo {
                top += rise_o * if rise_o > 0.0 { abyss_t } else { t_i };
            } else if rise_o > 0.0 {
                // The abyss water rises into the deep layer.
                bottom += rise_o * abyss_t;
            } else {
                // The deep layer brings the upper branch to the surface,
                // and the surface water sinks to the abyss.
                top -= rise_o * (d_i - t_i);
                bottom += rise_o * d_i;
            }
            let rise = (self.rise[i] - self.rise_o[i]) * f * area;
            if rise > 0.0 {
                // The share w of the upwelled water is warm water from above
                // the thermocline.
                let up_t = d_i + self.thermo_w[i] * (t_i - d_i);
                top += rise * up_t;
                if self.thermo_part[i] != usize::MAX {
                    top -= rise * payback[self.thermo_part[i]];
                }
                bottom -= rise * d_i;
            } else {
                top += rise * t_i;
                bottom -= rise * t_i;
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

    /// Ends a month of the overturning: moves the salt with the rates of the
    /// month, adds its fresh water, and sets the sinking from the mean
    /// sea surface temperature of the month in `means` and the ice cover of
    /// the last year. The next [`Circulation::month_end_from`] uses the new
    /// sinking.
    pub fn overturning_month_end(&mut self, grid: &Grid, setup: &Setup, means: &Means) {
        let Some(sst) = partial_mean(means, Output::SeaSurfaceTemperature) else {
            return;
        };
        let cover = if std::env::var_os("ISOTHERM_MOC_ICEMONTH").is_some() {
            partial_mean(means, Output::IceCover).unwrap_or_default()
        } else {
            winter_cover(means, partial_mean(means, Output::IceCover))
        };
        let rates = Rates {
            top: &self.flux_top,
            deep: &self.flux_deep,
            rise: &self.rise,
            stability: &self.stability,
        };
        self.overturning.month_end(grid, setup, rates, &sst, &cover);
        self.add_rotational(grid, setup);
    }

    /// Adds the square of the speed of the synoptic eddies of one step to
    /// the sums of the month, from the winds `u1` and `u2` of the layers of
    /// the zonal model in each band: the Eady growth rate times the mixing
    /// length, 0.31 (u1 − u2) L / L_R with L / L_R = min(1, 1.6 |f| / f45)
    /// (Eady 1949; Held and Larichev 1996), as in the surface fluxes.
    pub fn add_eddy(&mut self, grid: &Grid, setup: &Setup, u1: &[f64], u2: &[f64]) {
        if std::env::var_os("ISOTHERM_EDDY_STRESS").is_none() {
            return;
        }
        for i in 0..grid.len() {
            let lat = grid.lat_lon(i).0;
            let f = 2.0 * setup.omega * lat.sin();
            let shear =
                ((self.bands.value(i, u1) - self.bands.value(i, u2)) * (f * lat).signum()).max(0.0);
            let ratio = (1.6 * f.abs() / (std::f64::consts::SQRT_2 * setup.omega.abs())).min(1.0);
            let u = 0.31 * shear * ratio;
            self.eddy_sum[i] += u * u;
        }
        self.eddy_steps += 1.0;
    }

    /// Adds the rotational part of the flow of the overturning to its
    /// potential flow (Stommel and Arons 1960). The upper layer gains the
    /// rising water and loses the sinking water, so its divergent transport
    /// `U` stretches the columns: the vorticity balance of the gyres gets
    /// the source ∇·(f U). The interior flow of the upper layer is then
    /// toward the equator, and a western boundary current carries the
    /// water to the sinking. The deep layer carries the opposite flow.
    fn add_rotational(&mut self, grid: &Grid, setup: &Setup) {
        if std::env::var_os("ISOTHERM_MOC_ROT").is_none() {
            return;
        }
        let n = grid.len();
        let a = setup.radius_m;
        let flow = self.overturning.flow();
        let mut forcing = vec![0.0; n];
        for i in (0..n).filter(|&i| !setup.land[i]) {
            let c = grid.center(i);
            let mut sum = 0.0;
            for (k, e) in grid.edges(i).iter().enumerate() {
                let mid = normalize(add(c, e.mid_offset));
                let f = 2.0 * setup.omega * mid[2];
                sum -= f * flow[i][k];
            }
            forcing[i] = sum / (grid.area(i) * a * a);
        }
        let mut rot = vec![[0.0; 4]; n];
        self.gyres.forced_transport(grid, setup, &forcing, &mut rot);
        for (row, r) in self.overturning.flow_mut().iter_mut().zip(&rot) {
            for k in 0..4 {
                row[k] -= r[k];
            }
        }
    }

    /// Sets the state of the overturning of a saved run, as
    /// [`Overturning::carry`] gives it, and sets the sinking and the
    /// currents from the last month that ended in `means`.
    pub fn restore_salt(&mut self, grid: &Grid, setup: &Setup, means: &Means, carry: &[f64]) {
        self.overturning.set_carry(carry);
        if let Some(sst) = last_mean(means, Output::SeaSurfaceTemperature) {
            let cover = winter_cover(means, last_mean(means, Output::IceCover));
            self.overturning.set_sinking(grid, setup, &sst, &cover);
            self.add_rotational(grid, setup);
            self.apply_stress(grid, setup, false);
        }
    }

    /// The northward heat transport of the currents across the latitude
    /// `lat`, in degrees, between the longitudes `lon0` and `lon1` in degrees
    /// east (0 to 360), in W, with the surface temperature `t` and the deep
    /// temperature `deep` of each cell, in K. Loop print.
    #[allow(clippy::too_many_arguments)]
    pub fn northward_heat(
        &self,
        grid: &Grid,
        setup: &Setup,
        t: &[f64],
        deep: &[f64],
        lat: f64,
        lon0: f64,
        lon1: f64,
    ) -> f64 {
        let a2 = setup.radius_m * setup.radius_m;
        let mut sum = 0.0;
        let abyss_t = {
            let (mut s, mut w) = (0.0, 0.0);
            for i in (0..grid.len()).filter(|&i| !setup.land[i] && self.rise_o[i] < 0.0) {
                s -= self.rise_o[i] * grid.area(i) * t[i];
                w -= self.rise_o[i] * grid.area(i);
            }
            if w > 0.0 { s / w } else { 273.15 }
        };
        for i in (0..grid.len()).filter(|&i| !setup.land[i]) {
            let (la, lo) = grid.lat_lon(i);
            let lo = lo.to_degrees().rem_euclid(360.0);
            if la.to_degrees() >= lat || lo < lon0 || lo > lon1 {
                continue;
            }
            let v = grid.area(i) * a2 * self.mixed_capacity;
            for (k, e) in grid.edges(i).iter().enumerate() {
                let j = e.neighbor as usize;
                if setup.land[j] || grid.lat_lon(j).0.to_degrees() < lat {
                    continue;
                }
                // In °C, so a net flow of a section carries no heat.
                let o = if std::env::var_os("ISOTHERM_MOC_THERMO").is_some() {
                    self.flux_o[i][k]
                } else {
                    0.0
                };
                let f = (self.flux_top[i][k] - o) * v;
                sum += f * (if f > 0.0 { t[i] } else { t[j] } - 273.15);
                let f = (self.flux_deep[i][k] + self.flux_o[i][k] + o) * v;
                sum += f * (if f > 0.0 { deep[i] } else { deep[j] } - 273.15);
                sum -= self.flux_o[i][k] * v * (abyss_t - 273.15);
            }
        }
        sum
    }

    /// The rates of the flow of the sea of the last month.
    pub fn rates(&self) -> Rates<'_> {
        Rates {
            top: &self.flux_top,
            deep: &self.flux_deep,
            rise: &self.rise,
            stability: &self.stability,
        }
    }

    /// The overturning and the salinity of the sea.
    pub fn overturning(&self) -> &Overturning {
        &self.overturning
    }

    pub fn overturning_mut(&mut self) -> &mut Overturning {
        &mut self.overturning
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
            &self.thermo_h,
            &self.thermo_w,
            &self.rise,
        ]
        .iter()
        .map(|v| v.capacity())
        .sum::<usize>()
            + self.thermo_part.capacity() * size_of::<usize>() / 8;
        let vectors = self.scratch.capacity() + self.current.capacity() + self.ekman.capacity();
        let rows = self.inflow.capacity()
            + self.transport.capacity()
            + self.ekman_flow.capacity()
            + self.deep_inflow.capacity()
            + self.flux_top.capacity()
            + self.flux_deep.capacity();
        ((f64s + 3 * vectors + 4 * rows) * 8) as u64
            + self.gyres.heap_bytes()
            + self.overturning.heap_bytes()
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

/// The mean of the output `o` over the sums of `means`, if they hold a
/// whole month.
pub(crate) fn partial_mean(means: &Means, o: Output) -> Option<Vec<f64>> {
    let p = means.partial();
    if p.count != STEPS_PER_MONTH {
        return None;
    }
    let k = f64::from(p.count);
    let i = means.outputs().iter().position(|&x| x == o)?;
    Some(
        p.sums[i]
            .iter()
            .map(|s| f64::from((s / k) as f32))
            .collect(),
    )
}

/// The largest monthly mean ice cover of each cell over the months of
/// `means` and the month `last`.
fn winter_cover(means: &Means, last: Option<Vec<f64>>) -> Vec<f64> {
    let mut cover = last.unwrap_or_default();
    for month in 0..12 {
        if let Some(values) = means.field(Output::IceCover).get(Period::Month(month)) {
            cover.resize(values.len(), 0.0);
            for (c, &v) in cover.iter_mut().zip(values) {
                *c = c.max(f64::from(v));
            }
        }
    }
    cover
}

/// The mean of the output `o` over the last month that ended in `means`.
fn last_mean(means: &Means, o: Output) -> Option<Vec<f64>> {
    if let Some(v) = partial_mean(means, o) {
        return Some(v);
    }
    let p = means.partial();
    let month = if p.count == 0 {
        p.month
    } else {
        (p.month + 11) % 12
    };
    means.outputs().iter().position(|&x| x == o)?;
    let values = means.field(o).get(Period::Month(month))?;
    Some(values.iter().map(|&v| f64::from(v)).collect())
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
