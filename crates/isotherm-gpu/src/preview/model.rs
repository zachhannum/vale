//! The step of tiers 1 and 2 on the GPU.
//!
//! The state stays on the GPU. The CPU reads it back at the end of each
//! month, for the monthly means and the health check, and for a snapshot.
//! At the end of each month, the CPU solves the currents, and it uploads
//! them for the steps of the next month.
//!
//! The air runs on the CPU in f64, as on the CPU engine. In each step, the
//! GPU reduces the sea-level temperature to the sums of the bands and the
//! means of the cells of the damped mode, and the CPU reads those back. The
//! CPU advances the air and uploads the wind and the pressure of the damped
//! mode and of the bands. A kernel then carries them to the cells.

use bytemuck::{Pod, Zeroable};
use isotherm_fields::Means;
use isotherm_sim::advection::Advection;
use isotherm_sim::circulation::east_north;
use isotherm_sim::grid::dot;
use isotherm_sim::model::SNOW_BANDS;
use isotherm_sim::preview::{
    ANVIL_TOP_K, CONVERGENCE_SMOOTH_PASSES, EIS_HUMIDITY, EIS_LOW_MAX, LAND_WEIGHT_MAX,
    LAND_WEIGHT_MIN, LCL_REFERENCE_M, LOW_CLOUD_TOP_M, RAIN_BANDS, RAIN_HEAT_MEMORY_DAYS,
    WARM_SECTOR_MIXING_KM, carry_len, rain_band, rain_kernel, rain_share, salt_len, untag_air,
};
use isotherm_sim::timing::{EACH_MONTH, EACH_STEP, Lap, Timing};
use isotherm_sim::water::DAY_S;
use isotherm_sim::zonal::BANDS;
use isotherm_sim::{
    Air, Circulation, Grid, Ledger, Params, RunEnd, RunState, STEPS_PER_MONTH, Setup, State,
    Stepper, WaterState, YearSummary, humidity,
};
use isotherm_world::World;

use super::solve::{GpuSolver, SolveStats, stats_of};
use super::vapor::{Vapor, VaporUniform};
use crate::device::{Gpu, f32s};

/// The WGSL source of the step, other than the solve.
pub const MODEL_WGSL: &str = include_str!("../shaders/preview_model.wgsl");

