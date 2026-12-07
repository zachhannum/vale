//! The overturning circulation of the sea of tier 2: the salinity of the
//! two layers of the sea, the density of the surface water, and the flow of
//! the water that sinks where the surface water is dense.
//!
//! The sinking regions are the connected parts of the sea poleward of
//! `SINK_LAT` that the sea joins to the equator without a channel around
//! the planet (Toggweiler and Samuels 1995). A cell sinks if it has open
//! water all year, if its surface water is denser than the water at
//! `END_LAT` in the other hemisphere, and if it is at most `DEEP_MARGIN`
//! lighter than the densest open surface water of its connected sea. Each
//! region sinks `FLOW_LAW` times the mean excess of the density of these
//! cells, the flow law of Rahmstorf (1996, Eq. 3), spread in proportion to
//! the excess of each cell. The sinking water rises at the same rate per
//! area over the whole connected sea (Stommel and Arons 1960). The deep
//! layer carries it from the sinking cells to the rising cells as a
//! potential flow, and the surface layer carries it back.

use crate::grid::Grid;
use crate::{STEPS_PER_MONTH, Setup};

/// The fixed salinity that turns a flux of fresh water into a flux of salt,
/// in g/kg, of Rahmstorf (1996, Sect. 2).
pub const REFERENCE_SALINITY: f64 = 35.0;
/// The coefficients of the density of sea water at the surface of Roquet
/// et al. (2015, Eq. 17, Table 3): ρ − ρ₀ = b₀ S − (C_b / 2)(θ − θ₀)², with
/// S in g/kg and θ in °C.
const HALINE_B0: f64 = 0.77;
const CABBELING_CB: f64 = 0.011;
const THETA_0: f64 = -4.5;
/// The latitude poleward of which surface water sinks, in degrees. Tuned.
const SINK_LAT: f64 = 45.0;
/// The latitude of the southern end of the overturning cell of the
/// Atlantic, where its deep water leaves the basin, of Rahmstorf (1996,
/// Sect. 2), in degrees, and the half width of the band about it.
const END_LAT: f64 = 30.0;
const END_HALF_WIDTH: f64 = 5.0;
/// The flow of a sinking region per unit of the mean excess of the
/// density of its dense cells, in m³/s per kg/m³: the flow law of
/// Rahmstorf (1996, Eq. 3). Tuned to the overturning of the Atlantic at
/// 26° N of 17 Sv (McCarthy et al. 2015).
pub const FLOW_LAW: f64 = 14e6;
/// The largest monthly ice cover of the last year of a cell that sinks.
/// Deep convection needs open water in winter (Marshall and Schott 1999).
/// Tuned.
pub const OPEN_COVER: f64 = 0.15;
/// The most that the surface water of a sinking cell is lighter than the
/// densest open surface water of its connected sea, in kg/m³. Lighter
/// water sinks only to intermediate depths, as the water of the North
/// Pacific does (Warren 1983; Talley 1993). Tuned.
pub const DEEP_MARGIN: f64 = 0.8;
const WATER_DENSITY: f64 = 1025.0;
const ICE_DENSITY: f64 = 917.0;
const DAY_S: f64 = 86400.0;

/// The density of sea water at the surface minus the reference density,
/// in kg/m³, from the temperature in °C and the salinity in g/kg.
pub fn density(t_c: f64, salt: f64) -> f64 {
    HALINE_B0 * salt - 0.5 * CABBELING_CB * (t_c - THETA_0).powi(2)
}

