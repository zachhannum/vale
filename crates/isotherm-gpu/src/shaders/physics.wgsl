// The column physics of the atmosphere on the GPU, in f32: one thread for each
// column, as `isotherm_sim::atmos::column::step_column`. The stages share a
// scratch buffer in which each column is contiguous (cell major, the level
// fastest): a field has `P.stride` = L + 1 values.
//
// The geopotential in the scratch is relative to the ground, so that the
// dry static energy and the heights of the boundary layer do not lose digits.
// The wind is a vector of 3 components of the cell: every operation of the
// column is linear in the wind or uses its length, so the basis does not
// matter.

struct Params {
    n: u32, l: u32, refresh: u32, stride: u32,
    dt: f32, g: f32, p0: f32, lv: f32,
    diffusivity: f32, pexp: f32, k_h2o: f32, w_ref: f32,
    tau_cloud: f32, rh_sbm: f32, tau_sbm: f32, rh_crit: f32,
    r_clear0: f32, r_clear1: f32, r_cloud0: f32, r_cloud1: f32,
    a_clear0: f32, a_clear1: f32, a_cloud0: f32, a_cloud1: f32,
    cc0: f32, cc1: f32, cc_max: f32, clouds: u32,
    st0: f32, st1: f32, st_top: f32, st_layer: f32,
    kappa_vk: f32, ri_c: f32, f_b: f32, gust: f32,
    tofd0: f32, tofd1: f32, tofd2: f32, tofd3: f32,
    gray_fl: f32, gray_on: u32, pad0: u32, pad1: u32,
    byrne_a: f32, byrne_b: f32, dry_earth: f32, mu0: f32,
    sun_vis: f32, sun_ir: f32, cloud_w0: f32, cloud_ha: f32,
    cloud_d: f32, cloud_kl: f32, cloud_re: f32, cloud_chi: f32,
    oz_scale: f32, pad4: u32, pad5: u32, pad6: u32,
}

@group(0) @binding(0) var<uniform> P: Params;
@group(0) @binding(1) var<storage, read_write> ps: array<f32>;
@group(0) @binding(2) var<storage, read_write> tt: array<f32>;
@group(0) @binding(3) var<storage, read_write> qq: array<f32>;
@group(0) @binding(4) var<storage, read_write> ww: array<vec4<f32>>;
// (A, B, dA, dB) of the half level k: the pressure is A + B p_s, and the
// thickness of level k is dA + dB p_s.
@group(0) @binding(5) var<storage, read_write> lv: array<vec4<f32>>;
// (phi_s, a1, dry_tau, 0) and (insolation of the 2 bands, 0, 0) of a column.
@group(0) @binding(6) var<storage, read_write> cin: array<vec4<f32>>;
// 3 tiles of 12 values, each with the column fastest: share, t_s, wetness, z0, albedo 0, albedo 1,
// capacity, conductance, t_deep.
@group(0) @binding(7) var<storage, read_write> tiles: array<f32>;
// The cache of the columns: 3 fields (the heating of the longwave and of the
// shortwave, the clouds) and 16 scalars, each with the column fastest.
@group(0) @binding(8) var<storage, read_write> cache: array<f32>;
@group(0) @binding(9) var<storage, read_write> scr: array<f32>;
@group(0) @binding(10) var<storage, read_write> outp: array<f32>;
@group(0) @binding(11) var<storage, read_write> tend_t: array<f32>;
@group(0) @binding(12) var<storage, read_write> tend_q: array<f32>;
@group(0) @binding(13) var<storage, read_write> tend_w: array<vec4<f32>>;

const R_D: f32 = 287.04;
const CP: f32 = 1004.64;
const KAPPA: f32 = 287.04 / 1004.64;
const SIGMA: f32 = 5.670374e-8;
const LN2: f32 = 0.6931472;
const DAY_S: f32 = 86400.0;
const DRY_LINEAR: f32 = 0.1;

const NF: u32 = 34u;
const F_T: u32 = 0u;
const F_Q: u32 = 1u;
const F_W: u32 = 2u;     // 3 fields
const F_PH: u32 = 5u;
const F_PF: u32 = 6u;
const F_PHI: u32 = 7u;
const F_PHH: u32 = 8u;
const F_TAU: u32 = 9u;
const F_UP: u32 = 10u;
const F_DN: u32 = 11u;
const F_COND: u32 = 12u;
const F_TREF: u32 = 13u;
const F_QREF: u32 = 14u;
const F_DTC: u32 = 15u;
const F_DQC: u32 = 16u;
const F_E: u32 = 17u;    // 10 fields
const F_DRAG: u32 = 27u;
const F_W0: u32 = 28u;   // 3 fields
const F_BINT: u32 = 31u;
const F_HEAT: u32 = 32u;
const F_PI: u32 = 33u;
// The longwave and the shortwave use the fields of the boundary layer as work
// space; `phys_bound` writes them before it reads them.
const F_TAUW: u32 = 17u;
const F_FW: u32 = 18u;
const F_UPW: u32 = 19u;
const F_DNW: u32 = 20u;
const F_PATH: u32 = 21u;
const F_PATH2: u32 = 22u;
const F_CD: u32 = 23u;
const F_RF: u32 = 24u;
const F_FO: u32 = 25u;
const F_TAUO: u32 = 26u;
// The share, the coefficient, and the pressure exponent of each term of the
// ozone band, as `radiation::OZONE_TERMS`.
const OZONE_TERMS = array<vec3<f32>, 3>(
    vec3<f32>(0.5887, 0.168, 0.483),
    vec3<f32>(0.3239, 2.513, 0.559),
    vec3<f32>(0.0863, 33.59, 0.189),
);

// The scalars of the cache.
const C_VALID: u32 = 0u;
const C_COVER: u32 = 1u;
const C_OLR: u32 = 2u;
const C_LWD: u32 = 3u;
const C_LWU: u32 = 4u;
const C_SWA: u32 = 5u;
const C_SWD: u32 = 6u;   // 2
const C_REF: u32 = 8u;   // 2
const C_RAIN: u32 = 10u;
const C_BASE: u32 = 11u;
const C_TOP: u32 = 12u;
const C_LWMJ: u32 = 13u;

// The outputs of a column.
const O_PC: u32 = 0u;
const O_PL: u32 = 1u;
const O_OLR: u32 = 2u;
const O_LWD: u32 = 3u;
const O_SWA: u32 = 4u;
const O_SWD: u32 = 5u;   // 2
const O_REF: u32 = 7u;   // 2
const O_SWR: u32 = 9u;
const O_COV: u32 = 10u;
const O_LAPSE: u32 = 11u;
const O_TA: u32 = 12u;
const O_QA: u32 = 13u;
const O_WA: u32 = 14u;   // 3
const O_LWM: u32 = 17u;
const O_LWMS: u32 = 18u;
const O_TOP: u32 = 19u;
const O_BASE: u32 = 20u;
const O_TILE: u32 = 24u; // 3 x 10: sensible, latent, evaporation, lw_net, conduction, stress (3), exchange, delta_t
const O_STRESS: u32 = 54u; // 3
const O_ORO: u32 = 57u;  // 3
const O_ZA: u32 = 60u;
const O_H: u32 = 61u;
const O_LWC: u32 = 62u;
const O_KE: u32 = 63u;
const OUT_STRIDE: u32 = 64u;

var<private> ci: u32;
var<private> psv: f32;

fn begin(id: vec3<u32>) -> bool {
    if id.x >= P.n { return false; }
    ci = id.x;
    psv = ps[ci];
    return true;
}

