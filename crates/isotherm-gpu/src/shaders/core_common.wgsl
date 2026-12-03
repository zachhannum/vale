// The shared part of the shaders of the dry core: the structs of the mesh
// tables, the terms of the levels, and the helpers of the column kernels. The
// declarations of the buffers come before this text and are made in
// `core/mod.rs` from the table of the buffers.
//
// Layout: a cell field is `x[i * L + k]`, an edge field `x[e * L + k]`, with
// the level `k` fastest. A thread takes one cell or edge and one level.
// A column kernel takes one column in a workgroup of 32 threads, one thread
// for each level.

struct Params {
    n: u32, ne: u32, nv: u32, l: u32,
    inv_a: f32, a: f32, dt: f32, beta: f32,
    w0: f32, w1: f32, w2: f32, old: f32,
    bco: f32, trap: u32, steps: u32, g: u32,
    rtr: f32, p_ref: f32, t_ref: f32, kappa: f32,
    nu4: f32, fdiv: f32, h: f32, sponge: f32,
    nsub: u32, heating: u32, sub_max: u32, nwg: u32,
    cp: f32, r_gas: f32, gravity: f32, pad1: f32,
    hs_ka: f32, hs_ks: f32, hs_kf: f32, hs_sb: f32,
    hs_dt: f32, hs_dth: f32, hs_tmin: f32, hs_p0: f32,
    frac: u32, pad2: u32, pad3: u32, pad4: u32,
    ref_t0: f32, ref_p0: f32, ref_c: f32, ref_ttop: f32,
}

struct SubIdx { s: u32, pad0: u32, pad1: u32, pad2: u32 }

struct CellA {
    edges: vec4<u32>, nbr: vec4<u32>, divw: vec4<f32>, lapw: vec4<f32>,
    misc: vec4<f32>, sl: vec4<f32>,
}
struct CellB { rc: array<vec4<f32>, 4>, rn: array<vec4<f32>, 4> }
struct CellC { m: array<vec4<f32>, 12> }
struct QuadT { c: array<vec4<u32>, 2>, w: array<vec4<f32>, 8> }
struct EdgeT {
    cv: vec4<u32>, a: vec4<f32>, b: vec4<f32>,
    s: vec4<f32>, t: vec4<f32>, mxt: vec4<f32>, slot: vec4<u32>,
}
struct EdgeM {
    c: array<vec4<u32>, 3>, mw: array<vec4<f32>, 3>, gw: array<vec4<f32>, 3>,
    ce: array<vec4<u32>, 2>, cw: array<vec4<f32>, 2>,
}
struct VertT { e: vec4<u32>, c: vec4<u32>, circ: vec4<f32>, w: vec4<f32>, f: vec4<f32> }

const R_GAS: f32 = 287.04;
const CP: f32 = 1004.64;
const KAPPA: f32 = 0.2857142857;
const LN2: f32 = 0.6931472;

// The index of a thread in a dispatch of up to 65535 x 65535 groups of 64.
fn gid(id: vec3<u32>) -> u32 { return id.x + id.y * 4194240u; }
// The index of the column of a workgroup.
fn col_of(wid: vec3<u32>) -> u32 { return wid.x + wid.y * 65535u; }

// Level tables: (a_up, b_up, a_dn, b_dn), (dA, dB, c_coef, dp_ref), (T mean, T mean - T ref).
fn lv0(k: u32) -> vec4<f32> { return lev[3u * k]; }
fn lv1(k: u32) -> vec4<f32> { return lev[3u * k + 1u]; }
fn lv2(k: u32) -> vec4<f32> { return lev[3u * k + 2u]; }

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

// ln(1 + x), by the formula of Kahan.
fn log1p_(x: f32) -> f32 {
    let u1 = 1.0 + x;
    if u1 == 1.0 { return x; }
    return log(u1) * x / (u1 - 1.0);
}

// exp(x) - 1, with a series for a small x.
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

// The reference profile of the pressure force, at x = ln(p / p0): see
// `Reference` of the CPU core.
fn ref_xtop() -> f32 {
    if P.ref_c > 0.0 { return log(P.ref_ttop / P.ref_t0) / P.ref_c; }
    return -1.0e30;
}

fn ref_t(x: f32) -> f32 {
    if x <= ref_xtop() { return P.ref_ttop; }
    return P.ref_t0 * exp(P.ref_c * x);
}

