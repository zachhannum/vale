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
    precipitation: f32,
    rain_snow: f32,
    temperature_sd: f32,
    degree_day: f32,
    max_snow: f32,
    albedo_sea: f32,
    albedo_snow: f32,
    albedo_ice: f32,
    share_snow: f32,
    share_sea: f32,
    share_ice: f32,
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
    pad: u32,
    band_height: vec4<f32>,
    band_relief: vec4<f32>,
    // The albedo of the open ground and of the snow, and the share of the
    // light that each absorbs.
    optics: vec4<f32>,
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
    pad1: u32,
    pad2: u32,
    energy: array<vec2<f32>, 32>,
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
    pad0: u32,
    pad1: u32,
    pad2: u32,
}

struct Edges {
    n: vec4<u32>,
    kw: vec4<f32>,
}

// The circulation of the month.
struct Circ {
    // The pressure for each kelvin of the sea-level temperature, in Pa/K.
    kappa: f32,
    // The time of a sub-step of the advection, in s, and the share of the
    // step of each sub-step.
    h: f32,
    share: f32,
    friction: f32,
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
// The least-squares weights of the gradient of each edge, with the
// components of the center of the cell in `w`.
@group(0) @binding(17) var<storage, read> lsq: array<array<vec4<f32>, 4>>;
// The base of the pressure less `p_s`, the pressure less `p_s`, in Pa, and
// the sea-level temperature, in K.
@group(0) @binding(18) var<storage, read_write> air: array<vec4<f32>>;
// The rate of the inflow of heat through each edge, in 1/s.
@group(0) @binding(19) var<storage, read> rates: array<vec4<f32>>;

const PI: f32 = 3.14159265358979;
const TAU: f32 = 6.28318530717959;
const SQRT_2: f32 = 1.41421356237310;
const SIGMA: f32 = 5.670374e-8;
const LAND: u32 = 0u;
const OPEN: u32 = 1u;
const FROZEN: u32 = 2u;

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

fn tau_of(q: f32) -> f32 {
    return C.pressure_factor * (C.dry_tau + C.k_h2o * log(1.0 + q / C.q_ref));
}

// The outgoing infrared at `ts` and its derivative.
fn olr(ts: f32) -> vec2<f32> {
    let s = saturation(ts);
    let q = C.rh * s.x;
    let k = C.pressure_factor * C.k_h2o;
    let tau = C.pressure_factor * C.dry_tau + k * log(1.0 + q / C.q_ref);
    let dtau = k * C.rh * s.y / (C.q_ref + q);
    let d = 1.0 + 0.75 * tau;
    let emission = SIGMA * ts * ts * ts * ts;
    return vec2(emission / d, 4.0 * SIGMA * ts * ts * ts / d - emission * 0.75 * dtau / (d * d));
}

// The flux from the ground at `tg` to the air at `ta`, and its derivatives
// by `tg` and by `ta`.
fn ground_flux(tg: f32, ta: f32, wetness: f32) -> vec3<f32> {
    let sa = saturation(ta);
    let sg = saturation(tg);
    let q = C.rh * sa.x;
    let emissivity = 1.0 - exp(-1.66 * tau_of(q));
    let k = C.ground_exchange;
    let wet = k / C.cp * C.lv * wetness;
    let flux = k * (tg - ta) + wet * (sg.x - q) + emissivity * SIGMA * (tg * tg * tg * tg - ta * ta * ta * ta);
    let fg = k + wet * sg.y + 4.0 * emissivity * SIGMA * tg * tg * tg;
    let fa = -k - wet * C.rh * sa.y - 4.0 * emissivity * SIGMA * ta * ta * ta;
    return vec3(flux, fg, fa);
}

// The infrared of the surface at `tg` that goes through the air at `ta` to
// space, beyond that of a surface at `ta`, and its derivatives.
fn window(tg: f32, ta: f32) -> vec3<f32> {
    let q = C.rh * saturation(ta).x;
    let through = exp(-1.66 * tau_of(q));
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

fn albedo_of(st: State, tr: Terrain) -> f32 {
    let f = cover(st, tr);
    if tr.land != 0u {
        return tr.optics.x + (tr.optics.y - tr.optics.x) * f;
    }
    let ice = C.albedo_ice + (C.albedo_snow - C.albedo_ice) * snow_on_ice(st);
    return C.albedo_sea + (ice - C.albedo_sea) * f;
}

fn floe_share(st: State) -> f32 {
    return C.share_ice + (C.share_snow - C.share_ice) * snow_on_ice(st);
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
var<workgroup> red2: array<vec2<f32>, 256>;

// The energy balance of each cell at the state of the start of the step:
// the diagonal, `h′`, and the right side of the solve without the
// transport, the balance of the ground and of the floes, and the partial
// sums of the absorbed light, the outgoing infrared, and the temperature
// of the bands of latitude of the diffusivity.
@compute @workgroup_size(256)
fn physics(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lid: u32, @builtin(workgroup_id) group: vec3<u32>) {
    let i = id.x;
    var energy = vec2(0.0);
    var bands = vec4(0.0);
    if i < C.count {
        let st = state[i];
        let tr = terrain[i];
        let land = tr.land != 0u;
        let sun = insolation(tr);
        let t = st.t;
        let ts = t - C.lapse * tr.height;
        let ice = st.ice;
        let albedo = albedo_of(st, tr);
        let o = olr(ts);
        let area = tr.area;
        var absorbed = sun * (1.0 - albedo) * area;
        var outgoing = o.x * area;
        let sat = saturation(t);
        var w = Work(sun, C.cp * (t - 273.15) + C.lv * C.rh * sat.x, 0.0, 0.0, 0.0, 0.0, 0.0, 0u);
        let dh = C.cp + C.lv * C.rh * sat.y;
        let surface = select(C.ocean_capacity, 0.0, land || ice > 0.0);
        var net = sun * (1.0 - albedo) - o.x;
        var diag = (C.air_capacity + surface) / C.dt + o.y;
        if land {
            let f = cover(st, tr);
            let share = tr.optics.z + (tr.optics.w - tr.optics.z) * f;
            let to_ground = sun * share;
            let tg = st.g;
            let gf = ground_flux(tg, ts, C.ground_wetness);
            let wn = window(tg, ts);
            let a = C.land_capacity / C.dt + gf.y + wn.y;
            let rg = to_ground - gf.x - wn.x;
            net += gf.x - to_ground + gf.y * rg / a;
            diag += -gf.z + gf.y * (gf.z + wn.z) / a;
            outgoing += wn.x * area;
            w.ga = a;
            w.gr = rg;
            w.gf = gf.z + wn.z;
        }
        if !land && ice > 0.0 {
            let a = st.frac;
            let k = floe_conductance(st);
            let light = sun * floe_share(st);
            let tsurf = min(st.g, C.melting);
            let gf = ground_flux(tsurf, ts, 1.0);
            let wn = window(tsurf, ts);
            let ai = k + gf.y + wn.y;
            let ri = light + k * (C.freezing - tsurf) - gf.x - wn.x;
            if tsurf + ri / ai >= C.melting {
                let gm = ground_flux(C.melting, ts, 1.0);
                let wm = window(C.melting, ts);
                net += a * gm.x;
                diag -= a * gm.z;
                outgoing += a * wm.x * area;
                w.melt = 1u;
                w.gr = gm.x + wm.x;
                w.gf = gm.z + wm.z;
            } else {
                net += a * (gf.x + gf.y * ri / ai);
                diag += a * (-gf.z + gf.y * (gf.z + wn.z) / ai);
                outgoing += a * wn.x * area;
                w.ga = ai;
                w.gr = ri;
                w.gf = gf.z + wn.z;
            }
            net -= a * light;
            let water = sun * C.share_sea;
            let gw = ground_flux(C.freezing, ts, 1.0);
            let ww = window(C.freezing, ts);
            net += (1.0 - a) * (gw.x - water);
            diag -= (1.0 - a) * gw.z;
            outgoing += (1.0 - a) * ww.x * area;
            w.lead_q = (1.0 - a) * (gw.x + ww.x - water);
            w.lead_dq = (1.0 - a) * (gw.z + ww.z);
        }
        work[i] = w;
        rows[i].diag = diag;
        rows[i].w = dh;
        rows[i].b = net;
        energy = vec2(absorbed, outgoing);
        if tr.band < 4u {
            bands[tr.band] = (t - 273.15) * area;
        }
    }
    red4[lid] = bands;
    red2[lid] = energy;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            red4[lid] += red4[lid + s];
            red2[lid] += red2[lid + s];
        }
        workgroupBarrier();
    }
    if lid == 0u {
        let o = group.x * 6u;
        partials[o] = red2[0].x;
        partials[o + 1u] = red2[0].y;
        partials[o + 2u] = red4[0].x;
        partials[o + 3u] = red4[0].y;
        partials[o + 4u] = red4[0].z;
        partials[o + 5u] = red4[0].w;
    }
}

// Sums the partial sums: the energy of the step goes to its slot, and the
// gradient of the temperature between 25° and 55° of latitude sets the
// diffusivity of each hemisphere, after Lu et al. (2022), Eq. 2.
@compute @workgroup_size(256)
fn finish(@builtin(local_invocation_index) lid: u32) {
    let groups = (C.count + 255u) / 256u;
    var e = vec2(0.0);
    var b = vec4(0.0);
    for (var g = lid; g < groups; g += 256u) {
        let o = g * 6u;
        e += vec2(partials[o], partials[o + 1u]);
        b += vec4(partials[o + 2u], partials[o + 3u], partials[o + 4u], partials[o + 5u]);
    }
    red2[lid] = e;
    red4[lid] = b;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            red4[lid] += red4[lid + s];
            red2[lid] += red2[lid + s];
        }
        workgroupBarrier();
    }
    if lid != 0u {
        return;
    }
    globals.energy[S.slot] = red2[0];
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
// snow on each band of the land, and the sea ice with its snow.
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
    var t = st.t + delta;
    var g = st.g;
    var ice = st.ice;
    var a = st.frac;
    var snow = st.snow;
    if tr.land == 0u {
        if ice > 0.0 {
            let k = floe_conductance(st);
            let light = w.sun * floe_share(st);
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
            let air = screen(t, tsurf);
            snow.x = min(snow.x + C.dt * C.precipitation * snow_share(air), C.max_snow);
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
                a = 0.0;
                snow.x = 0.0;
                t = C.freezing + left / (C.air_capacity + C.ocean_capacity);
            } else {
                a = clamp(a, min(ice / C.new_ice, 1e-3), C.max_ice_fraction);
                a = max(a, 1e-3);
            }
        } else if t < C.freezing {
            let capacity = C.air_capacity + C.ocean_capacity;
            ice = capacity * (C.freezing - t) / latent;
            a = min(ice / C.new_ice, C.max_ice_fraction);
            t = C.freezing;
            g = t;
        }
    } else {
        var tg = st.g + (w.gr - w.gf * delta) / w.ga;
        let ta = t - C.lapse * tr.height;
        let ts = screen(ta, tg);
        var melted = 0.0;
        for (var k = 0u; k < 4u; k++) {
            let dz = tr.band_height[k] - tr.height;
            let band = ta - C.lapse * dz + (ts - ta) * exp(-max(dz, 0.0) / C.surface_layer);
            let fresh = snow[k] + C.dt * C.precipitation * snow_share(band);
            let melt = min(C.dt * C.degree_day * positive_degrees(band), fresh);
            snow[k] = min(fresh - melt, C.max_snow);
            melted += melt / 4.0;
        }
        tg -= melted * C.fusion / C.land_capacity;
        g = tg;
    }
    state[i] = State(t, g, ice, a, snow);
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
    var cell = OceanCell(1.0, 0.0, 0.0, 0.0, water, 0u, 0u, 0u);
    if water == OPEN {
        let t = state[i].t;
        var diag = terrain[i].area * (C.air_capacity + C.ocean_capacity) / C.dt;
        var r = 0.0;
        let e = edges[i];
        for (var k = 0u; k < 4u; k++) {
            let j = e.n[k];
            let other = water_of(j);
            if other == OPEN {
                diag += e.kw[k];
                r += e.kw[k] * (state[j].t - t);
            } else if other == FROZEN {
                diag += e.kw[k];
                r += e.kw[k] * (C.freezing - t);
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
            md -= e.kw[k] * ocean[j].d;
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
// advection in `x`.
@compute @workgroup_size(64)
fn advect_copy(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != OPEN {
        return;
    }
    ocean[i].x = state[i].t;
}

// One upwind sub-step of the advection of the open water by the currents.
// The heat that flows into a frozen cell adds to its `r`, in W/m².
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
    let rate = rates[i];
    let own = select(C.freezing, ocean[i].x, water == OPEN);
    var sum = 0.0;
    for (var k = 0u; k < 4u; k++) {
        if rate[k] == 0.0 {
            continue;
        }
        let j = e.n[k];
        let other = ocean[j].water;
        if other == LAND {
            continue;
        }
        let value = select(C.freezing, ocean[j].x, other == OPEN);
        sum += rate[k] * (value - own);
    }
    if water == OPEN {
        state[i].t = own + A.h * sum;
    } else {
        ocean[i].r += sum * (C.air_capacity + C.ocean_capacity) * A.share;
    }
}

// The heat that reaches a cell under ice by the diffusion and the currents
// melts the ice from below.
@compute @workgroup_size(64)
fn ocean_melt(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count || ocean[i].water != FROZEN {
        return;
    }
    let e = edges[i];
    var sum = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let j = e.n[k];
        if ocean[j].water == OPEN {
            sum += e.kw[k] * (state[j].t - C.freezing);
        }
    }
    let heat = sum / terrain[i].area + ocean[i].r;
    let latent = C.ice_density * C.fusion;
    let capacity = C.air_capacity + C.ocean_capacity;
    let melt = C.dt * heat / latent;
    let ice = state[i].ice;
    if melt >= ice {
        state[i].ice = 0.0;
        state[i].frac = 0.0;
        state[i].t = C.freezing + (melt - ice) * latent / capacity;
    } else {
        let a = state[i].frac;
        state[i].frac = max(a - a / (2.0 * ice) * melt, 1e-3);
        state[i].ice = ice - melt;
    }
}

fn bad(v: f32) -> bool {
    return (bitcast<u32>(v) & 0x7f800000u) == 0x7f800000u;
}

// Adds the surface air temperature, the cover, and the temperature of the
// sea of each cell to the sums of the month, and sets the pressure. On the last step of a month, it also marks a state that is
// not finite or a temperature at or below 0 K: one bit for each value, and
// the last such cell plus 1.
@compute @workgroup_size(64)
fn output(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let st = state[i];
    let tr = terrain[i];
    let ta = st.t - C.lapse * tr.height;
    var air_t = ta;
    if tr.land != 0u {
        air_t = screen(ta, st.g);
    } else if st.ice > 0.0 {
        air_t = st.frac * screen(ta, st.g) + (1.0 - st.frac) * screen(ta, C.freezing);
    }
    sums[i] += air_t - 273.15;
    sums[C.count + i] += cover(st, tr);
    var sst = 0.0;
    if tr.land == 0u {
        sst = select(st.t, C.freezing, st.ice > 0.0) - 273.15;
    }
    sums[5u * C.count + i] += sst;
    let t_sl = air_t + C.lapse * tr.height;
    let b = air[i].x;
    air[i] = vec4(b, b - A.kappa * t_sl, t_sl, 0.0);
    if S.check != 0u {
        let s = st.snow;
        var bits = 0u;
        bits |= select(0u, 1u, bad(st.t));
        bits |= select(0u, 2u, !bad(st.t) && st.t <= 0.0);
        bits |= select(0u, 4u, bad(st.g));
        bits |= select(0u, 8u, bad(st.ice) || bad(st.frac));
        bits |= select(0u, 16u, bad(s.x) || bad(s.y) || bad(s.z) || bad(s.w));
        if bits != 0u {
            atomicOr(&globals.health, bits);
            atomicMax(&globals.bad_cell, i + 1u);
        }
    }
}

// The surface wind from the least-squares gradient of the pressure, in the
// balance of the pressure force, the Coriolis force, and the friction.
// Adds the pressure, in hPa less `p_s`, and the wind east and north to the
// sums of the month.
@compute @workgroup_size(64)
fn wind(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= C.count {
        return;
    }
    let w = lsq[i];
    let c = vec3(w[0].w, w[1].w, w[2].w);
    let e = edges[i];
    let p = air[i].y;
    var g = vec3(0.0);
    for (var k = 0u; k < 4u; k++) {
        g += w[k].xyz * (air[e.n[k]].y - p);
    }
    let grad = (g - c * dot(g, c)) / C.radius;
    let density = C.ps / (C.gas_constant * air[i].z);
    let friction = select(A.friction, 2.0 * A.friction, terrain[i].land != 0u);
    let f = 2.0 * C.omega * c.z;
    let force = -grad / density;
    let u = (friction * force - f * cross(c, force)) / (friction * friction + f * f);
    var east = vec3(-c.y, c.x, 0.0);
    let len2 = dot(east, east);
    east = select(vec3(0.0, 1.0, 0.0), east / sqrt(len2), len2 > 1e-12);
    let north = cross(c, east);
    sums[2u * C.count + i] += p / 100.0;
    sums[3u * C.count + i] += dot(u, east);
    sums[4u * C.count + i] += dot(u, north);
}
