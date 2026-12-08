// The step of tiers 1 and 2 as `isotherm_sim::Model::step` does it, in f32,
// except the solve of the energy balance, which is in `solve.wgsl`, and the
// end of a month of the circulation, which is on the CPU.

struct Consts {
    count: u32,
    pad_u0: u32,
    pad_u1: u32,
    pad_u2: u32,
    dt: f32,
    air_capacity: f32,
    ocean_capacity: f32,
    land_capacity: f32,
    lapse: f32,
    pressure_factor: f32,
    dry_tau: f32,
    ps: f32,
    cp: f32,
    lv: f32,
    rh: f32,
    q_ref: f32,
    k_h2o: f32,
    ground_exchange: f32,
    ground_wetness: f32,
    screen_weight: f32,
    freezing: f32,
    melting: f32,
    ice_conductivity: f32,
    ice_density: f32,
    fusion: f32,
    min_ice: f32,
    new_ice: f32,
    max_ice_fraction: f32,
    snow_density: f32,
    snow_conductivity: f32,
    snow_cover_m: f32,
    rain_snow: f32,
    temperature_sd: f32,
    degree_day: f32,
    max_snow: f32,
    diffusion: f32,
    base_diffusivity: f32,
    max_diffusivity: f32,
    eddy_exponent: f32,
    reference_gradient: f32,
    distance: f32,
    surface_layer: f32,
    radius: f32,
    gas_constant: f32,
    omega: f32,
    // The conductance of the mixed layer, `k`, in W/(m² K) on the unit
    // sphere.
    ocean_k: f32,
    // The column of humid air `ρ_a H_q`, in kg/m².
    column: f32,
    // The scale height of the specific humidity, in m.
    humidity_scale: f32,
    // The share of the water above the threshold that falls in a step.
    rain_fall: f32,
    rain_humidity: f32,
    // The time of the lift of the air on a slope, in s.
    lift_time: f32,
    // `H_t / H_q`.
    transport: f32,
    boundary_layer: f32,
    cloud_humidity: f32,
    cloud_shift: f32,
    cloud_speed: f32,
    convective_a: f32,
    convective_b: f32,
    max_convective: f32,
    day: f32,
    clear_reflectance: f32,
    air_reflectance: f32,
    mean_cloud: f32,
    air_absorption: f32,
    visible: f32,
    cloud_tau: f32,
    // `a` of the evaporation of the sea over `|U| (1 − a_ice)`, in 1/m, and
    // the square of the speed of the gusts.
    sea_exchange: f32,
    gust2: f32,
    // `a` of the evaporation of the ground over `β`, in 1/s.
    ground_evaporation: f32,
    // The soil water above which the soil is wet, and the field capacity,
    // in kg/m².
    wet_soil: f32,
    field_capacity: f32,
    growing_cold: f32,
    growing_warm: f32,
    lai_max: f32,
    // The share of the way to their targets that the leaves and the
    // canopy go in a step.
    lai_relax: f32,
    canopy_relax: f32,
    light_extinction: f32,
    // The half-width of the spread of the humidity in a cell over `q_s`.
    rain_spread: f32,
    // `h c / (k λ)` of the short and the long edge of the window band, in K.
    window_short: f32,
    // `H_q`, in m.
    humidity_depth: f32,
    window_long: f32,
    // The optical depth of the ozone in the window band, times the factor
    // of the pressure.
    ozone_tau: f32,
    // The self-continuum at 296 K times `H_q / (2 k_B atm)`, its
    // exponent of the temperature, and the cooling from the surface to the
    // tops of the clouds, in K.
    continuum: f32,
    continuum_exponent: f32,
    cloud_drop: f32,
    pad_f5: f32,
    // The albedo of each surface, visible and infrared.
    albedo_land: vec2<f32>,
    albedo_snow: vec2<f32>,
    albedo_ice: vec2<f32>,
    albedo_sea: vec2<f32>,
    albedo_canopy: vec2<f32>,
    // The drop of the albedo of bare ice and of the snow on it at the
    // melting point.
    albedo_melt_ice: vec2<f32>,
    albedo_melt_snow: vec2<f32>,
    // The speed of the drift of the sea ice over the wind at 10 m, and its
    // angle to the wind, in radians.
    drift_factor: f32,
    drift_angle: f32,
    // The Priestley–Taylor factor of the bound on the evaporation of the
    // open sea.
    priestley_taylor: f32,
    // The precipitation after Willeit et al. (2022): the relative humidity
    // at which all of the water that enters a column falls, the rate of the
    // drizzle over land, in 1/s, the dry-adiabatic cooling of the lift of
    // the rain, in K, and the factor of the convergence of the humidity.
    rain_max_humidity: f32,
    drizzle_rate: f32,
    rain_cooling: f32,
    convergence_factor: f32,
    gravity: f32,
    // The equivalent temperature of the rain that heats the damped mode,
    // in K per kg/(m² s), and the share of the way to the rain of the step
    // that its running mean goes in a step.
    lh_k: f32,
    lh_a: f32,
    // The weight of a warm anomaly of land from its lifting condensation
    // level, in m.
    land_weight_min: f32,
    land_weight_max: f32,
    lcl_reference: f32,
    // The temperature of the top of the anvils, in K, and the cooling from
    // the surface to the top of the low cloud of the stability, in K.
    anvil_top: f32,
    low_cloud_drop: f32,
    // The low cloud of the inversion strength: its largest value, the
    // relative humidity of its moist adiabat, and the factor of the
    // meridional gradient of the moist static energy in the warm sector,
    // in m.
    eis_low_max: f32,
    eis_humidity: f32,
    warm_factor: f32,
    // The most snow and ice that a band of land keeps, in kg/m².
    max_land_ice: f32,
    pad_w1: f32,
    band_w: vec4<f32>,
}

struct Step {
    sin_dec: f32,
    cos_dec: f32,
    flux: f32,
    h0: f32,
    dh: f32,
    slot: u32,
    check: u32,
    pad: u32,
}

struct Terrain {
    land: u32,
    height: f32,
    sin_lat: f32,
    cos_lat: f32,
    lon: f32,
    area: f32,
    band: u32,
    // The index of each edge in the edges of the neighbor, 2 bits each.
    back: u32,
    band_height: vec4<f32>,
    band_relief: vec4<f32>,
    // The gradient of the mean height, in m/m, and the share of the mass
    // of the air of sea level above the mean height.
    slope: vec4<f32>,
    // The rain band of the cell, the share of the band mean in the
    // temperature of its rain, and the length of the cell, in m.
    rain: vec4<f32>,
}

struct State {
    t: f32,
    g: f32,
    ice: f32,
    frac: f32,
    snow: vec4<f32>,
}

struct Work {
    sun: f32,
    h: f32,
    ga: f32,
    gr: f32,
    gf: f32,
    lead_q: f32,
    lead_dq: f32,
    // The light that the surface absorbs, in W/m².
    light: f32,
    // The evaporation of a sea cell in the step, in kg/(m² s).
    evap: f32,
    // The bound on the evaporation of the ground, in kg/(m² s).
    most: f32,
    melt: u32,
    // The infrared of the anvils of the cell above that of the cloud at
    // `cloud_top_m`, in W/m² times the area.
    cre: f32,
    // The temperature at the start of the step, in K.
    t_start: f32,
}

struct Row {
    diag: f32,
    w: f32,
    inv: f32,
    b: f32,
    area: f32,
}

struct Globals {
    south: f32,
    north: f32,
    eddy_north: f32,
    eddy_south: f32,
    health: atomic<u32>,
    bad_cell: atomic<u32>,
    // The factor that keeps the water of the air in the diffusion of the
    // humidity.
    fix: f32,
    // The change of the temperature of the open water that keeps the heat
    // of the transport of the ocean, in K.
    ocean_fix: f32,
    // The absorbed light, the outgoing infrared, and both under a clear
    // sky, and the light at the top of the atmosphere, of each step.
    energy: array<vec4<f32>, 32>,
    light: array<f32, 32>,
}

struct Hemi {
    south: f32,
    north: f32,
    pad0: f32,
    pad1: f32,
}

struct OceanCell {
    diag: f32,
    r: f32,
    d: f32,
    x: f32,
    water: u32,
    // The deep temperature at the start of a sub-step of the advection.
    old_deep: f32,
    // The temperature and the deep temperature before the transport of the
    // step.
    before: f32,
    deep_before: f32,
}

// The constants of the same names in `isotherm_sim::preview`.
const CONVERGENCE_SMOOTH_WEIGHT: f32 = 0.2;
const LCL_PER_K_M: f32 = 125.0;

// The neighbor through each edge, and `L / d` of the edge on the unit
// sphere.
struct Edges {
    n: vec4<u32>,
    kw: vec4<f32>,
}

// The circulation of the month.
struct Circ {
    // The time of a sub-step of the advection, in s, and the share of the
    // step of each sub-step.
    h: f32,
    share: f32,
    // The time of a sub-step of the advection of the humidity, in s.
    hq: f32,
    // The heat capacity of the deep layer, in J/(m² K).
    deep_capacity: f32,
}

// The air: the sizes of the grids and the share of the wind of the lower
// layer that the wind at 10 m has.
struct AirU {
    // The face size of the model and of the damped mode.
    n: u32,
    nd: u32,
    // The face size of the model over that of the damped mode.
    ratio: u32,
    // The number of bands.
    bands: u32,
    // The width of the table of cells of the spline of a face.
    width: u32,
    // 1 if the damped mode has the grid of the model.
    direct: u32,
    // The share of the zonal wind at 10 m over the sea and over land.
    surface: f32,
    surface_land: f32,
}

struct Chebyshev {
    c1: f32,
    c2: f32,
    pad0: f32,
    pad1: f32,
}