// The arrays of the work of a column have the column as the fastest index, so
// that the threads of a warp read and write adjacent words.
fn rd(f: u32, k: u32) -> f32 { return scr[(f * P.stride + k) * P.n + ci]; }
fn wr(f: u32, k: u32, v: f32) { scr[(f * P.stride + k) * P.n + ci] = v; }
fn cr(f: u32, k: u32) -> f32 { return cache[(f * P.stride + k) * P.n + ci]; }
fn cw(f: u32, k: u32, v: f32) { cache[(f * P.stride + k) * P.n + ci] = v; }
fn cg(j: u32) -> f32 { return cache[(3u * P.stride + j) * P.n + ci]; }
fn cs(j: u32, v: f32) { cache[(3u * P.stride + j) * P.n + ci] = v; }
fn op(j: u32, v: f32) { outp[j * P.n + ci] = v; }
fn tl(i: u32, j: u32) -> f32 { return tiles[(i * 12u + j) * P.n + ci]; }
fn tls(i: u32, j: u32, v: f32) { tiles[(i * 12u + j) * P.n + ci] = v; }
fn dpk(k: u32) -> f32 { return lv[k].z + lv[k].w * psv; }
fn wv(k: u32) -> vec3<f32> { return vec3<f32>(rd(F_W, k), rd(F_W + 1u, k), rd(F_W + 2u, k)); }
fn wset3(f: u32, k: u32, v: vec3<f32>) {
    wr(f, k, v.x);
    wr(f + 1u, k, v.y);
    wr(f + 2u, k, v.z);
}
fn wset(k: u32, v: vec3<f32>) { wset3(F_W, k, v); }
fn pick(a: f32, b: f32, i: u32) -> f32 { if i == 0u { return a; } return b; }

fn expm1_(x: f32) -> f32 {
    if abs(x) < 0.5 {
        var term = x;
        var sum = 0.0;
        for (var j = 2u; j <= 12u; j++) {
            sum += term;
            term *= x / f32(j);
        }
        return sum;
    }
    return exp(x) - 1.0;
}

fn log1p_(x: f32) -> f32 {
    let u1 = 1.0 + x;
    if u1 == 1.0 { return x; }
    return log(u1) * x / (u1 - 1.0);
}

// 1 - ln(1 + x) / x, without the cancellation for a thin level.
fn alpha_of(x: f32) -> f32 {
    if x < 0.3 {
        var term = x;
        var sum = 0.0;
        var sign = 1.0;
        for (var j = 1u; j <= 20u; j++) {
            sum += sign * term / f32(j + 1u);
            term *= x;
            sign = -sign;
        }
        return sum;
    }
    return 1.0 - log(1.0 + x) / x;
}

// The saturation humidity and its slope, as `isotherm_sim::model::saturation`.
fn sat(t0: f32, p: f32) -> vec2<f32> {
    let t = max(t0, 100.0);
    let es = 611.2 * exp(17.67 * (t - 273.15) / (t - 29.65));
    let room = p - 0.378 * es;
    if es >= p || room <= 0.0 { return vec2<f32>(1.0, 0.0); }
    let q = 0.622 * es / room;
    if q >= 1.0 { return vec2<f32>(1.0, 0.0); }
    let dln = 17.67 * 243.5 / ((t - 29.65) * (t - 29.65));
    return vec2<f32>(q, q * dln * p / room);
}

// ---------------------------------------------------------------------------
// The state of the column and its geopotential.

@compute @workgroup_size(64)
fn phys_prep(@builtin(global_invocation_id) id: vec3<u32>) {
    if !begin(id) { return; }
    let l = P.l;
    for (var j = 0u; j < OUT_STRIDE; j++) { op(j, 0.0); }
    for (var k = 0u; k <= l; k++) {
        wr(F_PH, k, lv[k].x + lv[k].y * psv);
    }
    for (var k = 0u; k < l; k++) {
        wr(F_PF, k, 0.5 * (rd(F_PH, k) + rd(F_PH, k + 1u)));
        wr(F_T, k, tt[ci * l + k]);
        wr(F_Q, k, qq[ci * l + k]);
        wset(k, ww[ci * l + k].xyz);
    }
    wr(F_PHH, l, 0.0);
    for (var kk = 0u; kk < l; kk++) {
        let k = l - 1u - kk;
        let tk = rd(F_T, k);
        if k == 0u {
            let v = rd(F_PHH, 1u) + LN2 * R_D * tk;
            wr(F_PHI, 0u, v);
            wr(F_PHH, 0u, v);
        } else {
            let x = dpk(k) / rd(F_PH, k);
            let lam = log1p_(x);
            wr(F_PHI, k, rd(F_PHH, k + 1u) + alpha_of(x) * R_D * tk);
            wr(F_PHH, k, rd(F_PHH, k + 1u) + R_D * tk * lam);
        }
    }
}

// ---------------------------------------------------------------------------
// The radiation: clouds, optical depth, longwave and shortwave.

fn stratus_c() -> f32 {
    let l = P.l;
    let target_p = P.st_top * psv;
    var t_top = rd(F_T, l - 1u);
    if target_p <= rd(F_PF, 0u) {
        t_top = rd(F_T, 0u);
    } else {
        for (var k = 0u; k + 1u < l; k++) {
            if rd(F_PF, k + 1u) >= target_p {
                let w = log(target_p / rd(F_PF, k)) / log(rd(F_PF, k + 1u) / rd(F_PF, k));
                t_top = rd(F_T, k) + w * (rd(F_T, k + 1u) - rd(F_T, k));
                break;
            }
        }
    }
    let lts = t_top * pow(psv / target_p, KAPPA)
        - rd(F_T, l - 1u) * pow(psv / rd(F_PF, l - 1u), KAPPA);
    return clamp(P.st0 * lts - P.st1, 0.0, 1.0);
}

// The share of the Planck emission that falls in the window band (833 to
// 1250 cm^-1), by the quadrature of 6 points, as `radiation::window_share`.
// The wavenumber is in units of 1e5 per metre, so that the radiation constant
// and the cube of the wavenumber stay in range. The exponent is limited to
// 80: e^80 = 5.5e34 is within f32 and the term is 0 there.
fn window_share(t_in: f32) -> f32 { return band_share(t_in, 1.0416667, 0.20833333); }
// The share of the ozone band, 980 to 1100 cm⁻¹, as `radiation::ozone_share`.
fn ozone_share(t_in: f32) -> f32 { return band_share(t_in, 1.04, 0.06); }
fn band_share(t_in: f32, mid: f32, half: f32) -> f32 {
    let t = max(t_in, 20.0);
    var sum = 0.0;
    for (var i = 0u; i < 3u; i++) {
        var gx = 0.2386192;
        var gw = 0.46791393;
        if i == 1u { gx = 0.6612094; gw = 0.36076157; }
        if i == 2u { gx = 0.9324695; gw = 0.17132449; }
        for (var s = 0u; s < 2u; s++) {
            var x = mid + half * gx;
            if s == 1u { x = mid - half * gx; }
            let e = exp(min(1438.7769 * x / t, 80.0));
            sum += gw * 0.37417719 * x * x * x / (e - 1.0);
        }
    }
    let t2 = t * t;
    return sum * half * 1.0e5 / (SIGMA * t2 * t2);
}

// The source of layer k in the band: 0 the rest, 1 the window without the
// ozone band, 2 the ozone band.
fn bsrc(k: u32, band: u32) -> f32 {
    let t = rd(F_T, k);
    let t2 = t * t;
    let b = SIGMA * t2 * t2;
    let f = rd(F_FW, k);
    let fo = rd(F_FO, k);
    if band == 1u { return b * (f - fo); }
    if band == 2u { return b * fo; }
    return b * (1.0 - f);
}
fn tmid(tf: u32, k: u32) -> f32 { return 0.5 * (rd(tf, k) + rd(tf, k + 1u)); }
fn slope_of(tf: u32, band: u32, k0: u32, k1: u32) -> f32 {
    let span = tmid(tf, k1) - tmid(tf, k0);
    if span > 1e-12 { return (bsrc(k1, band) - bsrc(k0, band)) / span; }
    return 0.0;
}