/// The salinity and the overturning of a run.
pub struct Overturning {
    /// The salinity of the surface layer and of the deep layer of each sea
    /// cell, in g/kg.
    salt: Vec<f64>,
    salt_deep: Vec<f64>,
    /// The sums over the steps of the month of the fresh water into each
    /// sea cell, in kg/m² per day.
    fresh: Vec<f64>,
    steps: u32,
    /// The sums over the steps of the month of the ice of each cell, in m,
    /// and the mean ice of the month before.
    ice_sum: Vec<f64>,
    ice_start: Vec<f64>,
    /// The sea cell that takes the runoff of each land cell.
    mouth: Vec<u32>,
    /// True for each sea cell that the sea joins to the equator without a
    /// latitude whose circle is all sea.
    walled: Vec<bool>,
    /// The connected part of the sea of each sea cell.
    part: Vec<u32>,
    /// The sinking region of each sea cell: the connected parts of the
    /// walled sea poleward of `SINK_LAT`, or `u32::MAX`.
    region: Vec<u32>,
    /// The sinking of each sea cell, in m³/s.
    sink: Vec<f64>,
    /// R22 loop: the weight of the rising of each sea cell.
    rise_at: Vec<f64>,
    /// The potential of the deep flow, in m³/s.
    potential: Vec<f64>,
    /// The volume flux of the deep layer out of each sea cell through each
    /// edge, in m³/s. The surface layer carries the opposite flux.
    flow: Vec<[f64; 4]>,
    /// The sinking of each hemisphere, north and south, in m³/s.
    total: [f64; 2],
    /// The fresh water into each sea cell over the months since the last
    /// loop print, in kg/m². Loop print.
    water_log: Vec<f64>,
}

impl Overturning {
    pub fn new(grid: &Grid, setup: &Setup) -> Overturning {
        let n = grid.len();
        let land = &setup.land;
        let mouth = mouths(grid, land);
        let part = parts(grid, land);
        let walled = walled(grid, land);
        let candidate: Vec<bool> = (0..n)
            .map(|i| walled[i] && grid.lat_lon(i).0.to_degrees().abs() >= SINK_LAT)
            .collect();
        let region = parts(grid, &candidate.iter().map(|c| !c).collect::<Vec<_>>());
        let rise_at: Vec<f64> = {
            let r = rising(grid, land);
            let with: std::collections::HashSet<u32> =
                (0..n).filter(|&i| r[i]).map(|i| part[i]).collect();
            let any = |p: u32| with.contains(&p);
            let on = std::env::var_os("ISOTHERM_MOC_RISE").is_some();
            (0..n)
                .map(|i| {
                    if land[i] {
                        0.0
                    } else if !on || r[i] || !any(part[i]) {
                        1.0
                    } else {
                        0.0
                    }
                })
                .collect()
        };
        Overturning {
            salt: vec![REFERENCE_SALINITY; n],
            salt_deep: vec![REFERENCE_SALINITY; n],
            fresh: vec![0.0; n],
            steps: 0,
            ice_sum: vec![0.0; n],
            ice_start: vec![0.0; n],
            mouth,
            walled,
            part,
            region,
            sink: vec![0.0; n],
            rise_at,
            potential: vec![0.0; n],
            flow: vec![[0.0; 4]; n],
            total: [0.0; 2],
            water_log: vec![0.0; n],
        }
    }

    /// The salinity of the surface layer and of the deep layer, in g/kg,
    /// and the mean ice of the month before, in m.
    pub fn salt(&self) -> (&[f64], &[f64], &[f64]) {
        (&self.salt, &self.salt_deep, &self.ice_start)
    }

    /// Sets the salinity of the two layers, in g/kg.
    pub fn set_salt(&mut self, salt: &[f64], deep: &[f64]) {
        self.salt.copy_from_slice(salt);
        self.salt_deep.copy_from_slice(deep);
    }

    /// The state that a saved run keeps: the salinity of the two layers, the
    /// mean ice of the month before, and the sums of the fresh water and of
    /// the ice of the month so far, with their count of steps.
    pub fn carry(&self) -> Vec<f64> {
        let mut carry = Vec::with_capacity(5 * self.salt.len() + 1);
        for part in [
            &self.salt,
            &self.salt_deep,
            &self.ice_start,
            &self.fresh,
            &self.ice_sum,
        ] {
            carry.extend_from_slice(part);
        }
        carry.push(f64::from(self.steps));
        carry
    }

    /// Sets the state of [`Overturning::carry`].
    pub fn set_carry(&mut self, carry: &[f64]) {
        let n = self.salt.len();
        let parts = [
            &mut self.salt,
            &mut self.salt_deep,
            &mut self.ice_start,
            &mut self.fresh,
            &mut self.ice_sum,
        ];
        for (k, part) in parts.into_iter().enumerate() {
            part.copy_from_slice(&carry[k * n..(k + 1) * n]);
        }
        self.steps = carry[5 * n] as u32;
    }