@group(0) @binding(0) var<uniform> C: Consts;
@group(0) @binding(1) var<uniform> S: Step;
@group(0) @binding(2) var<storage, read> terrain: array<Terrain>;
@group(0) @binding(3) var<storage, read_write> state: array<State>;
@group(0) @binding(4) var<storage, read_write> work: array<Work>;
@group(0) @binding(5) var<storage, read_write> rows: array<Row>;
@group(0) @binding(6) var<storage, read> x: array<f32>;
@group(0) @binding(7) var<storage, read_write> partials: array<f32>;
@group(0) @binding(8) var<storage, read_write> globals: Globals;
@group(0) @binding(9) var<storage, read_write> sums: array<f32>;
@group(0) @binding(10) var<storage, read> cols: array<u32>;
@group(0) @binding(11) var<storage, read> wts: array<f32>;
@group(0) @binding(12) var<uniform> H: Hemi;
@group(0) @binding(13) var<storage, read_write> ocean: array<OceanCell>;
@group(0) @binding(14) var<uniform> O: Chebyshev;
@group(0) @binding(15) var<storage, read> edges: array<Edges>;
@group(0) @binding(16) var<uniform> A: Circ;
// The volume flux out of each sea cell through each edge in the surface
// layer and in the deep layer, as rates of the surface layer of the cell in
// 1/s.
@group(0) @binding(67) var<storage, read> flux_top: array<vec4<f32>>;
@group(0) @binding(68) var<storage, read> flux_deep: array<vec4<f32>>;
// The net upward flux of each sea cell as a rate of its surface layer, in
// 1/s, the sum of its rates in the advection, the weight of the surface
// temperature in its upwelled water, and its part of the equatorial band,
// or −1 outside the band.
@group(0) @binding(69) var<storage, read> circ: array<vec4<f32>>;
// The warm share of the upwelling of each part of the equatorial band that
// its upwelling pays back in a sub-step, in K, and the cells of each part.
// The entries of part `p` are `part_start[p]` to `part_start[p + 1]`.
@group(0) @binding(70) var<storage, read_write> payback: array<f32>;
@group(0) @binding(71) var<storage, read> part_start: array<u32>;
@group(0) @binding(72) var<storage, read> part_cells: array<u32>;
// The temperature of the deep layer of each cell, in K.
@group(0) @binding(42) var<storage, read_write> deep: array<f32>;
// The running mean of the rain that heats the damped mode, in kg/(m² s).
@group(0) @binding(58) var<storage, read_write> lh: array<f32>;
// The water that the transport and the evaporation of the step before
// brought to each column, `C + E`, in kg/(m² s). In the transport of the
// humidity, the humidity before it.
@group(0) @binding(59) var<storage, read_write> supply: array<f32>;
// The speed of the synoptic eddies at each cell, in m/s.
@group(0) @binding(60) var<storage, read_write> eady: array<f32>;
// The infrared that the anvils of each rain band of the step give to the
// air, in W/m² times the area, then the inverse of the sum of the kernel
// times the area of the bands for each band.
@group(0) @binding(61) var<storage, read_write> cre: array<f32>;
// The temperature of the rain of each rain band, in K, and the moist static
// energy of its warm sector above the mean, in J/kg.
@group(0) @binding(62) var<storage, read_write> band_out: array<vec2<f32>>;
// The diffusion of the vapor through each edge: its rate over the shape of
// the diffusivity, in 1/s, and the band of 5° and the weight of the next
// band of the shape at the midpoint of the edge.
struct VaporEdge {
    rate: vec4<f32>,
    w: vec4<f32>,
    k: vec4<u32>,
}
@group(0) @binding(63) var<storage, read> vapor: array<VaporEdge>;
// The shape of the vapor diffusivity at each 5° of latitude from the south
// pole, and the time of a sub-step of the diffusion, in s.
struct VaporU {
    shape: array<vec4<f32>, 10>,
    h: f32,
    pad0: f32,
    pad1: f32,
    pad2: f32,
}
@group(0) @binding(64) var<uniform> VU: VaporU;
// The convergence of the vapor of each column, in kg/(m² s), before and
// after a pass of its smoothing.
@group(0) @binding(65) var<storage, read_write> conv_src: array<f32>;
@group(0) @binding(66) var<storage, read_write> conv_dst: array<f32>;
// The humidity, in kg/kg, the soil water, in kg/m², the leaf area index,
// and the canopy of each cell.
@group(0) @binding(20) var<storage, read_write> water: array<vec4<f32>>;
// The precipitation, in kg/(m² s), the cloud cover, the snowfall, and the
// runoff, in kg/(m² s), of each cell in the step. Before `prepare`, the
// third value is the sea-level temperature of the rain of the cell and the
// fourth that of the cell, in K.
@group(0) @binding(21) var<storage, read_write> rain: array<vec4<f32>>;
// The cells of each rain band of 2° of latitude, their areas, and the
// share of the band mean in the temperature of their rain. The entries of
// band `k` are `rain_start[k]` to `rain_start[k + 1]`.
@group(0) @binding(44) var<storage, read> rain_start: array<u32>;
@group(0) @binding(45) var<storage, read> rain_cells: array<u32>;
@group(0) @binding(46) var<storage, read> rain_wts: array<vec2<f32>>;
@group(0) @binding(47) var<storage, read_write> rain_sums: array<vec4<f32>>;
@group(0) @binding(48) var<storage, read> rain_kernel: array<f32>;
// The surface wind of the step, in m/s, and the streamfunction of the
// lower layer, in m²/s.
@group(0) @binding(22) var<storage, read_write> wind_v: array<vec4<f32>>;
// The outward normal of each edge, and its length over the area of the
// cell and the radius, in 1/m.
// The outward normal and the length over the area of each edge, then the
// weights of the differences to the four neighbors in the wind at the
// midpoint of each edge.
@group(0) @binding(23) var<storage, read> faces: array<array<vec4<f32>, 8>>;
// The share of the humidity of each cell that leaves through each edge in
// each second, in 1/s.
@group(0) @binding(24) var<storage, read_write> outflow: array<vec4<f32>>;
// The rate at which the humidity of each neighbor flows into the column of
// a cell, in 1/s, and the share of its own humidity that a cell keeps in a
// sub-step.
@group(0) @binding(27) var<storage, read_write> inflow: array<vec4<f32>>;
@group(0) @binding(28) var<storage, read_write> keep: array<f32>;
// The humidity before and after a sub-step of the advection.
@group(0) @binding(29) var<storage, read_write> q_src: array<f32>;
@group(0) @binding(30) var<storage, read_write> q_dst: array<f32>;
@group(0) @binding(31) var<uniform> AU: AirU;
// The temperature of the surface air at sea level, in K.
@group(0) @binding(32) var<storage, read_write> t_sl: array<f32>;
// The cells of each band and their weights, with the area. The entries of
// band `k` are `band_start[k]` to `band_start[k + 1]`.
@group(0) @binding(33) var<storage, read> band_start: array<u32>;
@group(0) @binding(34) var<storage, read> band_cells: array<u32>;
@group(0) @binding(35) var<storage, read> band_wts: array<f32>;
// The weighted sums of the temperature in each band, then its mean in each
// cell of the damped mode.
@group(0) @binding(36) var<storage, read_write> air_in: array<f32>;
// The wind and the pressure of the damped mode, in m/s and Pa, then its
// streamfunction of the lower layer in `x`, in m²/s, for each cell.
@group(0) @binding(37) var<storage, read> air_coarse: array<vec4<f32>>;
// The zonal wind, the meridional wind at the surface, the sea-level
// pressure less `p_s`, and the streamfunction of the zonal wind of the
// lower layer of each band.
@group(0) @binding(38) var<storage, read> air_bands: array<vec4<f32>>;
// The first band of each cell and the weight of the second.
@group(0) @binding(39) var<storage, read> cell_band: array<vec2<f32>>;
// The spline: the cells of the damped mode around each place, and for each
// column or row of texels its weights, then its first column or row.
@group(0) @binding(40) var<storage, read> spline_cells: array<u32>;
@group(0) @binding(41) var<storage, read> spline_axis: array<vec4<f32>>;
// The drift of the sea ice of each cell: its velocity, in m/s, the share
// of its content that may leave in the step, its ice at the start of the
// drift (the mean thickness, the share under ice, the snow per area of the
// cell, and the temperature of the surface), and the share of its inflow
// that it takes, in two slots for the passes.
struct DriftCell {
    v: vec3<f32>,
    limit: f32,
    old: vec4<f32>,
    take: f32,
    take_b: f32,
    pad0: f32,
    pad1: f32,
}
@group(0) @binding(44) var<storage, read_write> drift: array<DriftCell>;

const PI: f32 = 3.14159265358979;
const TAU: f32 = 6.28318530717959;
const SQRT_2: f32 = 1.41421356237310;
const SIGMA: f32 = 5.670374e-8;
// The partial sums of each workgroup of `physics`.
const PARTS: u32 = 9u;
const RAIN_BANDS: u32 = 90u;
const LAND: u32 = 0u;
const OPEN: u32 = 1u;
const FROZEN: u32 = 2u;

// `x` and at least `lo`, and `x` and at most `hi`. Unlike `max` and `min`,
// they keep a NaN for the check of the run.
fn at_least(x: f32, lo: f32) -> f32 {
    return select(x, lo, x < lo);
}

fn at_most(x: f32, hi: f32) -> f32 {
    return select(x, hi, x > hi);
}

// 0, or `x` if it is not finite, for the check of the run.
fn zero_or_bad(x: f32) -> f32 {
    return select(0.0, x, bad(x));
}