// (transmissivity, (1 - t) / dtau) of the clear or the cloudy part of layer k.
// The cloud depth is in F_HEAT. (1 - t) is computed as -expm1(-dtau), which
// does not lose the digits for a thin layer.
fn layer(tf: u32, k: u32, cloudy: bool) -> vec2<f32> {
    var dtau = rd(tf, k + 1u) - rd(tf, k);
    if cloudy { dtau += rd(F_HEAT, k); }
    let trans = exp(-dtau);
    var phi = 1.0 - 0.5 * dtau;
    if dtau > 1e-6 { phi = -expm1_(-dtau) / dtau; }
    return vec2<f32>(trans, phi);
}

// The split of the streams (cloudy, clear) of a layer with the cloud fraction
// a into the next layer with the fraction b, as `radiation::overlap`.
fn overlap(cld: f32, clr: f32, a: f32, b: f32) -> vec2<f32> {
    let m = min(a, b);
    var cc = 0.0;
    if a > 1e-12 { cc = cld * m / a; }
    var rc = 0.0;
    if a < 1.0 - 1e-12 { rc = clr * (b - m) / (1.0 - a); }
    return vec2<f32>(cc + rc, cld - cc + clr - rc);
}

// The solve of one band, as `solve_band`: `tf` the field of the optical depth,
// `band` the band of `bsrc`, `ground` the source of the ground, the fluxes in `fu` and
// `fd`.
fn solve_band(tf: u32, band: u32, ground: f32, fu: u32, fd: u32) {
    let l = P.l;
    for (var k = 0u; k < l; k++) {
        var s = 0.0;
        if k > 0u && k + 1u < l {
            let lo = slope_of(tf, band, k - 1u, k);
            let hi = slope_of(tf, band, k, k + 1u);
            if lo * hi > 0.0 {
                let m = min(min(abs(0.5 * (lo + hi)), 2.0 * abs(lo)), 2.0 * abs(hi));
                s = select(-m, m, lo > 0.0);
            }
        } else if k == 0u && k + 1u < l {
            s = slope_of(tf, band, k, k + 1u);
        } else if k > 0u {
            s = slope_of(tf, band, k - 1u, k);
        }
        let d = s * (rd(tf, k + 1u) - rd(tf, k));
        let b = bsrc(k, band);
        wr(F_BINT, k, clamp(d, -2.0 * b, 2.0 * b));
    }
    var cld = 0.0;
    var clr = 0.0;
    var a = 0.0;
    wr(fd, 0u, 0.0);
    for (var k = 0u; k < l; k++) {
        let c = clamp(cr(2u, k), 0.0, 1.0);
        let o = overlap(cld, clr, a, c);
        cld = o.x;
        clr = o.y;
        let bk = bsrc(k, band);
        let b0 = bk - 0.5 * rd(F_BINT, k);
        let b1 = bk + 0.5 * rd(F_BINT, k);
        let t0 = layer(tf, k, false);
        clr = max(clr * t0.x + (1.0 - c) * (b1 - b0 * t0.x - (b1 - b0) * t0.y), 0.0);
        // With no cloud in the layer the cloudy stream is 0 (the overlap
        // gives it 0), and the exact result of the line is 0 too.
        if c > 0.0 {
            let t1 = layer(tf, k, true);
            cld = max(cld * t1.x + c * (b1 - b0 * t1.x - (b1 - b0) * t1.y), 0.0);
        } else {
            cld = 0.0;
        }
        wr(fd, k + 1u, clr + cld);
        a = c;
    }
    wr(fu, l, ground);
    cld = 0.0;
    clr = ground;
    a = 0.0;
    for (var kk = 0u; kk < l; kk++) {
        let k = l - 1u - kk;
        let c = clamp(cr(2u, k), 0.0, 1.0);
        let o = overlap(cld, clr, a, c);
        cld = o.x;
        clr = o.y;
        let bk = bsrc(k, band);
        let b0 = bk - 0.5 * rd(F_BINT, k);
        let b1 = bk + 0.5 * rd(F_BINT, k);
        let t0 = layer(tf, k, false);
        clr = max(clr * t0.x + (1.0 - c) * (b0 - b1 * t0.x + (b1 - b0) * t0.y), 0.0);
        if c > 0.0 {
            let t1 = layer(tf, k, true);
            cld = max(cld * t1.x + c * (b0 - b1 * t1.x + (b1 - b0) * t1.y), 0.0);
        } else {
            cld = 0.0;
        }
        wr(fu, k, clr + cld);
        a = c;
    }
}

// The shortwave of Lacis and Hansen (1974), as in `radiation.rs`.
fn ozone_absorption(x: f32) -> f32 {
    if x <= 0.0 { return 0.0; }
    let y = 103.63 * x;
    return 0.02118 * x / (1.0 + 0.042 * x + 0.000323 * x * x)
        + 1.08173 * x / pow(1.0 + 138.57 * x, 0.805)
        + 0.0658 * x / (1.0 + y * y * y);
}
fn water_absorption(y: f32) -> f32 {
    if y <= 0.0 { return 0.0; }
    return 2.9 * y / (pow(1.0 + 141.5 * y, 0.635) + 5.925 * y);
}
fn ozone_above(p: f32) -> f32 {
    if p <= 0.0 { return 0.0; }
    let z = 7.3e3 * log(P.p0 / p);
    return 0.3 * (1.0 + exp(-4.0)) / (1.0 + exp((z - 20.0e3) / 5.0e3));
}
// The absorbed share of the Sun in the band for the path x.
fn band_abs(b: u32, x: f32) -> f32 {
    if b == 0u { return ozone_absorption(x) / P.sun_vis; }
    return water_absorption(x) / P.sun_ir;
}
// The absorption of the beam that goes up from the edge `edge`.
fn add_refl(b: u32, edge: u32, flux: f32, m: f32, back: f32) {
    if flux <= 0.0 { return; }
    let pr = rd(F_PATH, edge);
    var x_top = m * pr + back * (pr - rd(F_PATH, 0u));
    var a_top = band_abs(b, x_top);
    for (var k = 0u; k < edge; k++) {
        let x_bot = m * pr + back * (pr - rd(F_PATH, k + 1u));
        let a_bot = band_abs(b, x_bot);
        wr(F_RF, k, rd(F_RF, k) + flux * (a_top - a_bot));
        a_top = a_bot;
    }
}

