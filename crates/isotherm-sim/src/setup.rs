//! The constants and the terrain of a run, and its first state. They do not
//! change during a run.

use isotherm_world::{Atmosphere, Planet, World};
use vale_terrain::TexelRect;

use crate::STEPS_PER_YEAR;
use crate::grid::{FACES, Grid, Vector, scale};
use crate::model::{Params, SIGMA, SNOW_BANDS, saturation};
use crate::ops::{gradient, tangent_part};
use crate::sun::{Sky, insolation};
use crate::water::{WaterState, snow_under_canopy};

/// The Boltzmann constant, in J/K, and the pressure of one atmosphere, in Pa.
const BOLTZMANN: f64 = 1.380_649e-23;
const ATM_PA: f64 = 101_325.0;

/// The second radiation constant `h c / k`, in m K.
const C2: f64 = 1.438_776_877e-2;

/// The share of the emission of a black body at `t` below the wavelength
/// `lambda_m`, from the series of Widger and Woodall (1976).
pub fn black_body_fraction(lambda_m: f64, t: f64) -> f64 {
    isotherm_world::black_body_fraction(lambda_m, t)
}

/// The derivative of [`black_body_fraction`] by the temperature:
/// `(15 / π⁴) x⁴ / ((eˣ − 1) T)`, with `x = h c / (k λ T)`.
pub fn black_body_slope(lambda_m: f64, t: f64) -> f64 {
    let x = C2 / (lambda_m * t);
    15.0 / std::f64::consts::PI.powi(4) * x.powi(4) / (x.exp_m1() * t)
}

/// The constants and the terrain of a run on one world and one grid.
#[derive(Clone, Debug)]
pub struct Setup {
    /// The share of the light that the air of each cell absorbs in one pass
    /// (loop switch VABS), or empty for `air_absorption` times the mass.
    pub absorption: Vec<f64>,
    pub params: Params,
    pub sky: Sky,
    pub atmosphere: Atmosphere,
    /// The length of a step, in s.
    pub dt: f64,
    /// `p_s D / (g R²)`, the factor of the Laplacian of moist static energy.
    pub diffusion: f64,
    /// The diffusivity at the reference gradient, in m²/s.
    pub base_diffusivity: f64,
    /// The largest diffusivity, in m²/s.
    pub max_diffusivity: f64,
    pub radius_m: f64,
    /// The gravity at the surface, in m/s².
    pub gravity: f64,
    /// The rotation rate, in rad/s, negative for a retrograde rotation.
    pub omega: f64,
    /// The tilt of the axis, in radians.
    pub tilt_rad: f64,
    /// The same side always faces the star.
    pub locked: bool,
    pub air_capacity: f64,
    pub lapse: f64,
    /// The pressure factor of the optical depth and the dry optical depth.
    pub pressure_factor: f64,
    pub dry_tau: f64,
    /// The conductance of the diffusion of the ocean on the unit sphere,
    /// in W/K.
    pub ocean_conductance: f64,
    /// The albedo of each surface at sea level at the top of the
    /// atmosphere, for the light of the star.
    pub albedo_sea: f64,
    pub albedo_snow: f64,
    pub albedo_ice: f64,
    /// The share of the light of the star at the top of the atmosphere that
    /// each surface at sea level absorbs.
    pub ground_share_snow: f64,
    pub ground_share_sea: f64,
    pub ground_share_ice: f64,
    pub land: Vec<bool>,
    /// The albedo of the open ground and of the snow of each land cell, and
    /// the share of the light that each absorbs, under the air above the
    /// mean height of the cell.
    pub land_albedo: Vec<[f64; 2]>,
    pub land_ground_share: Vec<[f64; 2]>,
    /// The mean height of the land of each cell, in m. A sea cell has 0.
    pub height_m: Vec<f64>,
    /// The mean depth of the sea of each sea cell, in m. A land cell has 0.
    pub sea_depth_m: Vec<f64>,
    /// The mean height of each band of the land of each cell, the quarters
    /// of its land from the lowest to the highest, and the standard
    /// deviation of the heights in each band, in m.
    pub band_height_m: Vec<[f64; SNOW_BANDS]>,
    pub band_relief_m: Vec<[f64; SNOW_BANDS]>,
    /// The mean of the squared height differences of adjacent terrain
    /// texels whose first texel lies in each cell, in m², with the sea at
    /// sea level, and the distance between the centers of adjacent texels
    /// on the sphere, in m.
    pub texel_diff2_m2: Vec<f64>,
    pub texel_m: f64,
    /// The share of the light of the star in the visible band.
    pub visible: f64,
    /// The share of the mass of the air of sea level above the mean height
    /// of each cell.
    pub air_mass: Vec<f64>,
    /// The gradient of the mean height of each cell, `∇z_s`, as a tangent
    /// vector in m/m.
    pub slope: Vec<Vector>,
    /// The density of the air at the surface, `ρ_a`, in kg/m³, and the
    /// mass of the column of humid air, `ρ_a H_q`, in kg/m².
    pub air_density: f64,
    pub column_kg: f64,
    /// The factor of the evaporation of the humidity setting.
    pub evaporation_factor: f64,
    /// The scale height of the specific humidity, in m, which is also the
    /// depth of the column.
    pub humidity_scale_m: f64,
    /// The heat capacity of the air that the wind of the lower layer
    /// carries across the edges, in J/(m² K): the share `1 − e^(−H_bl/H_s)`
    /// of the mass of the column in the boundary layer, with the scale
    /// height `H_s`.
    pub moving_capacity: f64,
    /// The share of the evaporation of a wet surface that the ground
    /// gives, from its surface resistance.
    pub ground_wetness: f64,
}