// The complementary error function, after Abramowitz and Stegun (1964),
// 7.1.26.
fn erfc_(x: f32) -> f32 {
    let z = abs(x);
    let t = 1.0 / (1.0 + 0.3275911 * z);
    let poly = t * (0.254829592 + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    let e = poly * exp(-z * z);
    return select(2.0 - e, e, x >= 0.0);
}

// The saturation specific humidity and its derivative at `t_in`.
fn saturation(t_in: f32) -> vec2<f32> {
    let t = max(t_in, 100.0);
    let es = 611.2 * exp(17.67 * (t - 273.15) / (t - 29.65));
    let q = min(0.622 * es / C.ps, 1.0);
    return vec2(q, q * 17.67 * 243.5 / ((t - 29.65) * (t - 29.65)));
}

// The saturation of `Setup`, which the energy balance of the surface uses:
// `q_s = ε e_s / (p − (1 − ε) e_s)`, and its slope.
fn saturation_setup(t_in: f32) -> vec2<f32> {
    let t = max(t_in, 100.0);
    let es = 611.2 * exp(17.67 * (t - 273.15) / (t - 29.65));
    let room = C.ps - 0.378 * es;
    if es >= C.ps || room <= 0.0 {
        return vec2(1.0, 0.0);
    }
    let q = 0.622 * es / room;
    if q >= 1.0 {
        return vec2(1.0, 0.0);
    }
    let dln = 17.67 * 243.5 / ((t - 29.65) * (t - 29.65));
    return vec2(q, q * dln * C.ps / room);
}

fn snow_share(t: f32) -> f32 {
    return 0.5 * erfc_((t - C.rain_snow) / (SQRT_2 * C.temperature_sd));
}

fn positive_degrees(t: f32) -> f32 {
    let c = t - 273.15;
    let sd = C.temperature_sd;
    return sd / sqrt(2.0 * PI) * exp(-c * c / (2.0 * sd * sd)) + c / 2.0 * erfc_(-c / (SQRT_2 * sd));
}

fn snow_cover(snow_kg: f32, relief_m: f32) -> f32 {
    if snow_kg <= 0.0 {
        return 0.0;
    }
    // tanh is 1 in f32 above 10, and a fast tanh of a large value can give
    // inf / inf.
    return 0.95 * tanh(min(0.1 * snow_kg, 10.0)) * sqrt(snow_kg / (snow_kg + 0.15 * relief_m));
}

// The optical depth outside the window band at `ts` under the cloud
// cover `cloud`, with the relative humidity `rh` of the air at `ts`, and
// its derivative at the fixed humidity of the cell, which is 0.
fn gray_tau(ts: f32, cloud: f32, rh: f32) -> vec2<f32> {
    let q = rh * saturation_setup(ts).x;
    let k = C.pressure_factor * C.k_h2o;
    let tau = C.pressure_factor * C.dry_tau + k * log(1.0 + q / C.q_ref);
    return vec2(max(tau + C.cloud_tau * cloud, 0.0), 0.0);
}

// The share of the emission of a black body below the wavelength of `x` =
// `h c / (k λ T)`, from the series of Widger and Woodall (1976), and the
// derivative of the share by `x`.
fn below(x: f32) -> vec2<f32> {
    var sum = 0.0;
    for (var k = 1u; k <= 40u; k++) {
        let n = f32(k);
        let term = exp(-n * x) / n * (x * x * x + 3.0 * x * x / n + 6.0 * x / (n * n) + 6.0 / (n * n * n));
        sum += term;
        if term < 1e-7 * sum {
            break;
        }
    }
    let c = 15.0 / (PI * PI * PI * PI);
    return vec2(clamp(c * sum, 0.0, 1.0), -c * x * x * x / (exp(x) - 1.0));
}

// The share of the emission of a black body at `t` in the window band, and
// its derivative.
fn window_share(t_in: f32) -> vec2<f32> {
    let t = max(t_in, 1.0);
    let xl = C.window_long / t;
    let xs = C.window_short / t;
    let l = below(xl);
    let s = below(xs);
    // dx/dT = −x / T.
    return vec2(l.x - s.x, -(l.y * xl - s.y * xs) / t);
}

// The optical depth of the window band above air at `t` with the relative
// humidity `rh`, and its derivative at the fixed humidity of the cell: the
// ozone and the self-continuum of the water vapor.
fn window_tau(t_in: f32, rh: f32) -> vec2<f32> {
    let t = max(t_in, 100.0);
    let e = rh * 611.2 * exp(17.67 * (t - 273.15) / (t - 29.65));
    let tau = C.continuum * pow(296.0 / t, C.continuum_exponent) * e * e / t;
    return vec2(C.ozone_tau + tau, -tau * (C.continuum_exponent + 1.0) / t);
}

// A band `f E / (1 + 3τ/4)` and its derivative, from the share `f`, the
// emission `e`, and the optical depth `tau`, each with its derivative.
fn band(f: vec2<f32>, e: vec2<f32>, tau: vec2<f32>) -> vec2<f32> {
    let d = 1.0 + 0.75 * tau.x;
    return vec2(f.x * e.x / d, (f.y * e.x + f.x * e.y) / d - f.x * e.x * 0.75 * tau.y / (d * d));
}

// The outgoing infrared at `ts` and its derivative under the cloud cover
// `cloud` and with the relative humidity `rh`, as `Longwave::cloudy_olr`.
fn olr(ts: f32, cloud: f32, rh: f32) -> vec2<f32> {
    return olr_top(ts, cloud, rh, ts - C.cloud_drop, 1.0);
}

// `olr` with the temperature `tc` of the cloud top and its derivative
// `dtc` by `ts`, as `Longwave::cloudy_olr_top`.
fn olr_top(ts: f32, cloud: f32, rh: f32, tc: f32, dtc: f32) -> vec2<f32> {
    let fw = window_share(ts);
    let e = vec2(SIGMA * ts * ts * ts * ts, 4.0 * SIGMA * ts * ts * ts);
    let t1 = max(tc, 1.0);
    let ec = vec2(SIGMA * t1 * t1 * t1 * t1, 4.0 * SIGMA * t1 * t1 * t1 * dtc);
    let gray = band(vec2(1.0 - fw.x, -fw.y), e, gray_tau(ts, cloud, rh));
    let clear = band(fw, e, window_tau(ts, rh));
    let fc = window_share(tc);
    let tcw = window_tau(tc, rh);
    let top = band(vec2(fc.x, fc.y * dtc), ec, vec2(tcw.x, tcw.y * dtc));
    return gray + (1.0 - cloud) * clear + cloud * top;
}

// The share of the infrared of the surface that goes through the air at
// `ta` with the relative humidity `rh` under the cloud cover `cloud`.
fn through_air(ta: f32, cloud: f32, rh: f32) -> f32 {
    let fw = window_share(ta).x;
    return (1.0 - fw) * exp(-1.66 * gray_tau(ta, cloud, rh).x) + (1.0 - cloud) * fw * exp(-1.66 * window_tau(ta, rh).x);
}

// The flux from the ground at `tg` to the air at `ta` under the cloud cover
// `cloud`, and its derivatives by `tg` and by `ta`. The infrared takes the
// relative humidity `rh`, and the latent heat the humidity of tier 1.
fn ground_flux(tg: f32, ta: f32, wetness: f32, cloud: f32, rh: f32) -> vec3<f32> {
    return surface_flux(tg, ta, wetness, cloud, rh, C.rh * saturation_setup(ta), 3.0e38);
}

// `ground_flux` with the humidity of the air and its derivative by `ta`. A
// latent heat above `most` stays at `most`.
fn surface_flux(tg: f32, ta: f32, wetness: f32, cloud: f32, rh: f32, q: vec2<f32>, most: f32) -> vec3<f32> {
    let sg = saturation_setup(tg);
    let emissivity = 1.0 - through_air(ta, cloud, rh);
    let k = C.ground_exchange;
    let wet = k / C.cp * C.lv * wetness;
    var latent = vec3(wet * (sg.x - q.x), wet * sg.y, wet * q.y);
    if latent.x > most {
        latent = vec3(most, 0.0, 0.0);
    }
    let flux = k * (tg - ta) + latent.x + emissivity * SIGMA * (tg * tg * tg * tg - ta * ta * ta * ta);
    let fg = k + latent.y + 4.0 * emissivity * SIGMA * tg * tg * tg;
    let fa = -k - latent.z - 4.0 * emissivity * SIGMA * ta * ta * ta;
    return vec3(flux, fg, fa);
}

// The infrared of the surface at `tg` that goes through the air at `ta` to
// space under the cloud cover `cloud`, beyond that of a surface at `ta`,
// and its derivatives, with the relative humidity `rh`.
fn window(tg: f32, ta: f32, cloud: f32, rh: f32) -> vec3<f32> {
    let through = through_air(ta, cloud, rh);
    return vec3(
        through * SIGMA * (tg * tg * tg * tg - ta * ta * ta * ta),
        4.0 * through * SIGMA * tg * tg * tg,
        -4.0 * through * SIGMA * ta * ta * ta,
    );
}

fn screen(ta: f32, tg: f32) -> f32 {
    return tg + C.screen_weight * (ta - tg);
}

fn cover(st: State, tr: Terrain) -> f32 {
    if tr.land != 0u {
        var sum = 0.0;
        for (var k = 0u; k < 4u; k++) {
            sum += snow_cover(st.snow[k], tr.band_relief[k]);
        }
        return sum / 4.0;
    }
    return st.frac;
}

fn snow_on_ice(st: State) -> f32 {
    let depth = st.snow.x / C.snow_density;
    return depth / (depth + C.snow_cover_m);
}

// The albedo of a surface with the albedo `surface` in each band under
// the share `mass` of the air of sea level, whose full mass reflects the
// share `reflection` of the light, and the share of the light that the
// surface absorbs.
fn through(surface: vec2<f32>, mass: f32, reflection: f32) -> vec2<f32> {
    let r = reflection * mass;
    let t = 1.0 - r - C.air_absorption * mass;
    let albedo = r + surface * t * t / (1.0 - surface * r);
    let take = t * (1.0 - surface) / (1.0 - surface * r);
    let v = vec2(C.visible, 1.0 - C.visible);
    return vec2(dot(v, albedo), dot(v, take));
}

// The albedo of a cell, the share of the light that its ground or its
// floes absorb, and the share that its open water absorbs, under the cloud
// cover `cloud`. The snow on land lies under the canopy `canopy`.
fn optics(st: State, tr: Terrain, cloud: f32, canopy: f32) -> vec3<f32> {
    // The clear air reflects in proportion to its mass, and the clouds of a
    // land cell are above its ground.
    let mass = select(1.0, tr.slope.w, tr.land != 0u);
    let clouds = (C.air_reflectance - C.clear_reflectance) * cloud / C.mean_cloud;
    let r = C.clear_reflectance + clouds / max(mass, 1e-3);
    let f = cover(st, tr);
    if tr.land != 0u {
        let m = tr.slope.w;
        let svf = exp(-max(canopy, 0.0));
        let snow = svf * C.albedo_snow + (1.0 - svf) * C.albedo_canopy;
        let open = through(C.albedo_land, m, r);
        let white = through(snow, m, r);
        let o = open + (white - open) * f;
        return vec3(o.x, o.y, 0.0);
    }
    let sea = through(C.albedo_sea, 1.0, r);
    if f <= 0.0 {
        return vec3(sea.x, 0.0, sea.y);
    }
    let s = snow_on_ice(st);
    // The floes get darker over the last kelvin below the melting point.
    let melt = clamp(st.g - (C.melting - 1.0), 0.0, 1.0);
    let ice = through(C.albedo_ice - melt * C.albedo_melt_ice, 1.0, r);
    let snow = through(C.albedo_snow - melt * C.albedo_melt_snow, 1.0, r);
    let floe = ice + (snow - ice) * s;
    return vec3(sea.x + (floe.x - sea.x) * f, floe.y, sea.y);
}

// The wetness `β` of the soil with the water `soil`, in kg/m².
fn wetness(soil: f32) -> f32 {
    return clamp(soil / C.wet_soil, 0.0, 1.0);
}

// The mean of `max(q' − c, 0)` over a triangular spread of `q'` about `q`
// with the half-width `b`, after Smith (1990).
fn excess(q: f32, c: f32, b: f32) -> f32 {
    let x = q - c;
    if b <= 0.0 || x >= b {
        return max(x, 0.0);
    }
    if x <= -b {
        return 0.0;
    }
    let r = x / b;
    if r <= 0.0 {
        let u = 1.0 + r;
        return b * u * u * u / 6.0;
    }
    let u = 1.0 - r;
    return b * (r + u * u * u / 6.0);
}

// The precipitation of a cell, in kg/(m² s), as `water::precipitation`,
// with the humidity `q`, the saturation humidity `qs`, and that of the
// lifted air `qs_top`, the water `supply` that enters the column, in
// kg/(m² s), and the column `column`, in kg/m².
fn precipitation(q: f32, qs: f32, qs_top: f32, supply: f32, land: bool, column: f32) -> f32 {
    let share = min(max(q / qs_top, 0.0) / C.rain_max_humidity, 1.0);
    let converged = max(supply, 0.0) * share;
    var drizzle = 0.0;
    if land {
        drizzle = C.drizzle_rate * clamp(q / qs, 0.0, 1.0) * max(q, 0.0) * column;
    }
    let saturated = excess(q, C.rain_humidity * qs, C.rain_spread * qs) * C.rain_fall * column / C.dt;
    return min(converged + drizzle + saturated, max(q, 0.0) * column / C.dt);
}

// The share of the humidity of sea level at the height `z`, in m.
fn height_share(z: f32) -> f32 {
    return exp(-max(z, 0.0) / C.humidity_scale);
}

// The saturation humidity `s.x`, with its slope `s.y`, of air that the
// upslope wind `up`, in m/s, lifts in the time of the lift. Sinking air
// warms, so its saturation rises.
fn lifted_saturation(s: vec2<f32>, up: f32) -> f32 {
    if s.y <= 0.0 {
        return s.x;
    }
    let scale = s.x / (C.lapse * s.y);
    return s.x * exp(-up * C.lift_time / scale);
}

// The cloud cover of a cell with the relative humidity `rh`, the vertical
// speed `w` at the top of the boundary layer, in m/s, and the
// precipitation `p`, in kg/(m² s).
fn cloud_cover(rh: f32, w: f32, p: f32) -> f32 {
    // tanh is 1 in f32 above 10.
    let critical = C.cloud_humidity - C.cloud_shift * tanh(clamp(w / C.cloud_speed, -10.0, 10.0));
    let humid = clamp((rh - critical) / (1.0 - critical), 0.0, 1.0);
    return max(humid * humid, convective_cloud(p));
}

// The convective cloud of Slingo (1987) of the precipitation `p`, in
// kg/(m² s).
fn convective_cloud(p: f32) -> f32 {
    let mm = p * C.day;
    if mm > 0.0 {
        return clamp(C.convective_a + C.convective_b * log(mm), 0.0, C.max_convective);
    }
    return 0.0;
}

// The equilibrium evaporation of Priestley and Taylor (1972) of the energy
// `available` at the temperature `t`, in kg/m²/s.
fn equilibrium(t: f32, available: f32) -> f32 {
    let e = C.lv / C.cp * saturation(t).y;
    return min(C.priestley_taylor * e / (1.0 + e), 1.0) * max(available, 0.0) / C.lv;
}

// The humidity of the column `column`, in kg/m², after a step with the
// evaporation `a (q_s − q)` implicit, and the evaporation, in kg/(m² s).
fn column_step(q: f32, qs: f32, a: f32, p: f32, column: f32) -> vec2<f32> {
    let next = max((q + C.dt * a * qs - C.dt * p / column) / (1.0 + C.dt * a), 0.0);
    return vec2(next, column * (next - q) / C.dt + p);
}

fn surface_air(st: State, tr: Terrain) -> f32 {
    let ta = st.t - C.lapse * tr.height;
    if tr.land != 0u {
        return screen(ta, st.g);
    }
    if st.ice > 0.0 {
        return st.frac * screen(ta, st.g) + (1.0 - st.frac) * screen(ta, C.freezing);
    }
    return ta;
}

// The mean share ln(1 + x) / x of the flux of the new ice of the leads, with
// x = c h0 / k_i, as in the CPU step. The series below 1e-3 keeps f32 exact.
fn lead_share(x: f32) -> f32 {
    if x < 1e-3 {
        return 1.0 - x * (0.5 - x / 3.0);
    }
    return log(1.0 + x) / x;
}

fn floe_conductance(st: State) -> f32 {
    let ice = max(st.ice / st.frac, C.min_ice);
    let snow = st.snow.x / C.snow_density;
    return 1.0 / (ice / C.ice_conductivity + snow / C.snow_conductivity);
}

// `∫ max(0, a + b cos h) dh` from `h0` to `h1`, with `b ≥ 0`.
fn antiderivative(h: f32, a: f32, b: f32, hs: f32, turn: f32) -> f32 {
    let turns = floor((h + PI) / TAU);
    let c = clamp(h - turns * TAU, -hs, hs);
    return turns * turn + a * c + b * sin(c);
}

fn clipped_cos_integral(a: f32, b: f32, h0: f32, h1: f32) -> f32 {
    if b < 1e-12 {
        return max(a, 0.0) * (h1 - h0);
    }
    let hs = acos(clamp(-a / b, -1.0, 1.0));
    let turn = 2.0 * (a * hs + b * sin(hs));
    return antiderivative(h1, a, b, hs, turn) - antiderivative(h0, a, b, hs, turn);
}

fn insolation(tr: Terrain) -> f32 {
    let a = tr.sin_lat * S.sin_dec;
    let b = tr.cos_lat * S.cos_dec;
    let h0 = S.h0 + tr.lon;
    var mean: f32;
    if abs(S.dh) < 1e-9 {
        mean = max(a + b * cos(h0 + S.dh / 2.0), 0.0);
    } else {
        mean = clipped_cos_integral(a, b, h0, h0 + S.dh) / S.dh;
    }
    return S.flux * mean;
}

var<workgroup> red4: array<vec4<f32>, 256>;
var<workgroup> red_e: array<vec4<f32>, 256>;
var<workgroup> red_l: array<f32, 256>;

// The energy balance of each cell at the state of the start of the step:
// the diagonal, `h′`, and the right side of the solve without the
// transport, the balance of the ground and of the floes, and the partial
// sums of the absorbed light, the outgoing infrared, and the temperature
// of the bands of latitude of the diffusivity.
@compute @workgroup_size(256)
fn physics(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lid: u32, @builtin(workgroup_id) group: vec3<u32>) {
    let i = id.x;
    var energy = vec4(0.0);
    var light = 0.0;
    var bands = vec4(0.0);
    if i < C.count {
        let st = state[i];
        let tr = terrain[i];
        let land = tr.land != 0u;
        let sun = insolation(tr);
        let t = st.t;
        let ts = t - C.lapse * tr.height;
        let ice = st.ice;
        let wt = water[i];
        let cloud = rain[i].y;
        let kind = u32(rain[i].z);
        let cre_band = rain[i].w;
        // The infrared takes the humidity of the model at the height of
        // the cell.
        let q_cell = wt.x * height_share(tr.height);
        let rh = clamp(q_cell / saturation_setup(ts).x, 0.05, 1.0);
        let op = optics(st, tr, cloud, wt.w);
        let albedo = op.x;
        let area = tr.area;
        // Each kind of cloud has its top: the anvil of the convective cloud
        // at a fixed temperature, whose infrared above that of the cloud at
        // `cloud_top_m` goes to the air of the rain bands within the
        // equatorial deformation radius, the cloud of the stability at the
        // inversion, and the cloud of the humidity at `cloud_top_m`.
        var o = olr(ts, cloud, rh);
        var toa = o.x;
        var anvil = 0.0;
        if kind == 1u {
            if C.anvil_top < ts - C.cloud_drop {
                let top = olr_top(ts, cloud, rh, C.anvil_top, 0.0);
                anvil = (o.x - top.x) * area;
                toa = top.x;
            }
        } else if kind == 2u {
            o = olr_top(ts, cloud, rh, ts - C.low_cloud_drop, 1.0);
            toa = o.x;
        }
        var absorbed = sun * (1.0 - albedo) * area;
        var outgoing = toa * area;
        // The clear sky also opens the window of the surface below.
        let clear_albedo = optics(st, tr, 0.0, wt.w).x;
        let clear_absorbed = sun * (1.0 - clear_albedo) * area;
        var clear_olr = (olr(ts, 0.0, rh).x - toa) * area;
        light = sun * area;
        let sat = saturation(t);
        var w = Work(sun, C.cp * (t - 273.15) + C.lv * C.rh * sat.x, 0.0, 0.0, 0.0, 0.0, 0.0, sun * op.z, 0.0, 0.0, 0u, 0.0, t);
        w.cre = anvil;
        let dh = C.cp + C.lv * C.rh * sat.y;
        let surface = select(C.ocean_capacity, 0.0, land || ice > 0.0);
        var net = sun * (1.0 - albedo) - (o.x - cre_band);
        var diag = (C.air_capacity + surface) / C.dt + o.y;
        if land {
            let to_ground = sun * op.y;
            w.light = to_ground;
            let tg = st.g;
            // The latent heat takes the humidity of the model, and it is at
            // most the equilibrium evaporation of the light of the ground.
            w.most = equilibrium(ts, to_ground);
            let gf = surface_flux(tg, ts, C.ground_wetness * wetness(wt.y), cloud, rh, vec2(q_cell, 0.0), C.lv * w.most);
            let wn = window(tg, ts, cloud, rh);
            let a = C.land_capacity / C.dt + gf.y + wn.y;
            let rg = to_ground - gf.x - wn.x;
            net += gf.x - to_ground + gf.y * rg / a;
            diag += -gf.z + gf.y * (gf.z + wn.z) / a;
            outgoing += wn.x * area;
            clear_olr += (window(tg, ts, 0.0, rh).x - wn.x) * area;
            w.ga = a;
            w.gr = rg;
            w.gf = gf.z + wn.z;
        }
        if !land && ice > 0.0 {
            let a = st.frac;
            let k = floe_conductance(st);
            let light = sun * op.y;
            w.light = a * light + (1.0 - a) * sun * op.z;
            let tsurf = min(st.g, C.melting);
            let gf = ground_flux(tsurf, ts, 1.0, cloud, rh);
            let wn = window(tsurf, ts, cloud, rh);
            let ai = k + gf.y + wn.y;
            let ri = light + k * (C.freezing - tsurf) - gf.x - wn.x;
            if tsurf + ri / ai >= C.melting {
                let gm = ground_flux(C.melting, ts, 1.0, cloud, rh);
                let wm = window(C.melting, ts, cloud, rh);
                net += a * gm.x;
                diag -= a * gm.z;
                outgoing += a * wm.x * area;
                clear_olr += a * (window(C.melting, ts, 0.0, rh).x - wm.x) * area;
                w.melt = 1u;
                w.gr = gm.x + wm.x;
                w.gf = gm.z + wm.z;
            } else {
                net += a * (gf.x + gf.y * ri / ai);
                diag += a * (-gf.z + gf.y * (gf.z + wn.z) / ai);
                outgoing += a * wn.x * area;
                clear_olr += a * (window(tsurf, ts, 0.0, rh).x - wn.x) * area;
                w.ga = ai;
                w.gr = ri;
                w.gf = gf.z + wn.z;
            }
            net -= a * light;
            let open = sun * op.z;
            let gw = ground_flux(C.freezing, ts, 1.0, cloud, rh);
            let ww = window(C.freezing, ts, cloud, rh);
            let wc = window(C.freezing, ts, 0.0, rh);
            let rl = open - gw.x - ww.x;
            // The new ice of the step closes the leads up to the largest
            // share, at the thickness h0.
            let closes = -C.dt * (1.0 - a) * rl >= (C.max_ice_fraction - a) * C.new_ice * C.ice_density * C.fusion;
            if rl < 0.0 && closes {
                // New ice from 0 to h0 thick covers the leads that lose heat.
                let c = gw.y + ww.y;
                let e = lead_share(c * C.new_ice / C.ice_conductivity);
                let inv = (1.0 - e) / c;
                // The window flux leaves the mean cooled surface of the new ice.
                let cooled = rl * inv;
                outgoing += (1.0 - a) * (ww.x + ww.y * cooled) * area;
                clear_olr += (1.0 - a) * (wc.x + wc.y * cooled - ww.x - ww.y * cooled) * area;
                net += (1.0 - a) * (gw.x + gw.y * rl * inv - open);
                diag += (1.0 - a) * (-gw.z + gw.y * (gw.z + ww.z) * inv);
                w.lead_q = -(1.0 - a) * e * rl;
                w.lead_dq = (1.0 - a) * e * (gw.z + ww.z);
            } else {
                outgoing += (1.0 - a) * ww.x * area;
                clear_olr += (1.0 - a) * (wc.x - ww.x) * area;
                net += (1.0 - a) * (gw.x - open);
                diag -= (1.0 - a) * gw.z;
                w.lead_q = -(1.0 - a) * rl;
                w.lead_dq = (1.0 - a) * (gw.z + ww.z);
            }
        }
        work[i] = w;
        rows[i].diag = diag;
        rows[i].w = dh;
        rows[i].b = net;
        energy = vec4(absorbed, outgoing, clear_absorbed, outgoing + clear_olr);
        if tr.band < 4u {
            bands[tr.band] = (t - 273.15) * area;
        }
    }
    red4[lid] = bands;
    red_e[lid] = energy;
    red_l[lid] = light;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            red4[lid] += red4[lid + s];
            red_e[lid] += red_e[lid + s];
            red_l[lid] += red_l[lid + s];
        }
        workgroupBarrier();
    }
    if lid == 0u {
        let o = group.x * PARTS;
        for (var k = 0u; k < 4u; k++) {
            partials[o + k] = red_e[0][k];
            partials[o + 4u + k] = red4[0][k];
        }
        partials[o + 8u] = red_l[0];
    }
}