    /// Sets the mean ice of the month before, in m.
    pub fn set_ice(&mut self, ice: &[f64]) {
        self.ice_start.copy_from_slice(ice);
    }

    /// The sinking of each sea cell, in m³/s.
    pub fn sink(&self) -> &[f64] {
        &self.sink
    }

    /// The sinking of the north and of the south, in m³/s.
    pub fn total(&self) -> [f64; 2] {
        self.total
    }

    /// The volume flux of the deep layer out of each sea cell through each
    /// edge, in m³/s.
    pub fn flow(&self) -> &[[f64; 4]] {
        &self.flow
    }

    /// The volume flux of the deep layer, to change.
    pub fn flow_mut(&mut self) -> &mut [[f64; 4]] {
        &mut self.flow
    }

    /// Adds the fresh water of one step: the precipitation minus the
    /// evaporation of each sea cell and the runoff of each land cell, in
    /// mm/day, and the ice of each cell, in m.
    pub fn add_fresh(
        &mut self,
        setup: &Setup,
        precip: &[f64],
        evap: &[f64],
        runoff: &[f64],
        ice: &[f64],
    ) {
        for i in 0..self.fresh.len() {
            self.ice_sum[i] += ice[i];
            if !setup.land[i] {
                self.fresh[i] += precip[i] - evap[i];
            } else if self.mouth[i] != u32::MAX {
                self.fresh[i] += runoff[i];
            }
        }
        self.steps += 1;
    }

    /// Adds the sums over `steps` steps of the precipitation `precip`, the
    /// evaporation `evap`, and the runoff `runoff` of each cell, in mm/day,
    /// and of the ice of each cell, in m.
    pub fn add_fresh_sums(
        &mut self,
        setup: &Setup,
        precip: &[f64],
        evap: &[f64],
        runoff: &[f64],
        ice: &[f64],
        steps: u32,
    ) {
        if steps > 0 {
            self.add_fresh(setup, precip, evap, runoff, ice);
            self.steps += steps - 1;
        }
    }

    /// Ends a month: moves the salt with the flux of the sea of the month,
    /// adds the fresh water of the month and of the ice, and sets the
    /// sinking from the mean surface temperature `sst_c` of the month, in
    /// °C, and from the salinity. `flux_top`, `flux_deep`, and `rise` are
    /// the rates of the circulation, and `stability` their sums, as in
    /// [`crate::circulation::Circulation::flux`].
    #[allow(clippy::too_many_arguments)]
    pub fn month_end(
        &mut self,
        grid: &Grid,
        setup: &Setup,
        rates: Rates<'_>,
        sst_c: &[f64],
        cover: &[f64],
    ) {
        let n = grid.len();
        let land = &setup.land;
        let month_s = f64::from(STEPS_PER_MONTH) * setup.dt;
        let mix_m = setup.params.ocean_capacity / (WATER_DENSITY * 3990.0);
        self.advect(grid, setup, &rates, month_s, mix_m);
        // The fresh water of the month, in kg/m², into the surface layer of
        // each sea cell: the precipitation minus the evaporation, the
        // runoff of the land, and the melt of the ice minus the growth.
        let steps = f64::from(self.steps.max(1));
        let ice: Vec<f64> = self.ice_sum.iter().map(|s| s / steps).collect();
        let mut water = vec![0.0; n];
        for i in 0..n {
            let mean = self.fresh[i] / steps * month_s / DAY_S;
            if land[i] {
                let m = self.mouth[i];
                if m != u32::MAX {
                    water[m as usize] += mean * grid.area(i) / grid.area(m as usize);
                }
            } else {
                water[i] += mean - ICE_DENSITY * (ice[i] - self.ice_start[i]);
            }
        }
        // Diagnostic loop switch ISOTHERM_MOC_FLUX (Sv): moves fresh water
        // from the Atlantic to the Pacific, 30° S to 65° N.
        if let Some(sv) = std::env::var("ISOTHERM_MOC_FLUX")
            .ok()
            .and_then(|v| v.parse::<f64>().ok())
        {
            let basin = |i: usize| {
                let (la, lo) = grid.lat_lon(i);
                let (la, lo) = (la.to_degrees(), lo.to_degrees().rem_euclid(360.0));
                if land[i] || !(-30.0..=65.0).contains(&la) {
                    0
                } else if (120.0..280.0).contains(&lo) {
                    2
                } else if lo >= 280.0 || lo < 20.0 {
                    1
                } else {
                    0
                }
            };
            let r2 = setup.radius_m * setup.radius_m;
            let mut area = [0.0f64; 3];
            for i in 0..n {
                area[basin(i)] += grid.area(i) * r2;
            }
            let kg = sv * 1e6 * 1000.0 * month_s;
            for i in 0..n {
                match basin(i) {
                    1 => water[i] -= kg / area[1],
                    2 => water[i] += kg / area[2],
                    _ => {}
                }
            }
        }
        // The virtual flux of salt, with the mean over the sea taken out, so
        // the salt of the sea stays the same.
        let (mut sum, mut area) = (0.0, 0.0);
        for i in (0..n).filter(|&i| !land[i]) {
            sum += water[i] * grid.area(i);
            area += grid.area(i);
        }
        let mean = if area > 0.0 { sum / area } else { 0.0 };
        for i in (0..n).filter(|&i| !land[i]) {
            self.water_log[i] += water[i] - mean;
            let kg = (water[i] - mean) / (WATER_DENSITY * mix_m);
            self.salt[i] -= REFERENCE_SALINITY * kg;
        }
        self.fresh.fill(0.0);
        self.ice_sum.fill(0.0);
        self.steps = 0;
        self.ice_start.copy_from_slice(&ice);
        self.set_sinking(grid, setup, sst_c, cover);
    }

