//! The step of tiers 1 and 2 on the GPU.
//!
//! The state stays on the GPU. The CPU reads it back at the end of each
//! month, for the monthly means and the health check, and for a snapshot.
//! At the end of each month, the CPU sets the pattern of the pressure and
//! solves the currents, and it uploads them for the steps of the next
//! month.

use bytemuck::{Pod, Zeroable};
use isotherm_fields::Means;
use isotherm_sim::circulation::{FRICTION_SEA, east_north};
use isotherm_sim::grid::dot;
use isotherm_sim::model::SNOW_BANDS;
use isotherm_sim::water::DAY_S;
use isotherm_sim::{
    Circulation, Grid, Ledger, Params, RunEnd, RunState, STEPS_PER_MONTH, Setup, State, Stepper,
    WaterState, YearSummary, humidity,
};
use isotherm_world::World;

use crate::device::{Gpu, f32s};
use crate::solve::{GpuSolver, SolveStats, stats_of};

/// The WGSL source of the step, other than the solve.
pub const MODEL_WGSL: &str = include_str!("shaders/model.wgsl");

/// The relative error of the change of the temperature of the open water
/// where the Chebyshev iteration of the ocean stops.
pub const OCEAN_TOLERANCE: f64 = 1e-6;
/// The largest number of iterations of the ocean.
pub const OCEAN_ITERATIONS: usize = 200;
/// The relative error of the change of the humidity in its diffusion where
/// the Chebyshev iteration stops.
pub const HUMIDITY_TOLERANCE: f64 = 1e-5;
/// The slots of the iterations of the diffusion of the humidity. A run
/// uses the iterations of 4 times its base diffusivity at most.
const HUMIDITY_SLOTS: usize = 384;
/// The bytes of the coefficients of each iteration of the humidity, the
/// alignment of a uniform buffer.
const SLOT_BYTES: u64 = 256;

const GROUP: u32 = 64;
const WIDE: u32 = 256;
/// The outputs that the GPU sums: the temperature, the cover, the
/// pressure, the wind east and north, the temperature of the sea, and the
/// seven outputs of the water.
const SUMS: u64 = 13;
/// The bytes of the buffers on the GPU for each cell, other than the
/// solve: the terrain, the state, the work, the ocean, the edges, the
/// weights of the gradient, the air, the rates of the inflow, the water,
/// the rain, the wind, the faces of the edges, the outflow, the inflow,
/// the share kept, the two buffers, the diffusion, and the edges of the
/// humidity, and the sums of the month.
const BYTES_PER_CELL: u64 = 64
    + 32
    + 32
    + 32
    + 32
    + 64
    + 16
    + 16
    + 16
    + 16
    + 16
    + 64
    + 16
    + 16
    + 4
    + 8
    + 16
    + 16
    + 4 * SUMS;
/// The bytes of the buffers on the GPU of a run that do not depend on the
/// grid: the coefficients and the dispatches of the humidity.
const FIXED_BYTES: u64 = HUMIDITY_SLOTS as u64 * (SLOT_BYTES + 12);