// Sums the partial sums: the energy of the step goes to its slot, and the
// gradient of the temperature between 25° and 55° of latitude sets the
// diffusivity of each hemisphere, after Lu et al. (2022), Eq. 2.
@compute @workgroup_size(256)
fn finish(@builtin(local_invocation_index) lid: u32) {
    let groups = (C.count + 255u) / 256u;
    var e = vec4(0.0);
    var b = vec4(0.0);
    var l = 0.0;
    for (var g = lid; g < groups; g += 256u) {
        let o = g * PARTS;
        e += vec4(partials[o], partials[o + 1u], partials[o + 2u], partials[o + 3u]);
        b += vec4(partials[o + 4u], partials[o + 5u], partials[o + 6u], partials[o + 7u]);
        l += partials[o + 8u];
    }
    red_e[lid] = e;
    red4[lid] = b;
    red_l[lid] = l;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            red4[lid] += red4[lid + s];
            red_e[lid] += red_e[lid + s];
            red_l[lid] += red_l[lid + s];
        }
        workgroupBarrier();
    }
    if lid != 0u {
        return;
    }
    globals.energy[S.slot] = red_e[0];
    globals.light[S.slot] = red_l[0];
    let mean = red4[0] / C.band_w;
    var eddy: array<f32, 2>;
    for (var h = 0u; h < 2u; h++) {
        let gradient = abs(mean[2u * h] - mean[2u * h + 1u]) / C.distance;
        // A fast pow takes the log of its base, so the base stays above 0.
        let ratio = max(gradient / C.reference_gradient, 1e-6);
        let d = C.base_diffusivity * pow(ratio, C.eddy_exponent);
        eddy[h] = min(d, C.max_diffusivity);
    }
    globals.eddy_north = eddy[0];
    globals.eddy_south = eddy[1];
    globals.north = eddy[0] / C.base_diffusivity;
    globals.south = eddy[1] / C.base_diffusivity;
}

// Adds the transport `c ∇²h` to the right side of the solve.
@compute @workgroup_size(64)
fn diffuse(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let info = cols[i * 14u + 13u];
    let kind = info & 3u;
    var sum = 0.0;
    if kind == 2u {
        let base = C.count * 13u + (info >> 2u) * 26u;
        for (var k = 0u; k < 13u; k++) {
            let w = H.south * wts[base + k] + (H.north - H.south) * wts[base + 13u + k];
            sum += w * work[cols[i * 14u + k]].h;
        }
    } else {
        for (var k = 0u; k < 13u; k++) {
            sum += wts[i * 13u + k] * work[cols[i * 14u + k]].h;
        }
        sum *= select(H.south, H.north, kind == 1u);
    }
    rows[i].b += C.diffusion * sum;
}