@compute @workgroup_size(64)
fn phys_rad(@builtin(global_invocation_id) id: vec3<u32>) {
    if !begin(id) { return; }
    let l = P.l;
    if P.refresh == 0u && cg(C_VALID) > 0.5 { return; }
    let g = P.g;
    // The clouds.
    // The layer cloud forms from the tropopause down (`first_tropospheric_level`).
    var first = 0u;
    var found = false;
    for (var kk = l - 1u; kk >= 1u; kk--) {
        if rd(F_PF, kk) > 0.3 * psv { continue; }
        let dz = 287.0 / 9.81 * 0.5 * (rd(F_T, kk) + rd(F_T, kk - 1u)) * log(rd(F_PF, kk) / rd(F_PF, kk - 1u));
        if (rd(F_T, kk - 1u) - rd(F_T, kk)) / dz * 1000.0 < 2.0 { first = kk - 1u; found = true; break; }
    }
    if !found {
        for (var kk = 0u; kk < l; kk++) {
            if rd(F_PF, kk) > 0.1 * psv { first = kk; break; }
        }
    }
    for (var k = 0u; k < l; k++) {
        let qs = sat(rd(F_T, k), rd(F_PF, k)).x;
        var c = 0.0;
        if k >= first { c = clamp((rd(F_Q, k) / qs - P.rh_crit) / (1.0 - P.rh_crit), 0.0, 1.0); }
        cw(2u, k, c * c);
    }
    let mm = cg(C_RAIN) * DAY_S;
    let ctop = i32(cg(C_TOP));
    if ctop >= 0 && mm > 0.0 {
        let c = clamp(P.cc0 + P.cc1 * log(mm), 0.0, P.cc_max);
        let last = min(u32(cg(C_BASE)), l - 1u);
        for (var k = u32(ctop); k <= last; k++) {
            cw(2u, k, max(cr(2u, k), c));
        }
    }
    let water = tl(1u, 0u);
    if water > 0.0 {
        let c = water * stratus_c();
        if c > 0.0 {
            let target_p = P.st_layer * psv;
            var best = l - 1u;
            var bd = 1e30;
            for (var k = 0u; k < l; k++) {
                let d = abs(rd(F_PF, k) - target_p);
                if d < bd { bd = d; best = k; }
            }
            cw(2u, best, max(cr(2u, best), c));
        }
    }
    if P.clouds == 0u {
        for (var k = 0u; k < l; k++) { cw(2u, k, 0.0); }
    }
    // The cover, with the overlap of Geleyn and Hollingsworth (1979), as
    // `clouds::total_cover`.
    var clear_c = 1.0;
    var above = 0.0;
    var full = false;
    for (var k = 0u; k < l; k++) {
        let c = clamp(cr(2u, k), 0.0, 1.0);
        if above >= 1.0 { full = true; break; }
        clear_c *= (1.0 - max(c, above)) / (1.0 - above);
        above = c;
    }
    var cover = 1.0 - clear_c;
    if full { cover = 1.0; }
    cs(C_COVER, cover);

    // The optical depth.
    var w = 0.0;
    for (var k = 0u; k < l; k++) { w += max(rd(F_Q, k), 0.0) * dpk(k); }
    w = w / g;
    let factor = P.diffusivity * pow(psv / P.p0, P.pexp);
    let dry_part = factor * max(cin[2u * ci].z, 0.0);
    wr(F_TAU, 0u, 0.0);
    wr(F_TAUW, 0u, 0.0);
    if P.gray_on != 0u {
        for (var k = 0u; k < l; k++) {
            let sg = rd(F_PH, k + 1u) / psv;
            let s2 = sg * sg;
            wr(F_TAU, k + 1u, dry_part * (P.gray_fl * sg + (1.0 - P.gray_fl) * s2 * s2));
            wr(F_TAUW, k + 1u, 0.0);
        }
    } else {
        // Byrne and O'Gorman (2013) for the rest band, and the water vapour
        // continuum of Williams (2025) for the window band.
        let mu = max(cin[2u * ci].z, 0.0) / P.dry_earth;
        var acc = 0.0;
        var accw = 0.0;
        for (var k = 0u; k < l; k++) {
            let dp = rd(F_PH, k + 1u) - rd(F_PH, k);
            let qk = max(rd(F_Q, k), 0.0);
            acc += (P.byrne_a * mu + P.byrne_b * qk) * dp / psv;
            wr(F_TAU, k + 1u, acc);
            let p = 0.5 * (rd(F_PH, k) + rd(F_PH, k + 1u));
            let pv = qk * p / (0.622 + 0.378 * qk);
            let kappa = 0.004 * (pv / 223.85) * exp(0.02 * (260.0 - rd(F_T, k)));
            accw += 1.5 * kappa * qk * dp / g;
            wr(F_TAUW, k + 1u, accw);
        }
    }

    // The cloud optical depth of CCM3 (Kiehl et al. 1998), in F_HEAT, and
    // the sum of `c τ` of the shortwave, as `radiation::cloud_reflectance`.
    let h = P.cloud_ha * log1p_(w);
    var zc = 0.0;
    var sw_sum = 0.0;
    for (var kk = 0u; kk < l; kk++) {
        let k = l - 1u - kk;
        let dz = R_D * rd(F_T, k) / g * log(rd(F_PH, k + 1u) / max(rd(F_PH, k), 1e-9));
        let zm = zc + 0.5 * dz;
        zc += dz;
        var d = 0.0;
        if cr(2u, k) > 0.0 && h > 0.0 {
            let cwp = P.cloud_w0 * exp(-zm / h) * dz;
            let fi = clamp(-0.05 * (rd(F_T, k) - 273.15 + 10.0), 0.0, 1.0);
            let sg = 0.5 * (rd(F_PH, k) + rd(F_PH, k + 1u)) / rd(F_PH, l);
            var rei = 30.0 - 20.0 * sg / 0.4;
            if sg > 0.4 { rei = 10.0; }
            let kappa = P.cloud_kl * (1.0 - fi) + (0.005 + 1.0 / rei) * fi;
            d = P.cloud_d * kappa * cwp;
            sw_sum += min(cr(2u, k), 1.0) * 1.5 * cwp * ((1.0 - fi) / P.cloud_re + fi / (0.917 * rei));
        }
        wr(F_HEAT, k, d);
    }

    // The longwave.
    let windowed = P.gray_on == 0u;
    var t4 = 0.0;
    for (var i = 0u; i < 3u; i++) {
        let ts = tl(i, 1u);
        let t2 = ts * ts;
        t4 += tl(i, 0u) * t2 * t2;
    }
    var fg = 0.0;
    var fgo = 0.0;
    for (var k = 0u; k < l; k++) {
        var f = 0.0;
        var fo = 0.0;
        if windowed {
            f = window_share(rd(F_T, k));
            fo = ozone_share(rd(F_T, k));
        }
        wr(F_FW, k, f);
        wr(F_FO, k, fo);
    }
    if windowed {
        let ts = sqrt(sqrt(max(t4, 0.0)));
        fg = window_share(ts);
        fgo = ozone_share(ts);
    }
    let ground = SIGMA * t4;
    solve_band(F_TAU, 0u, ground * (1.0 - fg), F_UP, F_DN);
    if windowed {
        solve_band(F_TAUW, 1u, ground * (fg - fgo), F_UPW, F_DNW);
        for (var k = 0u; k <= l; k++) {
            wr(F_UP, k, rd(F_UP, k) + rd(F_UPW, k));
            wr(F_DN, k, rd(F_DN, k) + rd(F_DNW, k));
        }
        // The ozone band, one solve for each term of `radiation::OZONE_TERMS`:
        // the continuum and the scaled ozone path above the edge.
        for (var i = 0u; i < 3u; i++) {
            var terms = OZONE_TERMS;
            let term = terms[i];
            var acc = 0.0;
            var u_top = 0.0;
            wr(F_TAUO, 0u, rd(F_TAUW, 0u));
            for (var k = 0u; k < l; k++) {
                let u_bot = ozone_above(rd(F_PH, k + 1u));
                let p = 0.5 * (rd(F_PH, k) + rd(F_PH, k + 1u));
                acc += P.oz_scale * term.y * pow(p / 2500.0, term.z) * (u_bot - u_top);
                u_top = u_bot;
                wr(F_TAUO, k + 1u, rd(F_TAUW, k + 1u) + acc);
            }
            solve_band(F_TAUO, 2u, ground * fgo, F_UPW, F_DNW);
            for (var k = 0u; k <= l; k++) {
                wr(F_UP, k, rd(F_UP, k) + term.x * rd(F_UPW, k));
                wr(F_DN, k, rd(F_DN, k) + term.x * rd(F_DNW, k));
            }
        }
    }
    for (var k = 0u; k < l; k++) {
        let below = rd(F_UP, k + 1u) - rd(F_DN, k + 1u);
        let above = rd(F_UP, k) - rd(F_DN, k);
        cw(0u, k, (below - above) * g / (CP * dpk(k)));
    }
    cs(C_OLR, rd(F_UP, 0u));
    cs(C_LWD, rd(F_DN, l));
    cs(C_LWU, rd(F_UP, l));

    // The shortwave.
    var air = 0.0;
    var wc = 0.0;
    for (var k = 0u; k < l; k++) {
        wc += cr(2u, k) * dpk(k);
        cw(1u, k, 0.0);
    }
    var top = l;
    for (var k = 0u; k < l; k++) {
        if cr(2u, k) > 0.0 { top = k; break; }
    }
    let m = 35.0 / sqrt(1224.0 * max(P.mu0, 0.01) * max(P.mu0, 0.01) + 1.0);
    if P.gray_on == 0u {
        // The paths above each edge of the water vapour in cm, scaled by the
        // pressure and 1 / sqrt(T); `p1^2 - p0^2` is written as a product.
        var yw = 0.0;
        wr(F_PATH2, 0u, 0.0);
        for (var k = 0u; k < l; k++) {
            let dp2 = dpk(k) * (rd(F_PH, k) + rd(F_PH, k + 1u));
            let scale = sqrt(273.0 / max(rd(F_T, k), 100.0));
            yw += 0.1 * max(rd(F_Q, k), 0.0) * scale * dp2 / (2.0 * P.p0 * g);
            wr(F_PATH2, k + 1u, yw);
        }
        for (var n = 0u; n <= l; n++) { wr(F_PATH, n, ozone_above(rd(F_PH, n))); }
    }
    // The reflectance of the clouds per unit of cover (Sagan and Pollack
    // 1967, NASA TM 83901, Sect. 2.7), with the asymmetry factor 0.85.
    var r_cl = 0.0;
    if cover > 0.0 {
        let x = 0.75 * (1.0 - 0.85) * P.cloud_chi * sw_sum / cover;
        r_cl = x / (1.0 + x);
    }
    for (var b = 0u; b < 2u; b++) {
        let s = cin[2u * ci + 1u][b];
        if P.gray_on != 0u {
            let r = min(pick(P.r_clear0, P.r_clear1, b) + pick(P.r_cloud0, P.r_cloud1, b) * cover, 1.0);
            var clear = pick(P.a_clear0, P.a_clear1, b);
            var cloudy = pick(P.a_cloud0, P.a_cloud1, b) * cover;
            let room = max(1.0 - r, 0.0);
            if clear + cloudy > room {
                let sc = room / (clear + cloudy);
                clear *= sc;
                cloudy *= sc;
            }
            cs(C_REF + b, r);
            cs(C_SWD + b, s * (1.0 - r - clear - cloudy));
            air += s * (clear + cloudy);
            let tau0 = -log1p_(-min(clear, 0.999));
            for (var k = 0u; k < l; k++) {
                let a0 = rd(F_PH, k) / psv;
                let a1 = rd(F_PH, k + 1u) / psv;
                let beam0 = exp(-tau0 * pow(a0, 4.0));
                let beam1 = exp(-tau0 * pow(a1, 4.0));
                cw(1u, k, cr(1u, k) + s * (beam0 - beam1) * g / (CP * dpk(k)));
            }
            continue;
        }
        // The visible band: ozone. The infrared band: water vapour. The path
        // of the band is in F_PATH.
        if b == 1u {
            for (var n = 0u; n <= l; n++) { wr(F_PATH, n, rd(F_PATH2, n)); }
        }
        let rc = min(r_cl * cover, 1.0);
        let r = min(pick(P.r_clear0, P.r_clear1, b) + rc, 1.0);
        let ac = pick(P.a_cloud0, P.a_cloud1, b) * cover;
        let pass_f = max(1.0 - rc - ac, 0.0);
        var back = 1.9;
        if b == 1u { back = 1.66; }
        var dir = ac;
        var a_prev = band_abs(b, m * rd(F_PATH, 0u));
        for (var k = 0u; k < l; k++) {
            var f = 1.0;
            if k >= top { f = pass_f; }
            let a_next = band_abs(b, m * rd(F_PATH, k + 1u));
            let cd = f * (a_next - a_prev);
            a_prev = a_next;
            wr(F_CD, k, cd);
            wr(F_RF, k, 0.0);
            dir += cd;
        }
        add_refl(b, l, pick(P.r_clear0, P.r_clear1, b) * pass_f * pass_f, m, back);
        if top < l { add_refl(b, top, rc, m, back); }
        let room = max(1.0 - r, 0.0);
        var scale = 1.0;
        if dir > room { scale = room / dir; }
        var rsum = 0.0;
        for (var k = 0u; k < l; k++) { rsum += rd(F_RF, k); }
        var rscale = 1.0;
        if rsum > r { rscale = r / rsum; }
        cs(C_REF + b, r - rsum * rscale);
        cs(C_SWD + b, s * (1.0 - r - dir * scale));
        for (var k = 0u; k < l; k++) {
            let dp = dpk(k);
            var cloud_share = dp / (rd(F_PH, l) - rd(F_PH, 0u));
            if wc > 0.0 { cloud_share = cr(2u, k) * dp / wc; }
            let a = rd(F_CD, k) * scale + rd(F_RF, k) * rscale + ac * scale * cloud_share;
            air += s * a;
            cw(1u, k, cr(1u, k) + s * a * g / (CP * dp));
        }
    }
    cs(C_SWA, air);
    cs(C_VALID, 1.0);
    cs(C_LWMJ, 0.0);
}

