//! The model step on the GPU.
//!
//! The atmosphere is the dry core with the column physics, the coupling of
//! the model grid to the core grid, and the surface step, all on the GPU in
//! f32. A model step plans on the CPU from the largest wind of the step
//! before, runs the blocks of physics and the steps of the core in command
//! buffers, closes the energy and the water of the air with two fixers, and
//! runs the surface, the transport of the heat of the sea, and the sums of
//! the month. The CPU reads the sums back at the end of each month for the
//! monthly means and the health check, and solves the currents from the
//! stress of the month. The CPU also reads the means and the sums of the air
//! once in each step, for the fixers.

use std::sync::Arc;

use bytemuck::{Pod, Zeroable};
use isotherm_fields::Means;
use isotherm_sim::atmos::spinup::{COLUMN_DAYS, FIXED_DAYS};
use isotherm_sim::atmos::{
    Atmosphere as Air, BANDS, CP, Cache, Config, Planner, TILES, default_core, tracer_steps,
};
use isotherm_sim::circulation::east_north;
use isotherm_sim::coupling::{Downscale, SurfaceBlocks, reduce};
use isotherm_sim::grid::dot;
use isotherm_sim::model::SNOW_BANDS;
use isotherm_sim::sun::insolation;
use isotherm_sim::water::DAY_S;
use isotherm_sim::{
    Circulation, Grid, Ledger, Params, RunEnd, RunState, STEPS_PER_MONTH, Setup, State, Stepper,
    Vector, WaterState, YearSummary,
};
use isotherm_world::World;

use crate::device::{Gpu, f32s};
use crate::physics::{Couple, GpuPhysics, STAGES};
use crate::{GpuCore, GpuCoupling, GpuSurface};

/// The WGSL source of the transport of the heat of the sea.
pub const MODEL_WGSL: &str = include_str!("shaders/model.wgsl");
/// The WGSL source of the carry, the fixers, and the sums of the month.
pub const AIR_WGSL: &str = include_str!("shaders/air.wgsl");

/// The relative error of the change of the temperature of the open water
/// where the Chebyshev iteration of the ocean stops.
pub const OCEAN_TOLERANCE: f64 = 1e-6;
/// The largest number of iterations of the ocean.
pub const OCEAN_ITERATIONS: usize = 200;
const GROUP: u32 = 64;
/// The model steps after a spin-up or a restore in which the plan of the core
/// is checked before each block.
const CAREFUL_STEPS: usize = 10;
/// The sums of the month: the 13 outputs and the 3 values of the stress.
const SUMS: u64 = 16;
/// The bytes of the buffers on the GPU for each model cell: the terrain of
/// the ocean, its cells and edges, the rates, the deep layer and its rates,
/// the surface, its outputs, the air of the cell, the sums of the month,
/// and the geometry and the work of the drift of the sea ice.
const BYTES_PER_CELL: u64 =
    64 + 32 + 32 + 16 + 48 + 32 + 20 + 16 + 4 + 48 + 8 + 32 + 100 + 4 + 4 * SUMS + 80 + 48;