// The state after the solve: the temperature of the air, the ground, the
// snow on each band of the land, the sea ice with its snow, and the water
// of the air, of the soil, and of the plants.
@compute @workgroup_size(64)
fn update(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let st = state[i];
    let tr = terrain[i];
    let w = work[i];
    let delta = x[i];
    let latent = C.ice_density * C.fusion;
    let rn = rain[i];
    let precip = rn.x;
    var wt = water[i];
    let u = wind_v[i].xyz;
    var t = st.t + delta;
    var g = st.g;
    var ice = st.ice;
    var a = st.frac;
    var snow = st.snow;
    var snowfall = 0.0;
    var runoff = 0.0;
    let column = C.column * tr.slope.w;
    if tr.land == 0u {
        // The air over open water, for the share of snow.
        var air = t;
        if ice > 0.0 {
            let k = floe_conductance(st);
            let light = w.sun * optics(st, tr, rn.y, 0.0).y;
            var grow: f32;
            var tsurf = C.melting;
            if w.melt != 0u {
                let flux = w.gr + w.gf * delta;
                let surplus = max(light + k * (C.freezing - C.melting) - flux, 0.0);
                var melt = C.dt * surplus / C.fusion;
                let s = min(melt, snow.x);
                snow.x -= s;
                melt -= s;
                grow = C.dt * a * k * (C.freezing - C.melting) / latent - a * melt * C.fusion / latent;
                g = C.melting;
            } else {
                tsurf = min(st.g, C.melting) + (w.gr - w.gf * delta) / w.ga;
                tsurf = min(tsurf, C.melting);
                grow = C.dt * a * k * (C.freezing - tsurf) / latent;
                g = tsurf;
            }
            air = screen(t, tsurf);
            snow.x = at_most(snow.x + C.dt * precip * snow_share(air), C.max_snow);
            let lead = C.dt * (w.lead_q + w.lead_dq * delta) / latent;
            grow += lead;
            if lead > 0.0 {
                a += lead / C.new_ice;
            }
            if grow < 0.0 {
                a += a / (2.0 * ice) * grow;
            }
            ice += grow;
            if ice <= 0.0 {
                let left = -ice * latent;
                ice = 0.0;
                a = zero_or_bad(a);
                snow.x = zero_or_bad(snow.x);
                t = C.freezing + left / (C.air_capacity + C.ocean_capacity);
            } else {
                let lo = min(ice / C.new_ice, 1e-3);
                a = at_least(at_most(at_least(a, lo), C.max_ice_fraction), 1e-3);
            }
        } else if t < C.freezing {
            let capacity = C.air_capacity + C.ocean_capacity;
            ice = capacity * (C.freezing - t) / latent;
            a = min(ice / C.new_ice, C.max_ice_fraction);
            t = C.freezing;
            g = t;
        }
        snowfall = precip * snow_share(air);
        // The open water evaporates.
        let sst = select(t, C.freezing, ice > 0.0);
        // The wind of the surface fluxes adds the speed of the synoptic
        // eddies.
        let e = eady[i];
        let rate = C.sea_exchange * sqrt(dot(u, u) + e * e + C.gust2) * (1.0 - a);
        let col = column_step(wt.x, saturation(sst).x, rate, precip, column);
        wt.x = col.x;
        work[i].evap = col.y;
    } else {
        var tg = st.g + (w.gr - w.gf * delta) / w.ga;
        let ta = t - C.lapse * tr.height;
        let ts = screen(ta, tg);
        var melted = 0.0;
        var spill = 0.0;
        // The high bands have less water above them.
        let bands = exp(-(tr.band_height - tr.height) / C.humidity_depth);
        let shares = bands / (0.25 * (bands.x + bands.y + bands.z + bands.w));
        for (var k = 0u; k < 4u; k++) {
            let dz = tr.band_height[k] - tr.height;
            let band = ta - C.lapse * dz + (ts - ta) * exp(-max(dz, 0.0) / C.surface_layer);
            let share = snow_share(band) * shares[k];
            let fresh = snow[k] + C.dt * precip * share;
            // Snow melts by its positive degree days, and ice only by the
            // surplus of the ground.
            let melt = select(min(C.dt * C.degree_day * positive_degrees(band), fresh), 0.0, snow[k] > C.max_snow);
            let left = fresh - melt;
            // Ice above the most that a band keeps flows away.
            spill += max(left - C.max_land_ice, 0.0) / 4.0;
            snow[k] = min(left, C.max_land_ice);
            melted += melt / 4.0;
            snowfall += precip * share / 4.0;
        }
        tg -= melted * C.fusion / C.land_capacity;
        // The ground under the snow and ice cover of each band stays at the
        // melting point, and its surplus melts the snow and the ice.
        if tg > C.melting {
            let heat = C.land_capacity * (tg - C.melting) / C.fusion;
            var taken = 0.0;
            for (var k = 0u; k < 4u; k++) {
                let m = min(snow_cover(snow[k], tr.band_relief[k]) * heat, snow[k]);
                snow[k] -= m;
                taken += m / 4.0;
            }
            tg -= taken * C.fusion / C.land_capacity;
            melted += taken;
        }
        g = tg;
        // The soil gives water to the air, at most the water that it holds,
        // and the bucket runs off above its capacity.
        let soil = wt.y;
        let inflow = C.dt * (precip - snowfall) + melted + spill;
        let rate = C.ground_evaporation * wetness(soil) / tr.slope.w;
        let q = wt.x;
        // The ground meets the humidity at its height, `f q`.
        let f = height_share(tr.height);
        var col = column_step(q, saturation(tg).x / f, rate * f, precip, column);
        // At most the equilibrium evaporation of the light of the ground,
        // and at most the water of the soil.
        let most = work[i].most;
        if col.y > most || C.dt * col.y > soil + inflow {
            col.y = min(most, (soil + inflow) / C.dt);
            col.x = q + C.dt * (col.y - precip) / column;
        }
        wt.x = max(col.x, 0.0);
        work[i].evap = col.y;
        let left = max(soil + inflow - C.dt * col.y, 0.0);
        let over = max(left - C.field_capacity, 0.0);
        wt.y = left - over;
        runoff = over / C.dt;
        // The leaves follow the soil water and the temperature, and the
        // canopy follows the leaves.
        let growing = clamp((ts - C.growing_cold) / (C.growing_warm - C.growing_cold), 0.0, 1.0);
        let goal = C.lai_max * growing * wetness(wt.y);
        wt.z += (goal - wt.z) * C.lai_relax;
        wt.w += (wt.z - wt.w) * C.canopy_relax;
    }
    state[i] = State(t, g, ice, a, snow);
    water[i] = wt;
    rain[i] = vec4(precip, rn.y, snowfall, runoff);
}

// The drift of the sea ice, as `ice_drift::Drift::step` and
// `ice_drift::settle` of the CPU. Each kernel reads what the kernel before
// wrote at the neighbors.

// The share of the area of cell `i` that crosses its edge `k` toward the
// neighbor `j` in the step. The cell with the smaller index gives the flux
// of an edge, and the other cell takes it with the opposite sign, so the
// two sides never both send.
fn drift_moved(i: u32, k: u32, j: u32) -> f32 {
    if terrain[i].land != 0u || terrain[j].land != 0u {
        return 0.0;
    }
    let v = 0.5 * (drift[i].v + drift[j].v);
    if i < j {
        let f = faces[i][k];
        return dot(v, f.xyz) * f.w * C.dt;
    }
    let b = (terrain[i].back >> (2u * k)) & 3u;
    let f = faces[j][b];
    return -dot(v, f.xyz) * f.w * C.dt * terrain[j].area / terrain[i].area;
}

// The velocity of the ice of each cell, and its ice at the start.
@compute @workgroup_size(64)
fn drift_velocity(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let tr = terrain[i];
    var v = vec3<f32>(0.0);
    if tr.land == 0u {
        let r = vec3(tr.cos_lat * cos(tr.lon), tr.cos_lat * sin(tr.lon), tr.sin_lat);
        let w = wind_v[i].xyz;
        // The turn is to the right in the north.
        let phi = select(C.drift_angle, -C.drift_angle, r.z >= 0.0);
        v = C.drift_factor * (cos(phi) * w + sin(phi) * cross(r, w));
    }
    let st = state[i];
    var old = vec4(0.0, 0.0, 0.0, st.g);
    if st.ice > 0.0 {
        old = vec4(st.ice, st.frac, st.frac * st.snow.x, st.g);
    }
    drift[i] = DriftCell(v, 1.0, old, 0.0, 0.0, 0.0, 0.0);
}

// The outflow of each cell, as a share of its content, at most 1.
@compute @workgroup_size(64)
fn drift_limit(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let e = edges[i];
    var out = 0.0;
    for (var k = 0u; k < 4u; k++) {
        out += max(drift_moved(i, k, e.n[k]), 0.0);
    }
    drift[i].limit = select(1.0, 1.0 / out, out > 1.0);
}

// The share of the inflow that each cell has room for, from the take of
// the pass before at the neighbors. The passes alternate between the two
// slots, and the last pass writes `take`.
fn drift_room(i: u32, b_to_a: bool) -> f32 {
    let e = edges[i];
    let a = drift[i].old.y;
    var out = 0.0;
    var inflow = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        let m = drift_moved(i, k, j);
        if m > 0.0 {
            let take = select(drift[j].take, drift[j].take_b, b_to_a);
            out += m * drift[i].limit * a * take;
        } else {
            inflow += -m * drift[j].limit * drift[j].old.y;
        }
    }
    let room = max(C.max_ice_fraction - a + out, 0.0);
    return select(1.0, room / inflow, inflow > room);
}

@compute @workgroup_size(64)
fn drift_take(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    drift[i].take = drift_room(i, true);
}

@compute @workgroup_size(64)
fn drift_take_b(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    drift[i].take_b = drift_room(i, false);
}

// The new ice of each sea cell. Ice that drifts into open water takes the
// heat of the water, first for the snow and then for the ice, and melts at
// once if the heat is enough. A cell that the ice leaves mixes its air with
// the water under the ice.
@compute @workgroup_size(64)
fn drift_apply(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || terrain[i].land != 0u {
        return;
    }
    // A cell with a value that is not finite keeps its state for the check
    // of the run.
    let st = state[i];
    if bad(st.ice) || bad(st.frac) || bad(st.snow.x) || bad(st.g) {
        return;
    }
    let own = drift[i].old;
    var vol = own.x;
    var cover = own.y;
    var snow_mass = own.z;
    var heat = 0.0;
    var stay = cover;
    let e = edges[i];
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        let m = drift_moved(i, k, j);
        if m > 0.0 {
            let w = -m * drift[i].limit * drift[j].take;
            vol += w * own.x;
            cover += w * own.y;
            snow_mass += w * own.z;
            stay += w * own.y;
        } else {
            let c = drift[j].old;
            let w = -m * drift[j].limit * drift[i].take;
            vol += w * c.x;
            cover += w * c.y;
            snow_mass += w * c.z;
            heat += w * c.y * c.w;
        }
    }
    let frozen = own.x > 0.0;
    let capacity = C.air_capacity + C.ocean_capacity;
    let t = state[i].t;
    if vol <= 0.0 {
        state[i].ice = 0.0;
        state[i].frac = 0.0;
        state[i].snow.x = 0.0;
        if frozen {
            state[i].t = (C.air_capacity * t + C.ocean_capacity * C.freezing) / capacity;
        }
        return;
    }
    // Rounding can leave a little ice with no cover. The ice stays, under
    // the smallest share.
    let a1 = select(1e-3, min(cover, C.max_ice_fraction), cover > 0.0);
    let h = vol;
    // `max` can drop a NaN, and the comparison keeps it.
    let mass = select(snow_mass, 0.0, snow_mass < 0.0);
    state[i].g = select(own.w, (max(stay, 0.0) * own.w + heat) / cover, cover > 0.0);
    let warmth = capacity * (t - C.freezing);
    if !frozen && warmth > 0.0 {
        let latent = C.ice_density * C.fusion;
        let need = h * latent + mass * C.fusion;
        if warmth >= need {
            state[i].ice = 0.0;
            state[i].frac = 0.0;
            state[i].snow.x = 0.0;
            state[i].t = C.freezing + (warmth - need) / capacity;
            return;
        }
        let on_snow = min(warmth, mass * C.fusion);
        let melt = (warmth - on_snow) / latent;
        let a2 = max(a1 - a1 / (2.0 * h) * melt, 1e-3);
        state[i].ice = h - melt;
        state[i].frac = a2;
        state[i].snow.x = (mass - on_snow / C.fusion) / a2;
        state[i].t = C.freezing;
        return;
    }
    state[i].ice = h;
    state[i].frac = a1;
    state[i].snow.x = mass / a1;
}

fn water_of(j: u32) -> u32 {
    if terrain[j].land != 0u {
        return LAND;
    }
    return select(OPEN, FROZEN, state[j].ice > 0.0);
}

// The diagonal of the diffusion of the open water and its residual at the
// temperature of the step, the start of a solve for the change of each
// open cell.
@compute @workgroup_size(64)
fn ocean_build(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let water = water_of(i);
    var cell = OceanCell(1.0, 0.0, 0.0, 0.0, water, 0.0, state[i].t, deep[i]);
    if water == OPEN {
        let t = state[i].t;
        var diag = terrain[i].area * (C.air_capacity + C.ocean_capacity) / C.dt;
        var r = 0.0;
        let e = edges[i];
        for (var k = 0u; k < 4u; k++) {
            let j = e.n[k];
            let other = water_of(j);
            let kw = C.ocean_k * e.kw[k];
            if other == OPEN {
                diag += kw;
                r += kw * (state[j].t - t);
            } else if other == FROZEN {
                diag += kw;
                r += kw * (C.freezing - t);
            }
        }
        cell.diag = diag;
        cell.r = r;
        cell.d = r / diag;
    }
    ocean[i] = cell;
}

// One step of the Chebyshev iteration: x += d and r −= M d.
@compute @workgroup_size(64)
fn ocean_advance(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != OPEN {
        return;
    }
    let e = edges[i];
    var md = ocean[i].diag * ocean[i].d;
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        if ocean[j].water == OPEN {
            md -= C.ocean_k * e.kw[k] * ocean[j].d;
        }
    }
    ocean[i].x += ocean[i].d;
    ocean[i].r -= md;
}

// The next direction of the Chebyshev iteration.
@compute @workgroup_size(64)
fn ocean_direction(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != OPEN {
        return;
    }
    let c = ocean[i];
    ocean[i].d = O.c1 * c.d + O.c2 * c.r / c.diag;
}

// Adds the change of the diffusion to each open cell.
@compute @workgroup_size(64)
fn ocean_apply(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != OPEN {
        return;
    }
    state[i].t += ocean[i].x;
}

// The heat that the diffusion brings to each frozen cell from the open
// water after it, in W/m², in `r`.
@compute @workgroup_size(64)
fn ocean_frozen(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != FROZEN {
        return;
    }
    let e = edges[i];
    var sum = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        if ocean[j].water == OPEN {
            sum += C.ocean_k * e.kw[k] * (state[j].t - C.freezing);
        }
    }
    ocean[i].r = sum / terrain[i].area;
}

// Keeps the temperature of each open cell before a sub-step of the
// advection in `x`, and the deep temperature of each sea cell in `old_deep`.
@compute @workgroup_size(64)
fn advect_copy(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water == LAND {
        return;
    }
    ocean[i].old_deep = deep[i];
    if ocean[i].water == OPEN {
        ocean[i].x = state[i].t;
    }
}

// The share of its rates that a cell with the sum `stability` of its rates
// keeps in a sub-step, so its outflow takes at most all of its water.
fn shrink(stability: f32) -> f32 {
    let sum = stability * A.h;
    return select(1.0, 1.0 / sum, sum > 1.0);
}

// The temperature of the surface layer of a sea cell at the start of a
// sub-step.
fn own_t(i: u32) -> f32 {
    return select(C.freezing, ocean[i].x, ocean[i].water == OPEN);
}