/// The optical shares of a cell in a step with its cloud cover.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Optics {
    /// The albedo of the cell at the top of the atmosphere.
    pub albedo: f64,
    /// The share of the light at the top of the atmosphere that the ground
    /// of a land cell absorbs, or the floes of a sea cell.
    pub ground: f64,
    /// The share that the open water of a sea cell absorbs.
    pub sea: f64,
}

/// The rotation rate of the Earth, in rad/s.
pub const EARTH_OMEGA: f64 = 7.292e-5;

/// The state of each cell that a step changes.
#[derive(Clone, Debug, PartialEq)]
pub struct State {
    /// The temperature at sea level, in K.
    pub temperature: Vec<f64>,
    /// The temperature of the ground of each land cell and of the surface
    /// of the floes of each sea cell, in K.
    pub ground: Vec<f64>,
    /// The thickness of the sea ice, in m.
    pub ice: Vec<f64>,
    /// The share of each sea cell under ice.
    pub ice_fraction: Vec<f64>,
    /// The temperature of the deep layer of the ocean below the mixed
    /// layer of each sea cell, in K.
    pub deep: Vec<f64>,
    /// The snow of each band of height of each land cell, and the snow on
    /// the floes of each sea cell in its first band, in kg/m².
    pub snow: Vec<f64>,
}

impl State {
    /// True when each value is finite, and each temperature is above 0 K.
    pub fn is_healthy(&self) -> bool {
        self.unhealthy().is_none()
    }

    /// The reason of the first value that is not finite, or of a
    /// temperature that is not above 0 K.
    pub fn unhealthy(&self) -> Option<&'static str> {
        let finite = |v: &[f64]| v.iter().all(|x| x.is_finite());
        let warm = |v: &[f64]| v.iter().all(|t| t.is_finite() && *t > 0.0);
        [
            (
                warm(&self.temperature),
                "The air temperature went out of range.",
            ),
            (
                finite(&self.ground),
                "The ground temperature went out of range.",
            ),
            (finite(&self.ice), "The sea ice went out of range."),
            (
                finite(&self.ice_fraction),
                "The share of the sea ice went out of range.",
            ),
            (warm(&self.deep), "The deep ocean went out of range."),
            (finite(&self.snow), "The snow went out of range."),
        ]
        .into_iter()
        .find(|(ok, _)| !ok)
        .map(|(_, why)| why)
    }

    pub fn heap_bytes(&self) -> u64 {
        ((self.temperature.capacity()
            + self.ground.capacity()
            + self.ice.capacity()
            + self.ice_fraction.capacity()
            + self.deep.capacity()
            + self.snow.capacity())
            * 8) as u64
    }
}

impl Setup {
    pub fn new(world: &World, grid: &Grid, params: Params) -> Setup {
        let planet: &Planet = &world.planet;
        let sky = Sky::new(planet);
        let atmosphere = planet.atmosphere;
        let ps = atmosphere.surface_pressure_pa;
        let g = planet.gravity;
        let omega = std::f64::consts::TAU / planet.rotation.sidereal_day_s.abs();
        let rotation = ((params.omega0 / omega).powi(2)).min(params.max_rotation_factor);
        let d = params.d0 * (ps / params.p0_pa) * rotation;
        let r = planet.radius_m;
        let terrain = sample_terrain(world, grid);
        let visible = planet.star.visible_fraction();
        let lapse = params.lapse(g);
        let (land_albedo, land_ground_share) = terrain
            .height_m
            .iter()
            .map(|&z| {
                let m = params.air_mass_above(z, lapse, g);
                let [open, snow] = [params.albedo_land, params.albedo_snow];
                (
                    [
                        params.albedo_under(open, visible, m),
                        params.albedo_under(snow, visible, m),
                    ],
                    [
                        params.ground_share_under(open, visible, m),
                        params.ground_share_under(snow, visible, m),
                    ],
                )
            })
            .unzip();
        let air_mass: Vec<f64> = terrain
            .height_m
            .iter()
            .map(|&z| params.air_mass_above(z, lapse, g))
            .collect();
        let mut slope = vec![[0.0; 3]; grid.len()];
        gradient(grid, &terrain.height_m, &mut slope);
        for (i, v) in slope.iter_mut().enumerate() {
            *v = scale(tangent_part(*v, grid.center(i)), 1.0 / r);
        }
        let air_density = ps / (params.gas_constant * params.standard_temperature_k);
        Setup {
            absorption: Vec::new(),
            visible,
            air_mass,
            slope,
            air_density,
            column_kg: air_density * params.humidity_depth_m,
            evaporation_factor: atmosphere.humidity.evaporation_factor(),
            humidity_scale_m: params.humidity_depth_m,
            moving_capacity: {
                let scale_height = params.gas_constant * params.standard_temperature_k / g;
                ps * params.cp / g * (1.0 - (-params.boundary_layer_m / scale_height).exp())
            },
            ground_wetness: crate::water::ground_wetness(&params, air_density),
            albedo_sea: params.albedo(params.albedo_sea, visible),
            albedo_snow: params.albedo(params.albedo_snow, visible),
            albedo_ice: params.albedo(params.albedo_ice, visible),
            ground_share_snow: params.ground_share(params.albedo_snow, visible),
            land_albedo,
            land_ground_share,
            ground_share_sea: params.ground_share(params.albedo_sea, visible),
            ground_share_ice: params.ground_share(params.albedo_ice, visible),
            sky,
            ocean_conductance: params.ocean_capacity * params.ocean_diffusivity / (r * r),
            atmosphere,
            dt: sky.period_s() / f64::from(STEPS_PER_YEAR),
            diffusion: ps * d / (g * r * r),
            base_diffusivity: d,
            radius_m: r,
            gravity: g,
            omega: std::f64::consts::TAU / planet.rotation.sidereal_day_s,
            tilt_rad: planet.rotation.tilt_deg.to_radians(),
            locked: {
                let orbit = sky.period_s();
                (1.0 / planet.rotation.sidereal_day_s - 1.0 / orbit).abs() * orbit < 0.01
            },
            max_diffusivity: params.d0 * params.max_rotation_factor,
            air_capacity: ps * params.cp / g,
            lapse,
            pressure_factor: (ps / params.p0_pa).powf(params.pressure_exponent),
            dry_tau: params.dry_optical_depth(&atmosphere),
            land: terrain.land,
            height_m: terrain.height_m,
            sea_depth_m: terrain.sea_depth_m,
            band_height_m: terrain.band_height_m,
            band_relief_m: terrain.band_relief_m,
            texel_diff2_m2: terrain.texel_diff2_m2,
            texel_m: terrain.texel_m,
            params,
        }
    }

