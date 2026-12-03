// The surface step of the model on the GPU, as `Model::step_surface` of the
// CPU: the ground of the land, the slab of the open sea, the floes and the
// leads of the sea ice, the snow of each band of height, the soil bucket, and
// the leaves, each implicit in the temperature of its own cell, with the air
// of `CellAir` (the `air` buffer of the coupling).
//
// `surface_light` scales the light of each block so that its cells absorb what
// the core says that the block absorbs. `surface_step` has one thread for each
// model cell. It reads and writes the state of the cell in place and writes the
// flux into the air and the evaporation for the carry of the coupling.

struct Params {
    mn: u32, cn: u32, ratio: u32, nc: u32,
    nm: u32, pad0: u32, pad1: u32, pad2: u32,
}

struct Consts {
    dt: f32, lv: f32, cap_land: f32, cap_sea: f32,
    ice_density: f32, fusion: f32, freezing: f32, melting: f32,
    new_ice: f32, max_ice_frac: f32, degree_day: f32, max_snow: f32,
    rain_snow: f32, temp_sd: f32, surface_layer: f32, lapse: f32,
    wet_share: f32, field_cap: f32, lai_max: f32, grow0: f32,
    grow1: f32, lai_rel: f32, can_rel: f32, evap_factor: f32,
    snow_density: f32, snow_cover_m: f32, ice_k: f32, snow_k: f32,
    min_ice: f32, light_ext: f32, r_bare: f32, r_forest: f32,
    r_snow: f32, r_sea: f32, r_ice: f32, a_land0: f32,
    a_land1: f32, a_snow0: f32, a_snow1: f32, a_can0: f32,
    a_can1: f32, a_sea0: f32, a_sea1: f32, a_ice0: f32,
    a_ice1: f32, pad0: f32, pad1: f32, pad2: f32,
}

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<uniform> C: Consts;
// (t, g, ice, frac, snow 0 to 3) of each model cell.
@group(0) @binding(2) var<storage, read_write> mstate: array<f32>;
// (humidity, soil, lai, canopy) of each model cell.
@group(0) @binding(3) var<storage, read_write> mwater: array<vec4<f32>>;
// 12 values of each model cell, see the coupling.
@group(0) @binding(4) var<storage, read> mterr: array<f32>;
@group(0) @binding(5) var<storage, read> blk: array<f32>;
@group(0) @binding(6) var<storage, read> means: array<f32>;
@group(0) @binding(7) var<storage, read> air: array<f32>;
@group(0) @binding(8) var<storage, read_write> cflux: array<f32>;
@group(0) @binding(9) var<storage, read_write> cevap: array<f32>;
// 8 values of each model cell: the height of each band of snow above the
// mean height of the cell, and the share of the snow of each band.
@group(0) @binding(10) var<storage, read> sterr: array<f32>;
@group(0) @binding(11) var<storage, read_write> sscale: array<f32>;
// The outputs of each model cell, `[field * nm + cell]`, see the O_ constants.
@group(0) @binding(12) var<storage, read_write> sout: array<f32>;

const CP: f32 = 1004.64;
const SIGMA: f32 = 5.670374e-8;
const SQRT_2: f32 = 1.41421356237310;
const PI: f32 = 3.14159265358979;
const T: u32 = 12u;
const B: u32 = 32u;
const B_INS: u32 = 27u;
const M_SW_AIR: u32 = 46u;
const M_SW_REFL: u32 = 47u;

const A_TA: u32 = 0u;
const A_T_REF: u32 = 1u;
const A_QA: u32 = 2u;
const A_PS: u32 = 4u;
const A_LW_DN: u32 = 5u;
const A_SW_DN: u32 = 6u;
const A_R_UP: u32 = 8u;
const A_PRECIP: u32 = 12u;
const A_EXCHANGE: u32 = 13u;
const A_W2M: u32 = 16u;

const O_T2M: u32 = 0u;
const O_SNOWFALL: u32 = 1u;
const O_RUNOFF: u32 = 2u;
const O_WATER_OUT: u32 = 3u;
const O_ENERGY_OUT: u32 = 4u;
const O_SW: u32 = 5u;
const O_MELT: u32 = 6u;
const O_PRECIP: u32 = 7u;