// The warm share of the upwelling of each part of the equatorial band, in
// one workgroup for each part: the mean of `w (T − T_d)` over the
// upwelling of the part.
@compute @workgroup_size(256)
fn ocean_payback(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(local_invocation_index) li: u32,
) {
    let p = wg.x;
    var sum = vec4(0.0);
    for (var e = part_start[p] + li; e < part_start[p + 1u]; e += 256u) {
        let i = part_cells[e];
        let c = circ[i];
        let up = terrain[i].area * max(c.x, 0.0) * shrink(c.y);
        sum += vec4(up * c.z * (own_t(i) - ocean[i].old_deep), up, 0.0, 0.0);
    }
    red4[li] = sum;
    for (var s = 128u; s > 0u; s >>= 1u) {
        workgroupBarrier();
        if li < s {
            red4[li] += red4[li + s];
        }
    }
    if li == 0u {
        payback[p] = select(0.0, red4[0].x / red4[0].y, red4[0].y > 0.0);
    }
}

// One sub-step of the flux form of the advection of the surface and the
// deep layer by the currents, as `Circulation::flux_step`. Each edge takes
// the smaller shrink of its two cells. The heat that flows into a frozen
// cell adds to its `r`, in W/m².
@compute @workgroup_size(64)
fn advect(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let water = ocean[i].water;
    if water == LAND {
        return;
    }
    let e = edges[i];
    let c = circ[i];
    let f = shrink(c.y);
    let t_i = own_t(i);
    let d_i = ocean[i].old_deep;
    let ft = flux_top[i];
    let fd = flux_deep[i];
    var top = 0.0;
    var bottom = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        if ocean[j].water == LAND {
            continue;
        }
        let g = min(f, shrink(circ[j].y));
        let a = ft[k] * g;
        top -= a * select(own_t(j), t_i, a > 0.0);
        let b = fd[k] * g;
        bottom -= b * select(ocean[j].old_deep, d_i, b > 0.0);
    }
    let rise = c.x * f;
    if rise > 0.0 {
        // The share w of the upwelled water is warm water from above the
        // thermocline, paid back by the upwelling of its part of the band.
        top += rise * (d_i + c.z * (t_i - d_i));
        if c.w >= 0.0 {
            top -= rise * payback[u32(c.w)];
        }
        bottom -= rise * d_i;
    } else {
        top += rise * t_i;
        bottom -= rise * t_i;
    }
    let capacity = C.air_capacity + C.ocean_capacity;
    deep[i] = d_i + A.h * C.ocean_capacity / A.deep_capacity * bottom;
    let sum = C.ocean_capacity / capacity * top;
    if water == OPEN {
        state[i].t = t_i + A.h * sum;
    } else {
        ocean[i].r += sum * capacity * A.share;
    }
}

// The heat that reaches a cell under ice by the diffusion, the currents,
// and a deep layer warmer than the freezing point melts the ice from below.
@compute @workgroup_size(64)
fn ocean_melt(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != FROZEN {
        return;
    }
    let heat = ocean[i].r;
    let latent = C.ice_density * C.fusion;
    let capacity = C.air_capacity + C.ocean_capacity;
    let melt = C.dt * heat / latent;
    let ice = state[i].ice;
    if melt >= ice {
        state[i].ice = 0.0;
        state[i].frac = zero_or_bad(state[i].frac);
        state[i].t = C.freezing + (melt - ice) * latent / capacity;
    } else {
        let a = state[i].frac;
        state[i].frac = at_least(a - a / (2.0 * ice) * melt, 1e-3);
        state[i].ice = ice - melt;
    }
}

// Mixes a deep layer that is warmer than the open water above it into it
// (the convective adjustment of Codron 2012, Sect. 2.3). A deep layer
// warmer than the freezing point under ice gives its heat to the ice.
@compute @workgroup_size(64)
fn ocean_mix(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    if ocean[i].water == FROZEN && deep[i] > C.freezing {
        ocean[i].r += A.deep_capacity * (deep[i] - C.freezing) / C.dt;
        deep[i] = C.freezing;
    }
    if ocean[i].water != OPEN {
        return;
    }
    let t = state[i].t;
    let d = deep[i];
    if d > t {
        let capacity = C.air_capacity + C.ocean_capacity;
        let mixed = (capacity * t + A.deep_capacity * d) / (capacity + A.deep_capacity);
        state[i].t = mixed;
        deep[i] = mixed;
    }
}

// The partial sums of the heat that the transport of the ocean made in the
// step: the change of the heat of the sea, the heat that went to the
// frozen cells times the step, and the heat capacity of the open water.
@compute @workgroup_size(256)
fn ocean_fix_sums(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lid: u32, @builtin(workgroup_id) group: vec3<u32>) {
    let i = id.x;
    var sums = vec4(0.0);
    if i < C.count {
        let cell = ocean[i];
        let a = terrain[i].area;
        let capacity = C.air_capacity + C.ocean_capacity;
        if cell.water != LAND {
            sums.x = a * A.deep_capacity * (deep[i] - cell.deep_before);
        }
        if cell.water == OPEN {
            sums.x += a * capacity * (state[i].t - cell.before);
            sums.z = a * capacity;
        } else if cell.water == FROZEN {
            sums.y = a * cell.r * C.dt;
        }
    }
    red4[lid] = sums;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            red4[lid] += red4[lid + s];
        }
        workgroupBarrier();
    }
    if lid == 0u {
        partials[group.x * 3u] = red4[0].x;
        partials[group.x * 3u + 1u] = red4[0].y;
        partials[group.x * 3u + 2u] = red4[0].z;
    }
}

// The change of the temperature of the open water that takes back the heat
// that the transport made, the same in each cell (the global energy fixer
// of CAM, Neale et al. 2010).
@compute @workgroup_size(256)
fn ocean_fix_total(@builtin(local_invocation_index) lid: u32) {
    let groups = (C.count + 255u) / 256u;
    var sums = vec4(0.0);
    for (var g = lid; g < groups; g += 256u) {
        sums += vec4(partials[g * 3u], partials[g * 3u + 1u], partials[g * 3u + 2u], 0.0);
    }
    red4[lid] = sums;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            red4[lid] += red4[lid + s];
        }
        workgroupBarrier();
    }
    if lid == 0u {
        let t = red4[0];
        globals.ocean_fix = select(0.0, (t.x + t.y) / t.z, t.z > 0.0);
    }
}

@compute @workgroup_size(64)
fn ocean_fix_apply(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != OPEN {
        return;
    }
    state[i].t -= globals.ocean_fix;
}

// Takes back the evaporation of the open sea above the equilibrium
// evaporation of the energy of its surface: the light that it absorbs and
// the heat that the currents brought to or took from the cell in the step.
@compute @workgroup_size(64)
fn bound_sea(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || terrain[i].land != 0u || state[i].ice > 0.0 {
        return;
    }
    let t = state[i].t;
    // The energy A = Rn − G of Priestley and Taylor (1972): the heat that
    // the transport brings, and the heat that a mixed layer that cools in
    // the step gives.
    let capacity = C.air_capacity + C.ocean_capacity;
    let gain = capacity * (t - ocean[i].before) / C.dt;
    let given = max(capacity * (work[i].t_start - t) / C.dt, 0.0);
    let most = equilibrium(t, work[i].light + gain + given);
    let excess = work[i].evap - most;
    if excess > 0.0 {
        let column = C.column * terrain[i].slope.w;
        water[i].x = max(water[i].x - C.dt * excess / column, 0.0);
        work[i].evap = most;
    }
}

// The inflow into each cell from the outflow of its neighbors, and the
// share of its humidity that it keeps in a sub-step.
@compute @workgroup_size(64)
fn humid_inflow(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let e = edges[i];
    let tr = terrain[i];
    let own = tr.area * tr.slope.w;
    var rate = vec4(0.0);
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        let back = (tr.back >> (2u * k)) & 3u;
        rate[k] = outflow[j][back] * terrain[j].area * terrain[j].slope.w / own;
    }
    inflow[i] = rate;
    let out = outflow[i];
    keep[i] = 1.0 - A.hq * (out.x + out.y + out.z + out.w);
}

// Copies the humidity of each cell to `q_dst`, the start of the advection,
// and to `supply`, for the convergence.
@compute @workgroup_size(64)
fn humid_load(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    q_dst[i] = water[i].x;
    supply[i] = water[i].x;
}

// One upwind sub-step of the advection of the humidity, in flux form.
@compute @workgroup_size(64)
fn humid_advect(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let n = edges[i].n;
    let rate = inflow[i];
    let gain = rate.x * q_src[n.x] + rate.y * q_src[n.y] + rate.z * q_src[n.z] + rate.w * q_src[n.w];
    q_dst[i] = q_src[i] * keep[i] + A.hq * gain;
}

// One explicit sub-step of the diffusion of the vapor in flux form, with
// the moist eddy diffusivity of its shape at the midpoint of each edge.
@compute @workgroup_size(64)
fn humid_vapor(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let n = edges[i].n;
    let v = vapor[i];
    let own = q_src[i];
    var d = 0.0;
    for (var e = 0u; e < 4u; e++) {
        let k = v.k[e];
        let lo = VU.shape[k / 4u][k % 4u];
        let hi = VU.shape[(k + 1u) / 4u][(k + 1u) % 4u];
        let rate = v.rate[e] * ((1.0 - v.w[e]) * lo + v.w[e] * hi);
        d += rate * (q_src[n[e]] - own);
    }
    q_dst[i] = own + VU.h * d;
}

var<workgroup> red_w: array<vec2<f32>, 256>;

// The humidity after the diffusion, at least 0, and the partial sums of
// the water of the air before and after the bound, `Σ A m q`.
@compute @workgroup_size(256)
fn humid_apply(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lid: u32, @builtin(workgroup_id) group: vec3<u32>) {
    let i = id.x;
    var sums = vec2(0.0);
    if i < C.count {
        let q = q_src[i];
        let next = max(q, 0.0);
        water[i].x = next;
        let tr = terrain[i];
        sums = tr.area * tr.slope.w * vec2(q, next);
    }
    red_w[lid] = sums;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            red_w[lid] += red_w[lid + s];
        }
        workgroupBarrier();
    }
    if lid == 0u {
        partials[group.x * 2u] = red_w[0].x;
        partials[group.x * 2u + 1u] = red_w[0].y;
    }
}

// The factor that keeps the water of the air in the diffusion.
@compute @workgroup_size(256)
fn humid_total(@builtin(local_invocation_index) lid: u32) {
    let groups = (C.count + 255u) / 256u;
    var sums = vec2(0.0);
    for (var g = lid; g < groups; g += 256u) {
        sums += vec2(partials[g * 2u], partials[g * 2u + 1u]);
    }
    red_w[lid] = sums;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            red_w[lid] += red_w[lid + s];
        }
        workgroupBarrier();
    }
    if lid == 0u {
        globals.fix = select(1.0, red_w[0].x / red_w[0].y, red_w[0].y > 0.0);
    }
}

// Keeps the water of the air in the diffusion.
@compute @workgroup_size(64)
fn humid_scale(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    water[i].x *= globals.fix;
}

// The convergence of the transport and the evaporation of each column, in
// kg/(m² s).
@compute @workgroup_size(64)
fn humid_conv(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let column = C.column * terrain[i].slope.w;
    conv_dst[i] = C.convergence_factor * column * (water[i].x - supply[i]) / C.dt;
}

// A conservative pass of the smoothing of the convergence between
// neighbors.
@compute @workgroup_size(64)
fn conv_smooth(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let n = edges[i].n;
    let a = terrain[i].area;
    let own = conv_src[i];
    var d = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let j = n[k];
        d += CONVERGENCE_SMOOTH_WEIGHT * min(a, terrain[j].area) / a * (conv_src[j] - own);
    }
    conv_dst[i] = own + d;
}

// The water that enters each column in the next step, `C + E`. Of the
// evaporation of a land cell with no convergence, only the share that falls
// in the cell counts, the recycling ratio E L / (E L + 2 F) of Trenberth
// (1999), by the share of the weak temperature gradient.
@compute @workgroup_size(64)
fn humid_supply(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let tr = terrain[i];
    let c = conv_src[i];
    let e = work[i].evap;
    var share = 1.0;
    if tr.land != 0u && c <= 0.0 {
        let u = wind_v[i].xyz;
        let flux = max(water[i].x, 0.0) * C.column * tr.slope.w * sqrt(dot(u, u));
        let el = max(e, 0.0) * tr.rain.z;
        if el > 0.0 {
            share = el / (el + 2.0 * flux);
        }
    }
    let w = tr.rain.y;
    supply[i] = c + (w * share + (1.0 - w)) * e;
}


fn bad(v: f32) -> bool {
    return (bitcast<u32>(v) & 0x7f800000u) == 0x7f800000u;
}