fn ref_lapse(x: f32) -> f32 {
    if P.ref_c > 0.0 { return -R_GAS * P.ref_t0 * expm1_(P.ref_c * x) / P.ref_c; }
    return -R_GAS * P.ref_t0 * x;
}

fn ref_phi(x: f32) -> f32 {
    let top = ref_xtop();
    if x >= top { return ref_lapse(x); }
    return ref_lapse(top) - R_GAS * P.ref_ttop * (x - top);
}

// ln(p / p0) of a full level from its terms: ln p_{k+1/2} - alpha_k.
fn x_full(tm: vec4<f32>) -> f32 {
    return log((tm.w + tm.x) / P.ref_p0) - tm.z;
}

// The temperature of cell-level x at level k less the reference profile.
fn tdev(x: u32, k: u32) -> f32 {
    return tabs(x, k) - ref_t(x_full(terms[x]));
}

// (dp, lambda, alpha, p_up) of level k at the surface pressure s. With
// x = dp / p_up, lambda is ln(1 + x), by the formula of Kahan that keeps the
// rounding of 1 + x out of the result.
fn terms_of(k: u32, s: f32) -> vec4<f32> {
    let l0 = lv0(k);
    let l1 = lv1(k);
    let up = l0.x + l0.y * s;
    let dp = l1.x + l1.y * s;
    if k == 0u {
        return vec4<f32>(dp, 0.0, LN2, up);
    }
    let x = dp / up;
    let u1 = 1.0 + x;
    var lam = x;
    if u1 != 1.0 { lam = log(u1) * x / (u1 - 1.0); }
    return vec4<f32>(dp, lam, alpha_of(x), up);
}

// The temperature of cell-level x at level k.
fn tabs(x: u32, k: u32) -> f32 { return t[x] + lv2(k).x; }

// The vector of the cell i at level k from the covariant wind of an array.
// The unit components of the 4 edges of a cell are in `cB`.
fn rec_u_ustar(i: u32, k: u32) -> vec3<f32> {
    let l = P.l;
    return cB[i].rc[0].xyz * ustar[cA[i].edges.x * l + k]
        + cB[i].rc[1].xyz * ustar[cA[i].edges.y * l + k]
        + cB[i].rc[2].xyz * ustar[cA[i].edges.z * l + k]
        + cB[i].rc[3].xyz * ustar[cA[i].edges.w * l + k];
}
fn rec_u_u(i: u32, k: u32) -> vec3<f32> {
    let l = P.l;
    return cB[i].rc[0].xyz * u[cA[i].edges.x * l + k]
        + cB[i].rc[1].xyz * u[cA[i].edges.y * l + k]
        + cB[i].rc[2].xyz * u[cA[i].edges.z * l + k]
        + cB[i].rc[3].xyz * u[cA[i].edges.w * l + k];
}
fn rec_u_e2(i: u32, k: u32) -> vec3<f32> {
    let l = P.l;
    return cB[i].rc[0].xyz * e2[cA[i].edges.x * l + k]
        + cB[i].rc[1].xyz * e2[cA[i].edges.y * l + k]
        + cB[i].rc[2].xyz * e2[cA[i].edges.z * l + k]
        + cB[i].rc[3].xyz * e2[cA[i].edges.w * l + k];
}

// The source of the wind of the generic kernels: 0 ustar, 1 u, 2 e2.
fn usrc(which: u32, idx: u32) -> f32 {
    if which == 0u { return ustar[idx]; }
    if which == 1u { return u[idx]; }
    return e2[idx];
}

// The normal wind of edge e at level k from the covariant wind `ue` and the
// vectors of the two cells (the plain mean of the cells).
fn normal_plain(e: u32, k: u32, ue: f32, va: vec3<f32>, vb: vec3<f32>) -> f32 {
    return ue * eT[e].a.y - eT[e].a.w * dot(va + vb, eT[e].s.xyz);
}

// Prefix sums over the levels of a column, in workgroup memory.
var<workgroup> sc0: array<f32, 32>;

// The inclusive sum at position `pos` of the values of the lanes. The
// values stay in `sc0`, so that the exclusive sum is `sc0[pos - 1]`.
fn scan_incl(pos: u32, v: f32) -> f32 {
    var x = v;
    workgroupBarrier();
    sc0[pos] = x;
    workgroupBarrier();
    for (var off = 1u; off < 32u; off = off << 1u) {
        var y = 0.0;
        if pos >= off {
            y = sc0[pos - off];
        }
        workgroupBarrier();
        x += y;
        sc0[pos] = x;
        workgroupBarrier();
    }
    return x;
}