    /// Moves the salt of the two layers for `time` seconds with the rates
    /// of the circulation, in the flux form of the heat of
    /// [`crate::circulation::Circulation::advect`], and mixes the salt of
    /// the surface layer with the eddy diffusivity of its heat.
    #[allow(clippy::needless_range_loop)]
    fn advect(&mut self, grid: &Grid, setup: &Setup, rates: &Rates<'_>, time: f64, mix_m: f64) {
        let n = grid.len();
        let land = &setup.land;
        // The rate of the diffusion through each edge, in 1/s.
        let kappa = setup.params.ocean_diffusivity / (setup.radius_m * setup.radius_m);
        let mix = |i: usize, e: &crate::grid::Edge| kappa * e.length / e.distance / grid.area(i);
        let mixing: Vec<f64> = (0..n)
            .map(|i| {
                grid.edges(i)
                    .iter()
                    .filter(|e| !land[i] && !land[e.neighbor as usize])
                    .map(|e| mix(i, e))
                    .sum()
            })
            .collect();
        let worst = (0..n)
            .filter(|&i| !land[i])
            .map(|i| rates.stability[i] + 2.0 * mixing[i])
            .fold(0.0, f64::max);
        let steps = ((worst * time).ceil() as usize).max(1);
        let h = time / steps as f64;
        let deep_scale = mix_m / setup.params.ocean_deep_m;
        let mut old = vec![0.0; n];
        let mut old_deep = vec![0.0; n];
        let shrink = |i: usize| {
            let sum = rates.stability[i] * h;
            if sum > 1.0 { 1.0 / sum } else { 1.0 }
        };
        for _ in 0..steps {
            old.copy_from_slice(&self.salt);
            old_deep.copy_from_slice(&self.salt_deep);
            for i in 0..n {
                if land[i] {
                    continue;
                }
                let area = grid.area(i);
                let f = shrink(i);
                let (s_i, d_i) = (old[i], old_deep[i]);
                let (mut top, mut bottom) = (0.0, 0.0);
                for (k, e) in grid.edges(i).iter().enumerate() {
                    let j = e.neighbor as usize;
                    if land[j] {
                        continue;
                    }
                    let g = f.min(shrink(j)) * area;
                    let flux = rates.top[i][k] * g;
                    top -= flux * if flux > 0.0 { s_i } else { old[j] };
                    let flux = rates.deep[i][k] * g;
                    bottom -= flux * if flux > 0.0 { d_i } else { old_deep[j] };
                    top += mix(i, e) * area * (old[j] - s_i);
                }
                let rise = rates.rise[i] * f * area;
                let carried = if rise > 0.0 { d_i } else { s_i };
                top += rise * carried;
                bottom -= rise * carried;
                self.salt[i] = s_i + h * top / area;
                self.salt_deep[i] = d_i + h * deep_scale * bottom / area;
            }
        }
    }

