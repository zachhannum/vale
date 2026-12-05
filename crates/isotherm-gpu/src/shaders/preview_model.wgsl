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
    pad_v: f32,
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
    pad2: u32,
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
    // The temperature before the transport of the step.
    before: f32,
    pad: u32,
}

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
// The rate of the inflow of heat into the surface layer through each edge,
// in 1/s, the rate of the upwelling into it in `c.x`, and the rate of the
// downwelling into the deep layer in `c.y`, in 1/s of the deep layer.
struct Rates {
    edge: vec4<f32>,
    c: vec4<f32>,
}
@group(0) @binding(19) var<storage, read> rates: array<Rates>;
// The temperature of the deep layer of each cell, in K.
@group(0) @binding(42) var<storage, read_write> deep: array<f32>;
// The rate of the inflow into the deep layer through each edge, in 1/s of
// the deep layer.
@group(0) @binding(43) var<storage, read> deep_rates: array<vec4<f32>>;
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
    let fw = window_share(ts);
    let tc = ts - C.cloud_drop;
    let e = vec2(SIGMA * ts * ts * ts * ts, 4.0 * SIGMA * ts * ts * ts);
    let t1 = max(tc, 1.0);
    let ec = vec2(SIGMA * t1 * t1 * t1 * t1, 4.0 * SIGMA * t1 * t1 * t1);
    let gray = band(vec2(1.0 - fw.x, -fw.y), e, gray_tau(ts, cloud, rh));
    let clear = band(fw, e, window_tau(ts, rh));
    let top = band(window_share(tc), ec, window_tau(tc, rh));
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

// The precipitation of a cell, in kg/(m² s), with the humidity `q`, the
// saturation humidity `qs`, and the column `column`, in kg/m².
fn precipitation(q: f32, qs: f32, column: f32) -> f32 {
    let saturated = excess(q, C.rain_humidity * qs, C.rain_spread * qs) * C.rain_fall * column / C.dt;
    return min(saturated, max(q, 0.0) * column / C.dt);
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
    let mm = p * C.day;
    var convective = 0.0;
    if mm > 0.0 {
        convective = clamp(C.convective_a + C.convective_b * log(mm), 0.0, C.max_convective);
    }
    return max(humid * humid, convective);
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
        // The infrared takes the humidity of the model at the height of
        // the cell.
        let q_cell = wt.x * height_share(tr.height);
        let rh = clamp(q_cell / saturation_setup(ts).x, 0.05, 1.0);
        let op = optics(st, tr, cloud, wt.w);
        let albedo = op.x;
        let o = olr(ts, cloud, rh);
        let area = tr.area;
        var absorbed = sun * (1.0 - albedo) * area;
        var outgoing = o.x * area;
        // The clear sky also opens the window of the surface below.
        let clear_albedo = optics(st, tr, 0.0, wt.w).x;
        let clear_absorbed = sun * (1.0 - clear_albedo) * area;
        var clear_olr = (olr(ts, 0.0, rh).x - o.x) * area;
        light = sun * area;
        let sat = saturation(t);
        var w = Work(sun, C.cp * (t - 273.15) + C.lv * C.rh * sat.x, 0.0, 0.0, 0.0, 0.0, 0.0, sun * op.z, 0.0, 0.0, 0u);
        let dh = C.cp + C.lv * C.rh * sat.y;
        let surface = select(C.ocean_capacity, 0.0, land || ice > 0.0);
        var net = sun * (1.0 - albedo) - o.x;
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
            net += (1.0 - a) * (gw.x - open);
            diag -= (1.0 - a) * gw.z;
            outgoing += (1.0 - a) * ww.x * area;
            clear_olr += (1.0 - a) * (window(C.freezing, ts, 0.0, rh).x - ww.x) * area;
            w.lead_q = (1.0 - a) * (gw.x + ww.x - open);
            w.lead_dq = (1.0 - a) * (gw.z + ww.z);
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
        let rate = C.sea_exchange * sqrt(dot(u, u) + C.gust2) * (1.0 - a);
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
            let melt = min(C.dt * C.degree_day * positive_degrees(band), fresh);
            let left = fresh - melt;
            // Snow above the most that a cell keeps flows away.
            spill += max(left - C.max_snow, 0.0) / 4.0;
            snow[k] = min(left, C.max_snow);
            melted += melt / 4.0;
            snowfall += precip * share / 4.0;
        }
        tg -= melted * C.fusion / C.land_capacity;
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
    var cell = OceanCell(1.0, 0.0, 0.0, 0.0, water, 0.0, state[i].t, 0u);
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