// Adds the outputs of each cell other than the pressure and the wind to
// the sums of the month. On the last step of a month, it also marks a
// state that is not finite, a temperature at or below 0 K, or water below
// 0: one bit for each value, and the last such cell plus 1.
@compute @workgroup_size(64)
fn output(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let st = state[i];
    let tr = terrain[i];
    let n = C.count;
    sums[i] += surface_air(st, tr) - 273.15;
    sums[n + i] += cover(st, tr);
    var sst = 0.0;
    if tr.land == 0u {
        sst = select(st.t, C.freezing, st.ice > 0.0) - 273.15;
    }
    sums[5u * n + i] += sst;
    let wt = water[i];
    let rn = rain[i];
    var vegetation = 0.0;
    if tr.land != 0u {
        vegetation = 1.0 - exp(-C.light_extinction * wt.z);
    }
    // The humidity 2 m above the ground has the profile of the surface
    // layer of the screen temperature: the share 1 − w of the surface
    // humidity `q + E r_a / ρ_a`, with `r_a = ρ_a c_p / k_g`.
    var screen_q = 0.0;
    let evap = work[i].evap;
    if tr.land != 0u && evap > 0.0 {
        screen_q = (1.0 - C.screen_weight) * evap * C.cp / C.ground_exchange;
    }
    sums[6u * n + i] += (wt.x * height_share(tr.height) + screen_q) * 1000.0;
    sums[7u * n + i] += rn.y;
    sums[8u * n + i] += rn.x * C.day;
    sums[9u * n + i] += rn.z * C.day;
    sums[10u * n + i] += wt.y;
    sums[11u * n + i] += vegetation;
    sums[12u * n + i] += rn.w * C.day;
    if S.check != 0u {
        let s = st.snow;
        var bits = 0u;
        bits |= select(0u, 1u, bad(st.t));
        bits |= select(0u, 2u, !bad(st.t) && st.t <= 0.0);
        bits |= select(0u, 4u, bad(st.g));
        bits |= select(0u, 8u, bad(st.ice) || bad(st.frac));
        bits |= select(0u, 16u, bad(s.x) || bad(s.y) || bad(s.z) || bad(s.w));
        let water_bad = bad(wt.x) || bad(wt.y) || bad(wt.z) || bad(wt.w) || any(wt < vec4(0.0));
        bits |= select(0u, 32u, water_bad);
        if bits != 0u {
            atomicOr(&globals.health, bits);
            atomicMax(&globals.bad_cell, i + 1u);
        }
    }
}

// The temperature of the surface air at sea level, and the running mean of
// the rain of the step before that heats the damped mode.
@compute @workgroup_size(64)
fn air_tsl(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let tr = terrain[i];
    t_sl[i] = surface_air(state[i], tr) + C.lapse * tr.height;
    lh[i] += C.lh_a * (rain[i].x - lh[i]);
}

var<workgroup> part: array<f32, 256>;

// The weighted sum of the temperature in each band, in one workgroup for
// each band.
@compute @workgroup_size(256)
fn air_band_sums(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(local_invocation_index) li: u32,
) {
    let k = wg.x;
    var sum = 0.0;
    for (var e = band_start[k] + li; e < band_start[k + 1u]; e += 256u) {
        sum += band_wts[e] * t_sl[band_cells[e]];
    }
    part[li] = sum;
    for (var s = 128u; s > 0u; s >>= 1u) {
        workgroupBarrier();
        if li < s {
            part[li] += part[li + s];
        }
    }
    if li == 0u {
        air_in[k] = part[0];
    }
}

// The weight of a warm anomaly of cell `i` in the forcing of the damped
// mode: over land, the depth of the mixed layer, which reaches the lifting
// condensation level of 25 m (100 − RH%) (Lawrence 2005).
fn warm_weight(i: u32) -> f32 {
    let tr = terrain[i];
    if tr.land == 0u {
        return 1.0;
    }
    let q = water[i].x * height_share(tr.height);
    let t = t_sl[i] - C.lapse * tr.height;
    let rh = clamp(q / saturation(t).x, 0.0, 1.0);
    return clamp(2500.0 * (1.0 - rh) / C.lcl_reference, C.land_weight_min, C.land_weight_max);
}

// The mean over the model cells in each cell of the damped mode of the
// temperature with the equivalent temperature of the rain, and of the
// weight of a warm anomaly.
@compute @workgroup_size(64)
fn air_blocks(@builtin(global_invocation_id) id: vec3<u32>) {
    let d = id.x;
    let nd = AU.nd;
    if d >= 6u * nd * nd {
        return;
    }
    let face = d / (nd * nd);
    let x = d % nd;
    let y = d / nd % nd;
    var sum = 0.0;
    var warm = 0.0;
    var area = 0.0;
    for (var dy = 0u; dy < AU.ratio; dy++) {
        for (var dx = 0u; dx < AU.ratio; dx++) {
            let j = (face * AU.n + y * AU.ratio + dy) * AU.n + x * AU.ratio + dx;
            let a = terrain[j].area;
            sum += a * (t_sl[j] + C.lh_k * lh[j]);
            warm += a * warm_weight(j);
            area += a;
        }
    }
    air_in[AU.bands + d] = sum / area;
    air_in[AU.bands + 6u * nd * nd + d] = warm / area;
}

// The surface wind, the sea-level pressure, and the streamfunction of the
// lower layer of each cell: the zonal part from the bands, and the damped
// mode carried to the cell by the spline.
// Adds the pressure, in hPa less `p_s`, and the wind east and north to the
// sums of the month.
@compute @workgroup_size(64)
fn air_wind(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let tr = terrain[i];
    let n = AU.n;
    let c = vec3(tr.cos_lat * cos(tr.lon), tr.cos_lat * sin(tr.lon), tr.sin_lat);
    var mode = vec3(0.0);
    var pressure = 0.0;
    var psi = 0.0;
    if AU.direct != 0u {
        let a = air_coarse[2u * i];
        mode = a.xyz;
        pressure = a.w;
        psi = air_coarse[2u * i + 1u].x;
    } else {
        let face = i / (n * n);
        let x = i % n;
        let y = i / n % n;
        let wx = spline_axis[2u * x];
        let wy = spline_axis[2u * y];
        let fx = i32(spline_axis[2u * x + 1u].x);
        let fy = i32(spline_axis[2u * y + 1u].x);
        let w = AU.width;
        for (var dj = 0u; dj < 4u; dj++) {
            let row = u32(fy + i32(dj) + 1);
            for (var di = 0u; di < 4u; di++) {
                let col = u32(fx + i32(di) + 1);
                let cell = spline_cells[(face * w + row) * w + col];
                let a = air_coarse[2u * cell];
                let weight = wx[di] * wy[dj];
                mode += weight * a.xyz;
                pressure += weight * a.w;
                psi += weight * air_coarse[2u * cell + 1u].x;
            }
        }
        mode -= c * dot(mode, c);
    }
    var east = vec3(-c.y, c.x, 0.0);
    let len2 = dot(east, east);
    east = select(vec3(0.0, 1.0, 0.0), east / sqrt(len2), len2 > 1e-24);
    let north = cross(c, east);
    let cb = cell_band[i];
    let k = u32(cb.x);
    let zonal = (1.0 - cb.y) * air_bands[2u * k] + cb.y * air_bands[2u * k + 2u];
    // The zonal wind of the lower layer takes the factor of the wind at
    // 10 m. The north wind of the zonal model is already at 10 m.
    let factor = select(AU.surface, AU.surface_land, tr.land != 0u);
    let u = factor * zonal.x * east + zonal.y * north + mode;
    pressure += zonal.z;
    wind_v[i] = vec4(u, zonal.w + psi);
    sums[2u * C.count + i] += pressure / 100.0;
    sums[3u * C.count + i] += dot(u, east);
    sums[4u * C.count + i] += dot(u, north);
}

// The speed of the synoptic eddies of each cell, which the wind of the
// surface fluxes adds: the Eady growth rate 0.31 f (u1 − u2) / (N H) times
// the mixing length L, with N H / f = L_R and L / L_R = min(1, 1.6 |f| /
// f45), as `PreviewModel::step`.
@compute @workgroup_size(64)
fn eady_speed(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let tr = terrain[i];
    let cb = cell_band[i];
    let k = u32(cb.x);
    let u2 = (1.0 - cb.y) * air_bands[2u * k].x + cb.y * air_bands[2u * k + 2u].x;
    let u1 = (1.0 - cb.y) * air_bands[2u * k + 1u].x + cb.y * air_bands[2u * k + 3u].x;
    let f = 2.0 * C.omega * tr.sin_lat;
    let shear = max((u1 - u2) * sign(C.omega), 0.0);
    let ratio = min(1.6 * abs(f) / (SQRT_2 * abs(C.omega)), 1.0);
    eady[i] = 0.31 * shear * ratio;
}

// The sums of each rain band, in one workgroup for each band: the
// sea-level temperature weighted by area and by the rain of the step before
// in the first value of `rain`, the weight, the temperature weighted by
// area, and the area, then the moist static energy of air at the relative
// humidity of the low cloud weighted by area.
@compute @workgroup_size(256)
fn rain_bands(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(local_invocation_index) li: u32,
) {
    let k = wg.x;
    var sum = vec4(0.0);
    var h = 0.0;
    for (var e = rain_start[k] + li; e < rain_start[k + 1u]; e += 256u) {
        let i = rain_cells[e];
        let a = rain_wts[e].x;
        let t = state[i].t;
        let w = a * rain[i].x;
        sum += vec4(w * t, w, a * t, a);
        h += a * (C.cp * t + C.lv * C.eis_humidity * saturation(t).x);
    }
    red4[li] = sum;
    red_l[li] = h;
    for (var s = 128u; s > 0u; s >>= 1u) {
        workgroupBarrier();
        if li < s {
            red4[li] += red4[li + s];
            red_l[li] += red_l[li + s];
        }
    }
    if li == 0u {
        rain_sums[2u * k] = red4[0];
        rain_sums[2u * k + 1u] = vec4(red_l[0], 0.0, 0.0, 0.0);
    }
}

// The sea-level temperature of the rain of each rain band, from the sums of
// the rain bands within the equatorial deformation radius, and the moist
// static energy of its warm sector above the mean, half the standard
// deviation of a mixing length times the meridional gradient of the band
// means (Juckes 2000; Frierson et al. 2006), in one workgroup for each
// band. With no rain, the mean is weighted by area.
@compute @workgroup_size(256)
fn rain_mix(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(local_invocation_index) li: u32,
) {
    let k = wg.x;
    var sum = vec4(0.0);
    if li < RAIN_BANDS {
        sum = rain_kernel[k * RAIN_BANDS + li] * rain_sums[2u * li];
    }
    red4[li] = sum;
    for (var s = 128u; s > 0u; s >>= 1u) {
        workgroupBarrier();
        if li < s {
            red4[li] += red4[li + s];
        }
    }
    if li == 0u {
        let total = red4[0];
        let mean = select(total.z / total.w, total.x / total.y, total.y > 0.0);
        let lo = select(k - 1u, 0u, k == 0u);
        let hi = min(k + 1u, RAIN_BANDS - 1u);
        let a_lo = rain_sums[2u * lo].w;
        let a_hi = rain_sums[2u * hi].w;
        var warm = 0.0;
        if a_lo > 0.0 && a_hi > 0.0 && hi > lo {
            let h_lo = rain_sums[2u * lo + 1u].x / max(a_lo, 1e-30);
            let h_hi = rain_sums[2u * hi + 1u].x / max(a_hi, 1e-30);
            warm = C.warm_factor * abs(h_hi - h_lo) / f32(hi - lo);
        }
        band_out[k] = vec2(mean, warm);
    }
}

// The wind of cell `i` at the midpoint of its edge `k`, from its
// least-squares gradient.
fn wind_at_edge(i: u32, k: u32) -> vec3<f32> {
    let u = wind_v[i].xyz;
    let n = edges[i].n;
    let w = faces[i][4u + k];
    return u + w.x * (wind_v[n.x].xyz - u) + w.y * (wind_v[n.y].xyz - u)
        + w.z * (wind_v[n.z].xyz - u) + w.w * (wind_v[n.w].xyz - u);
}

// The rates of the transport of the humidity from the wind of the step, and
// the vertical speed at the top of the boundary layer and the upslope wind
// of each cell in the second and the third value of `rain`. The outflow of
// a cell in a sub-step takes at most all of its water.
@compute @workgroup_size(64)
fn prepare(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let u = wind_v[i].xyz;
    let e = edges[i];
    let f = faces[i];
    let tr = terrain[i];
    var divergence = 0.0;
    var out = vec4(0.0);
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        let b = (tr.back >> (2u * k)) & 3u;
        let speed = dot(0.5 * (wind_at_edge(i, k) + wind_at_edge(j, b)), f[k].xyz);
        divergence += speed * f[k].w;
        // The air above both cells crosses the edge.
        let over = min(tr.slope.w, terrain[e.n[k]].slope.w) / tr.slope.w;
        out[k] = C.transport * over * max(speed, 0.0) * f[k].w;
    }
    let sum = out.x + out.y + out.z + out.w;
    if sum * A.hq > 1.0 {
        out /= sum * A.hq;
    }
    outflow[i] = out;
    let up = dot(u, tr.slope.xyz);
    let rise = up - C.boundary_layer * divergence;
    rain[i] = vec4(0.0, rise, up, 0.0);
}