    /// The mean density of the surface water of the band about `END_LAT`
    /// of the south and of the north, minus the reference density, in
    /// kg/m³, from the density `rho` of each cell.
    fn end_density(&self, grid: &Grid, land: &[bool], rho: &[f64]) -> [f64; 2] {
        let mut end = [[0.0f64; 2]; 2];
        for i in (0..grid.len()).filter(|&i| !land[i]) {
            let lat = grid.lat_lon(i).0.to_degrees();
            if (lat.abs() - END_LAT).abs() <= END_HALF_WIDTH {
                let h = usize::from(lat >= 0.0);
                end[h][0] += rho[i] * grid.area(i);
                end[h][1] += grid.area(i);
            }
        }
        end.map(|[s, a]| if a > 0.0 { s / a } else { f64::INFINITY })
    }

    /// Sets the sinking of each sea cell from the surface temperature
    /// `sst_c`, in °C, the largest monthly ice cover of the last year
    /// `cover`, from 0 to 1, and the salinity, and solves the deep flow.
    #[allow(clippy::needless_range_loop)]
    pub fn set_sinking(&mut self, grid: &Grid, setup: &Setup, sst_c: &[f64], cover: &[f64]) {
        let n = grid.len();
        let land = &setup.land;
        let mut rho = vec![0.0; n];
        for i in (0..n).filter(|&i| !land[i]) {
            rho[i] = density(sst_c[i], self.salt[i]);
        }
        let parts = count(&self.part);
        // The densest surface water of the open sinking cells of each
        // connected part of the sea.
        let mut densest = vec![f64::NEG_INFINITY; parts];
        let open_cover: f64 = std::env::var("ISOTHERM_MOC_ICE")
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(OPEN_COVER);
        let open = |i: usize| cover.get(i).copied().unwrap_or(0.0) < open_cover;
        for i in (0..n).filter(|&i| self.region[i] != u32::MAX && open(i)) {
            let p = self.part[i] as usize;
            densest[p] = densest[p].max(rho[i]);
        }
        let end = self.end_density(grid, land, &rho);
        // The excess of each dense cell, and the sums of the excess times
        // the area and of the area of each sinking region.
        let mut excess = vec![0.0; n];
        let mut sums = vec![[0.0f64; 2]; count(&self.region)];
        for i in (0..n).filter(|&i| self.region[i] != u32::MAX && open(i)) {
            let lat = grid.lat_lon(i).0;
            // The other end of the cell is in the other hemisphere.
            let e = rho[i] - end[usize::from(lat < 0.0)];
            if e > 0.0 && rho[i] >= densest[self.part[i] as usize] - DEEP_MARGIN {
                excess[i] = e;
                let r = self.region[i] as usize;
                sums[r][0] += e * grid.area(i);
                sums[r][1] += grid.area(i);
            }
        }
        // Each region sinks k times the mean excess of its dense cells
        // (Rahmstorf 1996, Eq. 3), spread in proportion to the excess
        // times the area. The sum of the excess times the area over the
        // sum of the area is the mean, so each cell sinks k e a / A.
        self.total = [0.0; 2];
        let mut part_sink = vec![0.0; parts];
        let mut part_area = vec![0.0; parts];
        for i in (0..n).filter(|&i| !land[i]) {
            part_area[self.part[i] as usize] += grid.area(i) * self.rise_at[i];
            self.sink[i] = 0.0;
            if excess[i] > 0.0 {
                let area = sums[self.region[i] as usize][1];
                self.sink[i] = std::env::var("ISOTHERM_MOC_K")
                    .ok()
                    .and_then(|v| v.parse::<f64>().ok())
                    .map_or(FLOW_LAW, |k| k * 1e6)
                    * excess[i]
                    * grid.area(i)
                    / area;
                part_sink[self.part[i] as usize] += self.sink[i];
                self.total[usize::from(grid.lat_lon(i).0 < 0.0)] += self.sink[i];
            }
        }
        // The source of the deep layer: the sinking minus the rising, which
        // is the same per area over the connected sea.
        let mut source = vec![0.0; n];
        for i in (0..n).filter(|&i| !land[i]) {
            let p = self.part[i] as usize;
            source[i] = self.sink[i] - part_sink[p] * grid.area(i) * self.rise_at[i] / part_area[p];
        }
        solve_potential(grid, land, &source, &mut self.potential);
        for i in 0..n {
            self.flow[i] = [0.0; 4];
            if land[i] {
                continue;
            }
            for (k, e) in grid.edges(i).iter().enumerate() {
                let j = e.neighbor as usize;
                if land[j] {
                    continue;
                }
                self.flow[i][k] = e.length / e.distance * (self.potential[i] - self.potential[j]);
            }
        }
    }