    /// The share of the contrast of the start that a world keeps,
    /// `Ω / Ω_Earth`, at most 1.
    pub fn contrast_share(&self) -> f64 {
        (self.omega.abs() / EARTH_OMEGA).min(1.0)
    }

    /// The state at the balance of the yearly mean insolation and the
    /// outgoing infrared of each cell, with no snow and no ice, and with
    /// open water no colder than its freezing point. On a world that turns
    /// slower than the Earth, the difference of each temperature from the
    /// area mean is scaled by `contrast_share`: a local balance with no
    /// transport, such as a sea at 399 K under a fixed sun, would boil the
    /// air. Our own construction.
    pub fn initial_state(&self, grid: &Grid) -> State {
        let n = grid.len();
        let samples = 72;
        let stride = STEPS_PER_YEAR / samples;
        let mut mean = vec![0.0; n];
        let mut sun = vec![0.0; n];
        for k in 0..samples {
            let t0 = f64::from(k * stride) * self.dt;
            insolation(&self.sky, grid, t0, self.dt, &mut sun);
            for (sum, s) in mean.iter_mut().zip(&sun) {
                *sum += s / f64::from(samples);
            }
        }
        let mut temperature = vec![0.0; n];
        let mut ground = vec![0.0; n];
        for i in 0..n {
            let z = self.height_m[i];
            let (mut lo, mut hi) = (100.0, 400.0);
            for _ in 0..50 {
                let ts = (lo + hi) / 2.0;
                let albedo = if self.land[i] {
                    self.land_albedo[i][0]
                } else {
                    self.albedo_sea
                };
                let net = mean[i] * (1.0 - albedo) - self.olr(ts).0;
                if net > 0.0 { lo = ts } else { hi = ts }
            }
            let mut t = lo + self.lapse * z;
            if !self.land[i] {
                t = t.max(self.params.freezing_k);
            }
            temperature[i] = t;
            ground[i] = t - self.lapse * z;
        }
        let share = self.contrast_share();
        if share < 1.0 {
            let area = grid.areas();
            let total: f64 = area.iter().sum();
            let mean = temperature
                .iter()
                .zip(area)
                .map(|(t, a)| t * a)
                .sum::<f64>()
                / total;
            for i in 0..n {
                temperature[i] = mean + share * (temperature[i] - mean);
                ground[i] = temperature[i] - self.lapse * self.height_m[i];
            }
        }
        // The deep layer starts at the temperature of the return flow of
        // the 1.5-layer scheme of Codron (2012, Eq. 4), with α = 2/3.
        let tf = self.params.freezing_k;
        let deep = temperature.iter().map(|t| (2.0 * t + tf) / 3.0).collect();
        State {
            temperature,
            ground,
            ice: vec![0.0; n],
            ice_fraction: vec![0.0; n],
            deep,
            snow: vec![0.0; n * SNOW_BANDS],
        }
    }

