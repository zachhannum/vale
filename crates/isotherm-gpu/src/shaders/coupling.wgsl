// The coupling of the model grid and the core grid on the GPU, as
// `isotherm_sim::coupling`: the block means that go up (`reduce_blocks`), the
// time means of the core (`means_*`), the spline that brings them down to the
// model cells (`downscale`, `precip_*`), and the carry of the energy and
// the water of each block (`carry_blocks`).
//
// A core cell of a face is a block of `ratio` by `ratio` model cells. The
// areas of the model cells are normalized to a mean of 1, so the block sums
// keep their digits. The sums of a block run in one thread in a fixed order,
// with the compensated sums of two f32 where a difference of two sums is
// taken.

struct Params {
    mn: u32, cn: u32, ratio: u32, nc: u32,
    nm: u32, l: u32, stride: u32, pad0: u32,
    dt: f32, weight: f32, g: f32, pad1: f32,
}

struct Consts {
    visible: f32, freezing: f32, melting: f32, snow_density: f32,
    snow_cover_m: f32, ice_k: f32, snow_k: f32, min_ice: f32,
    wet_share: f32, field_cap: f32, light_ext: f32, evap_factor: f32,
    r_bare: f32, r_forest: f32, r_snow: f32, r_sea: f32,
    r_ice: f32, cap_land: f32, cap_sea: f32, a_land0: f32,
    a_land1: f32, a_snow0: f32, a_snow1: f32, a_can0: f32,
    a_can1: f32, a_sea0: f32, a_sea1: f32, a_ice0: f32,
    a_ice1: f32, g_over_cp: f32, ps_ref: f32, own_kind: f32,
    m_ice0: f32, m_ice1: f32, m_snow0: f32, m_snow1: f32,
}

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<uniform> C: Consts;
// (t, g, ice, frac, snow 0 to 3) of each model cell, as the model.
@group(0) @binding(2) var<storage, read> mstate: array<f32>;
// (humidity, soil, lai, canopy) of each model cell.
@group(0) @binding(3) var<storage, read> mwater: array<vec4<f32>>;
// 12 values of each model cell: land, the relief of 4 bands, the height,
// the normalized area, the share of the air mass, the center (3), 0.
@group(0) @binding(4) var<storage, read> mterr: array<f32>;
@group(0) @binding(5) var<storage, read> msun: array<f32>;
// 32 values of each core cell, see the B_ constants.
@group(0) @binding(6) var<storage, read_write> blk: array<f32>;
// The means of the core, `[field * nc + cell]`, see the M_ constants.
@group(0) @binding(7) var<storage, read_write> means: array<f32>;
// The air of the model cells, `[field * nm + cell]`, see the A_ constants.
@group(0) @binding(8) var<storage, read_write> air: array<f32>;
@group(0) @binding(9) var<storage, read> cheight: array<f32>;
@group(0) @binding(10) var<storage, read> sp_cells: array<u32>;
@group(0) @binding(11) var<storage, read> sp_ai: array<i32>;
@group(0) @binding(12) var<storage, read> sp_w: array<vec4<f32>>;
// The flux into the air and the evaporation of each model cell, per m².
@group(0) @binding(13) var<storage, read> cflux: array<f32>;
@group(0) @binding(14) var<storage, read> cevap: array<f32>;
// The buffers of the column physics.
@group(0) @binding(15) var<storage, read> outp: array<f32>;
@group(0) @binding(16) var<storage, read_write> tiles: array<f32>;
@group(0) @binding(17) var<storage, read> ps: array<f32>;
@group(0) @binding(18) var<storage, read_write> cin: array<vec4<f32>>;
@group(0) @binding(19) var<storage, read> scr: array<f32>;
// The rain of the blocks: the coefficient of each core cell, the water of the
// cells of each block, the water of the core in each block, and the global
// factor.
@group(0) @binding(20) var<storage, read_write> prain: array<f32>;

const B: u32 = 32u;
const B_SHARE: u32 = 0u;
const B_TS: u32 = 3u;
const B_ALB: u32 = 6u;
const B_WET: u32 = 12u;
const B_LNZ: u32 = 15u;
const B_CAP: u32 = 18u;
const B_K: u32 = 21u;
const B_DEEP: u32 = 24u;
const B_INS: u32 = 27u;
const B_CE: u32 = 29u;
const B_CW: u32 = 30u;
const B_AREA: u32 = 31u;