    /// The sinking, in m³/s, and the mean surface salinity, in g/kg, of the
    /// sea cells between the latitudes `lat0` and `lat1` and the longitudes
    /// `lon0` and `lon1`, in degrees (0 to 360). Loop print.
    pub fn region(&self, grid: &Grid, setup: &Setup, lat: [f64; 2], lon: [f64; 2]) -> [f64; 4] {
        let (mut sink, mut salt, mut area, mut water) = (0.0, 0.0, 0.0, 0.0);
        for i in (0..grid.len()).filter(|&i| !setup.land[i]) {
            let (la, lo) = grid.lat_lon(i);
            let (la, lo) = (la.to_degrees(), lo.to_degrees().rem_euclid(360.0));
            if la < lat[0] || la > lat[1] || lo < lon[0] || lo > lon[1] {
                continue;
            }
            sink += self.sink[i];
            salt += self.salt[i] * grid.area(i);
            water += self.water_log[i] * grid.area(i);
            area += grid.area(i);
        }
        let mean = |x: f64| if area > 0.0 { x / area } else { 0.0 };
        let r2 = setup.radius_m * setup.radius_m;
        [
            sink,
            mean(salt),
            mean(water),
            water * r2 / (1000.0 * 365.25 * DAY_S * 1e6),
        ]
    }

    /// Clears the fresh water of the loop print.
    pub fn clear_log(&mut self) {
        self.water_log.fill(0.0);
    }

    /// The northward volume flux of the surface layer of the overturning
    /// across the latitude `lat` in degrees, between the longitudes `lon0`
    /// and `lon1` in degrees east (0 to 360), in m³/s.
    pub fn northward(&self, grid: &Grid, setup: &Setup, lat: f64, lon0: f64, lon1: f64) -> f64 {
        let mut sum = 0.0;
        for i in (0..grid.len()).filter(|&i| !setup.land[i]) {
            let (la, lo) = grid.lat_lon(i);
            let lo = lo.to_degrees().rem_euclid(360.0);
            if la.to_degrees() >= lat || lo < lon0 || lo > lon1 {
                continue;
            }
            for (k, e) in grid.edges(i).iter().enumerate() {
                let j = e.neighbor as usize;
                if setup.land[j] || grid.lat_lon(j).0.to_degrees() < lat {
                    continue;
                }
                // The surface layer carries the opposite of the deep flow.
                sum -= self.flow[i][k];
            }
        }
        sum
    }

    pub fn heap_bytes(&self) -> u64 {
        let f64s = self.salt.capacity()
            + self.salt_deep.capacity()
            + self.fresh.capacity()
            + self.ice_start.capacity()
            + self.ice_sum.capacity()
            + self.sink.capacity()
            + self.potential.capacity()
            + self.water_log.capacity()
            + 4 * self.flow.capacity();
        let small = self.mouth.capacity() + self.part.capacity() + self.region.capacity();
        (f64s * 8 + small * 4 + self.walled.capacity()) as u64
    }
}

/// The heap bytes of the overturning for each cell: 12 f64, 3 u32, and a
/// bool.
pub const BYTES_PER_CELL: u64 = 12 * 8 + 3 * 4 + 1;

/// The rates of the circulation that move the salt.
pub struct Rates<'a> {
    pub top: &'a [[f64; 4]],
    pub deep: &'a [[f64; 4]],
    pub rise: &'a [f64],
    pub stability: &'a [f64],
}

/// The number of the parts in `part`, whose cells outside a part are
/// `u32::MAX`.
fn count(part: &[u32]) -> usize {
    part.iter()
        .filter(|&&p| p != u32::MAX)
        .max()
        .map_or(0, |&p| p as usize + 1)
}