    /// The water at the start of a run: air at the relative humidity of
    /// the energy balance, half of the field capacity in the soil, and no
    /// plants.
    pub fn initial_water(&self, state: &State) -> WaterState {
        let n = state.temperature.len();
        let p = &self.params;
        let ps = self.atmosphere.surface_pressure_pa;
        let humidity = (0..n)
            .map(|i| {
                let ta = state.temperature[i] - self.lapse * self.height_m[i];
                p.relative_humidity * saturation(ta, ps).0
            })
            .collect();
        let soil = (0..n)
            .map(|i| {
                if self.land[i] {
                    0.5 * p.field_capacity_kg
                } else {
                    0.0
                }
            })
            .collect();
        WaterState {
            humidity,
            soil,
            lai: vec![0.0; n],
            canopy: vec![0.0; n],
            rain: vec![0.0; n],
        }
    }

    /// The mass of the column of humid air of a cell, `ρ_a H_q m(z)`, in
    /// kg/m²: the column of sea level times the share of the air above the
    /// mean height of the cell.
    pub fn column(&self, i: usize) -> f64 {
        self.column_kg * self.air_mass[i]
    }

    /// The share of the precipitation of a cell that falls on each band of
    /// height: `exp(−Δz / H_q)` of the height `Δz` of the band above the
    /// mean height, over the mean of the bands, so the mean share is 1.
    pub fn band_shares(&self, i: usize) -> [f64; SNOW_BANDS] {
        let depth = self.params.humidity_depth_m;
        let z = self.height_m[i];
        let w: [f64; SNOW_BANDS] =
            std::array::from_fn(|k| (-(self.band_height_m[i][k] - z) / depth).exp());
        let mean = w.iter().sum::<f64>() / SNOW_BANDS as f64;
        w.map(|x| x / mean)
    }

    /// The share of the light that one pass through the air of sea level
    /// reflects with the cloud cover `cloud`, for a cell with the share
    /// `mass` of that air above it. The clear air reflects in proportion to
    /// its mass. The clouds of a cell are above its ground, so their part
    /// does not follow the mass. The result is per unit of mass, as
    /// [`Params::albedo_through`] takes it.
    pub fn reflection(&self, cloud: f64, mass: f64) -> f64 {
        let p = &self.params;
        let clouds = (p.air_reflectance - p.clear_reflectance) * cloud / p.mean_cloud;
        p.clear_reflectance + clouds / mass.max(1e-3)
    }

    /// The albedo and the shares of the light of the surfaces of a cell
    /// under the cloud cover `cloud`. The snow on land lies under the
    /// canopy `canopy`.
    pub fn optics(&self, state: &State, i: usize, cloud: f64, canopy: f64) -> Optics {
        let p = &self.params;
        let a_of = |m: f64| {
            self.absorption
                .get(i)
                .copied()
                .unwrap_or(p.air_absorption * m)
        };
        let v = self.visible;
        let f = self.cover(state, i);
        let r = self.reflection(cloud, if self.land[i] { self.air_mass[i] } else { 1.0 });
        if self.land[i] {
            let m = self.air_mass[i];
            let snow = snow_under_canopy(p, canopy);
            let (open, white) = (
                p.albedo_with(p.albedo_land, v, m, r, a_of(m)),
                p.albedo_with(snow, v, m, r, a_of(m)),
            );
            let (take, take_white) = (
                p.ground_share_with(p.albedo_land, v, m, r, a_of(m)),
                p.ground_share_with(snow, v, m, r, a_of(m)),
            );
            Optics {
                albedo: open + (white - open) * f,
                ground: take + (take_white - take) * f,
                sea: 0.0,
            }
        } else {
            let sea = p.albedo_with(p.albedo_sea, v, 1.0, r, a_of(1.0));
            let sea_take = p.ground_share_with(p.albedo_sea, v, 1.0, r, a_of(1.0));
            if f <= 0.0 {
                return Optics {
                    albedo: sea,
                    ground: 0.0,
                    sea: sea_take,
                };
            }
            let s = self.snow_on_ice(state, i);
            let (bare, white) = (
                p.floe_albedo(0.0, state.ground[i]),
                p.floe_albedo(1.0, state.ground[i]),
            );
            let ice = p.albedo_with(bare, v, 1.0, r, a_of(1.0));
            let snow = p.albedo_with(white, v, 1.0, r, a_of(1.0));
            let ice_take = p.ground_share_with(bare, v, 1.0, r, a_of(1.0));
            let snow_take = p.ground_share_with(white, v, 1.0, r, a_of(1.0));
            let floe = ice + (snow - ice) * s;
            Optics {
                albedo: sea + (floe - sea) * f,
                ground: ice_take + (snow_take - ice_take) * s,
                sea: sea_take,
            }
        }
    }

    /// The share of a cell under snow or sea ice.
    pub fn cover(&self, state: &State, i: usize) -> f64 {
        if self.land[i] {
            let snow = &state.snow[i * SNOW_BANDS..(i + 1) * SNOW_BANDS];
            snow.iter()
                .zip(self.band_relief_m[i])
                .map(|(&s, relief)| self.params.snow_cover(s, relief))
                .sum::<f64>()
                / SNOW_BANDS as f64
        } else {
            state.ice_fraction[i]
        }
    }

    /// The surface air temperature of a band of height `dz` above the mean
    /// height of its cell, with the free air `ta` and the surface air `ts` at
    /// the mean height. A band above the mean reaches out of the air that the
    /// ground warms or cools.
    pub fn band_temperature(&self, ta: f64, ts: f64, dz: f64) -> f64 {
        let reach = (-dz.max(0.0) / self.params.surface_layer_m).exp();
        ta - self.lapse * dz + (ts - ta) * reach
    }