/// The relative error of the change of the temperature of the open water
/// where the Chebyshev iteration of the ocean stops.
pub const OCEAN_TOLERANCE: f64 = 1e-6;
/// The largest number of iterations of the ocean.
pub const OCEAN_ITERATIONS: usize = 200;
const GROUP: u32 = 64;
const WIDE: u32 = 256;
/// The second radiation constant `h c / k`, in m K, and the Boltzmann
/// constant, in J/K.
const C2: f64 = 1.438_776_877e-2;
const BOLTZMANN: f64 = 1.380_649e-23;
/// The bytes of the globals: the head, then the energy and the light of
/// each step of a readback.
const GLOBALS: u64 = 32 + 32 * 16 + 32 * 4;
/// The outputs that the GPU sums: the temperature, the cover, the
/// pressure, the wind east and north, the temperature of the sea, and the
/// seven outputs of the water.
const SUMS: u64 = 15;
/// The bytes of the buffers on the GPU for each cell, other than the
/// solve: the terrain, the state, the work, the ocean, the edges, the
/// the sea-level temperature, the lists and the table of the bands, the
/// rates of the inflow, the deep layer and its rates, the water, the rain,
/// the wind, the faces of the edges, the outflow, the inflow, the share
/// kept, and the two buffers of the humidity, the sums of the month, the
/// drift of the sea ice, for the transport of the heat of the columns the
/// tables, the cells, the two buffers of the temperature, and the lists of
/// the bands of the fit, then the rain of the terrain, the anvils of the
/// work, the rain heat, the supply, the speed of the eddies, the diffusion
/// of the vapor, the two buffers of the convergence, the payback of the
/// parts of the equatorial band, and the lists of the parts.
const BYTES_PER_CELL: u64 = 64
    + 32
    + 32
    + 32
    + 32
    + 4
    + 16
    + 8
    + 44
    + 16
    + 16
    + 16
    + 128
    + 16
    + 16
    + 4
    + 8
    + 12
    + 4 * SUMS
    + 48
    + 80
    + 32
    + 8
    + 16
    + 16
    + 4
    + 4
    + 4
    + 4
    + 48
    + 8
    + 4
    + 8;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Consts {
    count: u32,
    pad_u: [u32; 3],
    values: [f32; 116],
    band_w: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct StepUniform {
    interval: [f32; 5],
    slot: u32,
    check: u32,
    pad: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CircUniform {
    h: f32,
    share: f32,
    hq: f32,
    deep_capacity: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct AirUniform {
    n: u32,
    nd: u32,
    ratio: u32,
    bands: u32,
    width: u32,
    direct: u32,
    surface: f32,
    surface_land: f32,
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct HeatUniform {
    k: f32,
    bands: u32,
    pad: [u32; 2],
}

/// The tables of the transport of heat of a cell, as `HeatTable` in
/// `model.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct HeatTable {
    corner: [[u32; 4]; 4],
    ends: u32,
    band: u32,
    weight: f32,
    pad: u32,
}

/// The most bands of the fit of the transport of heat, as `MAX_FIT_BANDS`
/// in `model.wgsl`.
const MAX_FIT_BANDS: usize = 90;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Terrain {
    land: u32,
    height: f32,
    sin_lat: f32,
    cos_lat: f32,
    lon: f32,
    area: f32,
    band: u32,
    /// The index of each edge in the edges of the neighbor, 2 bits each.
    back: u32,
    band_height: [f32; 4],
    band_relief: [f32; 4],
    /// The gradient of the mean height, in m/m, and the share of the mass
    /// of the air of sea level above the mean height.
    slope: [f32; 4],
    /// The rain band, the share of the band mean in the temperature of the
    /// rain, and the length of the cell, in m.
    rain: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct CellState {
    t: f32,
    g: f32,
    ice: f32,
    frac: f32,
    snow: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Edges {
    n: [u32; 4],
    kw: [f32; 4],
}

/// The constants of `Consts` in `model.wgsl`, after `count`, in order.
fn consts(setup: &Setup, count: usize, band_w: [f64; 4]) -> Consts {
    let p: &Params = &setup.params;
    let dt = setup.dt;
    let factor = setup.evaporation_factor;
    let v = [
        dt,
        setup.air_capacity,
        p.ocean_capacity,
        p.land_capacity,
        setup.lapse,
        setup.pressure_factor,
        setup.dry_tau,
        setup.atmosphere.surface_pressure_pa,
        p.cp,
        p.lv,
        p.relative_humidity,
        p.q_ref,
        p.k_h2o,
        p.ground_exchange,
        setup.ground_wetness,
        p.screen_weight,
        p.freezing_k,
        p.melting_k,
        p.ice_conductivity,
        p.ice_density,
        p.fusion,
        p.min_ice_m,
        p.new_ice_m,
        p.max_ice_fraction,
        p.snow_density,
        p.snow_conductivity,
        p.snow_cover_m,
        p.rain_snow_k,
        p.temperature_sd_k,
        p.degree_day_snow,
        p.max_snow_kg,
        setup.diffusion,
        setup.base_diffusivity,
        setup.max_diffusivity,
        p.eddy_exponent,
        p.reference_gradient,
        20f64.to_radians() * setup.radius_m,
        p.surface_layer_m,
        setup.radius_m,
        p.gas_constant,
        setup.omega,
        setup.ocean_conductance,
        setup.column_kg,
        setup.humidity_scale_m,
        1.0 - (-dt / p.rain_time_s).exp(),
        p.rain_humidity,
        p.orographic * p.rain_time_s,
        p.transport_depth_m / p.humidity_depth_m,
        p.boundary_layer_m,
        p.cloud_humidity,
        p.cloud_humidity_shift,
        p.cloud_speed,
        p.convective_cloud[0],
        p.convective_cloud[1],
        p.max_convective_cloud,
        DAY_S,
        p.clear_reflectance,
        p.air_reflectance,
        p.mean_cloud,
        p.air_absorption,
        setup.visible,
        p.cloud_tau,
        p.exchange * factor / p.humidity_depth_m,
        p.gust_m_s * p.gust_m_s,
        p.ground_exchange / p.cp * setup.ground_wetness * factor / setup.column_kg,
        p.wet_share * p.field_capacity_kg,
        p.field_capacity_kg,
        p.growing_k[0],
        p.growing_k[1],
        p.lai_max,
        1.0 - (-dt / p.lai_time_s).exp(),
        1.0 - (-dt / p.canopy_time_s).exp(),
        p.light_extinction,
        p.rain_spread,
        C2 / p.window_m[0],
        p.humidity_depth_m,
        C2 / p.window_m[1],
        setup.pressure_factor * p.ozone_tau,
        p.continuum * p.humidity_depth_m / (2.0 * BOLTZMANN * 101_325.0),
        p.continuum_exponent,
        setup.lapse * p.cloud_top_m,
        0.0,
        p.albedo_land[0],
        p.albedo_land[1],
        p.albedo_snow[0],
        p.albedo_snow[1],
        p.albedo_ice[0],
        p.albedo_ice[1],
        p.albedo_sea[0],
        p.albedo_sea[1],
        p.albedo_canopy[0],
        p.albedo_canopy[1],
        p.albedo_melt_ice[0],
        p.albedo_melt_ice[1],
        p.albedo_melt_snow[0],
        p.albedo_melt_snow[1],
        p.ice_drift_factor,
        p.ice_drift_angle_deg.to_radians(),
        p.priestley_taylor,
        p.rain_max_humidity,
        p.drizzle_rate,
        setup.gravity / p.cp * p.rain_lift_m,
        p.convergence_factor,
        setup.gravity,
        // The damping time of the interface of the damped mode.
        isotherm_sim::air::damping_time_s(setup) * p.lv * setup.gravity
            / (p.cp * setup.atmosphere.surface_pressure_pa),
        (dt / (RAIN_HEAT_MEMORY_DAYS * DAY_S).max(dt)).min(1.0),
        LAND_WEIGHT_MIN,
        LAND_WEIGHT_MAX,
        LCL_REFERENCE_M,
        ANVIL_TOP_K,
        setup.lapse * LOW_CLOUD_TOP_M,
        EIS_LOW_MAX,
        EIS_HUMIDITY,
        0.5 * WARM_SECTOR_MIXING_KM * 1000.0 / (2f64.to_radians() * setup.radius_m),
        0.0,
        0.0,
    ];
    Consts {
        count: count as u32,
        pad_u: [0; 3],
        values: v.map(|x| x as f32),
        band_w: band_w.map(|x| x as f32),
    }
}

/// The band of latitude of the diffusivity of a cell, as
/// `Model::update_eddy_diffusivity` sorts it, or 4 outside the bands.
fn band_of(grid: &Grid, i: usize) -> u32 {
    let lat = grid.lat_lon(i).0.to_degrees();
    let band = match lat.abs() {
        x if (25.0..35.0).contains(&x) => 0,
        x if (45.0..55.0).contains(&x) => 1,
        _ => return 4,
    };
    2 * u32::from(lat < 0.0) + band
}

fn cell_state(state: &State, i: usize) -> CellState {
    let s = &state.snow[i * SNOW_BANDS..(i + 1) * SNOW_BANDS];
    CellState {
        t: state.temperature[i] as f32,
        g: state.ground[i] as f32,
        ice: state.ice[i] as f32,
        frac: state.ice_fraction[i] as f32,
        snow: [s[0] as f32, s[1] as f32, s[2] as f32, s[3] as f32],
    }
}

fn water_cell(water: &WaterState, i: usize) -> [f32; 4] {
    [
        water.humidity[i],
        water.soil[i],
        water.lai[i],
        water.canopy[i],
    ]
    .map(|x| x as f32)
}

/// The rain buffer of the GPU from the rain of the last step of `water`:
/// the rain in the first value of each cell.
fn rain_buffer(water: &WaterState, n: usize) -> Vec<[f32; 4]> {
    (0..n)
        .map(|i| {
            [
                water.rain.get(i).copied().unwrap_or(0.0) as f32,
                0.0,
                0.0,
                0.0,
            ]
        })
        .collect()
}

/// The coefficients of the Chebyshev iteration of the ocean, after Saad
/// (2003), Algorithm 12.1, with the eigenvalues of the operator with the
/// Jacobi preconditioner in `[1 − s, 1 + s]`. One pair for each iteration
/// after the first.
fn chebyshev(s: f64) -> Vec<[f32; 4]> {
    if s < 1e-12 {
        return Vec::new();
    }
    let k = iterations(s, OCEAN_TOLERANCE).clamp(1, OCEAN_ITERATIONS);
    let mut rho = s;
    (1..k)
        .map(|_| {
            let next = 1.0 / (2.0 / s - rho);
            let c = [(next * rho) as f32, (2.0 * next / s) as f32, 0.0, 0.0];
            rho = next;
            c
        })
        .collect()
}

/// The iterations of the Chebyshev iteration with the eigenvalues of the
/// operator with the Jacobi preconditioner in `[1 − s, 1 + s]` that bring
/// the relative error below `tolerance`.
fn iterations(s: f64, tolerance: f64) -> usize {
    if s < 1e-12 {
        return 1;
    }
    let kappa = (1.0 + s) / (1.0 - s);
    let q = (kappa.sqrt() - 1.0) / (kappa.sqrt() + 1.0);
    ((2.0 / tolerance).ln() / -q.ln()).ceil() as usize
}

/// The reason of a state that is not healthy, from the bits of the health
/// check of `model.wgsl` and the last such cell plus 1.
fn health_reason(bits: u32, bad_cell: u32, face_size: usize) -> String {
    // A value that is not finite spreads to the temperature within a step,
    // so the other values come first.
    let value = [
        (32, "water is not finite or below 0"),
        (16, "snow is not finite"),
        (8, "sea ice is not finite"),
        (4, "ground temperature is not finite"),
        (1, "temperature is not finite"),
        (2, "temperature is at or below 0 K"),
    ]
    .into_iter()
    .find(|&(bit, _)| bits & bit != 0)
    .map_or("state is not finite", |(_, text)| text);
    let grid = Grid::new(face_size);
    let cell = (bad_cell as usize).saturating_sub(1).min(grid.len() - 1);
    let (lat, lon) = grid.lat_lon(cell);
    let (lat, lon) = (lat.to_degrees(), lon.to_degrees());
    let ns = if lat < 0.0 { "S" } else { "N" };
    let ew = if lon < 0.0 { "W" } else { "E" };
    format!(
        "On the GPU, the {value} at {:.0}° {ns}, {:.0}° {ew}.",
        lat.abs(),
        lon.abs()
    )
}

/// The air of a run at `state`: from `saved` if it fits the grid, else spun
/// up from the sea-level temperature of the state.
fn make_air(grid: &Grid, setup: &Setup, state: &State, saved: Option<&[f64]>) -> Air {
    let mut air = Air::new(grid, setup);
    if saved.is_none_or(|s| air.set_state(s).is_err()) {
        let t_sl: Vec<f64> = (0..grid.len())
            .map(|i| setup.surface_air_k(state, i) + setup.lapse * setup.height_m[i])
            .collect();
        air.spin_up(grid, setup, &t_sl);
    }
    air
}

/// The start of each band in a list of cells, the cells, and their
/// weights.
type BandLists = (Vec<u32>, Vec<u32>, Vec<f32>);

/// The cells of each of `count` bands with their weights, in cell order,
/// from the first band of each cell and the weight of the second: the start
/// of each band in the list, the cell, and the weight of the hat with the
/// area.
fn band_lists(grid: &Grid, (first, second): (&[u16], &[f32]), count: usize) -> BandLists {
    let mut lists: Vec<Vec<(u32, f32)>> = vec![Vec::new(); count];
    for i in 0..grid.len() {
        let k = usize::from(first[i]);
        let w1 = f64::from(second[i]);
        let a = grid.area(i);
        lists[k].push((i as u32, (a * (1.0 - w1)) as f32));
        lists[k + 1].push((i as u32, (a * w1) as f32));
    }
    let mut start = vec![0];
    for list in &lists {
        start.push(start.last().copied().unwrap_or(0) + list.len() as u32);
    }
    let cells = lists.iter().flatten().map(|e| e.0).collect();
    let weights = lists.iter().flatten().map(|e| e.1).collect();
    (start, cells, weights)
}

/// The tables of the transport of the heat of the columns: those of each
/// cell, the lists of the bands of the fit, and for each band of the fit
/// the diagonal and the off-diagonal of its normal equations, 1 if it
/// holds cells, and 0 for its right side.
fn heat_tables(grid: &Grid) -> (Vec<HeatTable>, BandLists, Vec<[f32; 4]>) {
    let advection = Advection::new(grid);
    let (cells, ends) = advection.corners().tables();
    let (bands, projection) = advection.fit();
    let (first, second) = bands.tables();
    let (diagonal, off, valid) = projection.tables();
    let count = diagonal.len();
    assert!(count <= MAX_FIT_BANDS, "{count} bands of the fit");
    let tables = (0..grid.len())
        .map(|i| HeatTable {
            corner: cells[i],
            ends: (0..4)
                .map(|k| (u32::from(ends[i][k][0]) | (u32::from(ends[i][k][1]) << 2)) << (4 * k))
                .sum(),
            band: u32::from(first[i]),
            weight: second[i],
            pad: 0,
        })
        .collect();
    let rows = (0..count)
        .map(|k| {
            [
                diagonal[k] as f32,
                off.get(k).map_or(0.0, |&x| x as f32),
                f32::from(u8::from(valid[k])),
                0.0,
            ]
        })
        .collect();
    (tables, band_lists(grid, (first, second), count), rows)
}

/// The cells of each rain band, in cell order: the start of each band in
/// the list, the cell, and its area and share of the band mean in the
/// temperature of its rain, for the gravity wave speed `wave_speed`.
fn rain_lists(grid: &Grid, setup: &Setup, wave_speed: f64) -> (Vec<u32>, Vec<u32>, Vec<[f32; 2]>) {
    let mut lists: Vec<Vec<(u32, [f32; 2])>> = vec![Vec::new(); RAIN_BANDS];
    for i in 0..grid.len() {
        let lat = grid.lat_lon(i).0;
        let share = rain_share(lat, wave_speed, setup.omega, setup.radius_m);
        lists[rain_band(lat)].push((i as u32, [grid.area(i) as f32, share as f32]));
    }
    let mut start = vec![0];
    for list in &lists {
        start.push(start.last().copied().unwrap_or(0) + list.len() as u32);
    }
    let cells = lists.iter().flatten().map(|e| e.0).collect();
    let areas = lists.iter().flatten().map(|e| e.1).collect();
    (start, cells, areas)
}

/// The anvils of the rain bands at the start: no sums, then the inverse of
/// the sum over the bands of the rain kernel `kernel` times their area for
/// each band, or 0 for a band with no weight.
fn anvil_table(grid: &Grid, kernel: &[f64]) -> Vec<f32> {
    let mut area = vec![0.0; RAIN_BANDS];
    for i in 0..grid.len() {
        area[rain_band(grid.lat_lon(i).0)] += grid.area(i);
    }
    let inverse = (0..RAIN_BANDS).map(|j| {
        let w: f64 = (0..RAIN_BANDS)
            .map(|k| kernel[k * RAIN_BANDS + j] * area[k])
            .sum();
        if w > 0.0 { (1.0 / w) as f32 } else { 0.0 }
    });
    std::iter::repeat_n(0.0, RAIN_BANDS)
        .chain(inverse)
        .collect()
}

struct Pipelines {
    drift_velocity: wgpu::ComputePipeline,
    drift_limit: wgpu::ComputePipeline,
    drift_take: wgpu::ComputePipeline,
    drift_take_b: wgpu::ComputePipeline,
    drift_apply: wgpu::ComputePipeline,
    physics: wgpu::ComputePipeline,
    finish: wgpu::ComputePipeline,
    diffuse: wgpu::ComputePipeline,
    update: wgpu::ComputePipeline,
    ocean_build: wgpu::ComputePipeline,
    ocean_advance: wgpu::ComputePipeline,
    ocean_direction: wgpu::ComputePipeline,
    ocean_apply: wgpu::ComputePipeline,
    ocean_frozen: wgpu::ComputePipeline,
    advect_copy: wgpu::ComputePipeline,
    ocean_payback: wgpu::ComputePipeline,
    advect: wgpu::ComputePipeline,
    ocean_fix_sums: wgpu::ComputePipeline,
    ocean_fix_total: wgpu::ComputePipeline,
    ocean_fix_apply: wgpu::ComputePipeline,
    ocean_melt: wgpu::ComputePipeline,
    ocean_mix: wgpu::ComputePipeline,
    bound_sea: wgpu::ComputePipeline,
    output: wgpu::ComputePipeline,
    air_tsl: wgpu::ComputePipeline,
    air_band_sums: wgpu::ComputePipeline,
    air_blocks: wgpu::ComputePipeline,
    air_wind: wgpu::ComputePipeline,
    eady_speed: wgpu::ComputePipeline,
    rain_bands: wgpu::ComputePipeline,
    rain_mix: wgpu::ComputePipeline,
    prepare: wgpu::ComputePipeline,
    rain_cell: wgpu::ComputePipeline,
    cre_spread: wgpu::ComputePipeline,
    cre_sums: wgpu::ComputePipeline,
    humid_inflow: wgpu::ComputePipeline,
    humid_load: wgpu::ComputePipeline,
    humid_advect: wgpu::ComputePipeline,
    humid_vapor: wgpu::ComputePipeline,
    humid_apply: wgpu::ComputePipeline,
    humid_total: wgpu::ComputePipeline,
    humid_scale: wgpu::ComputePipeline,
    humid_conv: wgpu::ComputePipeline,
    conv_smooth: wgpu::ComputePipeline,
    humid_supply: wgpu::ComputePipeline,
    heat_prepare: wgpu::ComputePipeline,
    heat_advect: wgpu::ComputePipeline,
    heat_change: wgpu::ComputePipeline,
    heat_bands: wgpu::ComputePipeline,
    heat_fit: wgpu::ComputePipeline,
    heat_apply: wgpu::ComputePipeline,
}

struct Groups {
    drift_velocity: wgpu::BindGroup,
    drift_limit: wgpu::BindGroup,
    drift_take: wgpu::BindGroup,
    drift_take_b: wgpu::BindGroup,
    drift_apply: wgpu::BindGroup,
    physics: wgpu::BindGroup,
    finish: wgpu::BindGroup,
    diffuse: wgpu::BindGroup,
    update: wgpu::BindGroup,
    ocean_build: wgpu::BindGroup,
    ocean_advance: wgpu::BindGroup,
    ocean_direction: Vec<wgpu::BindGroup>,
    ocean_apply: wgpu::BindGroup,
    ocean_frozen: wgpu::BindGroup,
    advect_copy: wgpu::BindGroup,
    ocean_payback: wgpu::BindGroup,
    advect: wgpu::BindGroup,
    ocean_fix_sums: wgpu::BindGroup,
    ocean_fix_total: wgpu::BindGroup,
    ocean_fix_apply: wgpu::BindGroup,
    ocean_melt: wgpu::BindGroup,
    ocean_mix: wgpu::BindGroup,
    bound_sea: wgpu::BindGroup,
    output: wgpu::BindGroup,
    air_reduce: [wgpu::BindGroup; 3],
    air_wind: wgpu::BindGroup,
    eady_speed: wgpu::BindGroup,
    rain_bands: wgpu::BindGroup,
    rain_mix: wgpu::BindGroup,
    prepare: wgpu::BindGroup,
    rain_cell: wgpu::BindGroup,
    cre_spread: wgpu::BindGroup,
    cre_sums: wgpu::BindGroup,
    humid_inflow: wgpu::BindGroup,
    humid_load: wgpu::BindGroup,
    /// The sub-steps from the first buffer of the humidity to the second,
    /// and back.
    humid_advect: [wgpu::BindGroup; 2],
    /// The sub-steps of the diffusion of the vapor from the first buffer
    /// of the humidity to the second, and back.
    humid_vapor: [wgpu::BindGroup; 2],
    /// The bound of the humidity after an even and an odd number of
    /// sub-steps.
    humid_apply: [wgpu::BindGroup; 2],
    humid_total: wgpu::BindGroup,
    humid_scale: wgpu::BindGroup,
    humid_conv: wgpu::BindGroup,
    /// The passes of the smoothing from the first buffer of the
    /// convergence to the second, and back.
    conv_smooth: [wgpu::BindGroup; 2],
    humid_supply: wgpu::BindGroup,
    heat_prepare: wgpu::BindGroup,
    /// The sub-steps of the transport of heat from the first buffer of the
    /// temperature to the second, and back.
    heat_advect: [wgpu::BindGroup; 2],
    /// The change of heat after an even and an odd number of sub-steps.
    heat_change: [wgpu::BindGroup; 2],
    heat_bands: wgpu::BindGroup,
    heat_fit: wgpu::BindGroup,
    heat_apply: wgpu::BindGroup,
}

/// A run of tiers 1 and 2 on the GPU.
pub struct GpuPreviewModel {
    gpu: Gpu,
    /// The terrain of the setup keeps only the land and the mean height,
    /// for the circulation.
    setup: Setup,
    grid: Grid,
    circulation: Circulation,
    /// The current of the month at each cell, east and north, in m/s.
    current: [Vec<f32>; 2],
    /// The sub-steps of the advection of the heat and of the humidity in
    /// the month.
    substeps: usize,
    humidity_substeps: usize,
    circ_uniform: wgpu::Buffer,
    /// The air, on the CPU.
    air: Air,
    /// The sums of the bands and the means of the cells of the damped mode.
    air_in: wgpu::Buffer,
    /// The wind and the pressure of the damped mode, and the values of the
    /// bands.
    air_coarse: wgpu::Buffer,
    air_bands: wgpu::Buffer,
    /// The cells of the damped mode.
    air_cells: usize,
    /// The sub-steps of the transport of the heat of the columns in the
    /// last step, the bands of its fit, and the uniform of its sub-steps.
    heat_substeps: usize,
    fit_bands: usize,
    heat_uniform: wgpu::Buffer,
    /// The seconds of the air so far: the reduction on the GPU with its
    /// readback, the dynamics on the CPU, and the upload.
    air_seconds: [f64; 3],
    /// The times of the parts of the steps, the clock of the step, the
    /// timestamps of the sections of the GPU, if the device has them, and
    /// whether the step writes them.
    timing: Timing,
    clock: Lap,
    timer: Option<Timer>,
    timed: bool,
    /// The diffusion of the vapor, the sub-steps of its last step, and its
    /// uniform.
    vapor: Vapor,
    vapor_substeps: usize,
    vapor_uniform: wgpu::Buffer,
    /// The running mean of the rain that heats the damped mode, the supply
    /// of the rain, and the sums of the anvils of the rain bands.
    lh: wgpu::Buffer,
    supply: wgpu::Buffer,
    cre: wgpu::Buffer,
    /// The volume fluxes of the surface and the deep layer through each
    /// edge, the vertical flux, the sum of the rates, and the thermocline
    /// of each cell, and the cells of each part of the equatorial band and
    /// the number of parts.
    flux_top: wgpu::Buffer,
    flux_deep: wgpu::Buffer,
    circ: wgpu::Buffer,
    part_start: wgpu::Buffer,
    part_cells: wgpu::Buffer,
    parts: u32,
    /// The temperature of the deep layer of each cell, in K.
    deep: wgpu::Buffer,
    areas: Vec<f64>,
    face_size: usize,
    count: u32,
    ledger: Ledger,
    solver: GpuSolver,
    pipelines: Pipelines,
    groups: Groups,
    ocean: bool,
    step_uniform: wgpu::Buffer,
    state: wgpu::Buffer,
    water: wgpu::Buffer,
    rain: wgpu::Buffer,
    wind: wgpu::Buffer,
    globals: wgpu::Buffer,
    sums: wgpu::Buffer,
    /// The steps since the last readback.
    pending: u32,
    /// The error of the GPU that ended the run.
    failure: Option<String>,
    stats: SolveStats,
    gpu_bytes: u64,
}

/// The parts of the step on the CPU: the wait for the GPU, the air, the
/// commands of the GPU, the readback of a month, and the ocean currents.
const WAIT: &str = "Wait for the GPU";
const AIR: &str = "Air";
const SUBMIT: &str = "Commands";
const READBACK: &str = "Readback";
const CURRENTS: &str = "Ocean currents";

/// The steps between two steps whose sections the GPU times.
const TIMED_EVERY: u64 = 10;

/// The names of the sections of a step that the GPU times.
pub const SECTIONS: [&str; 10] = [
    "Air reduction",
    "Air wind, rain, and physics",
    "Heat solve",
    "Heat transport",
    "Sea ice drift",
    "Ocean diffusion",
    "Ocean advection",
    "Ocean mixing",
    "Vapor transport",
    "Rain supply and output",
];

/// The timestamp queries of the sections of a step, and the GPU seconds of
/// each section so far.
struct Timer {
    set: wgpu::QuerySet,
    resolve: wgpu::Buffer,
    period_ns: f64,
}

impl Timer {
    fn writes(&self, section: usize) -> wgpu::ComputePassTimestampWrites<'_> {
        wgpu::ComputePassTimestampWrites {
            query_set: &self.set,
            beginning_of_pass_write_index: Some(2 * section as u32),
            end_of_pass_write_index: Some(2 * section as u32 + 1),
        }
    }
}

impl GpuPreviewModel {
    /// Makes the timestamp queries of the sections of the step, if the
    /// device has them.
    fn make_timer(&mut self) {
        if !self.gpu.timestamps {
            return;
        }
        let count = 2 * SECTIONS.len() as u32;
        let set = self.gpu.device.create_query_set(&wgpu::QuerySetDescriptor {
            label: Some("isotherm step timer"),
            ty: wgpu::QueryType::Timestamp,
            count,
        });
        let resolve = self.gpu.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("isotherm step timer"),
            size: u64::from(count) * 8,
            usage: wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        self.timer = Some(Timer {
            set,
            resolve,
            period_ns: f64::from(self.gpu.queue.get_timestamp_period()),
        });
    }

    /// The times of the parts of the steps so far. The parts of the GPU
    /// come from the steps that the GPU times.
    pub fn timing(&self) -> &Timing {
        &self.timing
    }

    /// A compute pass of the section `section` of [`SECTIONS`].
    fn pass<'e>(
        &self,
        encoder: &'e mut wgpu::CommandEncoder,
        section: usize,
    ) -> wgpu::ComputePass<'e> {
        encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some(SECTIONS[section]),
            timestamp_writes: self
                .timer
                .as_ref()
                .filter(|_| self.timed)
                .map(|t| t.writes(section)),
        })
    }

    /// Adds the times of the sections of the last step to the timing, if
    /// the step wrote them.
    fn read_timer(&mut self) {
        let Some(timer) = self.timer.as_ref().filter(|_| self.timed) else {
            return;
        };
        let count = 2 * SECTIONS.len() as u64;
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        encoder.resolve_query_set(&timer.set, 0..count as u32, &timer.resolve, 0);
        self.gpu.queue.submit([encoder.finish()]);
        let Ok(bytes) = self.gpu.read(&[(&timer.resolve, count * 8)]) else {
            return;
        };
        let stamps: &[u64] = bytemuck::cast_slice(&bytes[0]);
        for (k, name) in SECTIONS.iter().enumerate() {
            let (a, b) = (stamps[2 * k], stamps[2 * k + 1]);
            let seconds = b.saturating_sub(a) as f64 * timer.period_ns * 1e-9;
            self.timing.add_gpu(name, seconds);
        }
    }

    /// A run that starts at the fixed initial state of `world`.
    pub fn new(gpu: &Gpu, world: &World, face_size: usize) -> Result<GpuPreviewModel, String> {
        GpuPreviewModel::with_params(gpu, world, face_size, Params::earth())
    }

    pub fn with_params(
        gpu: &Gpu,
        world: &World,
        face_size: usize,
        params: Params,
    ) -> Result<GpuPreviewModel, String> {
        let grid = Grid::new(face_size);
        let setup = Setup::new(world, &grid, params);
        let state = setup.initial_state(&grid);
        let water = setup.initial_water(&state);
        let mut circulation = Circulation::new(&grid, &setup, &state.temperature);
        circulation.overturning_mut().set_ice(&state.ice);
        let air = make_air(&grid, &setup, &state, None);
        GpuPreviewModel::build(
            gpu,
            grid,
            setup,
            (&state, &water),
            Ledger::new(face_size),
            (circulation, air),
        )
    }

    /// A run that continues a saved state on `world`.
    pub fn restore(gpu: &Gpu, world: &World, saved: RunState) -> Result<GpuPreviewModel, String> {
        let n = saved.face_size;
        if n < 2 {
            return Err(format!("A grid of {n} cells is too small."));
        }
        let grid = Grid::new(n);
        let mut saved = saved;
        let psi = saved.streamfunction.clone();
        let mut air_state = std::mem::take(&mut saved.air);
        let carry = untag_air(&mut air_state, n);
        let water = std::mem::take(&mut saved.water);
        let (state, ledger) = saved.into_parts(grid.len())?;
        let setup = Setup::new(world, &grid, Params::earth());
        let water = if water.humidity.is_empty() {
            setup.initial_water(&state)
        } else if water.fits(grid.len()) {
            water
        } else {
            return Err("The saved run does not match its grid.".to_owned());
        };
        let start = setup.initial_state(&grid);
        let mut circulation =
            Circulation::resume(&grid, &setup, &start.temperature, &ledger.means, &psi);
        circulation.overturning_mut().set_ice(&state.ice);
        let air = make_air(&grid, &setup, &state, Some(&air_state));
        let mut model = GpuPreviewModel::build(
            gpu,
            grid,
            setup,
            (&state, &water),
            ledger,
            (circulation, air),
        )?;
        model.set_carry(&carry);
        Ok(model)
    }

    fn build(
        gpu: &Gpu,
        grid: Grid,
        mut setup: Setup,
        (state, water): (&State, &WaterState),
        ledger: Ledger,
        (circulation, air): (Circulation, Air),
    ) -> Result<GpuPreviewModel, String> {
        let n = grid.len();
        let solver = GpuSolver::new(gpu, &grid, setup.diffusion)?;
        let mut band_w = [0.0; 4];
        let wave_speed = air.reference_wave_speed();
        let terrain: Vec<Terrain> = (0..n)
            .map(|i| {
                let (lat, lon) = grid.lat_lon(i);
                let band = band_of(&grid, i);
                if band < 4 {
                    band_w[band as usize] += grid.area(i);
                }
                Terrain {
                    land: u32::from(setup.land[i]),
                    height: setup.height_m[i] as f32,
                    sin_lat: lat.sin() as f32,
                    cos_lat: lat.cos() as f32,
                    lon: lon as f32,
                    area: grid.area(i) as f32,
                    band,
                    back: (0..4)
                        .map(|k| u32::from(grid.edges(i)[k].back) << (2 * k))
                        .sum(),
                    band_height: setup.band_height_m[i].map(|x| x as f32),
                    band_relief: setup.band_relief_m[i].map(|x| x as f32),
                    slope: [
                        setup.slope[i][0] as f32,
                        setup.slope[i][1] as f32,
                        setup.slope[i][2] as f32,
                        setup.air_mass[i] as f32,
                    ],
                    rain: [
                        rain_band(lat) as f32,
                        rain_share(lat, wave_speed, setup.omega, setup.radius_m) as f32,
                        (grid.area(i).sqrt() * setup.radius_m) as f32,
                        0.0,
                    ],
                }
            })
            .collect();
        let k = setup.ocean_conductance;
        let capacity = setup.air_capacity + setup.params.ocean_capacity;
        let mut s: f64 = 0.0;
        let edges: Vec<Edges> = (0..n)
            .map(|i| {
                let e = grid.edges(i);
                let w = e.map(|e| e.length / e.distance);
                if !setup.land[i] {
                    let own = grid.area(i) * capacity / setup.dt;
                    let sum: f64 = (0..4)
                        .filter(|&j| !setup.land[e[j].neighbor as usize])
                        .map(|j| k * w[j])
                        .sum();
                    s = s.max(sum / (own + sum));
                }
                Edges {
                    n: e.map(|e| e.neighbor),
                    kw: w.map(|x| x as f32),
                }
            })
            .collect();
        // The normal and the length of each edge, then the weights of the
        // wind at the midpoint of each edge.
        let faces: Vec<[[f32; 4]; 8]> = (0..n)
            .map(|i| {
                let scale = 1.0 / (grid.area(i) * setup.radius_m);
                let edges = grid.edges(i);
                std::array::from_fn(|r| {
                    if r < 4 {
                        let v = edges[r].normal;
                        [v[0], v[1], v[2], edges[r].length * scale].map(|x| x as f32)
                    } else {
                        humidity::edge_weights(&grid, i, r - 4).map(|x| x as f32)
                    }
                })
            })
            .collect();
        let cells: Vec<CellState> = (0..n).map(|i| cell_state(state, i)).collect();
        let waters: Vec<[f32; 4]> = (0..n).map(|i| water_cell(water, i)).collect();
        let consts = consts(&setup, n, band_w);
        let areas = (0..n).map(|i| grid.area(i)).collect();
        // The bands and the slope of the terrain are on the GPU now. The
        // sub-steps of the humidity take the air mass.
        setup.band_height_m = Vec::new();
        setup.band_relief_m = Vec::new();
        setup.slope = Vec::new();

        let consts = gpu.uniform("isotherm constants", bytemuck::bytes_of(&consts));
        let step_uniform = gpu.uniform("isotherm step", &[0; size_of::<StepUniform>()]);
        let terrain = gpu.storage("isotherm terrain", bytemuck::cast_slice(&terrain));
        let state_buffer = gpu.storage("isotherm state", bytemuck::cast_slice(&cells));
        let work = gpu.zeros("isotherm work", n as u64 * 48);
        let partials = gpu.zeros(
            "isotherm partials",
            u64::from((n as u32).div_ceil(WIDE)) * 36,
        );
        let globals = gpu.zeros("isotherm globals", GLOBALS);
        let sums = gpu.zeros("isotherm sums", n as u64 * 4 * SUMS);
        let circ_uniform = gpu.uniform("isotherm circulation", &[0; size_of::<CircUniform>()]);
        let (n_d, ratio) = (air.dynamics_grid().n(), air.ratio());
        let cells_d = 6 * n_d * n_d;
        let face = grid.n();
        let air_uniform = AirUniform {
            n: face as u32,
            nd: n_d as u32,
            ratio: ratio as u32,
            bands: BANDS as u32,
            width: air.spline_tables().map_or(0, |t| t.width) as u32,
            direct: u32::from(ratio == 1),
            surface: isotherm_sim::air::SURFACE_FACTOR as f32,
            surface_land: isotherm_sim::air::SURFACE_FACTOR_LAND as f32,
        };
        let air_uniform = gpu.uniform("isotherm air", bytemuck::bytes_of(&air_uniform));
        let tsl = gpu.zeros("isotherm sea-level temperature", n as u64 * 4);
        let (band_start, band_cells, band_wts) = band_lists(&grid, air.band_tables(), BANDS);
        let band_start = gpu.storage("isotherm band starts", bytemuck::cast_slice(&band_start));
        let band_cells = gpu.storage("isotherm band cells", bytemuck::cast_slice(&band_cells));
        let band_wts = gpu.storage("isotherm band weights", bytemuck::cast_slice(&band_wts));
        let (rain_start, rain_cells, rain_wts) =
            rain_lists(&grid, &setup, air.reference_wave_speed());
        let rain_start = gpu.storage(
            "isotherm rain band starts",
            bytemuck::cast_slice(&rain_start),
        );
        let rain_cells = gpu.storage(
            "isotherm rain band cells",
            bytemuck::cast_slice(&rain_cells),
        );
        let rain_wts = gpu.storage(
            "isotherm rain band weights",
            bytemuck::cast_slice(&rain_wts),
        );
        let rain_sums = gpu.zeros("isotherm rain band sums", RAIN_BANDS as u64 * 32);
        let kernel = rain_kernel(wave_speed, setup.omega, setup.radius_m);
        let cre = gpu.storage(
            "isotherm anvils",
            bytemuck::cast_slice(&anvil_table(&grid, &kernel)),
        );
        let band_out = gpu.zeros("isotherm rain band values", RAIN_BANDS as u64 * 8);
        let rain_kernel: Vec<f32> = kernel.into_iter().map(|f| f as f32).collect();
        let rain_kernel = gpu.storage(
            "isotherm rain band kernel",
            bytemuck::cast_slice(&rain_kernel),
        );
        let air_in = gpu.zeros("isotherm air inputs", ((BANDS + 2 * cells_d) * 4) as u64);
        let air_coarse = gpu.zeros("isotherm air modes", cells_d as u64 * 32);
        let air_bands = gpu.zeros("isotherm air bands", BANDS as u64 * 32);
        let cell_band = {
            let (first, second) = air.band_tables();
            let table: Vec<[f32; 2]> = first
                .iter()
                .zip(second)
                .map(|(&k, &w)| [f32::from(k), w])
                .collect();
            gpu.storage("isotherm cell bands", bytemuck::cast_slice(&table))
        };
        let (spline_cells, spline_axis) = match air.spline_tables() {
            Some(tables) => {
                let (cells, axis) = (tables.cells, tables.axis);
                let table: Vec<[f32; 4]> = axis
                    .iter()
                    .flat_map(|a| [a.1, [a.0 as f32, 0.0, 0.0, 0.0]])
                    .collect();
                (
                    gpu.storage("isotherm spline cells", bytemuck::cast_slice(cells)),
                    gpu.storage("isotherm spline axis", bytemuck::cast_slice(&table)),
                )
            }
            None => (
                gpu.zeros("isotherm spline cells", 16),
                gpu.zeros("isotherm spline axis", 16),
            ),
        };
        let flux_top = gpu.zeros("isotherm surface fluxes", n as u64 * 16);
        let flux_deep = gpu.zeros("isotherm deep fluxes", n as u64 * 16);
        let circ = gpu.zeros("isotherm vertical flux", n as u64 * 16);
        let payback = gpu.zeros("isotherm payback", n as u64 * 4);
        let part_start = gpu.zeros("isotherm part starts", (n as u64 + 1) * 4);
        let part_cells = gpu.zeros("isotherm part cells", n as u64 * 4);
        let lh = gpu.zeros("isotherm rain heat", n as u64 * 4);
        let supply = gpu.zeros("isotherm supply", n as u64 * 4);
        let eady = gpu.zeros("isotherm eddy speed", n as u64 * 4);
        let conv = [0, 1].map(|_| gpu.zeros("isotherm convergence", n as u64 * 4));
        let vapor = Vapor::new(&grid, &setup, air.band_tables());
        let vapor_edges = gpu.storage("isotherm vapor", bytemuck::cast_slice(&vapor.edges()));
        let vapor_uniform = gpu.uniform("isotherm vapor", &[0; size_of::<VaporUniform>()]);
        let deep_values: Vec<f32> = state.deep.iter().map(|&x| x as f32).collect();
        let deep = gpu.storage("isotherm deep", bytemuck::cast_slice(&deep_values));
        let ocean_cells = gpu.zeros("isotherm ocean", n as u64 * 32);
        let edges = gpu.storage("isotherm edges", bytemuck::cast_slice(&edges));
        let water_buffer = gpu.storage("isotherm water", bytemuck::cast_slice(&waters));
        let rain = gpu.storage(
            "isotherm rain",
            bytemuck::cast_slice(&rain_buffer(water, n)),
        );
        let wind = gpu.zeros("isotherm wind", n as u64 * 16);
        let faces = gpu.storage("isotherm faces", bytemuck::cast_slice(&faces));
        let drift = gpu.zeros("isotherm drift", n as u64 * 48);
        let outflow = gpu.zeros("isotherm outflow", n as u64 * 16);
        let inflow = gpu.zeros("isotherm inflow", n as u64 * 16);
        let keep = gpu.zeros("isotherm keep", n as u64 * 4);
        let q = [0, 1].map(|_| gpu.zeros("isotherm humidity", n as u64 * 4));
        let (heat_table, fit_lists, fit_rows) = heat_tables(&grid);
        let fit_bands = fit_rows.len();
        let heat_table = gpu.storage("isotherm heat tables", bytemuck::cast_slice(&heat_table));
        let heat_cells = gpu.zeros("isotherm heat cells", n as u64 * 32);
        let heat_t = [0, 1].map(|_| gpu.zeros("isotherm heat temperature", n as u64 * 4));
        let fit_start = gpu.storage("isotherm fit starts", bytemuck::cast_slice(&fit_lists.0));
        let fit_cells = gpu.storage("isotherm fit cells", bytemuck::cast_slice(&fit_lists.1));
        let fit_wts = gpu.storage("isotherm fit weights", bytemuck::cast_slice(&fit_lists.2));
        let fit = gpu.storage("isotherm fit", bytemuck::cast_slice(&fit_rows));
        let heat_uniform = gpu.uniform("isotherm heat", &[0; size_of::<HeatUniform>()]);
        let coefficients: Vec<wgpu::Buffer> = chebyshev(s)
            .iter()
            .map(|c| gpu.uniform("isotherm chebyshev", bytemuck::cast_slice(c)))
            .collect();
        let (cols, wts) = solver.finest_stencil();

        let pipeline = |entry: &str| gpu.pipeline(entry, MODEL_WGSL, entry);
        let pipelines = Pipelines {
            drift_velocity: pipeline("drift_velocity"),
            drift_limit: pipeline("drift_limit"),
            drift_take: pipeline("drift_take"),
            drift_take_b: pipeline("drift_take_b"),
            drift_apply: pipeline("drift_apply"),
            physics: pipeline("physics"),
            finish: pipeline("finish"),
            diffuse: pipeline("diffuse"),
            update: pipeline("update"),
            ocean_build: pipeline("ocean_build"),
            ocean_advance: pipeline("ocean_advance"),
            ocean_direction: pipeline("ocean_direction"),
            ocean_apply: pipeline("ocean_apply"),
            ocean_frozen: pipeline("ocean_frozen"),
            advect_copy: pipeline("advect_copy"),
            ocean_payback: pipeline("ocean_payback"),
            advect: pipeline("advect"),
            ocean_fix_sums: pipeline("ocean_fix_sums"),
            ocean_fix_total: pipeline("ocean_fix_total"),
            ocean_fix_apply: pipeline("ocean_fix_apply"),
            ocean_melt: pipeline("ocean_melt"),
            ocean_mix: pipeline("ocean_mix"),
            bound_sea: pipeline("bound_sea"),
            output: pipeline("output"),
            air_tsl: pipeline("air_tsl"),
            air_band_sums: pipeline("air_band_sums"),
            air_blocks: pipeline("air_blocks"),
            air_wind: pipeline("air_wind"),
            eady_speed: pipeline("eady_speed"),
            rain_bands: pipeline("rain_bands"),
            rain_mix: pipeline("rain_mix"),
            prepare: pipeline("prepare"),
            rain_cell: pipeline("rain_cell"),
            cre_spread: pipeline("cre_spread"),
            cre_sums: pipeline("cre_sums"),
            humid_inflow: pipeline("humid_inflow"),
            humid_load: pipeline("humid_load"),
            humid_advect: pipeline("humid_advect"),
            humid_vapor: pipeline("humid_vapor"),
            humid_apply: pipeline("humid_apply"),
            humid_total: pipeline("humid_total"),
            humid_scale: pipeline("humid_scale"),
            humid_conv: pipeline("humid_conv"),
            conv_smooth: pipeline("conv_smooth"),
            humid_supply: pipeline("humid_supply"),
            heat_prepare: pipeline("heat_prepare"),
            heat_advect: pipeline("heat_advect"),
            heat_change: pipeline("heat_change"),
            heat_bands: pipeline("heat_bands"),
            heat_fit: pipeline("heat_fit"),
            heat_apply: pipeline("heat_apply"),
        };
        let p = &pipelines;
        let rows = solver.rows();
        let groups = Groups {
            physics: gpu.group(
                &p.physics,
                &[
                    (0, &consts),
                    (1, &step_uniform),
                    (2, &terrain),
                    (3, &state_buffer),
                    (4, &work),
                    (5, rows),
                    (7, &partials),
                    (20, &water_buffer),
                    (21, &rain),
                ],
            ),
            finish: gpu.group(
                &p.finish,
                &[
                    (0, &consts),
                    (1, &step_uniform),
                    (7, &partials),
                    (8, &globals),
                ],
            ),
            diffuse: gpu.group(
                &p.diffuse,
                &[
                    (0, &consts),
                    (4, &work),
                    (5, rows),
                    (10, cols),
                    (11, wts),
                    (12, solver.hemispheres()),
                ],
            ),
            update: gpu.group(
                &p.update,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (4, &work),
                    (6, solver.x()),
                    (20, &water_buffer),
                    (21, &rain),
                    (22, &wind),
                    (60, &eady),
                ],
            ),
            drift_velocity: gpu.group(
                &p.drift_velocity,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (22, &wind),
                    (44, &drift),
                ],
            ),
            drift_limit: gpu.group(
                &p.drift_limit,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (15, &edges),
                    (23, &faces),
                    (44, &drift),
                ],
            ),
            drift_take: gpu.group(
                &p.drift_take,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (15, &edges),
                    (23, &faces),
                    (44, &drift),
                ],
            ),
            drift_take_b: gpu.group(
                &p.drift_take_b,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (15, &edges),
                    (23, &faces),
                    (44, &drift),
                ],
            ),
            drift_apply: gpu.group(
                &p.drift_apply,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (15, &edges),
                    (23, &faces),
                    (44, &drift),
                ],
            ),
            ocean_build: gpu.group(
                &p.ocean_build,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (13, &ocean_cells),
                    (15, &edges),
                    (42, &deep),
                ],
            ),
            ocean_advance: gpu.group(
                &p.ocean_advance,
                &[(0, &consts), (13, &ocean_cells), (15, &edges)],
            ),
            ocean_direction: coefficients
                .iter()
                .map(|c| {
                    gpu.group(
                        &p.ocean_direction,
                        &[(0, &consts), (13, &ocean_cells), (14, c)],
                    )
                })
                .collect(),
            ocean_apply: gpu.group(
                &p.ocean_apply,
                &[(0, &consts), (3, &state_buffer), (13, &ocean_cells)],
            ),
            ocean_frozen: gpu.group(
                &p.ocean_frozen,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (13, &ocean_cells),
                    (15, &edges),
                ],
            ),
            ocean_payback: gpu.group(
                &p.ocean_payback,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (13, &ocean_cells),
                    (16, &circ_uniform),
                    (69, &circ),
                    (70, &payback),
                    (71, &part_start),
                    (72, &part_cells),
                ],
            ),
            ocean_fix_sums: gpu.group(
                &p.ocean_fix_sums,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (7, &partials),
                    (13, &ocean_cells),
                    (16, &circ_uniform),
                    (42, &deep),
                ],
            ),
            ocean_fix_total: gpu.group(
                &p.ocean_fix_total,
                &[(0, &consts), (7, &partials), (8, &globals)],
            ),
            ocean_fix_apply: gpu.group(
                &p.ocean_fix_apply,
                &[
                    (0, &consts),
                    (3, &state_buffer),
                    (8, &globals),
                    (13, &ocean_cells),
                ],
            ),
            advect_copy: gpu.group(
                &p.advect_copy,
                &[
                    (0, &consts),
                    (3, &state_buffer),
                    (13, &ocean_cells),
                    (42, &deep),
                ],
            ),
            advect: gpu.group(
                &p.advect,
                &[
                    (0, &consts),
                    (3, &state_buffer),
                    (13, &ocean_cells),
                    (15, &edges),
                    (16, &circ_uniform),
                    (42, &deep),
                    (67, &flux_top),
                    (68, &flux_deep),
                    (69, &circ),
                    (70, &payback),
                ],
            ),
            ocean_melt: gpu.group(
                &p.ocean_melt,
                &[(0, &consts), (3, &state_buffer), (13, &ocean_cells)],
            ),
            ocean_mix: gpu.group(
                &p.ocean_mix,
                &[
                    (0, &consts),
                    (3, &state_buffer),
                    (13, &ocean_cells),
                    (16, &circ_uniform),
                    (42, &deep),
                ],
            ),
            bound_sea: gpu.group(
                &p.bound_sea,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (4, &work),
                    (13, &ocean_cells),
                    (20, &water_buffer),
                ],
            ),
            output: gpu.group(
                &p.output,
                &[
                    (0, &consts),
                    (1, &step_uniform),
                    (2, &terrain),
                    (3, &state_buffer),
                    (4, &work),
                    (8, &globals),
                    (9, &sums),
                    (20, &water_buffer),
                    (21, &rain),
                ],
            ),
            air_reduce: [
                gpu.group(
                    &p.air_tsl,
                    &[
                        (0, &consts),
                        (2, &terrain),
                        (3, &state_buffer),
                        (21, &rain),
                        (32, &tsl),
                        (58, &lh),
                    ],
                ),
                gpu.group(
                    &p.air_band_sums,
                    &[
                        (32, &tsl),
                        (33, &band_start),
                        (34, &band_cells),
                        (35, &band_wts),
                        (36, &air_in),
                    ],
                ),
                gpu.group(
                    &p.air_blocks,
                    &[
                        (0, &consts),
                        (2, &terrain),
                        (20, &water_buffer),
                        (31, &air_uniform),
                        (32, &tsl),
                        (36, &air_in),
                        (58, &lh),
                    ],
                ),
            ],
            air_wind: gpu.group(
                &p.air_wind,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (9, &sums),
                    (22, &wind),
                    (31, &air_uniform),
                    (37, &air_coarse),
                    (38, &air_bands),
                    (39, &cell_band),
                    (40, &spline_cells),
                    (41, &spline_axis),
                ],
            ),
            eady_speed: gpu.group(
                &p.eady_speed,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (38, &air_bands),
                    (39, &cell_band),
                    (60, &eady),
                ],
            ),
            rain_bands: gpu.group(
                &p.rain_bands,
                &[
                    (0, &consts),
                    (3, &state_buffer),
                    (21, &rain),
                    (44, &rain_start),
                    (45, &rain_cells),
                    (46, &rain_wts),
                    (47, &rain_sums),
                ],
            ),
            rain_mix: gpu.group(
                &p.rain_mix,
                &[
                    (0, &consts),
                    (47, &rain_sums),
                    (48, &rain_kernel),
                    (62, &band_out),
                ],
            ),
            rain_cell: gpu.group(
                &p.rain_cell,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (20, &water_buffer),
                    (21, &rain),
                    (59, &supply),
                    (62, &band_out),
                ],
            ),
            cre_spread: gpu.group(
                &p.cre_spread,
                &[
                    (21, &rain),
                    (44, &rain_start),
                    (45, &rain_cells),
                    (48, &rain_kernel),
                    (61, &cre),
                ],
            ),
            cre_sums: gpu.group(
                &p.cre_sums,
                &[(4, &work), (44, &rain_start), (45, &rain_cells), (61, &cre)],
            ),
            prepare: gpu.group(
                &p.prepare,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (15, &edges),
                    (16, &circ_uniform),
                    (21, &rain),
                    (22, &wind),
                    (23, &faces),
                    (24, &outflow),
                ],
            ),
            humid_inflow: gpu.group(
                &p.humid_inflow,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (15, &edges),
                    (16, &circ_uniform),
                    (24, &outflow),
                    (27, &inflow),
                    (28, &keep),
                ],
            ),
            humid_load: gpu.group(
                &p.humid_load,
                &[
                    (0, &consts),
                    (20, &water_buffer),
                    (30, &q[0]),
                    (59, &supply),
                ],
            ),
            humid_advect: [0, 1].map(|k| {
                gpu.group(
                    &p.humid_advect,
                    &[
                        (0, &consts),
                        (15, &edges),
                        (16, &circ_uniform),
                        (27, &inflow),
                        (28, &keep),
                        (29, &q[k]),
                        (30, &q[1 - k]),
                    ],
                )
            }),
            humid_vapor: [0, 1].map(|k| {
                gpu.group(
                    &p.humid_vapor,
                    &[
                        (0, &consts),
                        (15, &edges),
                        (29, &q[k]),
                        (30, &q[1 - k]),
                        (63, &vapor_edges),
                        (64, &vapor_uniform),
                    ],
                )
            }),
            humid_apply: [0, 1].map(|k| {
                gpu.group(
                    &p.humid_apply,
                    &[
                        (0, &consts),
                        (2, &terrain),
                        (7, &partials),
                        (20, &water_buffer),
                        (29, &q[k]),
                    ],
                )
            }),
            humid_total: gpu.group(
                &p.humid_total,
                &[(0, &consts), (7, &partials), (8, &globals)],
            ),
            humid_scale: gpu.group(
                &p.humid_scale,
                &[(0, &consts), (8, &globals), (20, &water_buffer)],
            ),
            humid_conv: gpu.group(
                &p.humid_conv,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (20, &water_buffer),
                    (59, &supply),
                    (66, &conv[0]),
                ],
            ),
            conv_smooth: [0, 1].map(|k| {
                gpu.group(
                    &p.conv_smooth,
                    &[
                        (0, &consts),
                        (2, &terrain),
                        (15, &edges),
                        (65, &conv[k]),
                        (66, &conv[1 - k]),
                    ],
                )
            }),
            humid_supply: gpu.group(
                &p.humid_supply,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (4, &work),
                    (20, &water_buffer),
                    (22, &wind),
                    (59, &supply),
                    (65, &conv[CONVERGENCE_SMOOTH_PASSES % 2]),
                ],
            ),
            heat_prepare: gpu.group(
                &p.heat_prepare,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (22, &wind),
                    (49, &heat_uniform),
                    (50, &heat_table),
                    (51, &heat_cells),
                    (53, &heat_t[0]),
                ],
            ),
            heat_advect: [0, 1].map(|k| {
                gpu.group(
                    &p.heat_advect,
                    &[
                        (0, &consts),
                        (15, &edges),
                        (51, &heat_cells),
                        (52, &heat_t[k]),
                        (53, &heat_t[1 - k]),
                    ],
                )
            }),
            heat_change: [0, 1].map(|k| {
                gpu.group(
                    &p.heat_change,
                    &[(0, &consts), (51, &heat_cells), (52, &heat_t[k])],
                )
            }),
            heat_bands: gpu.group(
                &p.heat_bands,
                &[
                    (51, &heat_cells),
                    (54, &fit_start),
                    (55, &fit_cells),
                    (56, &fit_wts),
                    (57, &fit),
                ],
            ),
            heat_fit: gpu.group(&p.heat_fit, &[(49, &heat_uniform), (57, &fit)]),
            heat_apply: gpu.group(
                &p.heat_apply,
                &[
                    (0, &consts),
                    (3, &state_buffer),
                    (50, &heat_table),
                    (51, &heat_cells),
                    (57, &fit),
                ],
            ),
        };
        let gpu_bytes = solver.bytes() + n as u64 * BYTES_PER_CELL;
        let mut model = GpuPreviewModel {
            gpu: gpu.clone(),
            grid,
            circulation,
            air,
            air_in,
            air_coarse,
            air_bands,
            air_cells: cells_d,
            heat_substeps: 1,
            fit_bands,
            heat_uniform,
            air_seconds: [0.0; 3],
            timing: Timing::default(),
            clock: Lap::start(),
            timer: None,
            timed: false,
            current: [vec![0.0; n], vec![0.0; n]],
            substeps: 1,
            humidity_substeps: 1,
            circ_uniform,
            vapor,
            vapor_substeps: 1,
            vapor_uniform,
            lh,
            supply,
            cre,
            flux_top,
            flux_deep,
            circ,
            part_start,
            part_cells,
            parts: 0,
            deep,
            face_size: (n / 6).isqrt(),
            count: n as u32,
            areas,
            setup,
            ledger,
            solver,
            pipelines,
            groups,
            ocean: k > 0.0,
            step_uniform,
            state: state_buffer,
            water: water_buffer,
            rain,
            wind,
            globals,
            sums,
            pending: 0,
            failure: None,
            stats: SolveStats {
                cycles: 0,
                limit: 0.0,
                residual: 0.0,
            },
            gpu_bytes,
        };
        model.make_timer();
        model.upload_circulation();
        Ok(model)
    }

    /// Uploads the circulation of the month: the volume fluxes, the
    /// vertical flux, and the thermocline of each cell, the cells of the
    /// parts of the equatorial band, and the currents.
    fn upload_circulation(&mut self) {
        let s = &self.setup;
        let substeps = self.circulation.inflow().1;
        self.substeps = substeps;
        self.humidity_substeps = humidity::substeps(&self.grid, s, Some(&self.ledger.means));
        let (top, deep) = self.circulation.flux();
        let (rise, stability) = self.circulation.vertical();
        let (weight, part) = self.circulation.thermo_mix();
        let f32s4 =
            |v: &[[f64; 4]]| -> Vec<[f32; 4]> { v.iter().map(|r| r.map(|x| x as f32)).collect() };
        let circ: Vec<[f32; 4]> = (0..self.grid.len())
            .map(|i| {
                let p = if part[i] == usize::MAX {
                    -1.0
                } else {
                    part[i] as f64
                };
                [rise[i], stability[i], weight[i], p].map(|x| x as f32)
            })
            .collect();
        let parts = part
            .iter()
            .filter(|&&p| p != usize::MAX)
            .max()
            .map_or(0, |p| p + 1);
        let mut lists = vec![Vec::new(); parts];
        for (i, &p) in part.iter().enumerate() {
            if p != usize::MAX {
                lists[p].push(i as u32);
            }
        }
        let mut starts = vec![0u32];
        for list in &lists {
            starts.push(starts.last().copied().unwrap_or(0) + list.len() as u32);
        }
        let cells: Vec<u32> = lists.concat();
        self.parts = parts as u32;
        let [ce, cn] = &mut self.current;
        for (i, c) in self.circulation.current().iter().enumerate() {
            let (east, north) = east_north(self.grid.center(i));
            ce[i] = dot(*c, east) as f32;
            cn[i] = dot(*c, north) as f32;
        }
        let uniform = CircUniform {
            h: (s.dt / substeps as f64) as f32,
            share: (1.0 / substeps as f64) as f32,
            hq: (s.dt / self.humidity_substeps as f64) as f32,
            deep_capacity: self.circulation.deep_capacity() as f32,
        };
        let queue = &self.gpu.queue;
        queue.write_buffer(&self.flux_top, 0, bytemuck::cast_slice(&f32s4(top)));
        queue.write_buffer(&self.flux_deep, 0, bytemuck::cast_slice(&f32s4(deep)));
        queue.write_buffer(&self.circ, 0, bytemuck::cast_slice(&circ));
        queue.write_buffer(&self.part_start, 0, bytemuck::cast_slice(&starts));
        if !cells.is_empty() {
            queue.write_buffer(&self.part_cells, 0, bytemuck::cast_slice(&cells));
        }
        queue.write_buffer(&self.circ_uniform, 0, bytemuck::bytes_of(&uniform));
    }

    /// The bytes of the buffers of a run on the GPU at face size `n`.
    pub fn bytes(n: usize) -> u64 {
        super::solve::solver_bytes(n) + (6 * n * n) as u64 * BYTES_PER_CELL
    }

    /// The heap bytes that a run at face size `n` keeps on the CPU, other
    /// than the ledger: the areas, the grid, the land, the mean height, the
    /// depth of the sea, the air mass, the squared height differences of the
    /// texels, the circulation, the currents of the month, and the air.
    pub fn host_bytes(n: usize) -> u64 {
        use isotherm_sim::{circulation, gyre};
        // The cells and the edges of the diffusion of the vapor.
        let vapor = 48 + 32 + 64;
        let per_cell = 8
            + Grid::bytes_per_cell()
            + 1
            + 4 * 8
            + (circulation::F64_PER_CELL * 8) as u64
            + 2 * 4
            + vapor;
        // The air on the GPU takes its latent heating on the GPU, so its
        // buffer of the heating stays empty.
        let air = Air::bytes(n) - (6 * n * n * 8) as u64;
        (6 * n * n) as u64 * per_cell + gyre::bytes(n) + gyre::factor_bytes(n) + air
    }

    /// The heap bytes that this run keeps on the CPU, other than the
    /// ledger.
    pub fn heap_bytes(&self) -> u64 {
        (self.areas.capacity() * 8) as u64
            + self.grid.heap_bytes()
            + self.setup.heap_bytes()
            + self.circulation.heap_bytes()
            + self.air.heap_bytes()
            + self.vapor.heap_bytes()
            + self
                .current
                .iter()
                .map(|c| c.capacity() as u64 * 4)
                .sum::<u64>()
    }

    /// The bytes of the buffers of this run on the GPU.
    pub fn gpu_bytes(&self) -> u64 {
        self.gpu_bytes
    }

    pub fn setup(&self) -> &Setup {
        &self.setup
    }

    pub fn ledger(&self) -> &Ledger {
        &self.ledger
    }

    /// The seconds that the air has taken so far: the reduction on the GPU
    /// with its readback, the dynamics on the CPU, and the upload.
    pub fn air_seconds(&self) -> [f64; 3] {
        self.air_seconds
    }

    /// The iterations of the diffusion of the ocean in each step.
    pub fn ocean_iterations(&self) -> usize {
        if self.ocean {
            self.groups.ocean_direction.len() + 1
        } else {
            0
        }
    }

    /// The sub-steps of the advection of the humidity in each step.
    pub fn humidity_substeps(&self) -> usize {
        self.humidity_substeps
    }

    /// The sub-steps of the transport of the heat of the columns in the
    /// last step.
    pub fn heat_substeps(&self) -> usize {
        self.heat_substeps
    }

    /// The state of the last solve, as of the last readback.
    pub fn solve_stats(&self) -> SolveStats {
        self.stats
    }

    /// Advances the run by one step.
    pub fn step(&mut self) {
        self.clock = Lap::start();
        self.timed = self.ledger.step.is_multiple_of(TIMED_EVERY);
        let dt = self.setup.dt;
        let t0 = self.ledger.step as f64 * dt;
        let interval = self.setup.sky.interval(t0, dt).uniform();
        let month = self.ledger.month();
        let month_end = (self.ledger.step + 1).is_multiple_of(u64::from(STEPS_PER_MONTH));
        let uniform = StepUniform {
            interval: interval.map(|x| x as f32),
            slot: self.pending,
            check: u32::from(month_end),
            pad: 0,
        };
        if let Err(error) = self.advance_air() {
            self.failure.get_or_insert(error);
            self.ledger.end = Some(RunEnd::Failed);
            return;
        }
        let gpu = &self.gpu;
        gpu.queue
            .write_buffer(&self.step_uniform, 0, bytemuck::bytes_of(&uniform));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        self.encode(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        self.clock.lap(&mut self.timing, SUBMIT, EACH_STEP);
        self.read_timer();
        self.clock.extend(&mut self.timing, WAIT, EACH_STEP);
        self.pending += 1;
        if month_end {
            let healthy = self.read_back(month);
            self.clock.lap(&mut self.timing, READBACK, EACH_MONTH);
            self.circulation
                .overturning_month_end(&self.grid, &self.setup, &self.ledger.means);
            self.circulation
                .month_end_from(&self.grid, &self.setup, &self.ledger.means);
            self.upload_circulation();
            self.clock.lap(&mut self.timing, CURRENTS, EACH_MONTH);
            self.ledger.end_step(&self.areas, || healthy);
        } else {
            self.ledger.end_step(&self.areas, || true);
        }
        self.clock.extend(&mut self.timing, SUBMIT, EACH_STEP);
    }

    /// Advances the air of the step. The GPU reduces the sea-level
    /// temperature of the state, the CPU reads the reduction back and runs
    /// the air, and the wind and the pressure of the damped mode and of the
    /// bands go to the GPU.
    fn advance_air(&mut self) -> Result<(), String> {
        let start = std::time::Instant::now();
        let gpu = &self.gpu;
        let p = &self.pipelines;
        let g = &self.groups.air_reduce;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = self.pass(&mut encoder, 0);
            pass.set_pipeline(&p.air_tsl);
            pass.set_bind_group(0, &g[0], &[]);
            pass.dispatch_workgroups(self.count.div_ceil(GROUP), 1, 1);
            pass.set_pipeline(&p.air_band_sums);
            pass.set_bind_group(0, &g[1], &[]);
            pass.dispatch_workgroups(BANDS as u32, 1, 1);
            pass.set_pipeline(&p.air_blocks);
            pass.set_bind_group(0, &g[2], &[]);
            pass.dispatch_workgroups((self.air_cells as u32).div_ceil(GROUP), 1, 1);
        }
        gpu.queue.submit([encoder.finish()]);
        let cells = self.air_cells;
        let size = ((BANDS + 2 * cells) * 4) as u64;
        let bytes = gpu.read(&[(&self.air_in, size)])?;
        self.clock.lap(&mut self.timing, WAIT, EACH_STEP);
        let inputs: Vec<f64> = f32s(&bytes[0]).iter().map(|&x| f64::from(x)).collect();
        let read = std::time::Instant::now();
        self.air
            .set_reduced(&inputs[..BANDS], &inputs[BANDS..BANDS + cells]);
        self.air.set_reduced_weight(&inputs[BANDS + cells..]);
        self.air.advance(self.setup.dt);
        let advanced = std::time::Instant::now();
        if !self.air.is_healthy() {
            return Err("The air is not finite.".to_owned());
        }
        let dt = self.setup.dt;
        self.heat_substeps = self.air.heat_substeps(dt);
        let heat = HeatUniform {
            k: (dt / self.heat_substeps as f64 * self.setup.moving_capacity
                / (self.setup.radius_m * self.setup.radius_m)) as f32,
            bands: self.fit_bands as u32,
            pad: [0; 2],
        };
        let (wind, pressure) = self.air.mode_fields();
        let (psi_d, psi_z) = self.air.psi_parts();
        let coarse: Vec<[f32; 4]> = wind
            .iter()
            .zip(pressure)
            .zip(psi_d)
            .flat_map(|((u, p), psi)| {
                [
                    [u[0], u[1], u[2], *p].map(|x| x as f32),
                    [*psi as f32, 0.0, 0.0, 0.0],
                ]
            })
            .collect();
        let zonal = self.air.zonal();
        let bands: Vec<[f32; 4]> = (0..BANDS)
            .flat_map(|k| {
                [
                    [zonal.u2[k], zonal.v_surface[k], zonal.slp_pa[k], psi_z[k]].map(|x| x as f32),
                    [zonal.u1[k] as f32, 0.0, 0.0, 0.0],
                ]
            })
            .collect();
        let (vapor, vapor_substeps) = self.vapor.uniform(&zonal.u1, &zonal.u2);
        self.vapor_substeps = vapor_substeps;
        gpu.queue
            .write_buffer(&self.vapor_uniform, 0, bytemuck::bytes_of(&vapor));
        gpu.queue
            .write_buffer(&self.heat_uniform, 0, bytemuck::bytes_of(&heat));
        gpu.queue
            .write_buffer(&self.air_coarse, 0, bytemuck::cast_slice(&coarse));
        gpu.queue
            .write_buffer(&self.air_bands, 0, bytemuck::cast_slice(&bands));
        let end = std::time::Instant::now();
        let seconds = |a: std::time::Instant, b: std::time::Instant| (b - a).as_secs_f64();
        self.air_seconds[0] += seconds(start, read);
        self.air_seconds[1] += seconds(read, advanced);
        self.air_seconds[2] += seconds(advanced, end);
        self.clock.lap(&mut self.timing, AIR, EACH_STEP);
        Ok(())
    }

    fn encode(&self, encoder: &mut wgpu::CommandEncoder) {
        let p = &self.pipelines;
        let g = &self.groups;
        let cells = self.count.div_ceil(GROUP);
        {
            let mut pass = self.pass(encoder, 1);
            pass.set_pipeline(&p.air_wind);
            pass.set_bind_group(0, &g.air_wind, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
            pass.set_pipeline(&p.eady_speed);
            pass.set_bind_group(0, &g.eady_speed, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
            pass.set_pipeline(&p.rain_bands);
            pass.set_bind_group(0, &g.rain_bands, &[]);
            pass.dispatch_workgroups(RAIN_BANDS as u32, 1, 1);
            pass.set_pipeline(&p.rain_mix);
            pass.set_bind_group(0, &g.rain_mix, &[]);
            pass.dispatch_workgroups(RAIN_BANDS as u32, 1, 1);
            pass.set_pipeline(&p.prepare);
            pass.set_bind_group(0, &g.prepare, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
            pass.set_pipeline(&p.rain_cell);
            pass.set_bind_group(0, &g.rain_cell, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
            // The anvils of the step before heat the air of the rain bands.
            pass.set_pipeline(&p.cre_spread);
            pass.set_bind_group(0, &g.cre_spread, &[]);
            pass.dispatch_workgroups(RAIN_BANDS as u32, 1, 1);
            pass.set_pipeline(&p.physics);
            pass.set_bind_group(0, &g.physics, &[]);
            pass.dispatch_workgroups(self.count.div_ceil(WIDE), 1, 1);
            pass.set_pipeline(&p.finish);
            pass.set_bind_group(0, &g.finish, &[]);
            pass.dispatch_workgroups(1, 1, 1);
            pass.set_pipeline(&p.cre_sums);
            pass.set_bind_group(0, &g.cre_sums, &[]);
            pass.dispatch_workgroups(RAIN_BANDS as u32, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&self.globals, 0, self.solver.hemispheres(), 0, 8);
        let mut pass = self.pass(encoder, 2);
        pass.set_pipeline(&p.diffuse);
        pass.set_bind_group(0, &g.diffuse, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        self.solver.encode(&mut pass);
        pass.set_pipeline(&p.update);
        pass.set_bind_group(0, &g.update, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        drop(pass);
        let mut pass = self.pass(encoder, 3);
        // The wind carries the heat of the columns.
        pass.set_pipeline(&p.heat_prepare);
        pass.set_bind_group(0, &g.heat_prepare, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        pass.set_pipeline(&p.heat_advect);
        for k in 0..self.heat_substeps {
            pass.set_bind_group(0, &g.heat_advect[k % 2], &[]);
            pass.dispatch_workgroups(cells, 1, 1);
        }
        pass.set_pipeline(&p.heat_change);
        pass.set_bind_group(0, &g.heat_change[self.heat_substeps % 2], &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        pass.set_pipeline(&p.heat_bands);
        pass.set_bind_group(0, &g.heat_bands, &[]);
        pass.dispatch_workgroups(self.fit_bands as u32, 1, 1);
        pass.set_pipeline(&p.heat_fit);
        pass.set_bind_group(0, &g.heat_fit, &[]);
        pass.dispatch_workgroups(1, 1, 1);
        pass.set_pipeline(&p.heat_apply);
        pass.set_bind_group(0, &g.heat_apply, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        drop(pass);
        let mut pass = self.pass(encoder, 4);
        // The sea ice drifts with the wind. The passes of the room alternate
        // between two slots, and the last pass writes `take`.
        pass.set_pipeline(&p.drift_velocity);
        pass.set_bind_group(0, &g.drift_velocity, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        pass.set_pipeline(&p.drift_limit);
        pass.set_bind_group(0, &g.drift_limit, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        let passes = isotherm_sim::ice_drift::room_passes(self.face_size);
        for k in 0..passes {
            if (passes - k) % 2 == 1 {
                pass.set_pipeline(&p.drift_take);
                pass.set_bind_group(0, &g.drift_take, &[]);
            } else {
                pass.set_pipeline(&p.drift_take_b);
                pass.set_bind_group(0, &g.drift_take_b, &[]);
            }
            pass.dispatch_workgroups(cells, 1, 1);
        }
        pass.set_pipeline(&p.drift_apply);
        pass.set_bind_group(0, &g.drift_apply, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        drop(pass);
        let mut pass = self.pass(encoder, 5);
        pass.set_pipeline(&p.ocean_build);
        pass.set_bind_group(0, &g.ocean_build, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        if self.ocean {
            for k in 0..=g.ocean_direction.len() {
                if k > 0 {
                    pass.set_pipeline(&p.ocean_direction);
                    pass.set_bind_group(0, &g.ocean_direction[k - 1], &[]);
                    pass.dispatch_workgroups(cells, 1, 1);
                }
                pass.set_pipeline(&p.ocean_advance);
                pass.set_bind_group(0, &g.ocean_advance, &[]);
                pass.dispatch_workgroups(cells, 1, 1);
            }
            pass.set_pipeline(&p.ocean_apply);
            pass.set_bind_group(0, &g.ocean_apply, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
            pass.set_pipeline(&p.ocean_frozen);
            pass.set_bind_group(0, &g.ocean_frozen, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
        }
        drop(pass);
        let mut pass = self.pass(encoder, 6);
        for _ in 0..self.substeps {
            pass.set_pipeline(&p.advect_copy);
            pass.set_bind_group(0, &g.advect_copy, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
            if self.parts > 0 {
                pass.set_pipeline(&p.ocean_payback);
                pass.set_bind_group(0, &g.ocean_payback, &[]);
                pass.dispatch_workgroups(self.parts, 1, 1);
            }
            pass.set_pipeline(&p.advect);
            pass.set_bind_group(0, &g.advect, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
        }
        drop(pass);
        let mut pass = self.pass(encoder, 7);
        pass.set_pipeline(&p.ocean_mix);
        pass.set_bind_group(0, &g.ocean_mix, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        // A global fixer takes the heat that the numerics of the transport
        // made out of the open water.
        pass.set_pipeline(&p.ocean_fix_sums);
        pass.set_bind_group(0, &g.ocean_fix_sums, &[]);
        pass.dispatch_workgroups(self.count.div_ceil(WIDE), 1, 1);
        pass.set_pipeline(&p.ocean_fix_total);
        pass.set_bind_group(0, &g.ocean_fix_total, &[]);
        pass.dispatch_workgroups(1, 1, 1);
        pass.set_pipeline(&p.ocean_fix_apply);
        pass.set_bind_group(0, &g.ocean_fix_apply, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        pass.set_pipeline(&p.ocean_melt);
        pass.set_bind_group(0, &g.ocean_melt, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        pass.set_pipeline(&p.bound_sea);
        pass.set_bind_group(0, &g.bound_sea, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        drop(pass);
        let mut pass = self.pass(encoder, 8);
        // The humidity goes with the wind and diffuses with the eddies.
        pass.set_pipeline(&p.humid_inflow);
        pass.set_bind_group(0, &g.humid_inflow, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        pass.set_pipeline(&p.humid_load);
        pass.set_bind_group(0, &g.humid_load, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        pass.set_pipeline(&p.humid_advect);
        for k in 0..self.humidity_substeps {
            pass.set_bind_group(0, &g.humid_advect[k % 2], &[]);
            pass.dispatch_workgroups(cells, 1, 1);
        }
        pass.set_pipeline(&p.humid_vapor);
        for k in 0..self.vapor_substeps {
            let at = (self.humidity_substeps + k) % 2;
            pass.set_bind_group(0, &g.humid_vapor[at], &[]);
            pass.dispatch_workgroups(cells, 1, 1);
        }
        let last = (self.humidity_substeps + self.vapor_substeps) % 2;
        pass.set_pipeline(&p.humid_apply);
        pass.set_bind_group(0, &g.humid_apply[last], &[]);
        pass.dispatch_workgroups(self.count.div_ceil(WIDE), 1, 1);
        pass.set_pipeline(&p.humid_total);
        pass.set_bind_group(0, &g.humid_total, &[]);
        pass.dispatch_workgroups(1, 1, 1);
        pass.set_pipeline(&p.humid_scale);
        pass.set_bind_group(0, &g.humid_scale, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        drop(pass);
        let mut pass = self.pass(encoder, 9);
        // The convergence of the vapor and the evaporation feed the rain of
        // the next step.
        pass.set_pipeline(&p.humid_conv);
        pass.set_bind_group(0, &g.humid_conv, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        pass.set_pipeline(&p.conv_smooth);
        for k in 0..CONVERGENCE_SMOOTH_PASSES {
            pass.set_bind_group(0, &g.conv_smooth[k % 2], &[]);
            pass.dispatch_workgroups(cells, 1, 1);
        }
        pass.set_pipeline(&p.humid_supply);
        pass.set_bind_group(0, &g.humid_supply, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        pass.set_pipeline(&p.output);
        pass.set_bind_group(0, &g.output, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
    }

    /// Reads back the sums and the energy of the steps since the last
    /// readback, adds them to the ledger as steps of `month`, and clears
    /// them. Returns false if the state of the last step of a month is not
    /// healthy.
    fn read_back(&mut self, month: usize) -> bool {
        if self.pending == 0 {
            return true;
        }
        let n = self.count as usize;
        let gpu = &self.gpu;
        let read = gpu.read(&[
            (&self.sums, n as u64 * 4 * SUMS),
            (&self.globals, GLOBALS),
            (self.solver.state(), 32),
        ]);
        let bytes = match read {
            Ok(bytes) => bytes,
            Err(error) => {
                self.failure.get_or_insert(error);
                self.pending = 0;
                return false;
            }
        };
        let sums = f32s(&bytes[0]);
        let sum = |k: usize| &sums[k * n..(k + 1) * n];
        let count = self.pending as f32;
        let ps = (self.setup.atmosphere.surface_pressure_pa / 100.0) as f32;
        let pressure: Vec<f32> = sum(2).iter().map(|p| p + ps * count).collect();
        let [east, north] = self
            .current
            .each_ref()
            .map(|c| -> Vec<f32> { c.iter().map(|v| v * count).collect() });
        let globals = f32s(&bytes[1]);
        let word =
            |at: usize| u32::from_le_bytes(bytes[1][at..at + 4].try_into().expect("4 bytes"));
        let (health, bad_cell) = (word(16), word(20));
        if health != 0 {
            let reason = health_reason(health, bad_cell, self.face_size);
            eprintln!("isotherm GPU: {reason}");
            self.failure.get_or_insert(reason);
        }
        self.stats = stats_of(&bytes[2]);
        self.ledger.means.add_sums(
            month,
            &[
                sum(0),
                sum(1),
                &pressure,
                sum(3),
                sum(4),
                &east,
                &north,
                sum(5),
                sum(6),
                sum(7),
                sum(8),
                sum(9),
                sum(10),
                sum(11),
                sum(12),
            ],
            self.pending,
        );
        let wide = |k: usize| -> Vec<f64> { sum(k).iter().map(|&v| f64::from(v)).collect() };
        self.circulation.overturning_mut().add_fresh_sums(
            &self.setup,
            &wide(8),
            &wide(13),
            &wide(12),
            &wide(14),
            self.pending,
        );
        for k in 0..self.pending as usize {
            let e = &globals[8 + 4 * k..12 + 4 * k];
            let light = globals[8 + 4 * 32 + k];
            self.ledger.add_energy(f64::from(e[0]), f64::from(e[1]));
            self.ledger
                .add_clear(f64::from(light), f64::from(e[2]), f64::from(e[3]));
        }
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.clear_buffer(&self.sums, 0, None);
        encoder.clear_buffer(&self.globals, 16, Some(8));
        gpu.queue.submit([encoder.finish()]);
        self.pending = 0;
        health == 0
    }

    /// The state of the run, read back from the GPU. Panics if the
    /// readback fails. For tests.
    pub fn state(&self) -> State {
        self.try_state().expect("the GPU reads back")
    }

    /// The state of the run, read back from the GPU.
    pub fn try_state(&self) -> Result<State, String> {
        let n = self.count as usize;
        let read = self
            .gpu
            .read(&[(&self.state, n as u64 * 32), (&self.deep, n as u64 * 4)])?;
        let cells = f32s(&read[0]);
        let mut state = State {
            temperature: vec![0.0; n],
            ground: vec![0.0; n],
            ice: vec![0.0; n],
            ice_fraction: vec![0.0; n],
            deep: f32s(&read[1]).iter().map(|&x| f64::from(x)).collect(),
            snow: vec![0.0; n * SNOW_BANDS],
        };
        for i in 0..n {
            let c = &cells[8 * i..8 * i + 8];
            state.temperature[i] = f64::from(c[0]);
            state.ground[i] = f64::from(c[1]);
            state.ice[i] = f64::from(c[2]);
            state.ice_fraction[i] = f64::from(c[3]);
            for k in 0..SNOW_BANDS {
                state.snow[i * SNOW_BANDS + k] = f64::from(c[4 + k]);
            }
        }
        Ok(state)
    }

    /// The water of the run, read back from the GPU.
    pub fn try_water(&self) -> Result<WaterState, String> {
        let n = self.count as usize;
        let read = self
            .gpu
            .read(&[(&self.water, n as u64 * 16), (&self.rain, n as u64 * 16)])?;
        let (cells, rain) = (f32s(&read[0]), f32s(&read[1]));
        let column = |k: usize| (0..n).map(|i| f64::from(cells[4 * i + k])).collect();
        Ok(WaterState {
            humidity: column(0),
            soil: column(1),
            lai: column(2),
            canopy: column(3),
            rain: (0..n).map(|i| f64::from(rain[4 * i])).collect(),
        })
    }

    /// The precipitation and the cloud cover of each cell in the last step,
    /// in mm/day and as a share. Panics if the readback fails. For tests.
    pub fn precipitation_and_cloud(&self) -> [Vec<f64>; 2] {
        let n = self.count as usize;
        let read = self.gpu.read(&[(&self.rain, n as u64 * 16)]);
        let cells = f32s(&read.expect("the GPU reads back")[0]);
        [
            (0..n).map(|i| f64::from(cells[4 * i]) * DAY_S).collect(),
            (0..n).map(|i| f64::from(cells[4 * i + 1])).collect(),
        ]
    }

    /// The wind of each cell in m/s and the sea-level pressure in Pa in the
    /// last step, which must be the only step since the last readback. Panics
    /// if the readback fails. For tests.
    pub fn wind_and_pressure(&self) -> (Vec<[f64; 3]>, Vec<f64>) {
        assert_eq!(self.pending, 1, "one step since the last readback");
        let n = self.count as usize;
        let read = self
            .gpu
            .read(&[(&self.wind, n as u64 * 16), (&self.sums, n as u64 * 12)]);
        let read = read.expect("the GPU reads back");
        let (wind, sums) = (f32s(&read[0]), f32s(&read[1]));
        let ps = self.setup.atmosphere.surface_pressure_pa;
        (
            (0..n)
                .map(|i| [0, 1, 2].map(|k| f64::from(wind[4 * i + k])))
                .collect(),
            (0..n)
                .map(|i| ps + f64::from(sums[2 * n + i]) * 100.0)
                .collect(),
        )
    }

    /// The water of the run. Panics if the readback fails. For tests.
    pub fn water(&self) -> WaterState {
        self.try_water().expect("the GPU reads back")
    }

    /// Replaces the water of the run, for tests that start the GPU and the
    /// CPU from the same state.
    pub fn set_water(&mut self, water: &WaterState) {
        let cells: Vec<[f32; 4]> = (0..self.count as usize)
            .map(|i| water_cell(water, i))
            .collect();
        self.gpu
            .queue
            .write_buffer(&self.water, 0, bytemuck::cast_slice(&cells));
        let rain = rain_buffer(water, self.count as usize);
        self.gpu
            .queue
            .write_buffer(&self.rain, 0, bytemuck::cast_slice(&rain));
    }

    /// Replaces the state of the run, for tests that start the GPU and the
    /// CPU from the same state.
    pub fn set_state(&mut self, state: &State) {
        let cells: Vec<CellState> = (0..self.count as usize)
            .map(|i| cell_state(state, i))
            .collect();
        self.gpu
            .queue
            .write_buffer(&self.state, 0, bytemuck::cast_slice(&cells));
        let deep: Vec<f32> = state.deep.iter().map(|&x| x as f32).collect();
        self.gpu
            .queue
            .write_buffer(&self.deep, 0, bytemuck::cast_slice(&deep));
    }

    /// Replaces the state of the air with the state of a CPU run, for tests
    /// that start the GPU and the CPU from the same state.
    pub fn set_air(&mut self, state: &[f64]) {
        self.air
            .set_state(state)
            .expect("the state of the air fits");
    }

    /// Moves the ledger to `ledger` and sets the circulation that
    /// continues it with the streamfunction `psi`, for tests.
    pub fn set_ledger(&mut self, ledger: Ledger, psi: &[f64]) {
        let start = self.setup.initial_state(&self.grid);
        self.circulation = Circulation::resume(
            &self.grid,
            &self.setup,
            &start.temperature,
            &ledger.means,
            psi,
        );
        self.ledger = ledger;
        self.upload_circulation();
    }

    /// The state that a step carries to the next step, as the CPU saves it
    /// after the air: the running mean of the rain and the supply of each
    /// cell, the sums of the anvils of each rain band, the
    /// streamfunction of the damped mode, the salinity of the two layers of
    /// the sea, and the mean ice of the month before.
    fn carry(&self) -> Result<Vec<f64>, String> {
        let n = self.count as usize;
        let read = self.gpu.read(&[
            (&self.lh, n as u64 * 4),
            (&self.supply, n as u64 * 4),
            (&self.cre, RAIN_BANDS as u64 * 4),
        ])?;
        let mut carry: Vec<f64> = read
            .iter()
            .flat_map(|bytes| f32s(bytes))
            .map(f64::from)
            .collect();
        carry.extend_from_slice(self.air.psi_parts().0);
        let (salt, deep, ice) = self.circulation.overturning().salt();
        carry.extend_from_slice(salt);
        carry.extend_from_slice(deep);
        carry.extend_from_slice(ice);
        Ok(carry)
    }

    /// Sets the state that a step carries to the next step from `carry`,
    /// as [`GpuPreviewModel::carry`] gives it. A carry of another length
    /// leaves the state at the start.
    fn set_carry(&mut self, carry: &[f64]) {
        let n = self.count as usize;
        let len = carry_len(self.face_size);
        if carry.len() == len + salt_len(self.face_size) {
            let (salt, rest) = carry[len..].split_at(n);
            let (deep, ice) = rest.split_at(n);
            self.circulation.restore_salt(
                &self.grid,
                &self.setup,
                &self.ledger.means,
                salt,
                deep,
                ice,
            );
            self.upload_circulation();
        } else if carry.len() != len {
            return;
        }
        let (rain, rest) = carry[..len].split_at(n);
        let (supply, rest) = rest.split_at(n);
        let (anvils, psi) = rest.split_at(RAIN_BANDS);
        let f32s = |v: &[f64]| -> Vec<f32> { v.iter().map(|&x| x as f32).collect() };
        let queue = &self.gpu.queue;
        queue.write_buffer(&self.lh, 0, bytemuck::cast_slice(&f32s(rain)));
        queue.write_buffer(&self.supply, 0, bytemuck::cast_slice(&f32s(supply)));
        queue.write_buffer(&self.cre, 0, bytemuck::cast_slice(&f32s(anvils)));
        self.air.set_psi_d(psi);
    }

    /// The circulation of the run.
    pub fn circulation(&self) -> &Circulation {
        &self.circulation
    }

    /// The diffusivity of each hemisphere in the last step, north first,
    /// in m²/s.
    pub fn diffusivity(&self) -> [f64; 2] {
        let g = f32s(
            &self
                .gpu
                .read(&[(&self.globals, 16)])
                .expect("the GPU reads back")[0],
        );
        [f64::from(g[2]), f64::from(g[3])]
    }
}

impl Stepper for GpuPreviewModel {
    fn timing(&self) -> Option<&Timing> {
        Some(&self.timing)
    }

    fn run(&mut self, steps: u64) -> u64 {
        for k in 0..steps {
            if self.ledger.end.is_some() {
                return k;
            }
            self.step();
        }
        steps
    }

    fn end(&self) -> Option<RunEnd> {
        self.ledger.end
    }

    fn years(&self) -> &[YearSummary] {
        &self.ledger.years
    }

    fn means(&self) -> &Means {
        &self.ledger.means
    }

    fn step_count(&self) -> u64 {
        self.ledger.step
    }

    fn face_size(&self) -> usize {
        self.face_size
    }

    fn settings_key(&self) -> u64 {
        self.ledger.settings_key
    }

    fn set_settings_key(&mut self, key: u64) {
        self.ledger.settings_key = key;
    }

    fn iterations(&self) -> usize {
        self.stats.cycles as usize
    }

    fn snapshot(&mut self) -> RunState {
        let month = self.ledger.month();
        self.read_back(month);
        let read = self.try_state().and_then(|s| Ok((s, self.try_water()?)));
        let (state, water) = match read {
            Ok(both) => both,
            Err(error) => {
                // A failed run keeps its means. Its state does not matter,
                // because it does not go on.
                self.failure.get_or_insert(error);
                let n = self.count as usize;
                let state = State {
                    temperature: vec![0.0; n],
                    ground: vec![0.0; n],
                    ice: vec![0.0; n],
                    ice_fraction: vec![0.0; n],
                    deep: vec![0.0; n],
                    snow: vec![0.0; n * SNOW_BANDS],
                };
                (state, WaterState::default())
            }
        };
        if self.failure.is_some() {
            self.ledger.end = Some(RunEnd::Failed);
        }
        let mut air = self.air.state();
        match self.carry() {
            Ok(carry) => air.extend(carry),
            Err(error) => {
                self.failure.get_or_insert(error);
                self.ledger.end = Some(RunEnd::Failed);
            }
        }
        air.push(isotherm_sim::preview::PREVIEW_TAG);
        RunState::from_parts(
            self.face_size,
            &state,
            &self.ledger,
            self.circulation.streamfunction(),
            &air,
        )
        .with_water(water)
    }

    fn failure(&self) -> Option<String> {
        self.failure.clone()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shader_constants_match_the_cpu_model() {
        use isotherm_sim::preview::{CONVERGENCE_SMOOTH_WEIGHT, LCL_PER_K_M};
        for (name, value) in [
            ("CONVERGENCE_SMOOTH_WEIGHT", CONVERGENCE_SMOOTH_WEIGHT),
            ("LCL_PER_K_M", LCL_PER_K_M),
        ] {
            let line = format!("const {name}: f32 = {value:?};");
            assert!(MODEL_WGSL.contains(&line), "{line}");
        }
    }

    #[test]
    fn the_reason_of_a_bad_state_names_the_value_and_the_place() {
        let grid = Grid::new(8);
        let cell = (0..grid.len())
            .find(|&i| grid.lat_lon(i).0 > 0.5 && grid.lat_lon(i).1 < -0.5)
            .unwrap();
        let text = health_reason(16 | 4, cell as u32 + 1, 8);
        assert!(text.starts_with("On the GPU, the snow is not finite at "));
        assert!(text.contains("° N, ") && text.ends_with("° W."), "{text}");
        assert!(health_reason(2, 1, 8).contains("at or below 0 K"));
        assert!(health_reason(4 | 1, 1, 8).contains("ground temperature"));
    }
}