struct Tile {
    share: f32, ts: f32, wet: f32,
    a0: f32, a1: f32, k: f32,
}

fn erfc_(x: f32) -> f32 {
    let z = abs(x);
    let t = 1.0 / (1.0 + 0.3275911 * z);
    let poly = t * (0.254829592 + t * (-0.284496736 + t * (1.421413741 + t * (-1.453152027 + t * 1.061405429))));
    let e = poly * exp(-z * z);
    return select(2.0 - e, e, x >= 0.0);
}

fn snow_share(t: f32) -> f32 {
    return 0.5 * erfc_((t - C.rain_snow) / (SQRT_2 * C.temp_sd));
}

fn positive_degrees(t: f32) -> f32 {
    let c = t - 273.15;
    let sd = C.temp_sd;
    return sd / sqrt(2.0 * PI) * exp(-c * c / (2.0 * sd * sd)) + c / 2.0 * erfc_(-c / (SQRT_2 * sd));
}

fn snow_cover(snow_kg: f32, relief_m: f32) -> f32 {
    if snow_kg <= 0.0 {
        return 0.0;
    }
    return 0.95 * tanh(min(0.1 * snow_kg, 10.0)) * sqrt(snow_kg / (snow_kg + 0.15 * relief_m));
}

// The saturation humidity and its slope at `t_in`, as `model::saturation`.
fn saturation(t_in: f32, p: f32) -> vec2<f32> {
    let t = max(t_in, 100.0);
    let es = 611.2 * exp(17.67 * (t - 273.15) / (t - 29.65));
    let room = p - 0.378 * es;
    if es >= p || room <= 0.0 {
        return vec2(1.0, 0.0);
    }
    let q = 0.622 * es / room;
    if q >= 1.0 {
        return vec2(1.0, 0.0);
    }
    let dln = 17.67 * 243.5 / ((t - 29.65) * (t - 29.65));
    return vec2(q, q * dln * p / room);
}

struct Skin {
    t_ref: f32, qa: f32, lw_dn: f32, ps: f32,
}

// The sensible heat, the latent heat, the evaporation, and the slopes of the
// three by `ts`.
struct Turb {
    h: f32, le: f32, e: f32, dh: f32, dle: f32, de: f32,
}

fn turbulence(ts: f32, c: f32, beta: f32, a: Skin) -> Turb {
    let s = saturation(ts, a.ps);
    let e = c * beta * (s.x - a.qa);
    let de = c * beta * s.y;
    return Turb(c * CP * (ts - a.t_ref), C.lv * e, e, c * CP, C.lv * de, de);
}

fn empty() -> Tile {
    return Tile(0.0, 0.0, 0.0, 0.0, 0.0, 0.0);
}

// The tiles of a model cell, as `cell_tiles` of the CPU.
fn cell_tiles(i: u32) -> array<Tile, 3> {
    var out = array<Tile, 3>(empty(), empty(), empty());
    let b = i * 8u;
    let t = mstate[b];
    let g = mstate[b + 1u];
    let ice = mstate[b + 2u];
    let frac = mstate[b + 3u];
    let s0 = mstate[b + 4u];
    let w = mwater[i];
    if mterr[i * T] > 0.5 {
        var f = 0.0;
        for (var k = 0u; k < 4u; k++) {
            f += snow_cover(mstate[b + 4u + k], mterr[i * T + 1u + k]);
        }
        f = f / 4.0;
        let svf = exp(-max(w.w, 0.0));
        let sa0 = svf * C.a_snow0 + (1.0 - svf) * C.a_can0;
        let sa1 = svf * C.a_snow1 + (1.0 - svf) * C.a_can1;
        let wet = clamp(w.y / (C.wet_share * C.field_cap), 0.0, 1.0) * C.evap_factor;
        out[0] = Tile(1.0, g, wet, C.a_land0 * (1.0 - f) + sa0 * f, C.a_land1 * (1.0 - f) + sa1 * f, 0.0);
        return out;
    }
    if ice <= 0.0 {
        out[1] = Tile(1.0, t, C.evap_factor, C.a_sea0, C.a_sea1, 0.0);
        return out;
    }
    let a = frac;
    let depth = s0 / C.snow_density;
    let s = depth / (depth + C.snow_cover_m);
    out[1] = Tile(1.0 - a, C.freezing, C.evap_factor, C.a_sea0, C.a_sea1, 0.0);
    let floe = max(ice / a, C.min_ice);
    let k = 1.0 / (floe / C.ice_k + depth / C.snow_k);
    out[2] = Tile(
        a, min(g, C.melting), C.evap_factor,
        C.a_ice0 * (1.0 - s) + C.a_snow0 * s, C.a_ice1 * (1.0 - s) + C.a_snow1 * s, k,
    );
    return out;
}