// ---------------------------------------------------------------------------
// The convection: the held heating, then the simplified Betts-Miller scheme.

fn virt(t: f32, q: f32) -> f32 { return t * (1.0 + 0.608 * q); }

// The residual and the slope of the pseudo-adiabat at the temperature tp. The
// residual is c_p (tp - dry) + L (q_s(tp) - q_b), the difference of the
// moist static energy of the parcel with no large terms.
fn parcel_resid(tp: f32, p: f32, dry: f32, qb: f32) -> vec2<f32> {
    let s = sat(tp, p);
    return vec2<f32>(CP * (tp - dry) + P.lv * (s.x - qb), CP + P.lv * s.y);
}

@compute @workgroup_size(64)
fn phys_conv(@builtin(global_invocation_id) id: vec3<u32>) {
    if !begin(id) { return; }
    let l = P.l;
    let dt = P.dt;
    let g = P.g;
    for (var k = 0u; k < l; k++) {
        wr(F_T, k, rd(F_T, k) + (cr(0u, k) + cr(1u, k)) * dt);
    }
    // The parcel of the lowest level.
    let b = l - 1u;
    let qb = rd(F_Q, b);
    let s0 = CP * rd(F_T, b) + rd(F_PHI, b);
    var base = b;
    var found = false;
    var last = 0.0;
    for (var kk = 0u; kk < l; kk++) {
        let k = l - 1u - kk;
        let p = rd(F_PF, k);
        let dry = (s0 - rd(F_PHI, k)) / CP;
        let qs = sat(dry, p).x;
        if qb <= qs {
            wr(F_TREF, k, dry);
            wr(F_DQC, k, qb);
        } else {
            if !found {
                base = k;
                found = true;
            }
            var lo = dry;
            var hi = dry + 20.0;
            for (var j = 0u; j < 12u; j++) {
                if parcel_resid(hi, p, dry, qb).x >= 0.0 { break; }
                lo = hi;
                hi = dry + 2.0 * (hi - dry);
            }
            var tp = dry + 0.5 * (hi - dry);
            if last > lo && last < hi { tp = last; }
            for (var j = 0u; j < 20u; j++) {
                let fd = parcel_resid(tp, p, dry, qb);
                if abs(fd.x) < 0.05 { break; }
                if fd.x < 0.0 { lo = tp; } else { hi = tp; }
                let next = tp - fd.x / fd.y;
                if next > lo && next < hi { tp = next; } else { tp = 0.5 * (lo + hi); }
            }
            last = tp;
            wr(F_TREF, k, tp);
            wr(F_DQC, k, sat(tp, p).x);
        }
    }
    var top = -1;
    for (var kk = 0u; kk + 1u < l; kk++) {
        let k = l - 2u - kk;
        if virt(rd(F_TREF, k), rd(F_DQC, k)) > virt(rd(F_T, k), rd(F_Q, k)) {
            top = i32(k);
        } else if top >= 0 {
            break;
        }
    }
    op(O_BASE, f32(base));
    op(O_TOP, -1.0);
    cs(C_BASE, f32(base));
    cs(C_TOP, -1.0);
    cs(C_RAIN, 0.0);
    if top < 0 { return; }
    let utop = u32(top);
    let f = min(dt / P.tau_sbm, 1.0);
    var p_t = 0.0;
    var p_q = 0.0;
    var mass = 0.0;
    var q_sum = 0.0;
    var qref_sum = 0.0;
    for (var k = utop; k < l; k++) {
        let m = dpk(k) / g;
        let qs = sat(rd(F_TREF, k), rd(F_PF, k)).x;
        wr(F_QREF, k, P.rh_sbm * qs);
        wr(F_DTC, k, -(rd(F_T, k) - rd(F_TREF, k)) * f);
        wr(F_DQC, k, -(rd(F_Q, k) - rd(F_QREF, k)) * f);
        p_t += CP / P.lv * rd(F_DTC, k) * m;
        p_q -= rd(F_DQC, k) * m;
        mass += m;
        q_sum += rd(F_Q, k) * m;
        qref_sum += rd(F_QREF, k) * m;
    }
    if p_t <= 0.0 { return; }
    op(O_TOP, f32(top));
    var rain = 0.0;
    if p_q > 0.0 {
        let shift = (p_q - p_t) * P.lv / (CP * f * mass);
        for (var k = utop; k < l; k++) { wr(F_DTC, k, rd(F_DTC, k) + f * shift); }
        rain = p_q;
    } else {
        let fq = q_sum / qref_sum;
        var mean_t = 0.0;
        for (var k = utop; k < l; k++) {
            mean_t += (rd(F_TREF, k) - rd(F_T, k)) * dpk(k) / g;
        }
        mean_t = mean_t / mass;
        for (var k = utop; k < l; k++) {
            wr(F_DQC, k, -(rd(F_Q, k) - fq * rd(F_QREF, k)) * f);
            wr(F_DTC, k, -(rd(F_T, k) - (rd(F_TREF, k) - mean_t)) * f);
        }
    }
    for (var k = utop; k < l; k++) {
        wr(F_T, k, rd(F_T, k) + rd(F_DTC, k));
        wr(F_Q, k, rd(F_Q, k) + rd(F_DQC, k));
    }
    op(O_PC, rain / dt);
    cs(C_RAIN, rain / dt);
    if rain > 0.0 { cs(C_TOP, f32(top)); }
}