/// The nearest sea cell of each land cell by steps across edges, or
/// `u32::MAX` for sea cells and for land with no sea.
fn mouths(grid: &Grid, land: &[bool]) -> Vec<u32> {
    let n = grid.len();
    let mut mouth = vec![u32::MAX; n];
    let mut front: Vec<usize> = (0..n).filter(|&i| !land[i]).collect();
    let mut from: Vec<u32> = (0..n as u32).collect();
    let mut seen: Vec<bool> = land.iter().map(|&l| !l).collect();
    while !front.is_empty() {
        let mut next = Vec::new();
        for &i in &front {
            for e in grid.edges(i) {
                let j = e.neighbor as usize;
                if !seen[j] {
                    seen[j] = true;
                    from[j] = from[i];
                    mouth[j] = from[i];
                    next.push(j);
                }
            }
        }
        front = next;
    }
    mouth
}

/// The connected part of the sea of each sea cell, or `u32::MAX` on land.
fn parts(grid: &Grid, land: &[bool]) -> Vec<u32> {
    let n = grid.len();
    let mut part = vec![u32::MAX; n];
    let mut count = 0;
    for start in 0..n {
        if land[start] || part[start] != u32::MAX {
            continue;
        }
        part[start] = count;
        let mut stack = vec![start];
        while let Some(i) = stack.pop() {
            for e in grid.edges(i) {
                let j = e.neighbor as usize;
                if !land[j] && part[j] == u32::MAX {
                    part[j] = count;
                    stack.push(j);
                }
            }
        }
        count += 1;
    }
    part
}

/// The rows of a latitude raster with twice the resolution of the grid
/// that are channels, and the row of each cell.
fn channel_rows<'a>(grid: &'a Grid, land: &[bool]) -> (Vec<bool>, impl Fn(usize) -> usize + 'a) {
    // The rows of a latitude raster with twice the resolution of the grid.
    let rows = 8 * grid.n();
    let cols = 2 * rows;
    let mut open_row = vec![true; rows];
    for (r, open) in open_row.iter_mut().enumerate() {
        let lat = ((r as f64 + 0.5) / rows as f64 - 0.5) * std::f64::consts::PI;
        for c in 0..cols {
            let lon = (c as f64 + 0.5) / cols as f64 * std::f64::consts::TAU;
            let d = [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()];
            if land[grid.cell_of(d)] {
                *open = false;
                break;
            }
        }
    }
    let row_of = move |i: usize| {
        let lat = grid.lat_lon(i).0;
        (((lat / std::f64::consts::PI + 0.5) * rows as f64) as usize).min(rows - 1)
    };
    // An open row with no land poleward of it is a polar cap of sea, not a
    // channel.
    let mut land_poleward = vec![false; rows];
    let mut seen = false;
    for r in 0..rows / 2 {
        land_poleward[r] = seen;
        seen |= !open_row[r];
    }
    seen = false;
    for r in (rows / 2..rows).rev() {
        land_poleward[r] = seen;
        seen |= !open_row[r];
    }
    for r in 0..rows {
        open_row[r] &= land_poleward[r];
    }
    (open_row, row_of)
}

/// R22 loop (MOC_RISE=1): true for each sea cell where the sinking water
/// rises. With a channel in a hemisphere, it rises in the latitudes of the
/// channel and poleward of them, where the westerlies drive the Ekman
/// divergence (Toggweiler and Samuels 1995; Marshall and Speer 2012).
/// Without a channel, it rises everywhere (Stommel and Arons 1960).
fn rising(grid: &Grid, land: &[bool]) -> Vec<bool> {
    let (open_row, row_of) = channel_rows(grid, land);
    let rows = open_row.len();
    let south = (0..rows / 2).rev().find(|&r| open_row[r]);
    let north = (rows / 2..rows).find(|&r| open_row[r]);
    (0..grid.len())
        .map(|i| {
            let r = row_of(i);
            !land[i]
                && match (south, north) {
                    (Some(s), _) if r <= s => true,
                    (_, Some(nn)) if r >= nn => true,
                    _ => false,
                }
        })
        .collect()
}