fn block_cell(c: u32, dx: u32, dy: u32) -> u32 {
    let nn = P.cn * P.cn;
    let f = c / nn;
    let cy = (c / P.cn) % P.cn;
    let cx = c % P.cn;
    return (f * P.mn + cy * P.ratio + dy) * P.mn + cx * P.ratio + dx;
}

fn two_sum(a: f32, b: f32) -> vec2<f32> {
    let s = a + b;
    let bb = s - a;
    return vec2<f32>(s, (a - (s - bb)) + (b - bb));
}

fn add2(acc: vec2<f32>, x: f32) -> vec2<f32> {
    let s = two_sum(acc.x, x);
    return vec2<f32>(s.x, acc.y + s.y);
}

// The light that a tile of a cell absorbs, before the scale of its block.
fn tile_light(i: u32, a0: f32, a1: f32) -> f32 {
    let r0 = air[A_R_UP * P.nm + i];
    let r1 = air[(A_R_UP + 1u) * P.nm + i];
    return air[A_SW_DN * P.nm + i] * (1.0 - a0) / (1.0 - a0 * r0)
        + air[(A_SW_DN + 1u) * P.nm + i] * (1.0 - a1) / (1.0 - a1 * r1);
}

// The scale of the light of each block.
// The humidity 2 m above the tile `t` of the cell `i` with the evaporation
// `e`, as `humidity_2m` of `CoreModel::step_surface`.
fn humidity_2m(i: u32, qa: f32, e: f32, t: u32) -> f32 {
    let nm = P.nm;
    let c = air[(A_EXCHANGE + t) * nm + i];
    var excess = 0.0;
    if c > 0.0 {
        excess = (1.0 - air[(A_W2M + t) * nm + i]) * e / c;
    }
    return max(qa + excess, 0.0);
}

@compute @workgroup_size(64)
fn surface_light(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = id.x;
    if c >= P.nc {
        return;
    }
    var model_sw = vec2<f32>(0.0, 0.0);
    var area = vec2<f32>(0.0, 0.0);
    for (var dy = 0u; dy < P.ratio; dy++) {
        for (var dx = 0u; dx < P.ratio; dx++) {
            let i = block_cell(c, dx, dy);
            let a = mterr[i * T + 6u];
            var tl = cell_tiles(i);
            var absorbed = 0.0;
            for (var t = 0u; t < 3u; t++) {
                if tl[t].share > 0.0 {
                    absorbed += tl[t].share * tile_light(i, tl[t].a0, tl[t].a1);
                }
            }
            model_sw = add2(model_sw, a * absorbed);
            area = add2(area, a);
        }
    }
    let area_sum = area.x + area.y;
    let sw = model_sw.x + model_sw.y;
    let insol = blk[c * B + B_INS] + blk[c * B + B_INS + 1u];
    let target_sw = area_sum * (insol - means[M_SW_REFL * P.nc + c] - means[M_SW_AIR * P.nc + c]);
    var scale = 1.0;
    if sw > 1e-9 * area_sum {
        scale = target_sw / sw;
    }
    sscale[c] = scale;
}

struct Balance {
    d: f32,
    f: Turb,
}