// ---------------------------------------------------------------------------
// The large-scale condensation and the dry adjustment.

@compute @workgroup_size(64)
fn phys_condense(@builtin(global_invocation_id) id: vec3<u32>) {
    if !begin(id) { return; }
    let l = P.l;
    var rain = 0.0;
    for (var k = 0u; k < l; k++) {
        let dp = dpk(k);
        var tk = rd(F_T, k);
        var qk = rd(F_Q, k);
        for (var j = 0u; j < 12u; j++) {
            let s = sat(tk, rd(F_PF, k));
            let excess = qk - s.x;
            if excess <= 2e-6 * max(s.x, 1e-12) { break; }
            let dq = excess / (1.0 + P.lv / CP * s.y);
            qk -= dq;
            tk += P.lv / CP * dq;
            rain += dq * dp / P.g;
        }
        wr(F_T, k, tk);
        wr(F_Q, k, qk);
    }
    op(O_PL, rain / P.dt);
}

@compute @workgroup_size(64)
fn phys_dry(@builtin(global_invocation_id) id: vec3<u32>) {
    if !begin(id) { return; }
    if P.gray_on != 0u { return; }
    let l = P.l;
    for (var k = 0u; k < l; k++) { wr(F_PI, k, pow(rd(F_PF, k) / 1.0e5, KAPPA)); }
    for (var sweep = 0u; sweep < 200u; sweep++) {
        var mixed = false;
        for (var kk = 0u; kk + 1u < l; kk++) {
            let a = l - 2u - kk;
            let b = a + 1u;
            let ta = rd(F_T, a);
            let tb = rd(F_T, b);
            if ta / rd(F_PI, a) >= tb / rd(F_PI, b) * (1.0 - 1e-6) { continue; }
            mixed = true;
            let dpa = dpk(a);
            let dpb = dpk(b);
            let w = dpa + dpb;
            let wa = wv(a);
            let wb = wv(b);
            let wm = (wa * dpa + wb * dpb) / w;
            let qm = (rd(F_Q, a) * dpa + rd(F_Q, b) * dpb) / w;
            let lost = 0.5 * dpa * dot(wa, wa) + 0.5 * dpb * dot(wb, wb) - 0.5 * w * dot(wm, wm);
            let heat = ta * dpa + tb * dpb + lost / CP;
            let theta = heat / (rd(F_PI, a) * dpa + rd(F_PI, b) * dpb);
            wr(F_T, a, theta * rd(F_PI, a));
            wr(F_T, b, theta * rd(F_PI, b));
            wr(F_Q, a, qm);
            wr(F_Q, b, qm);
            wset(a, wm);
            wset(b, wm);
        }
        if !mixed { break; }
    }
}

// ---------------------------------------------------------------------------
// The boundary layer and the surface fluxes of the tiles.

// The drag coefficients for momentum and for heat: the stable functions of
// Viterbo et al. (1999) with b = 5 and d = 1, as `drag_coefficients` of the CPU.
fn drag_coefficients(z_a: f32, z0: f32, ri: f32) -> vec2<f32> {
    let r = P.kappa_vk / log(max(z_a / z0, 1.0 + 1e-6));
    let neutral = r * r;
    if ri <= 0.0 { return vec2<f32>(neutral, neutral); }
    let root = sqrt(1.0 + ri);
    return vec2<f32>(neutral / (1.0 + 10.0 * ri / root), neutral / (1.0 + 10.0 * ri * root));
}

fn k_b(u_star: f32, ri: f32, ln_z0: f32, z: f32) -> f32 {
    let neutral = P.kappa_vk * u_star * z;
    if ri <= 0.0 { return neutral; }
    if ri >= P.ri_c { return 0.0; }
    let x = ri / P.ri_c;
    return neutral / (1.0 + x * max(log(z) - ln_z0, 0.0) / (1.0 - x));
}

fn diffusivity(u_star: f32, ri: f32, ln_z0: f32, h: f32, z: f32) -> f32 {
    if z >= h { return 0.0; }
    if z <= P.f_b * h { return k_b(u_star, ri, ln_z0, z); }
    let zb = P.f_b * h;
    let r = 1.0 - (z - zb) / ((1.0 - P.f_b) * h);
    return k_b(u_star, ri, ln_z0, zb) * (z / zb) * r * r;
}

fn free_diffusivity(shear2: f32, n2: f32, z: f32) -> f32 {
    let kz = 0.4 * max(z, 0.0);
    let l = kz * 30.0 / (kz + 30.0);
    let l2 = l * l;
    if n2 <= 0.0 { return l2 * sqrt(shear2 - 18.0 * n2); }
    let s2 = max(shear2, 1e-12);
    let ri = n2 / s2;
    return l2 * sqrt(s2) / (1.0 + 10.0 * ri * (1.0 + 8.0 * ri));
}