    /// The share of the floes of a sea cell under snow.
    pub fn snow_on_ice(&self, state: &State, i: usize) -> f64 {
        let depth = state.snow[i * SNOW_BANDS] / self.params.snow_density;
        depth / (depth + self.params.snow_cover_m)
    }

    /// The conductance of the floes and their snow, in W/(m² K).
    pub fn floe_conductance(&self, state: &State, i: usize) -> f64 {
        let p = &self.params;
        let a = state.ice_fraction[i];
        let ice = (state.ice[i] / a).max(p.min_ice_m);
        let snow = state.snow[i * SNOW_BANDS] / p.snow_density;
        1.0 / (ice / p.ice_conductivity + snow / p.snow_conductivity)
    }

    /// The outgoing infrared at the surface temperature `ts` and its
    /// derivative, with the humidity of the air at `ts` and the mean cloud
    /// cover.
    pub fn olr(&self, ts: f64) -> (f64, f64) {
        self.cloudy_olr(ts, self.params.mean_cloud)
    }

    /// The longwave of the run, with the relative humidity of tier 1.
    pub fn longwave(&self) -> Longwave<'_> {
        Longwave {
            params: &self.params,
            pressure_factor: self.pressure_factor,
            dry_tau: self.dry_tau,
            surface_pressure_pa: self.atmosphere.surface_pressure_pa,
            lapse: self.lapse,
            relative_humidity: self.params.relative_humidity,
            fixed_vapor: false,
        }
    }

    /// The longwave of the run with the relative humidity `rh` of the air
    /// of a cell. The derivatives keep the humidity of the cell.
    pub fn longwave_at(&self, rh: f64) -> Longwave<'_> {
        Longwave {
            relative_humidity: rh,
            fixed_vapor: true,
            ..self.longwave()
        }
    }

    /// [`Longwave::cloudy_olr`] of the run.
    pub fn cloudy_olr(&self, ts: f64, cloud: f64) -> (f64, f64) {
        self.longwave().cloudy_olr(ts, cloud)
    }

    /// [`Longwave::gray_tau`] of the run.
    pub fn gray_tau(&self, ts: f64, cloud: f64) -> (f64, f64) {
        self.longwave().gray_tau(ts, cloud)
    }

    /// [`Longwave::window_share`] of the run.
    pub fn window_share(&self, t: f64) -> (f64, f64) {
        self.longwave().window_share(t)
    }

    /// [`Longwave::window_tau`] of the run.
    pub fn window_tau(&self, t: f64) -> (f64, f64) {
        self.longwave().window_tau(t)
    }

    /// [`Longwave::through`] of the run.
    pub fn through(&self, ta: f64, cloud: f64) -> f64 {
        self.longwave().through(ta, cloud)
    }

    /// The flux of heat from the ground at `tg` to the air at `ta`, both in
    /// K, and its derivatives by `tg` and by `ta`, under the cloud cover
    /// `cloud`: the sensible heat, the latent heat, and the net infrared
    /// between the ground and the air.
    pub fn ground_flux(&self, tg: f64, ta: f64, wetness: f64, cloud: f64) -> (f64, f64, f64) {
        self.ground_flux_at(&self.longwave(), tg, ta, wetness, cloud)
    }

    /// [`Setup::ground_flux`] with the infrared of `longwave`. The latent
    /// heat keeps the relative humidity of tier 1.
    pub fn ground_flux_at(
        &self,
        longwave: &Longwave,
        tg: f64,
        ta: f64,
        wetness: f64,
        cloud: f64,
    ) -> (f64, f64, f64) {
        let p = &self.params;
        let (qa, dqa) = saturation(ta, self.atmosphere.surface_pressure_pa);
        let humidity = (p.relative_humidity * qa, p.relative_humidity * dqa);
        self.surface_flux(longwave, tg, ta, wetness, cloud, humidity, f64::INFINITY)
    }

    /// [`Setup::ground_flux_at`] with the humidity `q` of the air, in
    /// kg/kg, which does not change with the temperature of the air. The
    /// latent heat is at most `most_latent`, in W/m².
    #[allow(clippy::too_many_arguments)]
    pub fn ground_flux_with(
        &self,
        longwave: &Longwave,
        tg: f64,
        ta: f64,
        wetness: f64,
        cloud: f64,
        q: f64,
        most_latent: f64,
    ) -> (f64, f64, f64) {
        self.surface_flux(longwave, tg, ta, wetness, cloud, (q, 0.0), most_latent)
    }

    /// The flux from the sea surface at `ts` to the air at `ta` (loop
    /// switch SPLIT): the sensible heat `k (T_s − T_a)`, the latent heat
    /// `wet (q_s(T_s) − q)` with the humidity `q` of the air, and the net
    /// infrared, with the derivatives by `ts` and by `ta`.
    #[allow(clippy::too_many_arguments)]
    pub fn sea_flux(
        &self,
        longwave: &Longwave,
        ts: f64,
        ta: f64,
        cloud: f64,
        q: f64,
        k: f64,
        wet: f64,
    ) -> (f64, f64, f64) {
        let (qs, dqs) = saturation(ts, self.atmosphere.surface_pressure_pa);
        let emissivity = 1.0 - longwave.through(ta, cloud);
        let flux = k * (ts - ta) + wet * (qs - q) + emissivity * SIGMA * (ts.powi(4) - ta.powi(4));
        let fg = k + wet * dqs + 4.0 * emissivity * SIGMA * ts.powi(3);
        let fa = -k - 4.0 * emissivity * SIGMA * ta.powi(3);
        (flux, fg, fa)
    }

    /// The flux of [`Setup::ground_flux_at`] with the humidity of the air
    /// and its derivative by `ta`. A latent heat above `most_latent` stays
    /// at `most_latent`.
    #[allow(clippy::too_many_arguments)]
    fn surface_flux(
        &self,
        longwave: &Longwave,
        tg: f64,
        ta: f64,
        wetness: f64,
        cloud: f64,
        (q, dq): (f64, f64),
        most_latent: f64,
    ) -> (f64, f64, f64) {
        let p = &self.params;
        let (qg, dqg) = saturation(tg, self.atmosphere.surface_pressure_pa);
        let emissivity = 1.0 - longwave.through(ta, cloud);
        let k = p.ground_exchange;
        let wet = k / p.cp * p.lv * wetness;
        let mut latent = (wet * (qg - q), wet * dqg, wet * dq);
        if latent.0 > most_latent {
            latent = (most_latent, 0.0, 0.0);
        }
        let flux = k * (tg - ta) + latent.0 + emissivity * SIGMA * (tg.powi(4) - ta.powi(4));
        let fg = k + latent.1 + 4.0 * emissivity * SIGMA * tg.powi(3);
        let fa = -k - latent.2 - 4.0 * emissivity * SIGMA * ta.powi(3);
        (flux, fg, fa)
    }

    /// The infrared of the surface at `tg` that goes through the air at
    /// `ta` to space under the cloud cover `cloud`, beyond the infrared of a
    /// surface at `ta`, and its derivatives by `tg` and by `ta`.
    pub fn window(&self, tg: f64, ta: f64, cloud: f64) -> (f64, f64, f64) {
        self.window_at(&self.longwave(), tg, ta, cloud)
    }

    /// [`Setup::window`] with the infrared of `longwave`.
    pub fn window_at(&self, longwave: &Longwave, tg: f64, ta: f64, cloud: f64) -> (f64, f64, f64) {
        let through = longwave.through(ta, cloud);
        (
            through * SIGMA * (tg.powi(4) - ta.powi(4)),
            4.0 * through * SIGMA * tg.powi(3),
            -4.0 * through * SIGMA * ta.powi(3),
        )
    }

    /// The temperature 2 m above the ground, between the ground at `tg`
    /// and the air at `ta`.
    pub fn screen(&self, ta: f64, tg: f64) -> f64 {
        tg + self.params.screen_weight * (ta - tg)
    }

    /// The surface air temperature of a cell, in K.
    pub fn surface_air_k(&self, state: &State, i: usize) -> f64 {
        let ta = state.temperature[i] - self.lapse * self.height_m[i];
        if self.land[i] {
            self.screen(ta, state.ground[i])
        } else if state.ice[i] > 0.0 {
            let a = state.ice_fraction[i];
            a * self.screen(ta, state.ground[i])
                + (1.0 - a) * self.screen(ta, self.params.freezing_k)
        } else {
            ta
        }
    }

    /// The bytes that the terrain allocates on the heap.
    pub fn heap_bytes(&self) -> u64 {
        let bands = (self.band_height_m.capacity() + self.band_relief_m.capacity())
            * size_of::<[f64; SNOW_BANDS]>();
        let cells = (self.height_m.capacity()
            + self.sea_depth_m.capacity()
            + self.air_mass.capacity()
            + self.texel_diff2_m2.capacity())
            * 8
            + self.slope.capacity() * size_of::<Vector>();
        (cells + bands + self.land.capacity()) as u64
    }
}