// The saturation specific humidity and its derivative at `t_in` and the
// pressure `p`, in Pa, as `saturation`.
fn saturation_at(t_in: f32, p: f32) -> vec2<f32> {
    let t = max(t_in, 100.0);
    let es = 611.2 * exp(17.67 * (t - 273.15) / (t - 29.65));
    let q = min(0.622 * es / p, 1.0);
    return vec2(q, q * 17.67 * 243.5 / ((t - 29.65) * (t - 29.65)));
}

// The temperature of air at the relative humidity `rh` with the moist
// static energy `h`, by Newton's method from `t`.
fn moist_temperature(t: f32, rh: f32, h: f32) -> f32 {
    var x = t;
    for (var k = 0u; k < 6u; k++) {
        let s = saturation(x);
        x -= (C.cp * x + C.lv * rh * s.x - h) / (C.cp + C.lv * rh * s.y);
    }
    return x;
}

// The temperature at 700 hPa, or at the surface pressure if it is lower,
// of the moist pseudo-adiabat of saturated air at `t0`.
fn t_700(t0: f32) -> f32 {
    let top = min(70000.0, C.ps);
    let dp = (top - C.ps) / 12.0;
    var t = t0;
    var p = C.ps;
    for (var k = 0u; k < 12u; k++) {
        let q = saturation_at(t, p).x;
        let slope = (C.gas_constant * t + C.lv * q) / (p * (C.cp + C.lv * C.lv * q * 0.622 / (C.gas_constant * t * t)));
        t += slope * dp;
        p += dp;
    }
    return t;
}

// The low cloud of the sea of the estimated inversion strength of Wood and
// Bretherton (2006), as `PreviewModel::start_water`: the free air at 700
// hPa on the moist adiabat of air at a relative humidity, from the air of
// the warm sector blended with the band temperature `band` by the share
// `w`, over the surface air at `t` with the relative humidity `rh0`.
fn eis_cloud(t: f32, band: f32, w: f32, warm: f32, rh0: f32) -> f32 {
    let rh = C.eis_humidity;
    let local = moist_temperature(t, rh, C.cp * t + C.lv * rh * saturation(t).x + warm);
    let t0 = w * band + (1.0 - w) * local;
    let start = moist_temperature(t0, 1.0, C.cp * t0 + C.lv * rh * saturation(t0).x);
    let ra = C.gas_constant;
    let top = min(70000.0, C.ps);
    let t700 = t_700(start);
    let lts = t700 * pow(100000.0 / top, ra / C.cp) - t * pow(100000.0 / C.ps, ra / C.cp);
    let g = C.gravity;
    let z700 = ra * t / g * log(C.ps / top);
    let lcl = LCL_PER_K_M * (100.0 - 100.0 * rh0) / 5.0;
    let tm = 0.5 * (t + t700);
    let qm = saturation_at(tm, 85000.0).x;
    let rv = ra / 0.622;
    let gamma = g / C.cp * (1.0 - (1.0 + C.lv * qm / (ra * tm)) / (1.0 + C.lv * C.lv * qm / (C.cp * rv * tm * tm)));
    let eis = lts - gamma * max(z700 - lcl, 0.0);
    return clamp(0.14 + 0.060 * eis, 0.0, C.eis_low_max);
}

// The precipitation, the cloud cover, and the kind of the cloud of each
// cell: 0 humidity, 1 convection, 2 stability. The rain comes from the
// free troposphere. Near the equator, its saturation takes the temperature
// of the rain of the band of the cell. The cloud keeps the temperature of
// the cell.
@compute @workgroup_size(64)
fn rain_cell(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let tr = terrain[i];
    let land = tr.land != 0u;
    let t = state[i].t;
    let q = water[i].x * height_share(tr.height);
    let w = tr.rain.y;
    let bo = band_out[u32(tr.rain.x)];
    let lift = C.lapse * tr.height;
    let s = saturation(w * bo.x + (1.0 - w) * t - lift);
    let qs_cloud = saturation(t - lift).x;
    let rn = rain[i];
    let qs = lifted_saturation(s, rn.z);
    // The air rises dry-adiabatically by `rain_lift_m` for the relative
    // humidity of the rain.
    let qs_top = qs * exp(-s.y / qs * C.rain_cooling);
    let p = precipitation(q, qs, qs_top, supply[i], land, C.column * tr.slope.w);
    var cloud = cloud_cover(q / qs_cloud, rn.y, p);
    var kind = select(0.0, 1.0, convective_cloud(p) >= cloud && p > 0.0);
    if !land {
        let low = eis_cloud(t, bo.x, w, bo.y, clamp(q / qs_cloud, 0.0, 1.0));
        if low > cloud {
            kind = 2.0;
        }
        cloud = max(cloud, low);
    }
    rain[i] = vec4(p, cloud, kind, 0.0);
}

// The infrared that the anvils of the step before give to the air of each
// rain band in the fourth value of `rain`, in one workgroup for each band:
// each band gives its sum to the bands within the deformation radius, in
// proportion to their area and the kernel, so the heating is conserved.
@compute @workgroup_size(256)
fn cre_spread(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(local_invocation_index) li: u32,
) {
    let k = wg.x;
    var sum = 0.0;
    if li < RAIN_BANDS {
        sum = cre[li] * rain_kernel[k * RAIN_BANDS + li] * cre[RAIN_BANDS + li];
    }
    part[li] = sum;
    for (var s = 128u; s > 0u; s >>= 1u) {
        workgroupBarrier();
        if li < s {
            part[li] += part[li + s];
        }
    }
    workgroupBarrier();
    let spread = part[0];
    for (var e = rain_start[k] + li; e < rain_start[k + 1u]; e += 256u) {
        rain[rain_cells[e]].w = spread;
    }
}

// The sum of the infrared of the anvils of each rain band in the step, in
// one workgroup for each band.
@compute @workgroup_size(256)
fn cre_sums(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(local_invocation_index) li: u32,
) {
    let k = wg.x;
    var sum = 0.0;
    for (var e = rain_start[k] + li; e < rain_start[k + 1u]; e += 256u) {
        sum += work[rain_cells[e]].cre;
    }
    part[li] = sum;
    for (var s = 128u; s > 0u; s >>= 1u) {
        workgroupBarrier();
        if li < s {
            part[li] += part[li + s];
        }
    }
    if li == 0u {
        cre[k] = part[0];
    }
}

// The transport of the heat of the columns by the rotational part of the
// wind of the lower layer, as `isotherm_sim::advection::Advection` does it.

// The most bands of the fit.
const MAX_FIT_BANDS: u32 = 90u;

struct HeatU {
    // The sub-step times the heat capacity of the moving air over the
    // square of the radius, in J s/(m⁴ K).
    k: f32,
    // The number of bands of the fit.
    bands: u32,
    pad0: u32,
    pad1: u32,
}

// The cells that meet at each corner of a cell, in increasing order, with
// `0xffffffff` after the last one, the corners at the end and the start of
// each edge, 4 bits for each edge, and the first band of the fit and the
// weight of the second.
struct HeatTable {
    corner: array<vec4<u32>, 4>,
    ends: u32,
    band: u32,
    weight: f32,
    pad: u32,
}

// The flux of each edge out of the cell, in m²/s, the heat capacity of the
// cell, in J/(m² K), the share of its heat that leaves per unit flux in a
// sub-step, its temperature at the start, and the change of its heat, in
// J/m².
struct HeatCell {
    flux: vec4<f32>,
    capacity: f32,
    scale: f32,
    start: f32,
    change: f32,
}

@group(0) @binding(49) var<uniform> HU: HeatU;
@group(0) @binding(50) var<storage, read> heat_table: array<HeatTable>;
@group(0) @binding(51) var<storage, read_write> heat: array<HeatCell>;
// The temperature before and after a sub-step.
@group(0) @binding(52) var<storage, read_write> heat_src: array<f32>;
@group(0) @binding(53) var<storage, read_write> heat_dst: array<f32>;
// The cells of each band of the fit and their weights, with the area. The
// entries of band `k` are `fit_start[k]` to `fit_start[k + 1]`.
@group(0) @binding(54) var<storage, read> fit_start: array<u32>;
@group(0) @binding(55) var<storage, read> fit_cells: array<u32>;
@group(0) @binding(56) var<storage, read> fit_wts: array<f32>;
// The diagonal and the off-diagonal of the normal equations of the fit,
// 1 if the band holds cells, and the right side, then the fit.
@group(0) @binding(57) var<storage, read_write> fit: array<vec4<f32>>;

// The streamfunction at a corner: the mean of the cells that meet there,
// summed in their order.
fn corner_psi(cells: vec4<u32>) -> f32 {
    var sum = 0.0;
    var count = 0.0;
    for (var k = 0u; k < 4u; k++) {
        if cells[k] != 0xffffffffu {
            sum += wind_v[cells[k]].w;
            count += 1.0;
        }
    }
    return sum / count;
}

// The capacity and the fluxes of each cell, and the temperature at the
// start in `heat_dst`.
@compute @workgroup_size(64)
fn heat_prepare(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let tb = heat_table[i];
    let st = state[i];
    let tr = terrain[i];
    var psi: array<f32, 4>;
    for (var c = 0u; c < 4u; c++) {
        psi[c] = corner_psi(tb.corner[c]);
    }
    var flux = vec4(0.0);
    for (var k = 0u; k < 4u; k++) {
        let bits = tb.ends >> (4u * k);
        flux[k] = psi[bits & 3u] - psi[(bits >> 2u) & 3u];
    }
    let capacity = select(C.air_capacity + C.ocean_capacity, C.air_capacity, tr.land != 0u || st.ice > 0.0);
    heat[i] = HeatCell(flux, capacity, HU.k / (tr.area * capacity), st.t, 0.0);
    heat_dst[i] = st.t;
}

// One upwind sub-step in flux form.
@compute @workgroup_size(64)
fn heat_advect(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let h = heat[i];
    let n = edges[i].n;
    let own = heat_src[i];
    var gain = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let phi = h.flux[k];
        if phi > 0.0 {
            gain -= phi * own;
        } else {
            gain -= phi * heat_src[n[k]];
        }
    }
    heat_dst[i] = own + h.scale * gain;
}

// The change of the heat of each cell in the step.
@compute @workgroup_size(64)
fn heat_change(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let h = heat[i];
    heat[i].change = h.capacity * (heat_src[i] - h.start);
}

// The right side of the fit of each band, in one workgroup for each band.
@compute @workgroup_size(256)
fn heat_bands(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(local_invocation_index) li: u32,
) {
    let k = wg.x;
    var sum = 0.0;
    for (var e = fit_start[k] + li; e < fit_start[k + 1u]; e += 256u) {
        sum += fit_wts[e] * heat[fit_cells[e]].change;
    }
    part[li] = sum;
    for (var s = 128u; s > 0u; s >>= 1u) {
        workgroupBarrier();
        if li < s {
            part[li] += part[li + s];
        }
    }
    if li == 0u {
        fit[k].w = part[0];
    }
}

// The fit of the bands: the Thomas algorithm for the tridiagonal normal
// equations. The right side of a band that holds no cells is 0.
@compute @workgroup_size(1)
fn heat_fit() {
    let count = HU.bands;
    var c: array<f32, MAX_FIT_BANDS>;
    var d: array<f32, MAX_FIT_BANDS>;
    var b = fit[0];
    var m = b.x;
    c[0] = b.y / m;
    d[0] = b.z * b.w / m;
    for (var k = 1u; k < count; k++) {
        let a = fit[k - 1u].y;
        b = fit[k];
        m = b.x - a * c[k - 1u];
        c[k] = b.y / m;
        d[k] = (b.z * b.w - a * d[k - 1u]) / m;
    }
    var next = d[count - 1u];
    fit[count - 1u].w = next;
    for (var k = i32(count) - 2; k >= 0; k--) {
        next = d[k] - c[k] * next;
        fit[k].w = next;
    }
}

// Takes the fit of the bands from the change of heat, and sets the
// temperature.
@compute @workgroup_size(64)
fn heat_apply(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let h = heat[i];
    let tb = heat_table[i];
    let mean = (1.0 - tb.weight) * fit[tb.band].w + tb.weight * fit[tb.band + 1u].w;
    state[i].t = h.start + (h.change - mean) / h.capacity;
}