@compute @workgroup_size(64)
fn phys_bound(@builtin(global_invocation_id) id: vec3<u32>) {
    if !begin(id) { return; }
    let l = P.l;
    let b = l - 1u;
    let g = P.g;
    let dt = P.dt;
    let oro_a1 = cin[2u * ci].y;
    var sw_abs = array<f32, 3>(0.0, 0.0, 0.0);
    var reflected = 0.0;
    for (var band = 0u; band < 2u; band++) {
        let s = cin[2u * ci + 1u][band];
        let r = cg(C_REF + band);
        reflected += s * r;
        for (var i = 0u; i < 3u; i++) {
            let a = tl(i, 4u + band);
            let d = cg(C_SWD + band);
            sw_abs[i] += d * (1.0 - a) / (1.0 - a * r);
            reflected += tl(i, 0u) * d * a * (1.0 - r) / (1.0 - a * r);
        }
    }
    var emitted = 0.0;
    for (var i = 0u; i < 3u; i++) {
        let ts = tl(i, 1u);
        let t2 = ts * ts;
        emitted += tl(i, 0u) * SIGMA * t2 * t2;
    }
    op(O_SWR, reflected);
    let lw_down = cg(C_LWD);
    for (var k = 0u; k < l; k++) { wset3(F_W0, k, wv(k)); }

    // The surface layer.
    let z_a = max(rd(F_PHI, b) / g, 1.0);
    let w_b = wv(b);
    let speed_a = max(length(w_b), P.gust);
    let t_b = rd(F_T, b);
    let rho_a = rd(F_PF, b) / (R_D * t_b);
    let s_a = CP * t_b + rd(F_PHI, b);
    var c_h = array<f32, 3>(0.0, 0.0, 0.0);
    var c_m = array<f32, 3>(0.0, 0.0, 0.0);
    var drag_mean = 0.0;
    var ri_mean = 0.0;
    var ln_z0 = 0.0;
    for (var i = 0u; i < 3u; i++) {
        let share = tl(i, 0u);
        if share <= 0.0 { continue; }
        let s_s = CP * tl(i, 1u);
        let ri = g * z_a * (s_a - s_s) / (CP * t_b * speed_a * speed_a);
        let cd = drag_coefficients(z_a, tl(i, 3u), ri);
        c_h[i] = rho_a * cd.y * speed_a;
        c_m[i] = rho_a * cd.x * speed_a;
        drag_mean += share * cd.x;
        ri_mean += share * ri;
        ln_z0 += share * log(tl(i, 3u));
    }
    let u_star = speed_a * sqrt(drag_mean);

    // The height of the boundary layer.
    let sv_a = CP * t_b * (1.0 + 0.608 * rd(F_Q, b)) + rd(F_PHI, b);
    var height = max(rd(F_PHI, 0u) / g, z_a);
    var below = 0.0;
    var below_z = z_a;
    for (var kk = 0u; kk < b; kk++) {
        let k = b - 1u - kk;
        let wk = wv(k);
        let sp = max(dot(wk, wk), P.gust * P.gust);
        let zk = rd(F_PHI, k) / g;
        let svk = CP * rd(F_T, k) * (1.0 + 0.608 * rd(F_Q, k)) + rd(F_PHI, k);
        let ri = g * (zk - z_a) * (svk - sv_a) / (CP * t_b * sp);
        if ri > P.ri_c {
            height = below_z + (P.ri_c - below) / (ri - below) * (zk - below_z);
            break;
        }
        below = ri;
        below_z = zk;
    }
    op(O_ZA, z_a);
    op(O_H, height);

    // The conductance between the levels.
    for (var k = 0u; k < b; k++) {
        let z = rd(F_PHH, k + 1u) / g;
        var kd = diffusivity(u_star, ri_mean, ln_z0, height, z);
        {
            let dz = max((rd(F_PHI, k) - rd(F_PHI, k + 1u)) / g, 1.0);
            let dw = wv(k) - wv(k + 1u);
            let qk = rd(F_Q, k);
            let qn = rd(F_Q, k + 1u);
            let tv = 0.5 * (rd(F_T, k) * (1.0 + 0.608 * qk) + rd(F_T, k + 1u) * (1.0 + 0.608 * qn));
            let svk = CP * rd(F_T, k) * (1.0 + 0.608 * qk) + rd(F_PHI, k);
            let svn = CP * rd(F_T, k + 1u) * (1.0 + 0.608 * qn) + rd(F_PHI, k + 1u);
            let n2 = g * (svk - svn) / (CP * tv * dz);
            kd = max(kd, free_diffusivity(dot(dw, dw) / (dz * dz), n2, z));
        }
        let tm = 0.5 * (rd(F_T, k) + rd(F_T, k + 1u));
        let rho = rd(F_PH, k + 1u) / (R_D * tm);
        wr(F_COND, k, rho * rho * g * kd / (rd(F_PF, k + 1u) - rd(F_PF, k)));
    }

    // The orographic form drag, per unit of speed of the level.
    let a2 = oro_a1 * pow(0.003, 0.9);
    for (var k = 0u; k < l; k++) {
        var d = 0.0;
        if oro_a1 > 0.0 {
            let z = rd(F_PHI, k) / g;
            let coef = P.tofd0 * P.tofd1 * P.tofd2 * P.tofd3 * 2.109
                * exp(-pow(max(z, 0.0) / 1500.0, 1.5)) * a2 * pow(max(z, 1.0), -1.2);
            d = coef * length(wv(k));
        }
        wr(F_DRAG, k, d);
    }

    // The tiles: delta T = a + b s_n + d q_n.
    var hs0 = 0.0;
    var hss = 0.0;
    var hsq = 0.0;
    var hq0 = 0.0;
    var hqs = 0.0;
    var hqq = 0.0;
    var lin = array<vec3<f32>, 3>(vec3<f32>(0.0), vec3<f32>(0.0), vec3<f32>(0.0));
    var linq = array<vec2<f32>, 3>(vec2<f32>(0.0), vec2<f32>(0.0), vec2<f32>(0.0));
    for (var i = 0u; i < 3u; i++) {
        let w = tl(i, 0u);
        if w <= 0.0 { continue; }
        let ts = tl(i, 1u);
        let sq = sat(ts, psv);
        let s_s = CP * ts;
        let ch = c_h[i];
        let cq = ch * tl(i, 2u);
        let a_i = sw_abs[i] + lw_down - SIGMA * ts * ts * ts * ts + tl(i, 7u) * (tl(i, 8u) - ts);
        let b_i = 4.0 * SIGMA * ts * ts * ts + tl(i, 7u);
        let den = tl(i, 6u) / dt + b_i + ch * CP + P.lv * cq * sq.y;
        let a = (a_i - ch * s_s - P.lv * cq * sq.x) / den;
        let bs = ch / den;
        let dq = P.lv * cq / den;
        lin[i] = vec3<f32>(a, bs, dq);
        linq[i] = sq;
        hs0 += w * ch * (s_s + CP * a);
        hss += w * ch * (1.0 - CP * bs);
        hsq += w * ch * CP * dq;
        hq0 += w * cq * (sq.x + sq.y * a);
        hqs += w * cq * sq.y * bs;
        hqq += w * cq * (1.0 - sq.y * dq);
    }

    // The elimination from the top, x_k = e_k + f_k x_{k+1}, for s, q, and
    // the 3 components of the wind.
    for (var k = 0u; k < b; k++) {
        let m = dpk(k) / g;
        let up = rd(F_COND, k);
        var down = 0.0;
        if k > 0u { down = rd(F_COND, k - 1u); }
        for (var n = 0u; n < 5u; n++) {
            var old = rd(F_Q, k);
            if n == 0u { old = CP * rd(F_T, k) + rd(F_PHI, k); }
            if n >= 2u { old = rd(F_W + n - 2u, k); }
            var sink = 0.0;
            if n >= 2u { sink = m * rd(F_DRAG, k); }
            var e_prev = 0.0;
            var f_prev = 0.0;
            if k > 0u {
                e_prev = rd(F_E + n, k - 1u);
                f_prev = rd(F_E + 5u + n, k - 1u);
            }
            let den = m / dt + up + down * (1.0 - f_prev) + sink;
            wr(F_E + n, k, (m / dt * old + down * e_prev) / den);
            wr(F_E + 5u + n, k, up / den);
        }
    }
    // The lowest level: s and q as a 2 x 2 system, the wind with the drag.
    let c_b = rd(F_COND, b - 1u);
    let m = dpk(b) / g;
    let e_s = rd(F_E, b - 1u);
    let f_s = rd(F_E + 5u, b - 1u);
    let e_q = rd(F_E + 1u, b - 1u);
    let f_q = rd(F_E + 6u, b - 1u);
    let a11 = m / dt + hss + c_b * (1.0 - f_s);
    let a12 = -hsq;
    let r1 = m / dt * (CP * t_b + rd(F_PHI, b)) + hs0 + c_b * e_s;
    let a21 = -hqs;
    let a22 = m / dt + hqq + c_b * (1.0 - f_q);
    let r2 = m / dt * rd(F_Q, b) + hq0 + c_b * e_q;
    let det = a11 * a22 - a12 * a21;
    var xs = array<f32, 5>(0.0, 0.0, 0.0, 0.0, 0.0);
    xs[0] = (r1 * a22 - a12 * r2) / det;
    xs[1] = (a11 * r2 - a21 * r1) / det;
    var drag_sfc = 0.0;
    for (var i = 0u; i < 3u; i++) { drag_sfc += tl(i, 0u) * c_m[i]; }
    for (var n = 2u; n < 5u; n++) {
        let old = rd(F_W + n - 2u, b);
        let e_n = rd(F_E + n, b - 1u);
        let f_n = rd(F_E + 5u + n, b - 1u);
        let den = m / dt + drag_sfc + m * rd(F_DRAG, b) + c_b * (1.0 - f_n);
        xs[n] = (m / dt * old + c_b * e_n) / den;
    }
    let s_n = xs[0];
    let q_n = xs[1];
    let w_new_b = vec3<f32>(xs[2], xs[3], xs[4]);
    wr(F_T, b, (xs[0] - rd(F_PHI, b)) / CP);
    wr(F_Q, b, xs[1]);
    wset(b, w_new_b);
    for (var kk = 0u; kk < b; kk++) {
        let k = b - 1u - kk;
        for (var n = 0u; n < 5u; n++) {
            xs[n] = rd(F_E + n, k) + rd(F_E + 5u + n, k) * xs[n];
        }
        wr(F_T, k, (xs[0] - rd(F_PHI, k)) / CP);
        wr(F_Q, k, xs[1]);
        wset(k, vec3<f32>(xs[2], xs[3], xs[4]));
    }

    // The tiles.
    var stress = vec3<f32>(0.0);
    var lw_corr = 0.0;
    for (var i = 0u; i < 3u; i++) {
        let w = tl(i, 0u);
        if w <= 0.0 { continue; }
        let ts = tl(i, 1u);
        let lq = linq[i];
        let dtemp = lin[i].x + lin[i].y * s_n + lin[i].z * q_n;
        let ch = c_h[i];
        let cq = ch * tl(i, 2u);
        let s_s = CP * ts;
        let evap = cq * (lq.x + lq.y * dtemp - q_n);
        let t3 = ts * ts * ts;
        let o = O_TILE + 10u * i;
        op(o, ch * (s_s + CP * dtemp - s_n));
        op(o + 1u, P.lv * evap);
        op(o + 2u, evap);
        op(o + 3u, lw_down - SIGMA * t3 * ts - 4.0 * SIGMA * t3 * dtemp);
        op(o + 4u, tl(i, 7u) * (tl(i, 8u) - ts - dtemp));
        let st = c_m[i] * w_new_b;
        op(o + 5u, st.x);
        op(o + 6u, st.y);
        op(o + 7u, st.z);
        op(o + 8u, ch);
        op(o + 9u, dtemp);
        stress += w * st;
        lw_corr += w * 4.0 * SIGMA * t3 * dtemp;
        tls(i, 1u, ts + dtemp);
    }
    op(O_STRESS, stress.x);
    op(O_STRESS + 1u, stress.y);
    op(O_STRESS + 2u, stress.z);
    op(O_LWC, lw_corr);
    // The kinetic energy that the friction removes returns as heat.
    var total = 0.0;
    var gross = 0.0;
    for (var k = 0u; k < l; k++) {
        let w0 = vec3<f32>(rd(F_W0, k), rd(F_W0 + 1u, k), rd(F_W0 + 2u, k));
        let w1 = wv(k);
        let d = 0.5 * dpk(k) / g * (dot(w0, w0) - dot(w1, w1)) / dt;
        wr(F_DTC, k, d);
        total += d;
        gross += max(d, 0.0);
    }
    if total > 0.0 && gross > 0.0 {
        for (var k = 0u; k < l; k++) {
            let heat = max(rd(F_DTC, k), 0.0) * total / gross;
            wr(F_T, k, rd(F_T, k) + heat * dt / (CP * dpk(k) / g));
        }
        op(O_KE, total);
    }
    var oro = vec3<f32>(0.0);
    for (var k = 0u; k < l; k++) {
        oro += dpk(k) / g * rd(F_DRAG, k) * wv(k);
    }
    op(O_ORO, oro.x);
    op(O_ORO + 1u, oro.y);
    op(O_ORO + 2u, oro.z);
    let lw_mis = emitted + lw_corr - cg(C_LWU);
    op(O_LWM, lw_mis);
    let mj = cg(C_LWMJ) + lw_mis * dt;
    cs(C_LWMJ, mj);
    op(O_LWMS, mj);
}