/// True for each cell of `grid` that is land in `world`.
pub fn land_cells(world: &World, grid: &Grid) -> Vec<bool> {
    sample_terrain(world, grid).land
}

/// The mean height of the land of each cell of `grid`, in m. A sea cell
/// has 0.
pub fn cell_heights(world: &World, grid: &Grid) -> Vec<f64> {
    sample_terrain(world, grid).height_m
}

/// The land of each cell, the mean height of its land, and the bands of
/// height of its land, from the terrain texels in the cell.
pub(crate) struct CellTerrain {
    pub(crate) land: Vec<bool>,
    pub(crate) height_m: Vec<f64>,
    pub(crate) sea_depth_m: Vec<f64>,
    band_height_m: Vec<[f64; SNOW_BANDS]>,
    band_relief_m: Vec<[f64; SNOW_BANDS]>,
    pub(crate) texel_diff2_m2: Vec<f64>,
    pub(crate) texel_m: f64,
}

/// A cell is land if half of its texels or more are at or above the sea
/// level. Each band is a quarter of the land texels of the cell, from the
/// lowest to the highest.
pub(crate) fn sample_terrain(world: &World, grid: &Grid) -> CellTerrain {
    let terrain = &world.terrain;
    let big = terrain.heights.face_size();
    let n = grid.n();
    let sea = terrain.level(terrain.sea_level_m);
    let mut out = CellTerrain {
        land: Vec::with_capacity(grid.len()),
        height_m: Vec::with_capacity(grid.len()),
        sea_depth_m: Vec::with_capacity(grid.len()),
        band_height_m: Vec::with_capacity(grid.len()),
        band_relief_m: Vec::with_capacity(grid.len()),
        texel_diff2_m2: Vec::with_capacity(grid.len()),
        // The area of the sphere over the texels of the six faces.
        texel_m: world.planet.radius_m * (2.0 * std::f64::consts::PI / 3.0).sqrt() / big as f64,
    };
    let sea_m = terrain.sea_level_m;
    let mut ext = Vec::new();
    let mut up = Vec::new();
    let span = |c: usize| {
        let lo = c * big / n;
        (lo, ((c + 1) * big / n).max(lo + 1))
    };
    let mut texels = Vec::new();
    let mut meters = Vec::new();
    for face in 0..FACES {
        for y in 0..n {
            for x in 0..n {
                let (x0, x1) = span(x);
                let (y0, y1) = span(y);
                texels.clear();
                terrain
                    .heights
                    .read_rect(face, TexelRect { x0, y0, x1, y1 }, &mut texels);
                meters.clear();
                meters.extend(
                    texels
                        .iter()
                        .filter(|&&l| l >= sea)
                        .map(|&l| terrain.meters(l) - terrain.sea_level_m),
                );
                let (ex, ey) = ((x1 + 1).min(big), (y1 + 1).min(big));
                ext.clear();
                terrain.heights.read_rect(
                    face,
                    TexelRect {
                        x0,
                        y0,
                        x1: ex,
                        y1: ey,
                    },
                    &mut ext,
                );
                up.clear();
                up.extend(ext.iter().map(|&l| terrain.meters(l).max(sea_m)));
                let w = ex - x0;
                let (mut sum, mut pairs) = (0.0, 0usize);
                for j in 0..y1 - y0 {
                    for i in 0..x1 - x0 {
                        let h = up[j * w + i];
                        if x0 + i + 1 < ex {
                            sum += (up[j * w + i + 1] - h).powi(2);
                            pairs += 1;
                        }
                        if y0 + j + 1 < ey {
                            sum += (up[(j + 1) * w + i] - h).powi(2);
                            pairs += 1;
                        }
                    }
                }
                out.texel_diff2_m2.push(sum / pairs.max(1) as f64);
                let is_land = 2 * meters.len() >= texels.len();
                let mut heights = [0.0; SNOW_BANDS];
                let mut reliefs = [0.0; SNOW_BANDS];
                let mut mean = 0.0;
                if is_land {
                    meters.sort_by(f64::total_cmp);
                    let k = meters.len();
                    mean = meters.iter().sum::<f64>() / k as f64;
                    for b in 0..SNOW_BANDS {
                        let lo = b * k / SNOW_BANDS;
                        let hi = ((b + 1) * k / SNOW_BANDS).max(lo + 1).min(k);
                        let lo = lo.min(hi - 1);
                        let part = &meters[lo..hi];
                        let m = part.iter().sum::<f64>() / part.len() as f64;
                        let v =
                            part.iter().map(|z| (z - m) * (z - m)).sum::<f64>() / part.len() as f64;
                        heights[b] = m.max(0.0);
                        reliefs[b] = v.sqrt();
                    }
                }
                let mut depth = 0.0;
                if !is_land {
                    let wet = texels.iter().filter(|&&l| l < sea);
                    let (sum, count) = wet.fold((0.0, 0usize), |(s, c), &l| {
                        (s + sea_m - terrain.meters(l), c + 1)
                    });
                    depth = sum / count.max(1) as f64;
                }
                out.land.push(is_land);
                out.sea_depth_m.push(depth.max(0.0));
                out.height_m.push(mean.max(0.0));
                out.band_height_m.push(heights);
                out.band_relief_m.push(reliefs);
            }
        }
    }
    out
}