// The change of the temperature of the ground in a step, and the fluxes. With
// `fixed`, the evaporation is `e_fixed` and has no slope.
fn land_balance(tg: f32, ex: f32, beta: f32, sw: f32, sk: Skin, fixed: bool, e_fixed: f32) -> Balance {
    let heat = C.cap_land / C.dt;
    let f = turbulence(tg, ex, beta, sk);
    var net = sw + sk.lw_dn - SIGMA * tg * tg * tg * tg - f.h - f.le;
    var de = f.dle;
    if fixed {
        net = net + f.le - C.lv * e_fixed;
        de = 0.0;
    }
    let den = heat + 4.0 * SIGMA * tg * tg * tg + f.dh + de;
    return Balance(net / den, f);
}

fn band_temperature(ta: f32, ts: f32, dz: f32) -> f32 {
    let reach = exp(-max(dz, 0.0) / C.surface_layer);
    return ta - C.lapse * dz + (ts - ta) * reach;
}

@compute @workgroup_size(64)
fn surface_step(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= P.nm {
        return;
    }
    let nm = P.nm;
    let nn = P.cn * P.cn;
    let cell_c = (i / (P.mn * P.mn)) * nn + (((i / P.mn) % P.mn) / P.ratio) * P.cn + (i % P.mn) / P.ratio;
    let scale = sscale[cell_c];
    let dt = C.dt;
    let ta = air[A_TA * nm + i];
    let sk = Skin(air[A_T_REF * nm + i], air[A_QA * nm + i], air[A_LW_DN * nm + i], air[A_PS * nm + i]);
    var tl = cell_tiles(i);
    let precip = air[A_PRECIP * nm + i];
    let b = i * 8u;
    var w = mwater[i];
    let latent = C.ice_density * C.fusion;
    let height = mterr[i * T + 5u];

    var flux = 0.0;
    var evap = 0.0;
    var q2 = 0.0;
    var snowfall = 0.0;
    var t2 = 0.0;
    var water_out = 0.0;
    var energy_out = 0.0;
    var runoff_rate = 0.0;
    var sw_cell = 0.0;
    var melt_energy = 0.0;

    if mterr[i * T] > 0.5 {
        let sw = scale * tile_light(i, tl[0].a0, tl[0].a1);
        sw_cell = sw;
        let ex = air[A_EXCHANGE * nm + i];
        let tg = mstate[b + 1u];
        let beta_t = tl[0].wet;
        let first = land_balance(tg, ex, beta_t, sw, sk, false, 0.0);
        var dtemp = first.d;
        let tg1 = tg + dtemp;
        let t2m = tg1 + air[A_W2M * nm + i] * (sk.t_ref - tg1);
        var melted = 0.0;
        var spill = 0.0;
        var fall = 0.0;
        var snow_new = array<f32, 4>(0.0, 0.0, 0.0, 0.0);
        for (var k = 0u; k < 4u; k++) {
            let band = band_temperature(ta, t2m, sterr[i * 8u + k]);
            let snow = mstate[b + 4u + k];
            let share = snow_share(band) * sterr[i * 8u + 4u + k];
            let fresh = snow + dt * precip * share;
            let melt = min(dt * C.degree_day * positive_degrees(band), fresh);
            let left = fresh - melt;
            spill += max(left - C.max_snow, 0.0) / 4.0;
            snow_new[k] = min(left, C.max_snow);
            melted += melt / 4.0;
            fall += precip * share / 4.0;
        }
        snowfall = fall;
        let soil = w.y;
        let inflow = dt * (precip - fall) + melted;
        let avail = soil + inflow;
        var f = first.f;
        var e = f.e + f.de * dtemp;
        if dt * e > avail {
            e = max(avail / dt, 0.0);
            let again = land_balance(tg, ex, beta_t, sw, sk, true, e);
            dtemp = again.d;
            f = again.f;
        }
        let tg2 = tg + dtemp;
        let tg3 = tg * tg * tg;
        let h1 = f.h + f.dh * dtemp;
        let lw_up = SIGMA * tg3 * tg + 4.0 * SIGMA * tg3 * dtemp;
        flux = h1 + C.lv * e + lw_up - sk.lw_dn;
        evap = e;
        melt_energy = melted * C.fusion;
        let g_new = tg2 - melted * C.fusion / C.cap_land;
        mstate[b + 1u] = g_new;
        for (var k = 0u; k < 4u; k++) {
            mstate[b + 4u + k] = snow_new[k];
        }
        let wsum = max(soil + inflow - dt * e, 0.0);
        let runoff = max(wsum - C.field_cap, 0.0);
        let w_new = wsum - runoff;
        w.y = w_new;
        runoff_rate = (runoff + spill) / dt;
        water_out = runoff + spill;
        energy_out = spill * C.fusion;
        let beta = clamp(w_new / (C.wet_share * C.field_cap), 0.0, 1.0);
        let grow = clamp((t2m - C.grow0) / (C.grow1 - C.grow0), 0.0, 1.0);
        let target_lai = C.lai_max * grow * beta;
        w.z = w.z + (target_lai - w.z) * C.lai_rel;
        w.w = w.w + (w.z - w.w) * C.can_rel;
        mstate[b] = ta + C.lapse * height;
        t2 = g_new + air[A_W2M * nm + i] * (sk.t_ref - g_new);
        q2 = humidity_2m(i, sk.qa, e, 0u);
    } else if mstate[b + 2u] <= 0.0 {
        let sw = scale * tile_light(i, tl[1].a0, tl[1].a1);
        sw_cell = sw;
        let t = mstate[b];
        let ex = air[(A_EXCHANGE + 1u) * nm + i];
        let f = turbulence(t, ex, tl[1].wet, sk);
        let t3 = t * t * t;
        let net = sw + sk.lw_dn - SIGMA * t3 * t - f.h - f.le;
        let den = C.cap_sea / dt + 4.0 * SIGMA * t3 + f.dh + f.dle;
        let dtemp = net / den;
        let e = f.e + f.de * dtemp;
        flux = f.h + f.dh * dtemp + C.lv * e + SIGMA * t3 * t + 4.0 * SIGMA * t3 * dtemp - sk.lw_dn;
        evap = e;
        var t1 = t + dtemp;
        water_out = dt * (precip - e);
        t2 = t1 + air[(A_W2M + 1u) * nm + i] * (sk.t_ref - t1);
        q2 = humidity_2m(i, sk.qa, e, 1u);
        if t1 < C.freezing {
            let ice = C.cap_sea * (C.freezing - t1) / latent;
            mstate[b + 2u] = ice;
            mstate[b + 3u] = min(ice / C.new_ice, C.max_ice_frac);
            t1 = C.freezing;
            mstate[b + 1u] = t1;
        }
        mstate[b] = t1;
    } else {
        let a = mstate[b + 3u];
        let ice = mstate[b + 2u];
        let snow0 = mstate[b + 4u];
        let floe = tl[2];
        let lead = tl[1];
        let k = floe.k;
        let ts = floe.ts;
        let light = scale * tile_light(i, floe.a0, floe.a1);
        let ex = air[(A_EXCHANGE + 2u) * nm + i];
        let f = turbulence(ts, ex, floe.wet, sk);
        let ts3 = ts * ts * ts;
        let net = light + k * (C.freezing - ts) + sk.lw_dn - SIGMA * ts3 * ts - f.h - f.le;
        let den = k + 4.0 * SIGMA * ts3 + f.dh + f.dle;
        var ts1 = ts + net / den;
        var melt_mass = 0.0;
        var fl = 0.0;
        var e_f = 0.0;
        // The linear step can pass the melting point where the heat at the
        // melting point is a deficit. Then the surface keeps the linear step.
        var melting = false;
        if ts1 >= C.melting {
            let m = turbulence(C.melting, ex, floe.wet, sk);
            let m4 = C.melting * C.melting * C.melting * C.melting;
            let surplus = light + k * (C.freezing - C.melting) + sk.lw_dn - SIGMA * m4 - m.h - m.le;
            if surplus > 0.0 {
                melting = true;
                ts1 = C.melting;
                melt_mass = dt * surplus / C.fusion;
                fl = m.h + m.le + SIGMA * m4 - sk.lw_dn;
                e_f = m.e;
            }
        }
        if !melting {
            let dtemp = ts1 - ts;
            e_f = f.e + f.de * dtemp;
            fl = f.h + f.dh * dtemp + C.lv * e_f + SIGMA * ts3 * ts + 4.0 * SIGMA * ts3 * dtemp - sk.lw_dn;
        }
        let tf = C.freezing;
        let sw_lead = scale * tile_light(i, lead.a0, lead.a1);
        let fe = turbulence(tf, air[(A_EXCHANGE + 1u) * nm + i], lead.wet, sk);
        let fl_lead = fe.h + fe.le + SIGMA * tf * tf * tf * tf - sk.lw_dn;
        let e_lead = fe.e;
        flux = a * fl + (1.0 - a) * fl_lead;
        evap = a * e_f + (1.0 - a) * e_lead;
        sw_cell = a * light + (1.0 - a) * sw_lead;
        let air2 = ts1 + air[(A_W2M + 2u) * nm + i] * (sk.t_ref - ts1);
        t2 = a * air2 + (1.0 - a) * (tf + air[(A_W2M + 1u) * nm + i] * (sk.t_ref - tf));
        q2 = a * humidity_2m(i, sk.qa, e_f, 2u) + (1.0 - a) * humidity_2m(i, sk.qa, e_lead, 1u);
        let fall = precip * a * snow_share(air2);
        snowfall = fall;
        let snow_melt = min(melt_mass, snow0);
        let mass = a * snow0 + dt * fall - a * snow_melt;
        let top = a * (melt_mass - snow_melt) / C.ice_density;
        var grow = dt * a * k * (C.freezing - ts1) / latent - top;
        let lead_grow = dt * (1.0 - a) * (fl_lead - sw_lead) / latent;
        grow += lead_grow;
        var a1 = a;
        if lead_grow > 0.0 {
            a1 += lead_grow / C.new_ice;
        }
        if grow < 0.0 {
            a1 += a / (2.0 * ice) * grow;
        }
        var ice1 = ice + grow;
        water_out = dt * (precip - fall) - dt * evap + a * snow_melt;
        var t_ocean = C.freezing;
        if ice1 <= 0.0 {
            let left = -ice1 * latent - mass * C.fusion;
            water_out += mass;
            ice1 = 0.0;
            a1 = 0.0;
            t_ocean = C.freezing + left / C.cap_sea;
            mstate[b + 4u] = 0.0;
            if t_ocean < C.freezing {
                ice1 = C.cap_sea * (C.freezing - t_ocean) / latent;
                a1 = min(ice1 / C.new_ice, C.max_ice_frac);
                t_ocean = C.freezing;
            }
        } else {
            a1 = clamp(a1, min(ice1 / C.new_ice, 1e-3), C.max_ice_frac);
            a1 = max(a1, 1e-3);
            var s1 = mass / a1;
            if s1 > C.max_snow {
                let spill = (s1 - C.max_snow) * a1;
                s1 = C.max_snow;
                water_out += spill;
                ice1 += spill * C.fusion / latent;
            }
            mstate[b + 4u] = s1;
        }
        mstate[b + 2u] = ice1;
        mstate[b + 3u] = a1;
        mstate[b + 1u] = select(C.freezing, ts1, ice1 > 0.0);
        mstate[b] = t_ocean;
    }
    mwater[i] = vec4<f32>(q2, w.y, w.z, w.w);
    cflux[i] = flux + C.fusion * snowfall;
    cevap[i] = evap;
    sout[O_T2M * nm + i] = t2;
    sout[O_SNOWFALL * nm + i] = snowfall;
    sout[O_RUNOFF * nm + i] = runoff_rate;
    sout[O_WATER_OUT * nm + i] = water_out;
    sout[O_ENERGY_OUT * nm + i] = energy_out;
    sout[O_SW * nm + i] = sw_cell;
    sout[O_MELT * nm + i] = melt_energy;
    sout[O_PRECIP * nm + i] = precip;
}