// ---------------------------------------------------------------------------
// The outputs and the tendencies of the state.

@compute @workgroup_size(64)
fn phys_finish(@builtin(global_invocation_id) id: vec3<u32>) {
    if !begin(id) { return; }
    let l = P.l;
    let dt = P.dt;
    op(O_OLR, cg(C_OLR));
    op(O_LWD, cg(C_LWD));
    op(O_SWA, cg(C_SWA));
    for (var b = 0u; b < 2u; b++) {
        op(O_SWD + b, cg(C_SWD + b));
        op(O_REF + b, cg(C_REF + b));
    }
    op(O_COV, cg(C_COVER));
    op(O_TA, rd(F_T, l - 1u));
    op(O_QA, rd(F_Q, l - 1u));
    let wa = wv(l - 1u);
    op(O_WA, wa.x);
    op(O_WA + 1u, wa.y);
    op(O_WA + 2u, wa.z);
    if l >= 3u {
        let dz = (rd(F_PHI, l - 3u) - rd(F_PHI, l - 1u)) / P.g;
        op(O_LAPSE, clamp((rd(F_T, l - 1u) - rd(F_T, l - 3u)) / dz * 1000.0, 2.0, 9.8));
    }
    for (var k = 0u; k < l; k++) {
        let x = ci * l + k;
        tend_t[x] = (rd(F_T, k) - tt[x]) / dt;
        tend_q[x] = (rd(F_Q, k) - qq[x]) / dt;
        tend_w[x] = vec4<f32>((wv(k) - ww[x].xyz) / dt, 0.0);
    }
}