// One upwind sub-step of the advection of the surface and the deep layer
// by the currents. The heat that flows into a frozen cell adds to its `r`,
// in W/m².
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
    let rate = rates[i].edge;
    let deep_rate = deep_rates[i];
    let own = select(C.freezing, ocean[i].x, water == OPEN);
    let own_deep = ocean[i].old_deep;
    var sum = 0.0;
    var deep_sum = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        let other = ocean[j].water;
        if other == LAND {
            continue;
        }
        let value = select(C.freezing, ocean[j].x, other == OPEN);
        sum += rate[k] * (value - own);
        deep_sum += deep_rate[k] * (ocean[j].old_deep - own_deep);
    }
    sum += rates[i].c.x * (own_deep - own);
    deep_sum += rates[i].c.y * (own - own_deep);
    deep[i] = own_deep + A.h * deep_sum;
    if water == OPEN {
        state[i].t = own + A.h * sum;
    } else {
        ocean[i].r += sum * (C.air_capacity + C.ocean_capacity) * A.share;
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
    if deep[i] > C.freezing {
        ocean[i].r += A.deep_capacity * (deep[i] - C.freezing) / C.dt;
        deep[i] = C.freezing;
    }
    let e = edges[i];
    var sum = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        if ocean[j].water == OPEN {
            sum += C.ocean_k * e.kw[k] * (state[j].t - C.freezing);
        }
    }
    let heat = sum / terrain[i].area + ocean[i].r;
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
// (the convective adjustment of Codron 2012, Sect. 2.3).
@compute @workgroup_size(64)
fn ocean_mix(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != OPEN {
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
    var gain = 0.0;
    if ocean[i].water == OPEN {
        gain = (C.air_capacity + C.ocean_capacity) * (t - ocean[i].before) / C.dt;
    }
    let most = equilibrium(t, work[i].light + gain);
    let excess = work[i].evap - most;
    if excess > 0.0 {
        let column = C.column * terrain[i].slope.w;
        water[i].x = max(water[i].x - C.dt * excess / column, 0.0);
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

// Copies the humidity of each cell to `q_dst`, the start of the advection.
@compute @workgroup_size(64)
fn humid_load(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    q_dst[i] = water[i].x;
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

// The rows of the implicit diffusion of the humidity after the advection
// in `q_src`, `dq/Δt − c ∇²dq = c ∇²q` with `c` the diffusion of the moist
// static energy, times `p_s / g`: the system of the energy balance with
// `w = 1`, on the stencil of the step.
@compute @workgroup_size(64)
fn humid_rows(@builtin(global_invocation_id) id: vec3<u32>) {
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
            sum += w * q_src[cols[i * 14u + k]];
        }
    } else {
        for (var k = 0u; k < 13u; k++) {
            sum += wts[i * 13u + k] * q_src[cols[i * 14u + k]];
        }
        sum *= select(H.south, H.north, kind == 1u);
    }
    rows[i].diag = C.air_capacity / (C.cp * C.dt);
    rows[i].w = 1.0;
    rows[i].b = C.diffusion * sum;
}

var<workgroup> red_w: array<vec2<f32>, 256>;

// The humidity after the diffusion, at least 0, and the partial sums of
// the water of the air before and after it, `Σ A m q`.
@compute @workgroup_size(256)
fn humid_apply(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lid: u32, @builtin(workgroup_id) group: vec3<u32>) {
    let i = id.x;
    var sums = vec2(0.0);
    if i < C.count {
        let q = q_src[i];
        let next = max(q + x[i], 0.0);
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
    sums[6u * n + i] += wt.x * height_share(tr.height) * 1000.0;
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

// The temperature of the surface air at sea level.
@compute @workgroup_size(64)
fn air_tsl(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let tr = terrain[i];
    t_sl[i] = surface_air(state[i], tr) + C.lapse * tr.height;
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

// The mean temperature of the model cells in each cell of the damped mode.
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
    var area = 0.0;
    for (var dy = 0u; dy < AU.ratio; dy++) {
        for (var dx = 0u; dx < AU.ratio; dx++) {
            let j = (face * AU.n + y * AU.ratio + dy) * AU.n + x * AU.ratio + dx;
            let a = terrain[j].area;
            sum += a * t_sl[j];
            area += a;
        }
    }
    air_in[AU.bands + d] = sum / area;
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
    let zonal = (1.0 - cb.y) * air_bands[k] + cb.y * air_bands[k + 1u];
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

// The sums of each rain band, in one workgroup for each band: the
// sea-level temperature weighted by area and by the rain of the step before
// in the first value of `rain`, the weight, the temperature weighted by
// area, and the area.
@compute @workgroup_size(256)
fn rain_bands(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(local_invocation_index) li: u32,
) {
    let k = wg.x;
    var sum = vec4(0.0);
    for (var e = rain_start[k] + li; e < rain_start[k + 1u]; e += 256u) {
        let i = rain_cells[e];
        let a = rain_wts[e].x;
        let t = state[i].t;
        let w = a * rain[i].x;
        sum += vec4(w * t, w, a * t, a);
    }
    red4[li] = sum;
    for (var s = 128u; s > 0u; s >>= 1u) {
        workgroupBarrier();
        if li < s {
            red4[li] += red4[li + s];
        }
    }
    if li == 0u {
        rain_sums[k] = red4[0];
    }
}

// The sea-level temperature of the rain of each cell in the third value of
// `rain`, from the sums of the rain bands within the equatorial deformation
// radius of its band, and the temperature of the cell in the fourth, in one
// workgroup for each band. With no rain, the mean is weighted by area.
@compute @workgroup_size(256)
fn rain_mix(
    @builtin(workgroup_id) wg: vec3<u32>,
    @builtin(local_invocation_index) li: u32,
) {
    let k = wg.x;
    let bands = arrayLength(&rain_sums);
    var sum = vec4(0.0);
    if li < bands {
        sum = rain_kernel[k * bands + li] * rain_sums[li];
    }
    red4[li] = sum;
    for (var s = 128u; s > 0u; s >>= 1u) {
        workgroupBarrier();
        if li < s {
            red4[li] += red4[li + s];
        }
    }
    workgroupBarrier();
    let total = red4[0];
    let mean = select(total.z / total.w, total.x / total.y, total.y > 0.0);
    for (var e = rain_start[k] + li; e < rain_start[k + 1u]; e += 256u) {
        let i = rain_cells[e];
        let w = rain_wts[e].y;
        let t = state[i].t;
        rain[i].z = w * mean + (1.0 - w) * t;
        rain[i].w = t;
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

// The rates of the transport of the humidity from the wind of the step,
// and the precipitation and the cloud cover of each cell. The outflow of a
// cell in a sub-step takes at most all of its water.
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
    let q = water[i].x * height_share(tr.height);
    // The rain comes from the free troposphere. Near the equator, its
    // saturation takes the mean sea-level temperature of the band of the
    // cell. The cloud keeps the temperature of the cell.
    let lift = C.lapse * tr.height;
    let up = dot(u, tr.slope.xyz);
    let qs = lifted_saturation(saturation(rain[i].z - lift), up);
    let qs_cloud = saturation(rain[i].w - lift).x;
    let p = precipitation(q, qs, C.column * tr.slope.w);
    let rise = up - C.boundary_layer * divergence;
    rain[i] = vec4(p, cloud_cover(q / qs_cloud, rise, p), 0.0, 0.0);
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