/// The longwave of a planet: its constants and the values that its
/// atmosphere and its gravity set.
pub struct Longwave<'a> {
    pub params: &'a Params,
    /// `(p_s / p_0)^n`.
    pub pressure_factor: f64,
    /// The dry optical depth outside the window band.
    pub dry_tau: f64,
    pub surface_pressure_pa: f64,
    /// The lapse rate of the free air, in K/m.
    pub lapse: f64,
    /// The relative humidity of the air of the gray band and of the
    /// continuum of the window band.
    pub relative_humidity: f64,
    /// The derivatives by the temperature keep the vapor, not the relative
    /// humidity.
    pub fixed_vapor: bool,
}

impl<'a> Longwave<'a> {
    /// The longwave of `atmosphere` on a planet with the surface gravity
    /// `gravity`.
    pub fn new(params: &'a Params, atmosphere: &Atmosphere, gravity: f64) -> Longwave<'a> {
        Longwave {
            params,
            pressure_factor: (atmosphere.surface_pressure_pa / params.p0_pa)
                .powf(params.pressure_exponent),
            dry_tau: params.dry_optical_depth(atmosphere),
            surface_pressure_pa: atmosphere.surface_pressure_pa,
            lapse: params.lapse(gravity),
            relative_humidity: params.relative_humidity,
            fixed_vapor: false,
        }
    }

    /// The outgoing infrared at the surface temperature `ts` and its
    /// derivative, under the cloud cover `cloud`. The window band takes the
    /// share of the emission between the edges of `window_m`. Outside it
    /// the air is gray and the clouds add to its optical depth. In it the
    /// ozone and the continuum of water vapor absorb, and the clouds are
    /// black at their tops.
    pub fn cloudy_olr(&self, ts: f64, cloud: f64) -> (f64, f64) {
        self.cloudy_olr_top(ts, cloud, ts - self.lapse * self.params.cloud_top_m, 1.0)
    }

    /// [`Longwave::cloudy_olr`] with the temperature `tc` of the cloud top
    /// and its derivative `dtc` by `ts`.
    pub fn cloudy_olr_top(&self, ts: f64, cloud: f64, tc: f64, dtc: f64) -> (f64, f64) {
        let (tau, dtau) = self.gray_tau(ts, cloud);
        let (fw, dfw) = self.window_share(ts);
        let (tw, dtw) = self.window_tau(ts);
        let (fc, dfc) = self.window_share(tc);
        let (tcw, dtcw) = self.window_tau(tc);
        let (dfc, dtcw) = (dfc * dtc, dtcw * dtc);
        let e = SIGMA * ts.powi(4);
        let de = 4.0 * SIGMA * ts.powi(3);
        let ec = SIGMA * tc.max(1.0).powi(4);
        let dec = 4.0 * SIGMA * tc.max(1.0).powi(3) * dtc;
        // A band `f E / (1 + 3τ/4)` and its derivative.
        let band = |f: f64, df: f64, e: f64, de: f64, t: f64, dt: f64| {
            let d = 1.0 + 0.75 * t;
            (
                f * e / d,
                (df * e + f * de) / d - f * e * 0.75 * dt / (d * d),
            )
        };
        let (gray, dgray) = band(1.0 - fw, -dfw, e, de, tau, dtau);
        let (clear, dclear) = band(fw, dfw, e, de, tw, dtw);
        let (top, dtop) = band(fc, dfc, ec, dec, tcw, dtcw);
        (
            gray + (1.0 - cloud) * clear + cloud * top,
            dgray + (1.0 - cloud) * dclear + cloud * dtop,
        )
    }

    /// The optical depth outside the window band at the surface
    /// temperature `ts` under the cloud cover `cloud`, with the humidity of
    /// the air at `ts`, and its derivative.
    pub fn gray_tau(&self, ts: f64, cloud: f64) -> (f64, f64) {
        let p = self.params;
        let ps = self.surface_pressure_pa;
        let (qs, dqs) = saturation(ts, ps);
        let rh = self.relative_humidity;
        let q = rh * qs;
        let k = self.pressure_factor * p.k_h2o;
        let tau = self.pressure_factor * self.dry_tau + k * (1.0 + q / p.q_ref).ln();
        let dtau = if self.fixed_vapor {
            0.0
        } else {
            k * rh * dqs / (p.q_ref + q)
        };
        ((tau + p.cloud_tau * cloud).max(0.0), dtau)
    }

    /// The share of the emission of a black body at `t` in the window band,
    /// and its derivative.
    pub fn window_share(&self, t: f64) -> (f64, f64) {
        let [short, long] = self.params.window_m;
        let t = t.max(1.0);
        let f = black_body_fraction(long, t) - black_body_fraction(short, t);
        (f, black_body_slope(long, t) - black_body_slope(short, t))
    }

    /// The optical depth of the window band above air at `t`, and its
    /// derivative: the ozone, and the self-continuum of the water vapor of
    /// a column with the scale height `H_q`. The continuum takes the vapor
    /// pressure `e` times the number density of the vapor, so it grows as
    /// `e²`.
    pub fn window_tau(&self, t: f64) -> (f64, f64) {
        let p = self.params;
        let t = t.max(100.0);
        let es = 611.2 * (17.67 * (t - 273.15) / (t - 29.65)).exp();
        let dln_es = 17.67 * 243.5 / ((t - 29.65) * (t - 29.65));
        let e = self.relative_humidity * es;
        let dln_e = if self.fixed_vapor { 0.0 } else { dln_es };
        let n = e / (BOLTZMANN * t);
        let n_exp = p.continuum_exponent;
        let tau = p.continuum * (296.0 / t).powf(n_exp) * e / ATM_PA * n * p.humidity_depth_m / 2.0;
        (
            self.pressure_factor * p.ozone_tau + tau,
            tau * (2.0 * dln_e - (n_exp + 1.0) / t),
        )
    }

    /// The share of the infrared of the surface that goes through the air
    /// at `ta` under the cloud cover `cloud`: through the gray air outside
    /// the window band, and through the clear sky of the window band.
    pub fn through(&self, ta: f64, cloud: f64) -> f64 {
        let (fw, _) = self.window_share(ta);
        let (tau, _) = self.gray_tau(ta, cloud);
        let (tw, _) = self.window_tau(ta);
        (1.0 - fw) * (-1.66 * tau).exp() + (1.0 - cloud) * fw * (-1.66 * tw).exp()
    }
}