/// The bytes of the buffers on the GPU for each core cell with 16 levels:
/// the state and the work of the core, its tables, the solve, the physics,
/// and the coupling.
const BYTES_PER_CORE_CELL: u64 = 16 * 320 + 800 + 400 + 1200;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Consts {
    count: u32,
    pad_u: [u32; 3],
    values: [f32; 88],
    band_w: [f32; 4],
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

/// The normal and the length of each edge, and the center of the cell, for
/// the drift of the sea ice.
#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct DriftGeo {
    e: [[f32; 4]; 4],
    center: [f32; 4],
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
        p.ground_wetness,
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
        setup.air_density,
        1.0 - (-dt / p.rain_time_s).exp(),
        p.rain_humidity,
        p.orographic,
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
        p.ground_exchange / p.cp * p.ground_wetness * factor / setup.column_kg,
        p.wet_share * p.field_capacity_kg,
        p.field_capacity_kg,
        p.growing_k[0],
        p.growing_k[1],
        p.lai_max,
        1.0 - (-dt / p.lai_time_s).exp(),
        1.0 - (-dt / p.canopy_time_s).exp(),
        p.light_extinction,
        p.ice_drift_factor,
        p.ice_drift_angle_deg.to_radians(),
        p.humidity_depth_m,
        0.0,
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

struct Pipelines {
    drift_velocity: wgpu::ComputePipeline,
    drift_limit: wgpu::ComputePipeline,
    drift_take: wgpu::ComputePipeline,
    drift_take_b: wgpu::ComputePipeline,
    drift_apply: wgpu::ComputePipeline,
    ocean_build: wgpu::ComputePipeline,
    ocean_advance: wgpu::ComputePipeline,
    ocean_direction: wgpu::ComputePipeline,
    ocean_apply: wgpu::ComputePipeline,
    advect_copy: wgpu::ComputePipeline,
    advect: wgpu::ComputePipeline,
    ocean_melt: wgpu::ComputePipeline,
    ocean_mix: wgpu::ComputePipeline,
}

struct Groups {
    drift_velocity: wgpu::BindGroup,
    drift_limit: wgpu::BindGroup,
    drift_take: wgpu::BindGroup,
    drift_take_b: wgpu::BindGroup,
    drift_apply: wgpu::BindGroup,
    ocean_build: wgpu::BindGroup,
    ocean_advance: wgpu::BindGroup,
    ocean_direction: Vec<wgpu::BindGroup>,
    ocean_apply: wgpu::BindGroup,
    advect_copy: wgpu::BindGroup,
    advect: wgpu::BindGroup,
    ocean_melt: wgpu::BindGroup,
    ocean_mix: wgpu::BindGroup,
}

/// A kernel of `air.wgsl` and its bind group.
struct Stage {
    pipeline: wgpu::ComputePipeline,
    group: wgpu::BindGroup,
}

impl Stage {
    fn go(&self, pass: &mut wgpu::ComputePass<'_>, count: usize) {
        let groups = count.div_ceil(GROUP as usize) as u32;
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.dispatch_workgroups(groups.min(65535), groups.div_ceil(65535), 1);
    }
}

/// The kernels of `air.wgsl` and their parameters.
struct Kit {
    params: wgpu::Buffer,
    apply_carry: Stage,
    scale_q: Stage,
    shift_t: Stage,
    output: Stage,
}

/// The choices of the atmosphere that the GPU model starts from. Its columns
/// rest on the CPU, and its threads do not stay.
fn config(core_n: usize) -> Config {
    Config {
        core_n: Some(core_n),
        threads: 4,
        ..Config::default()
    }
}

/// What a start or a restore makes before the GPU takes it.
struct Init {
    grid: Grid,
    setup: Setup,
    state: State,
    water: WaterState,
    ledger: Ledger,
    circulation: Circulation,
    air: Air,
    /// True if the air starts from a spin-up.
    spin_up: bool,
    /// True if the air starts at rest, with no spin-up.
    unspun: bool,
    carry: Option<(Vec<f64>, Vec<f64>)>,
    stress: Option<(Vec<Vector>, u32)>,
}

/// A run of the model on the GPU.
pub struct GpuCoreModel {
    gpu: Gpu,
    /// The terrain of the setup keeps only the land and the mean height,
    /// for the circulation.
    setup: Setup,
    grid: Grid,
    circulation: Circulation,
    /// The current of the month at each cell, east and north, in m/s.
    current: [Vec<f32>; 2],
    /// The sub-steps of the advection of the heat in the month.
    substeps: usize,
    circ_uniform: wgpu::Buffer,
    rates: wgpu::Buffer,
    /// The rates of the inflow into the deep layer through each edge.
    deep_rates: wgpu::Buffer,
    /// The temperature of the deep layer of each cell, in K.
    deep: wgpu::Buffer,
    areas: Vec<f64>,
    face_size: usize,
    count: u32,
    ledger: Ledger,
    /// The plan of the steps of the core and the latent heat of the water.
    planner: Planner,
    lv: f64,
    core: GpuCore,
    physics: GpuPhysics,
    couple: Arc<Couple>,
    coupling: GpuCoupling,
    surface: GpuSurface,
    kit: Kit,
    /// The area of each core cell, in steradians, and the radius squared.
    core_area: Vec<f64>,
    radius2: f64,
    /// The energy and the water of the air in J and kg, and the largest wind
    /// in m/s, after the last step. `None` before the first.
    totals: Option<(f64, f64, f64)>,
    /// The blocks of the last step, with the carry that the step applies.
    blocks: SurfaceBlocks,
    /// The steps of the core in the last model step.
    n_prev: usize,
    /// The model steps left in which the plan of the core is checked
    /// against the largest wind before each block, as on the CPU.
    careful: usize,
    /// The seconds since the radiation was refreshed.
    since_radiation: f64,
    pipelines: Pipelines,
    groups: Groups,
    ocean: bool,
    sums: wgpu::Buffer,
    health: wgpu::Buffer,
    /// The sum of the stress of the sea over the steps of the month that the
    /// readbacks have taken, and the steps in it.
    stress_sum: Vec<Vector>,
    stress_count: u32,
    /// The steps since the last readback.
    pending: u32,
    /// The error of the GPU that ended the run.
    failure: Option<String>,
    gpu_bytes: u64,
}

impl GpuCoreModel {
    /// A run that starts at the fixed initial state of `world`.
    pub fn new(gpu: &Gpu, world: &World, face_size: usize) -> Result<GpuCoreModel, String> {
        GpuCoreModel::with_core(gpu, world, face_size, None)
    }

    /// The same with the core grid `core` (it divides the face size), or the
    /// default core grid if `None`.
    pub fn with_core(
        gpu: &Gpu,
        world: &World,
        face_size: usize,
        core: Option<usize>,
    ) -> Result<GpuCoreModel, String> {
        GpuCoreModel::with_params(gpu, world, face_size, Params::earth(), core)
    }

    pub fn with_params(
        gpu: &Gpu,
        world: &World,
        face_size: usize,
        params: Params,
        core: Option<usize>,
    ) -> Result<GpuCoreModel, String> {
        GpuCoreModel::start(gpu, world, face_size, params, core, true)
    }

    /// A run with no spin-up of the air: the air starts at rest. For the
    /// measure of the speed of a device, not for a run.
    pub fn unspun(gpu: &Gpu, world: &World, face_size: usize) -> Result<GpuCoreModel, String> {
        GpuCoreModel::start(gpu, world, face_size, Params::earth(), None, false)
    }

    fn start(
        gpu: &Gpu,
        world: &World,
        face_size: usize,
        params: Params,
        core: Option<usize>,
        spin_up: bool,
    ) -> Result<GpuCoreModel, String> {
        let core_n = core.unwrap_or_else(|| default_core(face_size));
        if core_n == 0 || !face_size.is_multiple_of(core_n) {
            return Err(format!(
                "The core {core_n} does not divide the grid {face_size}"
            ));
        }
        let grid = Grid::new(face_size);
        let setup = Setup::new(world, &grid, params);
        let state = setup.initial_state(&grid);
        let water = setup.initial_water(&state);
        let circulation = Circulation::new(&grid, &setup, &state.temperature);
        let air = Air::with_config(&grid, &setup, config(core_n));
        GpuCoreModel::build(
            gpu,
            Init {
                ledger: Ledger::new(face_size),
                grid,
                setup,
                state,
                water,
                circulation,
                air,
                spin_up,
                unspun: !spin_up,
                carry: None,
                stress: None,
            },
        )
    }

    /// A run that continues a saved state on `world`.
    pub fn restore(gpu: &Gpu, world: &World, saved: RunState) -> Result<GpuCoreModel, String> {
        GpuCoreModel::restore_with_core(gpu, world, saved, None)
    }

    /// The same with the core grid `core`, or the default one.
    pub fn restore_with_core(
        gpu: &Gpu,
        world: &World,
        saved: RunState,
        core: Option<usize>,
    ) -> Result<GpuCoreModel, String> {
        let n = saved.face_size;
        if n < 2 {
            return Err(format!("A grid of {n} cells is too small."));
        }
        let core_n = core.unwrap_or_else(|| default_core(n));
        if core_n == 0 || !n.is_multiple_of(core_n) {
            return Err(format!("The core {core_n} does not divide the grid {n}"));
        }
        let grid = Grid::new(n);
        let mut saved = saved;
        let psi = saved.streamfunction.clone();
        let air_state = std::mem::take(&mut saved.air);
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
        let mut air = Air::with_config(&grid, &setup, config(core_n));
        let cells = grid.len();
        let core_cells = air.core_grid().len();
        let atmosphere = Air::state_len(n);
        let fits =
            isotherm_sim::model::air_state_len(n) == air_state.len() && core_n == default_core(n);
        let spin_up = !fits || air.set_state(&air_state[..atmosphere]).is_err();
        let vectors = |at: usize| -> Vec<Vector> {
            air_state[at..at + 3 * cells].as_chunks::<3>().0.to_vec()
        };
        let (carry, stress, circulation) = if !spin_up {
            let at = atmosphere + 2 * core_cells;
            let last = vectors(at + 3 * cells);
            let carry = (
                air_state[atmosphere..atmosphere + core_cells].to_vec(),
                air_state[atmosphere + core_cells..atmosphere + 2 * core_cells].to_vec(),
            );
            let stress = (vectors(at), air_state[at + 6 * cells] as u32);
            let circulation = Circulation::resume_stress(
                &grid,
                &setup,
                &start.temperature,
                &ledger.means,
                &psi,
                &last,
            );
            (Some(carry), Some(stress), circulation)
        } else {
            (
                None,
                None,
                Circulation::resume(&grid, &setup, &start.temperature, &ledger.means, &psi),
            )
        };
        GpuCoreModel::build(
            gpu,
            Init {
                grid,
                setup,
                state,
                water,
                ledger,
                circulation,
                air,
                spin_up,
                unspun: false,
                carry,
                stress,
            },
        )
    }

    fn build(gpu: &Gpu, init: Init) -> Result<GpuCoreModel, String> {
        let Init {
            grid,
            mut setup,
            state,
            water,
            ledger,
            circulation,
            mut air,
            spin_up,
            unspun,
            carry,
            stress,
        } = init;
        let n = grid.len();
        let dt = setup.dt;
        let core_grid = Grid::new(air.core_grid().n());
        let nc = core_grid.len();
        let downscale = Downscale::new(&grid, &core_grid, &setup);
        let mut blocks = SurfaceBlocks::new(nc);
        let mut sun = vec![0.0; n];
        insolation(&setup.sky, &grid, ledger.step as f64 * dt, dt, &mut sun);
        reduce(
            &grid,
            &core_grid,
            downscale.block(),
            &setup,
            &state,
            &water,
            &sun,
            &mut blocks,
        );
        if let Some((e, w)) = &carry {
            blocks.carry_e.copy_from_slice(e);
            blocks.carry_w.copy_from_slice(w);
        }
        if spin_up {
            air.rest_columns(&setup, &blocks, COLUMN_DAYS);
        } else if unspun {
            air.rest_columns(&setup, &blocks, 0.0);
        }

        // The atmosphere.
        let c = &air.core;
        let l = c.levels();
        let mut core = GpuCore::new(gpu, &c.grid, &c.mesh, &c.vert, &c.params, &c.phis)?;
        core.upload(&c.s, &c.hist);
        core.set_reference(c.reference);
        let physics = GpuPhysics::new(gpu, nc, &c.vert, &air.phys)?;
        let dry_tau = air
            .dry_tau
            .clone()
            .unwrap_or_else(|| vec![setup.dry_tau; nc]);
        physics.set_inputs(&c.phis, air.oro_a1(), &dry_tau, &vec![[0.0; BANDS]; nc]);
        physics.set_cache(&vec![Cache::new(l); nc]);
        let couple = Arc::new(Couple::new(&physics, &core)?);
        core.set_physics(Some(couple.clone()));
        let coupling =
            GpuCoupling::new(gpu, &grid, &core_grid, &setup, &downscale, &physics, None)?;
        let surface = GpuSurface::new(gpu, &coupling, &grid, &setup)?;
        coupling.write_blocks(&blocks, &vec![0.0; nc]);
        coupling.upload_surface(&state, &water, &sun);
        coupling.set_step(dt, 1.0);
        let planner = air.planner();
        let lv = air.phys.lv;
        let core_area = c.mesh.cell_area.clone();
        let radius2 = c.params.a * c.params.a;
        let half = |k: usize| {
            (
                c.vert.half(k, 0.0),
                c.vert.half(k, 1.0) - c.vert.half(k, 0.0),
            )
        };
        let ab: Vec<[f32; 2]> = (0..=l)
            .map(|k| [half(k).0 as f32, half(k).1 as f32])
            .collect();
        let (lowest_a, lowest_b) = half(l - 1);
        let p = &setup.params;
        let values: [f32; 12] = [
            lowest_a as f32,
            (1.0 - lowest_b) as f32,
            c.params.gravity as f32,
            CP as f32,
            p.lv as f32,
            1.0,
            0.0,
            DAY_S as f32,
            p.light_extinction as f32,
            p.freezing_k as f32,
            0.0,
            0.0,
        ];
        let mut head = [0u8; 64];
        head[..16].copy_from_slice(bytemuck::cast_slice(&[nc as u32, l as u32, n as u32, 0u32]));
        // The share of the carry is at byte 16, then the values.
        head[16..16 + 48].copy_from_slice(bytemuck::cast_slice(&[
            1.0f32, values[0], values[1], values[2], values[3], values[4], values[5], values[6],
            values[7], values[8], values[9], 0.0,
        ]));
        let params = gpu.uniform("isotherm air parameters", &head);
        let ab_buffer = gpu.storage("isotherm half levels", bytemuck::cast_slice(&ab));
        let osums = gpu.zeros("isotherm sums", n as u64 * 4 * SUMS);
        let health = gpu.zeros("isotherm health", 16);
        let stage = |entry: &str, bindings: &[(u32, &wgpu::Buffer)]| -> Stage {
            let pipeline = gpu.pipeline(entry, AIR_WGSL, entry);
            let group = gpu.group(&pipeline, bindings);
            Stage { pipeline, group }
        };
        let kit = Kit {
            apply_carry: stage(
                "apply_carry",
                &[
                    (0, &params),
                    (1, coupling.buffer("blk")),
                    (2, core.buffer("ps")),
                    (3, core.buffer("t")),
                    (4, core.buffer("q")),
                    (5, &ab_buffer),
                ],
            ),
            scale_q: stage("scale_q", &[(0, &params), (4, core.buffer("q"))]),
            shift_t: stage("shift_t", &[(0, &params), (3, core.buffer("t"))]),
            output: stage(
                "output",
                &[
                    (0, &params),
                    (6, coupling.buffer("mstate")),
                    (7, coupling.buffer("mwater")),
                    (8, coupling.buffer("mterr")),
                    (9, coupling.buffer("air")),
                    (10, surface.buffer("sout")),
                    (11, &osums),
                    (12, &health),
                ],
            ),
            params,
        };

        // The transport of the heat of the sea.
        let mut band_w = [0.0; 4];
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
                }
            })
            .collect();
        let k = setup.ocean_conductance;
        let capacity = setup.params.ocean_capacity;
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
        let consts = consts(&setup, n, band_w);
        let areas = (0..n).map(|i| grid.area(i)).collect();
        // The bands and the slope of the terrain are on the GPU now.
        setup.band_height_m = Vec::new();
        setup.band_relief_m = Vec::new();
        setup.slope = Vec::new();

        let consts = gpu.uniform("isotherm constants", bytemuck::bytes_of(&consts));
        let terrain = gpu.storage("isotherm terrain", bytemuck::cast_slice(&terrain));
        let circ_uniform = gpu.uniform("isotherm circulation", &[0; size_of::<CircUniform>()]);
        let rates = gpu.zeros("isotherm rates", n as u64 * 32);
        let deep_rates = gpu.zeros("isotherm deep rates", n as u64 * 16);
        let deep_values: Vec<f32> = state.deep.iter().map(|&x| x as f32).collect();
        let deep = gpu.storage("isotherm deep", bytemuck::cast_slice(&deep_values));
        let ocean_cells = gpu.zeros("isotherm ocean", n as u64 * 32);
        let edges = gpu.storage("isotherm edges", bytemuck::cast_slice(&edges));
        let drift_geo: Vec<DriftGeo> = (0..n)
            .map(|i| {
                let c = grid.center(i);
                DriftGeo {
                    e: grid.edges(i).map(|e| {
                        let v = e.normal;
                        [v[0] as f32, v[1] as f32, v[2] as f32, e.length as f32]
                    }),
                    center: [c[0] as f32, c[1] as f32, c[2] as f32, 0.0],
                }
            })
            .collect();
        let drift_geo = gpu.storage("isotherm drift geometry", bytemuck::cast_slice(&drift_geo));
        let drift = gpu.zeros("isotherm drift", n as u64 * 48);
        let coefficients: Vec<wgpu::Buffer> = chebyshev(s)
            .iter()
            .map(|c| gpu.uniform("isotherm chebyshev", bytemuck::cast_slice(c)))
            .collect();
        let pipeline = |entry: &str| gpu.pipeline(entry, MODEL_WGSL, entry);
        let pipelines = Pipelines {
            drift_velocity: pipeline("drift_velocity"),
            drift_limit: pipeline("drift_limit"),
            drift_take: pipeline("drift_take"),
            drift_take_b: pipeline("drift_take_b"),
            drift_apply: pipeline("drift_apply"),
            ocean_build: pipeline("ocean_build"),
            ocean_advance: pipeline("ocean_advance"),
            ocean_direction: pipeline("ocean_direction"),
            ocean_apply: pipeline("ocean_apply"),
            advect_copy: pipeline("advect_copy"),
            advect: pipeline("advect"),
            ocean_melt: pipeline("ocean_melt"),
            ocean_mix: pipeline("ocean_mix"),
        };
        let p = &pipelines;
        let state_buffer = coupling.buffer("mstate");
        let drift_group = |pipeline: &wgpu::ComputePipeline| {
            gpu.group(
                pipeline,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (15, &edges),
                    (22, &drift_geo),
                    (23, &drift),
                ],
            )
        };
        let groups = Groups {
            drift_velocity: gpu.group(
                &p.drift_velocity,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, state_buffer),
                    (22, &drift_geo),
                    (23, &drift),
                    (24, coupling.buffer("air")),
                ],
            ),
            drift_limit: drift_group(&p.drift_limit),
            drift_take: drift_group(&p.drift_take),
            drift_take_b: drift_group(&p.drift_take_b),
            drift_apply: gpu.group(
                &p.drift_apply,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, state_buffer),
                    (15, &edges),
                    (22, &drift_geo),
                    (23, &drift),
                ],
            ),
            ocean_build: gpu.group(
                &p.ocean_build,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, state_buffer),
                    (13, &ocean_cells),
                    (15, &edges),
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
                &[(0, &consts), (3, state_buffer), (13, &ocean_cells)],
            ),
            advect_copy: gpu.group(
                &p.advect_copy,
                &[
                    (0, &consts),
                    (3, state_buffer),
                    (13, &ocean_cells),
                    (20, &deep),
                ],
            ),
            advect: gpu.group(
                &p.advect,
                &[
                    (0, &consts),
                    (3, state_buffer),
                    (13, &ocean_cells),
                    (15, &edges),
                    (16, &circ_uniform),
                    (19, &rates),
                    (20, &deep),
                    (21, &deep_rates),
                ],
            ),
            ocean_melt: gpu.group(
                &p.ocean_melt,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, state_buffer),
                    (13, &ocean_cells),
                    (15, &edges),
                    (16, &circ_uniform),
                    (20, &deep),
                ],
            ),
            ocean_mix: gpu.group(
                &p.ocean_mix,
                &[
                    (0, &consts),
                    (3, state_buffer),
                    (13, &ocean_cells),
                    (16, &circ_uniform),
                    (20, &deep),
                ],
            ),
        };
        let gpu_bytes = GpuCoreModel::bytes(grid.n());
        let (stress_sum, stress_count) = stress.unwrap_or_else(|| (vec![[0.0; 3]; n], 0));
        let mut model = GpuCoreModel {
            gpu: gpu.clone(),
            face_size: grid.n(),
            grid,
            circulation,
            current: [vec![0.0; n], vec![0.0; n]],
            substeps: 1,
            circ_uniform,
            rates,
            deep_rates,
            deep,
            count: n as u32,
            areas,
            setup,
            ledger,
            planner,
            lv,
            core,
            physics,
            couple,
            coupling,
            surface,
            kit,
            core_area,
            radius2,
            totals: None,
            blocks,
            n_prev: 0,
            careful: CAREFUL_STEPS,
            since_radiation: f64::INFINITY,
            pipelines,
            groups,
            ocean: k > 0.0,
            sums: osums,
            health,
            stress_sum,
            stress_count,
            pending: 0,
            failure: None,
            gpu_bytes,
        };
        model.upload_circulation();
        if spin_up {
            // The air runs for some days with the surface fixed.
            let steps = (FIXED_DAYS * 86_400.0 / dt).round() as usize;
            for k in 0..steps {
                model.atmosphere_step(k == 0)?;
            }
        }
        Ok(model)
    }

    /// Uploads the circulation of the month: the rates of the inflow and of
    /// the vertical flow, and the currents.
    fn upload_circulation(&mut self) {
        let s = &self.setup;
        let (inflow, substeps) = self.circulation.inflow();
        self.substeps = substeps;
        let (deep_inflow, downwelling) = self.circulation.deep_inflow();
        let rates: Vec<[f32; 8]> = inflow
            .iter()
            .zip(self.circulation.upwelling())
            .zip(downwelling)
            .map(|((r, &up), &down)| {
                let [a, b, d, e] = r.map(|x| x as f32);
                [a, b, d, e, up as f32, down as f32, 0.0, 0.0]
            })
            .collect();
        let deep_rates: Vec<[f32; 4]> = deep_inflow.iter().map(|r| r.map(|x| x as f32)).collect();
        let [ce, cn] = &mut self.current;
        for (i, c) in self.circulation.current().iter().enumerate() {
            let (east, north) = east_north(self.grid.center(i));
            ce[i] = dot(*c, east) as f32;
            cn[i] = dot(*c, north) as f32;
        }
        let uniform = CircUniform {
            h: (s.dt / substeps as f64) as f32,
            share: (1.0 / substeps as f64) as f32,
            hq: 0.0,
            deep_capacity: self.circulation.deep_capacity() as f32,
        };
        let queue = &self.gpu.queue;
        queue.write_buffer(&self.rates, 0, bytemuck::cast_slice(&rates));
        queue.write_buffer(&self.deep_rates, 0, bytemuck::cast_slice(&deep_rates));
        queue.write_buffer(&self.circ_uniform, 0, bytemuck::bytes_of(&uniform));
    }

    /// The bytes of the buffers of a run on the GPU at face size `n`.
    pub fn bytes(n: usize) -> u64 {
        let core = default_core(n);
        (6 * n * n) as u64 * BYTES_PER_CELL + (6 * core * core) as u64 * BYTES_PER_CORE_CELL
    }

    /// The heap bytes that a run at face size `n` keeps on the CPU, other
    /// than the ledger: the areas, the grid, the land, the mean height, the
    /// depth of the sea, the air mass, the terrain differences of the form drag, the circulation
    /// with an allowance for the shores of its islands, the currents of the
    /// month, and the atmosphere that plans the steps.
    pub fn host_bytes(n: usize) -> u64 {
        use isotherm_sim::{circulation, gyre};
        let per_cell =
            8 + Grid::bytes_per_cell() + 1 + 4 * 8 + (circulation::F64_PER_CELL * 8) as u64 + 2 * 4;
        (6 * n * n) as u64 * per_cell
            + gyre::bytes(n)
            + gyre::shore_bytes(n)
            + SurfaceBlocks::bytes(6 * default_core(n).pow(2))
    }

    /// The heap bytes that this run keeps on the CPU, other than the
    /// ledger.
    pub fn heap_bytes(&self) -> u64 {
        (self.areas.capacity() * 8) as u64
            + self.grid.heap_bytes()
            + self.setup.heap_bytes()
            + self.circulation.heap_bytes()
            + self.blocks.heap_bytes()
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

    /// The iterations of the diffusion of the ocean in each step.
    pub fn ocean_iterations(&self) -> usize {
        if self.ocean {
            self.groups.ocean_direction.len() + 1
        } else {
            0
        }
    }

    /// The energy and the water of the air in J and kg, and its largest wind
    /// in m/s, as of the end of the last step.
    pub fn air_totals(&mut self) -> Result<(f64, f64, f64), String> {
        let s = self.core.sums();
        let dry = s.kinetic + s.internal + s.potential;
        let energy = dry + self.lv * s.tracer_mass;
        if !(energy.is_finite() && s.max_wind.is_finite() && s.tracer_mass.is_finite()) {
            return Err("The air is not finite.".to_owned());
        }
        Ok((energy, s.tracer_mass, s.max_wind))
    }

    /// The atmosphere of one model step: the blocks of physics and the steps
    /// of the core, the fixers of the water and the energy of the air, and
    /// the air of each model cell. `reduce` takes the block means of the
    /// surface first. Returns the light that the planet absorbs and the
    /// infrared that it emits, summed over the core cells, in W/m² of the
    /// unit sphere.
    fn atmosphere_step(&mut self, reduce: bool) -> Result<(f64, f64), String> {
        let gpu = self.gpu.clone();
        let dt_model = self.setup.dt;
        let queue = &gpu.queue;
        let step_pass = |names: &[&str], encoder: &mut wgpu::CommandEncoder| {
            for name in names {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                self.coupling.encode(&mut pass, &[name]);
            }
        };
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        if reduce {
            let mut sun = vec![0.0; self.grid.len()];
            insolation(
                &self.setup.sky,
                &self.grid,
                self.ledger.step as f64 * dt_model,
                dt_model,
                &mut sun,
            );
            self.coupling.set_sun(&sun);
            step_pass(&["reduce_blocks", "pack_physics"], &mut encoder);
        }
        step_pass(&["means_clear"], &mut encoder);
        queue.submit([encoder.finish()]);
        if reduce {
            self.blocks = self.coupling.read_blocks();
        }
        let (e0, w0, u_max) = match self.totals {
            Some(totals) => totals,
            None => self.air_totals()?,
        };
        let lv = self.lv;
        let (block_seconds, radiation_seconds) =
            (self.planner.physics_step, self.planner.radiation_step);
        let count = self.planner.steps(u_max, dt_model, self.n_prev);
        self.n_prev = count;
        let mut dt = dt_model / count as f64;
        let mut k = ((block_seconds / dt).round() as usize).max(1);
        let (mut left, mut carried) = (count, 0.0);
        let careful = self.careful > 0;
        self.careful = self.careful.saturating_sub(1);
        let mut first = true;
        while left > 0 {
            // After a spin-up or a restore, the wind can grow fast within a
            // model step, so the plan is checked before each block.
            if careful && !first {
                let (_, _, u_now) = self.air_totals()?;
                let allowed = self.planner.allowed(u_now);
                if dt > allowed * (1.0 + 1e-9) {
                    let rest = left as f64 * dt;
                    left = (rest / allowed).ceil().max(1.0) as usize;
                    dt = rest / left as f64;
                    k = ((block_seconds / dt).round() as usize).max(1);
                    self.n_prev = self.n_prev.max(left);
                }
            }
            first = false;
            let j = k.min(left);
            let dt_block = j as f64 * dt;
            let refresh = self.since_radiation + 1e-6 >= radiation_seconds;
            if refresh {
                self.since_radiation = 0.0;
            }
            // The carry goes in with the blocks, evenly over the model step.
            let share = if left == j {
                1.0 - carried
            } else {
                dt_block / dt_model
            };
            carried += share;
            self.core.flush_tracers();
            queue.write_buffer(&self.kit.params, 16, bytemuck::bytes_of(&(share as f32)));
            self.coupling.set_step(dt_model, dt_block / dt_model);
            self.physics.set_step(dt_block, refresh);
            let mut encoder = gpu.device.create_command_encoder(&Default::default());
            {
                let mut pass = encoder.begin_compute_pass(&Default::default());
                self.kit.apply_carry.go(&mut pass, self.core_area.len());
                self.couple.encode_gather(&mut pass);
                self.physics.encode(&mut pass, &STAGES);
                self.couple.encode_scatter(&mut pass);
                self.coupling.encode(&mut pass, &["means_add"]);
            }
            queue.submit([encoder.finish()]);
            self.since_radiation += dt_block;
            self.core.set_tracer_every(tracer_steps(k));
            self.core.step(j, dt);
            left -= j;
        }
        self.core.flush_tracers();
        self.coupling.run(&["means_finish"]);
        let means = self.coupling.read_means();
        let s = self.core.sums();
        // The fluxes that the physics gave the air and the carry that came in.
        let (mut e_phys, mut w_phys, mut carry_e, mut carry_w) = (0.0, 0.0, 0.0, 0.0);
        let (mut absorbed, mut outgoing) = (0.0, 0.0);
        let b = &self.blocks;
        for c in 0..self.core_area.len() {
            let area = self.core_area[c];
            let mut energy = means.sw_air[c] - means.olr[c] - means.lw_mismatch[c];
            let mut water = -means.precip[c];
            for t in 0..TILES {
                let j = c * TILES + t;
                let share = b.share[j];
                energy += share * (means.sensible[j] + means.latent[j] - means.lw_net[j]);
                water += share * means.evaporation[j];
            }
            e_phys += area * energy;
            w_phys += area * water;
            carry_e += area * b.carry_e[c];
            carry_w += area * b.carry_w[c];
            let insolation = b.insolation[c * BANDS] + b.insolation[c * BANDS + 1];
            absorbed += area * (insolation - means.sw_reflected[c]);
            outgoing += area * means.olr[c];
        }
        let scale = self.radius2;
        let (e_phys, w_phys) = (e_phys * dt_model * scale, w_phys * dt_model * scale);
        let (carry_e, carry_w) = (carry_e * scale, carry_w * scale);
        // The water fixer: a factor on the mixing ratio closes the water of
        // the air. The energy fixer: a uniform temperature takes the rest.
        let w_raw = s.tracer_mass;
        let w_target = w0 + carry_w + w_phys;
        let factor = if w_raw > 0.0 && w_target > 0.0 {
            w_target / w_raw
        } else {
            1.0
        };
        let dry = s.kinetic + s.internal + s.potential;
        let missing = e0 + carry_e + e_phys - (dry + lv * w_raw * factor);
        let shift = missing / (CP * s.mass);
        if !(factor.is_finite() && shift.is_finite()) {
            return Err("The air is not finite.".to_owned());
        }
        queue.write_buffer(
            &self.kit.params,
            40,
            bytemuck::cast_slice(&[factor as f32, shift as f32]),
        );
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            self.kit
                .scale_q
                .go(&mut pass, self.core_area.len() * self.core.levels());
        }
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            self.kit
                .shift_t
                .go(&mut pass, self.core_area.len() * self.core.levels());
        }
        queue.submit([encoder.finish()]);
        self.coupling.downscale();
        self.totals = Some(self.air_totals()?);
        Ok((absorbed, outgoing))
    }

    /// Advances the run by one step.
    pub fn step(&mut self) {
        let dt = self.setup.dt;
        let _ = dt;
        let month = self.ledger.month();
        let month_end = (self.ledger.step + 1).is_multiple_of(u64::from(STEPS_PER_MONTH));
        let (absorbed, outgoing) = match self.atmosphere_step(true) {
            Ok(energy) => energy,
            Err(error) => {
                self.failure.get_or_insert(error);
                self.ledger.end = Some(RunEnd::Failed);
                return;
            }
        };
        let gpu = &self.gpu;
        gpu.queue.write_buffer(
            &self.kit.params,
            12,
            bytemuck::bytes_of(&u32::from(month_end)),
        );
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        self.encode_surface(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        self.pending += 1;
        self.ledger.add_energy(absorbed, outgoing);
        if month_end {
            let healthy = self.read_back(month);
            let k = f64::from(self.stress_count.max(1));
            let mean: Vec<Vector> = self
                .stress_sum
                .iter()
                .map(|v| [v[0] / k, v[1] / k, v[2] / k])
                .collect();
            self.circulation.month_end_from_stress(
                &self.grid,
                &self.setup,
                &self.ledger.means,
                &mean,
            );
            self.stress_sum.fill([0.0; 3]);
            self.stress_count = 0;
            self.upload_circulation();
            self.ledger.end_step(&self.areas, || healthy);
        } else {
            self.ledger.end_step(&self.areas, || true);
        }
    }

    /// The drift of the sea ice.
    fn encode_drift(&self, pass: &mut wgpu::ComputePass) {
        let p = &self.pipelines;
        let g = &self.groups;
        let cells = self.count.div_ceil(GROUP);
        // The passes of the room alternate between the two slots of the
        // take, and the last one writes `take`, which the apply reads.
        let mut drift: Vec<(&wgpu::ComputePipeline, &wgpu::BindGroup)> = vec![
            (&p.drift_velocity, &g.drift_velocity),
            (&p.drift_limit, &g.drift_limit),
        ];
        let passes = isotherm_sim::ice_drift::room_passes(self.face_size);
        for k in 0..passes {
            drift.push(if (passes - k).is_multiple_of(2) {
                (&p.drift_take_b, &g.drift_take_b)
            } else {
                (&p.drift_take, &g.drift_take)
            });
        }
        drift.push((&p.drift_apply, &g.drift_apply));
        for (pipeline, group) in drift {
            pass.set_pipeline(pipeline);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
        }
    }

    /// Moves the sea ice of one step with the drift alone, for the tests that
    /// compare the drift with the CPU.
    #[doc(hidden)]
    pub fn drift_only(&mut self) {
        let mut encoder = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            self.encode_drift(&mut pass);
        }
        self.gpu.queue.submit([encoder.finish()]);
    }

    /// The surface step, the transport of the heat of the sea, and the sums
    /// of the month.
    fn encode_surface(&self, encoder: &mut wgpu::CommandEncoder) {
        self.surface.encode(encoder);
        let p = &self.pipelines;
        let g = &self.groups;
        let cells = self.count.div_ceil(GROUP);
        let mut pass = encoder.begin_compute_pass(&Default::default());
        self.coupling.encode(&mut pass, &["carry_blocks"]);
        self.encode_drift(&mut pass);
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
        }
        for _ in 0..self.substeps {
            pass.set_pipeline(&p.advect_copy);
            pass.set_bind_group(0, &g.advect_copy, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
            pass.set_pipeline(&p.advect);
            pass.set_bind_group(0, &g.advect, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
        }
        pass.set_pipeline(&p.ocean_melt);
        pass.set_bind_group(0, &g.ocean_melt, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        pass.set_pipeline(&p.ocean_mix);
        pass.set_bind_group(0, &g.ocean_mix, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        self.kit.output.go(&mut pass, self.count as usize);
    }

    /// Reads back the sums of the steps since the last readback, adds them
    /// to the ledger as steps of `month`, and clears them. Returns false if
    /// the state of the last step of a month is not healthy.
    fn read_back(&mut self, month: usize) -> bool {
        if self.pending == 0 {
            return true;
        }
        let n = self.count as usize;
        let gpu = &self.gpu;
        let read = gpu.read(&[(&self.sums, n as u64 * 4 * SUMS), (&self.health, 8)]);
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
        let [east, north] = self
            .current
            .each_ref()
            .map(|c| -> Vec<f32> { c.iter().map(|v| v * count).collect() });
        let word =
            |at: usize| u32::from_le_bytes(bytes[1][at..at + 4].try_into().expect("4 bytes"));
        let (health, bad_cell) = (word(0), word(4));
        if health != 0 {
            let reason = health_reason(health, bad_cell, self.face_size);
            eprintln!("isotherm GPU: {reason}");
            self.failure.get_or_insert(reason);
        }
        self.ledger.means.add_sums(
            month,
            &[
                sum(0),
                sum(1),
                sum(2),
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
        for (i, v) in self.stress_sum.iter_mut().enumerate() {
            for (a, x) in v.iter_mut().enumerate() {
                *x += f64::from(sums[(13 + a) * n + i]);
            }
        }
        self.stress_count += self.pending;
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        encoder.clear_buffer(&self.sums, 0, None);
        encoder.clear_buffer(&self.health, 0, None);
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
        let read = self.gpu.read(&[
            (self.coupling.buffer("mstate"), n as u64 * 32),
            (&self.deep, n as u64 * 4),
        ])?;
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
        let cells = f32s(
            &self
                .gpu
                .read(&[(self.coupling.buffer("mwater"), n as u64 * 16)])?[0],
        );
        let column = |k: usize| (0..n).map(|i| f64::from(cells[4 * i + k])).collect();
        Ok(WaterState {
            humidity: column(0),
            soil: column(1),
            lai: column(2),
            canopy: column(3),
        })
    }

    /// The precipitation and the cloud cover of each cell in the last step,
    /// in mm/day and as a share. Panics if the readback fails. For tests.
    pub fn precipitation_and_cloud(&self) -> [Vec<f64>; 2] {
        let n = self.count as usize;
        let air = self.coupling.read_air();
        let _ = n;
        [
            air.precip.iter().map(|p| p * DAY_S).collect(),
            air.cloud.clone(),
        ]
    }

    /// The wind of each cell in m/s and the pressure at sea level in Pa in
    /// the last step. Panics if the readback fails. For tests.
    pub fn wind_and_pressure(&self) -> (Vec<[f64; 3]>, Vec<f64>) {
        let air = self.coupling.read_air();
        (air.wind.clone(), air.slp.clone())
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
        self.gpu.queue.write_buffer(
            self.coupling.buffer("mwater"),
            0,
            bytemuck::cast_slice(&cells),
        );
    }

    /// Replaces the state of the run, for tests that start the GPU and the
    /// CPU from the same state.
    pub fn set_state(&mut self, state: &State) {
        let cells: Vec<CellState> = (0..self.count as usize)
            .map(|i| cell_state(state, i))
            .collect();
        self.gpu.queue.write_buffer(
            self.coupling.buffer("mstate"),
            0,
            bytemuck::cast_slice(&cells),
        );
        let deep: Vec<f32> = state.deep.iter().map(|&x| x as f32).collect();
        self.gpu
            .queue
            .write_buffer(&self.deep, 0, bytemuck::cast_slice(&deep));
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

    /// The circulation of the run.
    pub fn circulation(&self) -> &Circulation {
        &self.circulation
    }

    /// The core of the atmosphere on the GPU.
    pub fn core(&mut self) -> &mut GpuCore {
        &mut self.core
    }

    /// The steps of the core in the last model step.
    pub fn core_steps(&self) -> usize {
        self.n_prev
    }
}

impl Stepper for GpuCoreModel {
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
        self.core.cycles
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
        // The air does not go in the snapshot. A restore spins it up.
        RunState::from_parts(
            self.face_size,
            &state,
            &self.ledger,
            self.circulation.streamfunction(),
            &[],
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