const M_TA: u32 = 0u;
const M_RH: u32 = 1u;
const M_QA: u32 = 2u;
const M_PS: u32 = 3u;
const M_SLP: u32 = 4u;
const M_SPEED: u32 = 5u;
const M_WIND10: u32 = 6u;
const M_STRESS: u32 = 9u;
const M_EXCHANGE: u32 = 12u;
const M_W2M: u32 = 15u;
const M_PRECIP: u32 = 18u;
const M_PRECIP_CONV: u32 = 19u;
const M_CLOUD: u32 = 20u;
const M_SW_DOWN: u32 = 21u;
const M_R_UP: u32 = 23u;
const M_LW_DOWN: u32 = 25u;
const M_LAPSE: u32 = 26u;
const M_SENSIBLE: u32 = 27u;
const M_LATENT: u32 = 30u;
const M_LW_NET: u32 = 33u;
const M_CONDUCTION: u32 = 36u;
const M_EVAP: u32 = 39u;
const M_TS_END: u32 = 42u;
const M_OLR: u32 = 45u;
const M_SW_AIR: u32 = 46u;
const M_SW_REFL: u32 = 47u;
const M_LW_MISMATCH: u32 = 48u;
const M_KE: u32 = 49u;
const M_HEIGHT_A: u32 = 50u;
const M_PRESSURE_A: u32 = 51u;
const M_COUNT: u32 = 52u;

const A_TA: u32 = 0u;
const A_T_REF: u32 = 1u;
const A_QA: u32 = 2u;
const A_RH: u32 = 3u;
const A_PS: u32 = 4u;
const A_LW_DN: u32 = 5u;
const A_SW_DN: u32 = 6u;
const A_R_UP: u32 = 8u;
const A_SLP: u32 = 10u;
const A_CLOUD: u32 = 11u;
const A_PRECIP: u32 = 12u;
const A_EXCHANGE: u32 = 13u;
const A_W2M: u32 = 16u;
const A_WIND: u32 = 19u;
const A_STRESS: u32 = 22u;

const T: u32 = 12u;
const TILE_WORDS: u32 = 12u;

struct Tile {
    share: f32, ts: f32, wet: f32, z0: f32,
    a0: f32, a1: f32, cap: f32, k: f32, deep: f32,
}

fn empty() -> Tile {
    return Tile(0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0);
}