/// True for each sea cell where water can sink: the sea joins it to the
/// cells within 5° of the equator, and its hemisphere has no channel. A
/// channel is a latitude whose circle is all sea, with land poleward of it.
/// Across a channel, the zonal flow has no wall to hold a zonal pressure
/// gradient, so no geostrophic meridional flow closes an overturning cell,
/// and the deep water forms in the other hemisphere (Toggweiler and Samuels
/// 1995).
fn walled(grid: &Grid, land: &[bool]) -> Vec<bool> {
    let n = grid.len();
    let (open_row, row_of) = channel_rows(grid, land);
    let rows = open_row.len();
    let channel_south = open_row[..rows / 2].iter().any(|&o| o);
    let channel_north = open_row[rows / 2..].iter().any(|&o| o);
    let channel = |i: usize| open_row[row_of(i)];
    let mut walled = vec![false; n];
    let mut stack: Vec<usize> = (0..n)
        .filter(|&i| !land[i] && !channel(i) && grid.lat_lon(i).0.to_degrees().abs() < 5.0)
        .collect();
    for &i in &stack {
        walled[i] = true;
    }
    while let Some(i) = stack.pop() {
        for e in grid.edges(i) {
            let j = e.neighbor as usize;
            if !land[j] && !walled[j] && !channel(j) {
                walled[j] = true;
                stack.push(j);
            }
        }
    }
    for (i, w) in walled.iter_mut().enumerate() {
        let south = grid.lat_lon(i).0 < 0.0;
        if (south && channel_south) || (!south && channel_north) {
            *w = false;
        }
    }
    walled
}

/// Solves `Σ_j c_ij (φ_i − φ_j) = source_i` over the sea, with
/// `c_ij = length / distance` of each edge, by conjugate gradients from the
/// last solution. The source of each connected part sums to zero.
#[allow(clippy::needless_range_loop)]
fn solve_potential(grid: &Grid, land: &[bool], source: &[f64], phi: &mut [f64]) {
    let n = grid.len();
    let apply = |x: &[f64], out: &mut [f64]| {
        for i in 0..n {
            out[i] = 0.0;
            if land[i] {
                continue;
            }
            for e in grid.edges(i) {
                let j = e.neighbor as usize;
                if !land[j] {
                    out[i] += e.length / e.distance * (x[i] - x[j]);
                }
            }
        }
    };
    let diag: Vec<f64> = (0..n)
        .map(|i| {
            grid.edges(i)
                .iter()
                .filter(|e| !land[i] && !land[e.neighbor as usize])
                .map(|e| e.length / e.distance)
                .sum::<f64>()
        })
        .collect();
    let mut r = vec![0.0; n];
    apply(phi, &mut r);
    for i in 0..n {
        r[i] = if diag[i] > 0.0 { source[i] - r[i] } else { 0.0 };
    }
    let norm = |v: &[f64]| v.iter().map(|x| x * x).sum::<f64>().sqrt();
    let scale = norm(source);
    if scale == 0.0 {
        phi.fill(0.0);
        return;
    }
    let precond = |r: &[f64], z: &mut [f64]| {
        for i in 0..n {
            z[i] = if diag[i] > 0.0 { r[i] / diag[i] } else { 0.0 };
        }
    };
    let mut z = vec![0.0; n];
    precond(&r, &mut z);
    let mut p = z.clone();
    let mut ap = vec![0.0; n];
    let mut rz: f64 = r.iter().zip(&z).map(|(a, b)| a * b).sum();
    for _ in 0..4 * n {
        if norm(&r) <= 1e-10 * scale {
            break;
        }
        apply(&p, &mut ap);
        let pap: f64 = p.iter().zip(&ap).map(|(a, b)| a * b).sum();
        if pap <= 0.0 {
            break;
        }
        let alpha = rz / pap;
        for i in 0..n {
            phi[i] += alpha * p[i];
            r[i] -= alpha * ap[i];
        }
        precond(&r, &mut z);
        let rz_new: f64 = r.iter().zip(&z).map(|(a, b)| a * b).sum();
        if rz_new == 0.0 {
            break;
        }
        let beta = rz_new / rz;
        rz = rz_new;
        for i in 0..n {
            p[i] = z[i] + beta * p[i];
        }
    }
}