const _: () = assert!(SNOW_BANDS == 4);

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Consts {
    count: u32,
    humidity_cap: u32,
    pad_u: [u32; 2],
    values: [f32; 88],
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
    kappa: f32,
    h: f32,
    share: f32,
    friction: f32,
    hq: f32,
    pad: [f32; 3],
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

/// The constants of `Consts` in `model.wgsl`, after `count`, in order.
/// `m` is the largest `Σ L/d` of a cell over its column over `Δt`.
fn consts(setup: &Setup, count: usize, band_w: [f64; 4], m: f64, cap: usize) -> Consts {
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
        m,
        (2.0 / HUMIDITY_TOLERANCE).ln(),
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
        humidity_cap: cap as u32,
        pad_u: [0; 2],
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

fn entry(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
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
    physics: wgpu::ComputePipeline,
    finish: wgpu::ComputePipeline,
    diffuse: wgpu::ComputePipeline,
    update: wgpu::ComputePipeline,
    ocean_build: wgpu::ComputePipeline,
    ocean_advance: wgpu::ComputePipeline,
    ocean_direction: wgpu::ComputePipeline,
    ocean_apply: wgpu::ComputePipeline,
    advect_copy: wgpu::ComputePipeline,
    advect: wgpu::ComputePipeline,
    ocean_melt: wgpu::ComputePipeline,
    output: wgpu::ComputePipeline,
    air_prep: wgpu::ComputePipeline,
    wind: wgpu::ComputePipeline,
    prepare: wgpu::ComputePipeline,
    humid_inflow: wgpu::ComputePipeline,
    humid_load: wgpu::ComputePipeline,
    humid_advect: wgpu::ComputePipeline,
    humid_coefficients: wgpu::ComputePipeline,
    humid_build: wgpu::ComputePipeline,
    humid_first: wgpu::ComputePipeline,
    humid_advance: wgpu::ComputePipeline,
    humid_direction: wgpu::ComputePipeline,
    humid_apply: wgpu::ComputePipeline,
}

struct Groups {
    physics: wgpu::BindGroup,
    finish: wgpu::BindGroup,
    diffuse: wgpu::BindGroup,
    update: wgpu::BindGroup,
    ocean_build: wgpu::BindGroup,
    ocean_advance: wgpu::BindGroup,
    ocean_direction: Vec<wgpu::BindGroup>,
    ocean_apply: wgpu::BindGroup,
    advect_copy: wgpu::BindGroup,
    advect: wgpu::BindGroup,
    ocean_melt: wgpu::BindGroup,
    output: wgpu::BindGroup,
    air_prep: wgpu::BindGroup,
    wind: wgpu::BindGroup,
    prepare: wgpu::BindGroup,
    humid_inflow: wgpu::BindGroup,
    humid_load: wgpu::BindGroup,
    /// The sub-steps from the first buffer of the humidity to the second,
    /// and back.
    humid_advect: [wgpu::BindGroup; 2],
    humid_coefficients: wgpu::BindGroup,
    /// The groups of the humidity after an even and an odd number of
    /// sub-steps.
    humid_build: [wgpu::BindGroup; 2],
    humid_first: wgpu::BindGroup,
    humid_advance: wgpu::BindGroup,
    /// The direction of each iteration of the humidity after the first.
    humid_direction: Vec<wgpu::BindGroup>,
    humid_apply: [wgpu::BindGroup; 2],
}

/// A run of tiers 1 and 2 on the GPU.
pub struct GpuModel {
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
    air: wgpu::Buffer,
    rates: wgpu::Buffer,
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
    /// The dispatches of each iteration of the humidity.
    args: wgpu::Buffer,
    globals: wgpu::Buffer,
    sums: wgpu::Buffer,
    /// The steps since the last readback.
    pending: u32,
    /// The error of the GPU that ended the run.
    failure: Option<String>,
    stats: SolveStats,
    gpu_bytes: u64,
}

impl GpuModel {
    /// A run that starts at the fixed initial state of `world`.
    pub fn new(gpu: &Gpu, world: &World, face_size: usize) -> Result<GpuModel, String> {
        GpuModel::with_params(gpu, world, face_size, Params::earth())
    }

    pub fn with_params(
        gpu: &Gpu,
        world: &World,
        face_size: usize,
        params: Params,
    ) -> Result<GpuModel, String> {
        let grid = Grid::new(face_size);
        let setup = Setup::new(world, &grid, params);
        let state = setup.initial_state(&grid);
        let water = setup.initial_water(&state);
        let circulation = Circulation::new(&grid, &setup, &state.temperature);
        GpuModel::build(
            gpu,
            grid,
            setup,
            (&state, &water),
            Ledger::new(face_size),
            circulation,
        )
    }

    /// A run that continues a saved state on `world`.
    pub fn restore(gpu: &Gpu, world: &World, saved: RunState) -> Result<GpuModel, String> {
        let n = saved.face_size;
        if n < 2 {
            return Err(format!("A grid of {n} cells is too small."));
        }
        let grid = Grid::new(n);
        let mut saved = saved;
        let psi = saved.streamfunction.clone();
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
        let circulation =
            Circulation::resume(&grid, &setup, &start.temperature, &ledger.means, &psi);
        GpuModel::build(gpu, grid, setup, (&state, &water), ledger, circulation)
    }

    fn build(
        gpu: &Gpu,
        grid: Grid,
        mut setup: Setup,
        (state, water): (&State, &WaterState),
        ledger: Ledger,
        circulation: Circulation,
    ) -> Result<GpuModel, String> {
        let n = grid.len();
        let solver = GpuSolver::new(gpu, &grid, setup.diffusion)?;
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
        let capacity = setup.air_capacity + setup.params.ocean_capacity;
        let mut s: f64 = 0.0;
        let mut m: f64 = 0.0;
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
                let own = grid.area(i) * setup.air_mass[i] / setup.dt;
                let through = (0..4)
                    .map(|j| w[j] * setup.air_mass[i].min(setup.air_mass[e[j].neighbor as usize]))
                    .sum::<f64>();
                m = m.max(through / own);
                Edges {
                    n: e.map(|e| e.neighbor),
                    kw: w.map(|x| x as f32),
                }
            })
            .collect();
        // The iterations of the humidity at 4 times the base diffusivity.
        let r2 = setup.radius_m * setup.radius_m;
        let km = (4.0 * setup.base_diffusivity).min(setup.max_diffusivity) / r2 * m;
        let cap = iterations(km / (1.0 + km), HUMIDITY_TOLERANCE).clamp(2, HUMIDITY_SLOTS);
        let h_w: Vec<[f32; 4]> = (0..n)
            .map(|i| {
                let m = &setup.air_mass;
                grid.edges(i)
                    .map(|e| e.length / e.distance * m[i].min(m[e.neighbor as usize]))
                    .map(|x| x as f32)
            })
            .collect();
        let faces: Vec<[[f32; 4]; 4]> = (0..n)
            .map(|i| {
                let scale = 1.0 / (grid.area(i) * setup.radius_m);
                grid.edges(i).map(|e| {
                    let v = e.normal;
                    [v[0], v[1], v[2], e.length * scale].map(|x| x as f32)
                })
            })
            .collect();
        let cells: Vec<CellState> = (0..n).map(|i| cell_state(state, i)).collect();
        let waters: Vec<[f32; 4]> = (0..n).map(|i| water_cell(water, i)).collect();
        let consts = consts(&setup, n, band_w, m, cap);
        let areas = (0..n).map(|i| grid.area(i)).collect();
        let lsq: Vec<[[f32; 4]; 4]> = (0..n)
            .map(|i| {
                let (w, c) = (grid.lsq(i), grid.center(i));
                std::array::from_fn(|k| {
                    let z = if k < 3 { c[k] } else { 0.0 };
                    [w[k][0], w[k][1], w[k][2], z].map(|x| x as f32)
                })
            })
            .collect();
        // The bands and the slope of the terrain are on the GPU now. The
        // sub-steps of the humidity take the air mass.
        setup.band_height_m = Vec::new();
        setup.band_relief_m = Vec::new();
        setup.slope = Vec::new();

        let consts = gpu.uniform("isotherm constants", bytemuck::bytes_of(&consts));
        let step_uniform = gpu.uniform("isotherm step", &[0; size_of::<StepUniform>()]);
        let terrain = gpu.storage("isotherm terrain", bytemuck::cast_slice(&terrain));
        let state_buffer = gpu.storage("isotherm state", bytemuck::cast_slice(&cells));
        let work = gpu.zeros("isotherm work", n as u64 * 32);
        let partials = gpu.zeros(
            "isotherm partials",
            u64::from((n as u32).div_ceil(WIDE)) * 24,
        );
        let globals = gpu.zeros("isotherm globals", 32 + 32 * 8);
        let sums = gpu.zeros("isotherm sums", n as u64 * 4 * SUMS);
        let circ_uniform = gpu.uniform("isotherm circulation", &[0; size_of::<CircUniform>()]);
        let lsq = gpu.storage("isotherm gradient", bytemuck::cast_slice(&lsq));
        let air = gpu.zeros("isotherm air", n as u64 * 16);
        let rates = gpu.zeros("isotherm rates", n as u64 * 16);
        let ocean_cells = gpu.zeros("isotherm ocean", n as u64 * 32);
        let edges = gpu.storage("isotherm edges", bytemuck::cast_slice(&edges));
        let water_buffer = gpu.storage("isotherm water", bytemuck::cast_slice(&waters));
        let rain = gpu.zeros("isotherm rain", n as u64 * 16);
        let wind = gpu.zeros("isotherm wind", n as u64 * 16);
        let faces = gpu.storage("isotherm faces", bytemuck::cast_slice(&faces));
        let outflow = gpu.zeros("isotherm outflow", n as u64 * 16);
        let inflow = gpu.zeros("isotherm inflow", n as u64 * 16);
        let keep = gpu.zeros("isotherm keep", n as u64 * 4);
        let q = [0, 1].map(|_| gpu.zeros("isotherm humidity", n as u64 * 4));
        let h_w = gpu.storage("isotherm humidity edges", bytemuck::cast_slice(&h_w));
        let h = [0, 1, 2, 3].map(|_| gpu.zeros("isotherm humidity diffusion", n as u64 * 4));
        let slots = HUMIDITY_SLOTS as u64;
        let cheb = gpu.buffer(
            "isotherm humidity coefficients",
            &vec![0; (slots * SLOT_BYTES) as usize],
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::UNIFORM
                | wgpu::BufferUsages::COPY_DST,
        );
        let args = gpu.buffer(
            "isotherm humidity dispatches",
            &vec![0; (slots * 12) as usize],
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
        );
        let coefficients: Vec<wgpu::Buffer> = chebyshev(s)
            .iter()
            .map(|c| gpu.uniform("isotherm chebyshev", bytemuck::cast_slice(c)))
            .collect();
        let (cols, wts) = solver.finest_stencil();

        let pipeline = |entry: &str| gpu.pipeline(entry, MODEL_WGSL, entry);
        let pipelines = Pipelines {
            physics: pipeline("physics"),
            finish: pipeline("finish"),
            diffuse: pipeline("diffuse"),
            update: pipeline("update"),
            ocean_build: pipeline("ocean_build"),
            ocean_advance: pipeline("ocean_advance"),
            ocean_direction: pipeline("ocean_direction"),
            ocean_apply: pipeline("ocean_apply"),
            advect_copy: pipeline("advect_copy"),
            advect: pipeline("advect"),
            ocean_melt: pipeline("ocean_melt"),
            output: pipeline("output"),
            air_prep: pipeline("air_prep"),
            wind: pipeline("wind"),
            prepare: pipeline("prepare"),
            humid_inflow: pipeline("humid_inflow"),
            humid_load: pipeline("humid_load"),
            humid_advect: pipeline("humid_advect"),
            humid_coefficients: pipeline("humid_coefficients"),
            humid_build: pipeline("humid_build"),
            humid_first: pipeline("humid_first"),
            humid_advance: pipeline("humid_advance"),
            humid_direction: pipeline("humid_direction"),
            humid_apply: pipeline("humid_apply"),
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
            advect_copy: gpu.group(
                &p.advect_copy,
                &[(0, &consts), (3, &state_buffer), (13, &ocean_cells)],
            ),
            advect: gpu.group(
                &p.advect,
                &[
                    (0, &consts),
                    (3, &state_buffer),
                    (13, &ocean_cells),
                    (15, &edges),
                    (16, &circ_uniform),
                    (19, &rates),
                ],
            ),
            ocean_melt: gpu.group(
                &p.ocean_melt,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (13, &ocean_cells),
                    (15, &edges),
                ],
            ),
            output: gpu.group(
                &p.output,
                &[
                    (0, &consts),
                    (1, &step_uniform),
                    (2, &terrain),
                    (3, &state_buffer),
                    (8, &globals),
                    (9, &sums),
                    (20, &water_buffer),
                    (21, &rain),
                ],
            ),
            air_prep: gpu.group(
                &p.air_prep,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (16, &circ_uniform),
                    (18, &air),
                ],
            ),
            wind: gpu.group(
                &p.wind,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (9, &sums),
                    (15, &edges),
                    (16, &circ_uniform),
                    (17, &lsq),
                    (18, &air),
                    (22, &wind),
                ],
            ),
            prepare: gpu.group(
                &p.prepare,
                &[
                    (0, &consts),
                    (2, &terrain),
                    (3, &state_buffer),
                    (15, &edges),
                    (16, &circ_uniform),
                    (20, &water_buffer),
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
                &[(0, &consts), (20, &water_buffer), (30, &q[0])],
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
            humid_coefficients: gpu.group(
                &p.humid_coefficients,
                &[(0, &consts), (8, &globals), (25, &cheb), (26, &args)],
            ),
            humid_build: [0, 1].map(|k| {
                gpu.group(
                    &p.humid_build,
                    &[
                        (0, &consts),
                        (2, &terrain),
                        (8, &globals),
                        (15, &edges),
                        (29, &q[k]),
                        (31, &h[0]),
                        (32, &h[1]),
                        (33, &h[2]),
                        (35, &h_w),
                    ],
                )
            }),
            humid_first: gpu.group(
                &p.humid_first,
                &[
                    (0, &consts),
                    (8, &globals),
                    (15, &edges),
                    (31, &h[0]),
                    (32, &h[1]),
                    (33, &h[2]),
                    (34, &h[3]),
                    (35, &h_w),
                ],
            ),
            humid_advance: gpu.group(
                &p.humid_advance,
                &[
                    (0, &consts),
                    (8, &globals),
                    (15, &edges),
                    (31, &h[0]),
                    (32, &h[1]),
                    (33, &h[2]),
                    (34, &h[3]),
                    (35, &h_w),
                ],
            ),
            humid_direction: (1..cap as u64)
                .map(|j| {
                    gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                        label: None,
                        layout: &p.humid_direction.get_bind_group_layout(0),
                        entries: &[
                            entry(0, &consts),
                            wgpu::BindGroupEntry {
                                binding: 14,
                                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                                    buffer: &cheb,
                                    offset: j * SLOT_BYTES,
                                    size: wgpu::BufferSize::new(16),
                                }),
                            },
                            entry(31, &h[0]),
                            entry(32, &h[1]),
                            entry(33, &h[2]),
                        ],
                    })
                })
                .collect(),
            humid_apply: [0, 1].map(|k| {
                gpu.group(
                    &p.humid_apply,
                    &[(0, &consts), (20, &water_buffer), (29, &q[k]), (34, &h[3])],
                )
            }),
        };
        let gpu_bytes = solver.bytes() + n as u64 * BYTES_PER_CELL + FIXED_BYTES;
        let mut model = GpuModel {
            gpu: gpu.clone(),
            grid,
            circulation,
            current: [vec![0.0; n], vec![0.0; n]],
            substeps: 1,
            humidity_substeps: 1,
            circ_uniform,
            air,
            rates,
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
            args,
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
        model.upload_circulation();
        Ok(model)
    }

    /// Uploads the circulation of the month: the base of the pressure, the
    /// rates of the inflow, and the currents.
    fn upload_circulation(&mut self) {
        let s = &self.setup;
        let ps = s.atmosphere.surface_pressure_pa;
        let (base, kappa) = self.circulation.base();
        let (inflow, substeps) = self.circulation.inflow();
        self.substeps = substeps;
        self.humidity_substeps = humidity::substeps(&self.grid, s, Some(&self.ledger.means));
        let air: Vec<[f32; 4]> = base
            .iter()
            .map(|b| [(b - ps) as f32, 0.0, 0.0, 0.0])
            .collect();
        let rates: Vec<[f32; 4]> = inflow.iter().map(|r| r.map(|x| x as f32)).collect();
        let [ce, cn] = &mut self.current;
        for (i, c) in self.circulation.current().iter().enumerate() {
            let (east, north) = east_north(self.grid.center(i));
            ce[i] = dot(*c, east) as f32;
            cn[i] = dot(*c, north) as f32;
        }
        let uniform = CircUniform {
            kappa: kappa as f32,
            h: (s.dt / substeps as f64) as f32,
            share: (1.0 / substeps as f64) as f32,
            friction: FRICTION_SEA as f32,
            hq: (s.dt / self.humidity_substeps as f64) as f32,
            pad: [0.0; 3],
        };
        let queue = &self.gpu.queue;
        queue.write_buffer(&self.air, 0, bytemuck::cast_slice(&air));
        queue.write_buffer(&self.rates, 0, bytemuck::cast_slice(&rates));
        queue.write_buffer(&self.circ_uniform, 0, bytemuck::bytes_of(&uniform));
    }

    /// The bytes of the buffers of a run on the GPU at face size `n`.
    pub fn bytes(n: usize) -> u64 {
        crate::solve::solver_bytes(n) + (6 * n * n) as u64 * BYTES_PER_CELL + FIXED_BYTES
    }

    /// The heap bytes that a run at face size `n` keeps on the CPU, other
    /// than the ledger: the areas, the grid, the land, the mean height and
    /// the air mass, the circulation, and the currents of the month.
    pub fn host_bytes(n: usize) -> u64 {
        use isotherm_sim::{circulation, gyre};
        let per_cell =
            8 + Grid::bytes_per_cell() + 1 + 2 * 8 + (circulation::F64_PER_CELL * 8) as u64 + 2 * 4;
        (6 * n * n) as u64 * per_cell + gyre::bytes(n)
    }

    /// The heap bytes that this run keeps on the CPU, other than the
    /// ledger.
    pub fn heap_bytes(&self) -> u64 {
        (self.areas.capacity() * 8) as u64
            + self.grid.heap_bytes()
            + self.setup.heap_bytes()
            + self.circulation.heap_bytes()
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

    /// The sub-steps of the advection of the humidity in each step, and
    /// the iterations of its diffusion in the last step.
    pub fn humidity_iterations(&self) -> (usize, usize) {
        let read = self.gpu.read(&[(&self.args, self.args.size())]);
        let args = crate::device::u32s(&read.expect("the GPU reads back")[0]);
        let n = 1
            + (1..self.groups.humid_direction.len() + 1)
                .filter(|&j| args[3 * j] > 0)
                .count();
        (self.humidity_substeps, n)
    }

    /// The state of the last solve, as of the last readback.
    pub fn solve_stats(&self) -> SolveStats {
        self.stats
    }

    /// Advances the run by one step.
    pub fn step(&mut self) {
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
        let gpu = &self.gpu;
        gpu.queue
            .write_buffer(&self.step_uniform, 0, bytemuck::bytes_of(&uniform));
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        self.encode(&mut encoder);
        gpu.queue.submit([encoder.finish()]);
        self.pending += 1;
        if month_end {
            let healthy = self.read_back(month);
            self.circulation
                .month_end_from(&self.grid, &self.setup, &self.ledger.means);
            self.upload_circulation();
            self.ledger.end_step(&self.areas, || healthy);
        } else {
            self.ledger.end_step(&self.areas, || true);
        }
    }

    fn encode(&self, encoder: &mut wgpu::CommandEncoder) {
        let p = &self.pipelines;
        let g = &self.groups;
        let cells = self.count.div_ceil(GROUP);
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&p.air_prep);
            pass.set_bind_group(0, &g.air_prep, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
            pass.set_pipeline(&p.wind);
            pass.set_bind_group(0, &g.wind, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
            pass.set_pipeline(&p.prepare);
            pass.set_bind_group(0, &g.prepare, &[]);
            pass.dispatch_workgroups(cells, 1, 1);
            pass.set_pipeline(&p.physics);
            pass.set_bind_group(0, &g.physics, &[]);
            pass.dispatch_workgroups(self.count.div_ceil(WIDE), 1, 1);
            pass.set_pipeline(&p.finish);
            pass.set_bind_group(0, &g.finish, &[]);
            pass.dispatch_workgroups(1, 1, 1);
            pass.set_pipeline(&p.humid_coefficients);
            pass.set_bind_group(0, &g.humid_coefficients, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        encoder.copy_buffer_to_buffer(&self.globals, 0, self.solver.hemispheres(), 0, 8);
        let mut pass = encoder.begin_compute_pass(&Default::default());
        pass.set_pipeline(&p.diffuse);
        pass.set_bind_group(0, &g.diffuse, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        self.solver.encode(&mut pass);
        pass.set_pipeline(&p.update);
        pass.set_bind_group(0, &g.update, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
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
        let last = self.humidity_substeps % 2;
        pass.set_pipeline(&p.humid_build);
        pass.set_bind_group(0, &g.humid_build[last], &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        pass.set_pipeline(&p.humid_first);
        pass.set_bind_group(0, &g.humid_first, &[]);
        pass.dispatch_workgroups(cells, 1, 1);
        for (j, group) in g.humid_direction.iter().enumerate() {
            let at = 12 * (j as u64 + 1);
            pass.set_pipeline(&p.humid_direction);
            pass.set_bind_group(0, group, &[]);
            pass.dispatch_workgroups_indirect(&self.args, at);
            pass.set_pipeline(&p.humid_advance);
            pass.set_bind_group(0, &g.humid_advance, &[]);
            pass.dispatch_workgroups_indirect(&self.args, at);
        }
        pass.set_pipeline(&p.humid_apply);
        pass.set_bind_group(0, &g.humid_apply[last], &[]);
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
            (&self.globals, 32 + 32 * 8),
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
        for k in 0..self.pending as usize {
            let e = &globals[8 + 2 * k..10 + 2 * k];
            self.ledger.add_energy(f64::from(e[0]), f64::from(e[1]));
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
        let cells = f32s(&self.gpu.read(&[(&self.state, n as u64 * 32)])?[0]);
        let mut state = State {
            temperature: vec![0.0; n],
            ground: vec![0.0; n],
            ice: vec![0.0; n],
            ice_fraction: vec![0.0; n],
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
        let cells = f32s(&self.gpu.read(&[(&self.water, n as u64 * 16)])?[0]);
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
        let read = self.gpu.read(&[(&self.rain, n as u64 * 16)]);
        let cells = f32s(&read.expect("the GPU reads back")[0]);
        [
            (0..n).map(|i| f64::from(cells[4 * i]) * DAY_S).collect(),
            (0..n).map(|i| f64::from(cells[4 * i + 1])).collect(),
        ]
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

impl Stepper for GpuModel {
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
                    snow: vec![0.0; n * SNOW_BANDS],
                };
                (state, WaterState::default())
            }
        };
        if self.failure.is_some() {
            self.ledger.end = Some(RunEnd::Failed);
        }
        RunState::from_parts(
            self.face_size,
            &state,
            &self.ledger,
            self.circulation.streamfunction(),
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