fn snow_cover(snow_kg: f32, relief_m: f32) -> f32 {
    if snow_kg <= 0.0 {
        return 0.0;
    }
    return 0.95 * tanh(min(0.1 * snow_kg, 10.0)) * sqrt(snow_kg / (snow_kg + 0.15 * relief_m));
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
        let veg = 1.0 - exp(-C.light_ext * w.z);
        let bare = C.r_bare * (1.0 - veg) + C.r_forest * veg;
        let wet = clamp(w.y / (C.wet_share * C.field_cap), 0.0, 1.0) * C.evap_factor;
        out[0] = Tile(
            1.0, g, wet, bare * (1.0 - f) + C.r_snow * f,
            C.a_land0 * (1.0 - f) + sa0 * f, C.a_land1 * (1.0 - f) + sa1 * f,
            C.cap_land, 0.0, g,
        );
        return out;
    }
    let open = Tile(1.0, t, C.evap_factor, C.r_sea, C.a_sea0, C.a_sea1, C.cap_sea, 0.0, t);
    if ice <= 0.0 {
        out[1] = open;
        return out;
    }
    let a = frac;
    let depth = s0 / C.snow_density;
    let s = depth / (depth + C.snow_cover_m);
    out[1] = Tile(
        1.0 - a, C.freezing, open.wet, open.z0, open.a0, open.a1, open.cap, 0.0, C.freezing,
    );
    let floe = max(ice / a, C.min_ice);
    let k = 1.0 / (floe / C.ice_k + depth / C.snow_k);
    // The albedo of the floes drops over the last kelvin below the melting
    // point, as `Params::floe_albedo`.
    let t_s = min(g, C.melting);
    let melt = clamp(t_s - (C.melting - 1.0), 0.0, 1.0);
    out[2] = Tile(
        a, t_s, C.evap_factor, C.r_ice,
        (C.a_ice0 - melt * C.m_ice0) * (1.0 - s) + (C.a_snow0 - melt * C.m_snow0) * s,
        (C.a_ice1 - melt * C.m_ice1) * (1.0 - s) + (C.a_snow1 - melt * C.m_snow1) * s,
        0.0, k, C.freezing,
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

// The sum of `a` and `b` as two f32: the sum and its rounding error.
fn two_sum(a: f32, b: f32) -> vec2<f32> {
    let s = a + b;
    let bb = s - a;
    return vec2<f32>(s, (a - (s - bb)) + (b - bb));
}

fn add2(acc: vec2<f32>, x: f32) -> vec2<f32> {
    let s = two_sum(acc.x, x);
    return vec2<f32>(s.x, acc.y + s.y);
}

@compute @workgroup_size(64)
fn reduce_blocks(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = id.x;
    if c >= P.nc {
        return;
    }
    // The sums of a tile `t` are at 3 * (field) + t, as the layout of `blk`.
    var acc: array<f32, 32>;
    for (var j = 0u; j < 32u; j++) {
        acc[j] = 0.0;
    }
    var area = 0.0;
    var ins0 = 0.0;
    var ins1 = 0.0;
    for (var dy = 0u; dy < P.ratio; dy++) {
        for (var dx = 0u; dx < P.ratio; dx++) {
            let i = block_cell(c, dx, dy);
            let a = mterr[i * T + 6u];
            area += a;
            ins0 += a * msun[i] * C.visible;
            ins1 += a * msun[i] * (1.0 - C.visible);
            var tl = cell_tiles(i);
            for (var t = 0u; t < 3u; t++) {
                let tile = tl[t];
                if tile.share <= 0.0 {
                    continue;
                }
                let w = a * tile.share;
                acc[B_SHARE + t] += w;
                acc[B_TS + t] += w * tile.ts;
                acc[B_ALB + 2u * t] += w * tile.a0;
                acc[B_ALB + 2u * t + 1u] += w * tile.a1;
                acc[B_WET + t] += w * tile.wet;
                acc[B_LNZ + t] += w * log(tile.z0);
                acc[B_CAP + t] += w * tile.cap;
                acc[B_K + t] += w * tile.k;
                acc[B_DEEP + t] += w * tile.deep;
            }
        }
    }
    let o = c * B;
    for (var t = 0u; t < 3u; t++) {
        let w = acc[B_SHARE + t];
        if w <= 0.0 {
            blk[o + B_SHARE + t] = 0.0;
            continue;
        }
        blk[o + B_SHARE + t] = w / area;
        blk[o + B_TS + t] = acc[B_TS + t] / w;
        blk[o + B_ALB + 2u * t] = acc[B_ALB + 2u * t] / w;
        blk[o + B_ALB + 2u * t + 1u] = acc[B_ALB + 2u * t + 1u] / w;
        blk[o + B_WET + t] = acc[B_WET + t] / w;
        blk[o + B_LNZ + t] = acc[B_LNZ + t] / w;
        blk[o + B_CAP + t] = acc[B_CAP + t] / w;
        blk[o + B_K + t] = acc[B_K + t] / w;
        blk[o + B_DEEP + t] = acc[B_DEEP + t] / w;
    }
    blk[o + B_INS] = ins0 / area;
    blk[o + B_INS + 1u] = ins1 / area;
    blk[o + B_AREA] = area;
}

// The tiles and the insolation of the blocks in the layout of the column
// physics.
@compute @workgroup_size(64)
fn pack_physics(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = id.x;
    if c >= P.nc {
        return;
    }
    let o = c * B;
    for (var t = 0u; t < 3u; t++) {
        let share = blk[o + B_SHARE + t];
        var v = array<f32, 9>(share, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 0.0, 0.0);
        if share > 0.0 {
            v[1] = blk[o + B_TS + t];
            v[2] = blk[o + B_WET + t];
            v[3] = exp(blk[o + B_LNZ + t]);
            v[4] = blk[o + B_ALB + 2u * t];
            v[5] = blk[o + B_ALB + 2u * t + 1u];
            v[6] = blk[o + B_CAP + t];
            v[7] = blk[o + B_K + t];
            v[8] = blk[o + B_DEEP + t];
        }
        for (var j = 0u; j < 9u; j++) {
            tiles[(t * TILE_WORDS + j) * P.nc + c] = v[j];
        }
    }
    cin[2u * c + 1u] = vec4<f32>(blk[o + B_INS], blk[o + B_INS + 1u], 0.0, 0.0);
}

// The carry of each block: what the model cells gave the air and took from
// the soil, less what the core did.
@compute @workgroup_size(64)
fn carry_blocks(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = id.x;
    if c >= P.nc {
        return;
    }
    let o = c * B;
    var core_flux = -means[M_LW_MISMATCH * P.nc + c];
    var core_evap = 0.0;
    for (var t = 0u; t < 3u; t++) {
        let share = blk[o + B_SHARE + t];
        let j = (t) * P.nc + c;
        core_flux += share * (means[M_SENSIBLE * P.nc + j] + means[M_LATENT * P.nc + j]
            - means[M_LW_NET * P.nc + j]);
        core_evap += share * means[M_EVAP * P.nc + j];
    }
    var area = vec2<f32>(0.0, 0.0);
    var flux = vec2<f32>(0.0, 0.0);
    var evap = vec2<f32>(0.0, 0.0);
    for (var dy = 0u; dy < P.ratio; dy++) {
        for (var dx = 0u; dx < P.ratio; dx++) {
            let i = block_cell(c, dx, dy);
            let a = mterr[i * T + 6u];
            area = add2(area, a);
            flux = add2(flux, a * cflux[i]);
            evap = add2(evap, a * cevap[i]);
        }
    }
    let ba = area.x + area.y;
    blk[o + B_CE] = P.dt * (fma(-ba, core_flux, flux.x) + flux.y) / ba;
    blk[o + B_CW] = P.dt * (fma(-ba, core_evap, evap.x) + evap.y) / ba;
}

fn saturation_q(t_in: f32, p: f32) -> f32 {
    let t = max(t_in, 100.0);
    let es = 611.2 * exp(17.67 * (t - 273.15) / (t - 29.65));
    let room = p - 0.378 * es;
    if es >= p || room <= 0.0 {
        return 1.0;
    }
    return min(0.622 * es / room, 1.0);
}

fn sea_level_pressure(ps_in: f32, phi_s: f32, g: f32, t: f32, p: f32) -> f32 {
    let r_d = 287.04;
    let gamma = 0.0065;
    let height = phi_s / g;
    if abs(height) < 1e-4 {
        return ps_in;
    }
    let alpha = r_d * gamma / g;
    var t_star = t * (1.0 + alpha * (ps_in / p - 1.0));
    let t0 = t_star + gamma * height;
    var a = alpha;
    if t0 > 290.5 {
        if t_star <= 290.5 {
            a = r_d * (290.5 - t_star) / phi_s;
        } else {
            a = 0.0;
            t_star = 0.5 * (290.5 + t_star);
        }
    } else if t_star < 255.0 {
        t_star = 0.5 * (255.0 + t_star);
    }
    let beta = phi_s / (r_d * t_star);
    return ps_in * exp(beta * (1.0 - a * beta / 2.0 + (a * beta) * (a * beta) / 3.0));
}

@compute @workgroup_size(64)
fn means_clear(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = id.x;
    if c >= P.nc {
        return;
    }
    for (var f = 0u; f < M_COUNT; f++) {
        means[f * P.nc + c] = 0.0;
    }
}

// Adds the outputs of the column physics of one block of the step to the
// means, with the weight `P.weight` of the block in the step.
@compute @workgroup_size(64)
fn means_add(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    let n = P.nc;
    if i >= n {
        return;
    }
    let w = P.weight;
    let l = P.l;
    let psv = ps[i];
    let p_a = scr[(6u * P.stride + (l - 1u)) * n + i];
    let phi_s = cin[2u * i].x;
    let t_a = outp[12u * n + i];
    let q_a = outp[13u * n + i];
    let wind = vec3<f32>(outp[14u * n + i], outp[15u * n + i], outp[16u * n + i]);
    let z_a = outp[60u * n + i];
    let precip = outp[i] + outp[n + i];
    means[M_TA * n + i] += w * t_a;
    means[M_RH * n + i] += w * q_a / saturation_q(t_a, p_a);
    means[M_QA * n + i] += w * q_a;
    means[M_PS * n + i] += w * psv;
    means[M_SLP * n + i] += w * sea_level_pressure(psv, phi_s, P.g, t_a, p_a);
    means[M_HEIGHT_A * n + i] += w * z_a;
    means[M_PRESSURE_A * n + i] += w * p_a;
    means[M_SPEED * n + i] += w * length(wind);
    var f10 = 0.0;
    for (var t = 0u; t < 3u; t++) {
        let base = 24u + t * 10u;
        let j = t * n + i;
        means[M_EXCHANGE * n + j] += w * outp[(base + 8u) * n + i];
        means[M_SENSIBLE * n + j] += w * outp[base * n + i];
        means[M_LATENT * n + j] += w * outp[(base + 1u) * n + i];
        means[M_LW_NET * n + j] += w * outp[(base + 3u) * n + i];
        means[M_CONDUCTION * n + j] += w * outp[(base + 4u) * n + i];
        means[M_EVAP * n + j] += w * outp[(base + 2u) * n + i];
        let share = tiles[(t * TILE_WORDS) * n + i];
        if share > 0.0 {
            let z0 = tiles[(t * TILE_WORDS + 3u) * n + i];
            f10 += share * clamp(log(10.0 / z0) / log(max(z_a, 10.0) / z0), 0.0, 1.0);
            let w2 = clamp(log((2.0 + z0) / z0) / log((z_a + z0) / z0), 0.0, 1.0);
            means[M_W2M * n + j] += w * w2;
        }
    }
    for (var a = 0u; a < 3u; a++) {
        means[(M_WIND10 + a) * n + i] += w * wind[a] * f10;
        means[(M_STRESS + a) * n + i] += w * (outp[(54u + a) * n + i] + outp[(57u + a) * n + i]);
    }
    means[M_PRECIP * n + i] += w * precip;
    means[M_PRECIP_CONV * n + i] += w * outp[i];
    means[M_CLOUD * n + i] += w * outp[10u * n + i];
    for (var b = 0u; b < 2u; b++) {
        means[(M_SW_DOWN + b) * n + i] += w * outp[(5u + b) * n + i];
        means[(M_R_UP + b) * n + i] += w * outp[(7u + b) * n + i];
    }
    means[M_LW_DOWN * n + i] += w * outp[3u * n + i];
    means[M_LAPSE * n + i] += w * outp[11u * n + i];
    means[M_OLR * n + i] += w * outp[2u * n + i];
    means[M_SW_AIR * n + i] += w * outp[4u * n + i];
    means[M_SW_REFL * n + i] += w * outp[9u * n + i];
    means[M_LW_MISMATCH * n + i] += w * outp[17u * n + i];
    means[M_KE * n + i] += w * outp[63u * n + i];
}

// The temperature of the tiles at the end of the step.
@compute @workgroup_size(64)
fn means_finish(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= P.nc {
        return;
    }
    for (var t = 0u; t < 3u; t++) {
        means[M_TS_END * P.nc + t * P.nc + i] = tiles[(t * TILE_WORDS + 1u) * P.nc + i];
    }
}

// The cells of the spline around a model cell, with the weight of each.
var<private> cc: array<u32, 16>;
var<private> cw: array<f32, 16>;
var<private> is_land: array<u32, 16>;

fn corners(i: u32) {
    let nn = P.mn * P.mn;
    let f = i / nn;
    let x = i % P.mn;
    let y = (i / P.mn) % P.mn;
    let wd = P.cn + 4u;
    let ix = sp_ai[x];
    let iy = sp_ai[y];
    let wx = sp_w[x];
    let wy = sp_w[y];
    for (var k = 0u; k < 16u; k++) {
        let di = k % 4u;
        let dj = k / 4u;
        let row = u32(iy - 1 + i32(dj) + 2);
        let col = u32(ix - 1 + i32(di) + 2);
        let cell = sp_cells[f * wd * wd + row * wd + col];
        cc[k] = cell;
        cw[k] = wx[di] * wy[dj];
        is_land[k] = u32(blk[cell * B + B_SHARE] >= 0.5);
    }
}

// The value of a field at a corner. `mode` 0: the field `idx` of the means,
// 1: the temperature of the lowest level at sea level, 2: the ratio of the
// pressure of the lowest level to the surface pressure, 3: the coefficient of
// the rain.
fn fetch(mode: u32, idx: u32, c: u32) -> f32 {
    let n = P.nc;
    if mode == 1u {
        return means[M_TA * n + c]
            + means[M_LAPSE * n + c] * 1e-3 * (cheight[c] + means[M_HEIGHT_A * n + c]);
    }
    if mode == 2u {
        return means[M_PRESSURE_A * n + c] / means[M_PS * n + c];
    }
    if mode == 3u {
        return prain[c];
    }
    return means[idx * n + c];
}

// The mean of a field over the corners of the kind of the place.
fn kind_mean(mode: u32, idx: u32, land: bool) -> f32 {
    var land_sum = 0.0;
    var land_weight = 0.0;
    var sea_sum = 0.0;
    var sea_weight = 0.0;
    for (var k = 0u; k < 16u; k++) {
        let w = cw[k];
        let x = w * fetch(mode, idx, cc[k]);
        if is_land[k] != 0u {
            land_sum += x;
            land_weight += w;
        } else {
            sea_sum += x;
            sea_weight += w;
        }
    }
    let all = land_sum + sea_sum;
    let total = land_weight + sea_weight;
    var own = sea_sum;
    var weight = sea_weight;
    if land {
        own = land_sum;
        weight = land_weight;
    }
    let everything = all / total;
    if weight >= C.own_kind * total {
        return own / weight;
    }
    let share = max(weight, 0.0) / (C.own_kind * total);
    if share > 0.0 {
        return share * own / weight + (1.0 - share) * everything;
    }
    return everything;
}

fn mean_of(idx: u32, land: bool) -> f32 {
    return kind_mean(0u, idx, land);
}

@compute @workgroup_size(64)
fn downscale(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= P.nm {
        return;
    }
    let nm = P.nm;
    let nc = P.nc;
    corners(i);
    let land = mterr[i * T] > 0.5;
    let height = mterr[i * T + 5u];
    let z_a = mean_of(M_HEIGHT_A, land);
    let gamma = mean_of(M_LAPSE, land) * 1e-3;
    let sea_level = kind_mean(1u, 0u, land);
    let ta = sea_level - gamma * (height + z_a);
    let ta_raw = mean_of(M_TA, land);
    air[A_TA * nm + i] = ta;
    air[A_T_REF * nm + i] = ta + C.g_over_cp * z_a;
    let psv = C.ps_ref * mterr[i * T + 7u];
    air[A_PS * nm + i] = psv;
    let p_a = psv * kind_mean(2u, 0u, land);
    let rh = max(mean_of(M_RH, land), 0.0);
    air[A_RH * nm + i] = rh;
    air[A_QA * nm + i] = rh * saturation_q(ta, p_a);
    let r = ta / ta_raw;
    air[A_LW_DN * nm + i] = mean_of(M_LW_DOWN, land) * (r * r) * (r * r);
    for (var b = 0u; b < 2u; b++) {
        air[(A_SW_DN + b) * nm + i] = max(mean_of(M_SW_DOWN + b, land), 0.0);
        air[(A_R_UP + b) * nm + i] = mean_of(M_R_UP + b, land);
    }
    air[A_SLP * nm + i] = mean_of(M_SLP, land);
    air[A_CLOUD * nm + i] = clamp(mean_of(M_CLOUD, land), 0.0, 1.0);
    let c0 = i_block(i);
    for (var t = 0u; t < 3u; t++) {
        var w_sum = 0.0;
        var ex = 0.0;
        var w2 = 0.0;
        for (var k = 0u; k < 16u; k++) {
            let s = cw[k] * blk[cc[k] * B + B_SHARE + t];
            w_sum += s;
            ex += s * means[(M_EXCHANGE + t) * nc + cc[k]];
            w2 += s * means[(M_W2M + t) * nc + cc[k]];
        }
        if w_sum > 1e-6 {
            ex = ex / w_sum;
            w2 = w2 / w_sum;
        } else {
            ex = 0.0;
            w2 = 0.0;
            for (var q = 0u; q < 3u; q++) {
                let s = blk[c0 * B + B_SHARE + q];
                ex += s * means[(M_EXCHANGE + q) * nc + c0];
                w2 += s * means[(M_W2M + q) * nc + c0];
            }
        }
        air[(A_EXCHANGE + t) * nm + i] = ex;
        air[(A_W2M + t) * nm + i] = w2;
    }
    let centre = vec3<f32>(mterr[i * T + 8u], mterr[i * T + 9u], mterr[i * T + 10u]);
    var wind = vec3<f32>(0.0);
    var stress = vec3<f32>(0.0);
    for (var a = 0u; a < 3u; a++) {
        wind[a] = mean_of(M_WIND10 + a, land);
        stress[a] = mean_of(M_STRESS + a, land);
    }
    wind = wind - centre * dot(wind, centre);
    stress = stress - centre * dot(stress, centre);
    for (var a = 0u; a < 3u; a++) {
        air[(A_WIND + a) * nm + i] = wind[a];
        air[(A_STRESS + a) * nm + i] = stress[a];
    }
}

// The core cell of a model cell.
fn i_block(i: u32) -> u32 {
    let nn = P.mn * P.mn;
    let f = i / nn;
    let x = i % P.mn;
    let y = (i / P.mn) % P.mn;
    return (f * P.cn + y / P.ratio) * P.cn + x / P.ratio;
}

// The sum of the area and of the rain times the area over the cells of the
// block `c`.
fn rain_of_block(c: u32) -> vec2<f32> {
    var area = vec2<f32>(0.0, 0.0);
    var rain = vec2<f32>(0.0, 0.0);
    for (var dy = 0u; dy < P.ratio; dy++) {
        for (var dx = 0u; dx < P.ratio; dx++) {
            let i = block_cell(c, dx, dy);
            let a = mterr[i * T + 6u];
            area = add2(area, a);
            rain = add2(rain, a * air[A_PRECIP * P.nm + i]);
        }
    }
    return vec2<f32>(area.x + area.y, rain.x + rain.y);
}

// The first coefficient of the rain of each core cell: its rain.
@compute @workgroup_size(64)
fn precip_init(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = id.x;
    if c >= P.nc {
        return;
    }
    prain[c] = max(means[M_PRECIP * P.nc + c], 0.0);
}

// The rain of each model cell: the spline of the coefficients, at least 0.
@compute @workgroup_size(64)
fn precip_fill(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= P.nm {
        return;
    }
    corners(i);
    let land = mterr[i * T] > 0.5;
    air[A_PRECIP * P.nm + i] = max(kind_mean(3u, 0u, land), 0.0);
}

// One pass of the coefficient of each core cell: it adds the rain of the
// core less the mean rain of the block.
@compute @workgroup_size(64)
fn precip_update(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = id.x;
    if c >= P.nc {
        return;
    }
    let sums = rain_of_block(c);
    prain[c] += max(means[M_PRECIP * P.nc + c], 0.0) - sums.y / sums.x;
}

// The water of the rain of each block, and the water of the core in it.
@compute @workgroup_size(64)
fn precip_blocks(@builtin(global_invocation_id) id: vec3<u32>) {
    let c = id.x;
    if c >= P.nc {
        return;
    }
    let sums = rain_of_block(c);
    prain[P.nc + c] = sums.y;
    prain[2u * P.nc + c] = max(means[M_PRECIP * P.nc + c], 0.0) * sums.x;
}

// The factor that makes the total of the rain the water of the core, or -1
// where the cells have no rain.
@compute @workgroup_size(64)
fn precip_total(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x != 0u {
        return;
    }
    var total = vec2<f32>(0.0, 0.0);
    var target_total = vec2<f32>(0.0, 0.0);
    for (var c = 0u; c < P.nc; c++) {
        total = add2(total, prain[P.nc + c]);
        target_total = add2(target_total, prain[2u * P.nc + c]);
    }
    let t = total.x + total.y;
    var scale = -1.0;
    if t > 0.0 {
        scale = (target_total.x + target_total.y) / t;
    }
    prain[3u * P.nc] = scale;
}

@compute @workgroup_size(64)
fn precip_finish(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= P.nm {
        return;
    }
    let scale = prain[3u * P.nc];
    if scale >= 0.0 {
        air[A_PRECIP * P.nm + i] *= scale;
    } else {
        air[A_PRECIP * P.nm + i] = max(means[M_PRECIP * P.nc + i_block(i)], 0.0);
    }
}
