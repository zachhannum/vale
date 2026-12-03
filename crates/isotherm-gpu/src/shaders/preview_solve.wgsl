// The multigrid solve of `diag·x − c ∇²(w·x) = b`, as `isotherm_sim::solver`
// does it, in f32.
//
// A stencil row has 14 words in `cols`: the 13 columns and a word with the
// hemisphere of the row in its low 2 bits and, for a row of both
// hemispheres, the index of its mixed row above them. `wts` holds 13
// weights for each row, then 26 for each mixed row: the weights with the
// coefficient 1 and the part of those weights from the north.

struct Level {
    count: u32,
    coarse_count: u32,
    n: u32,
    max_iterations: u32,
    c: f32,
    omega: f32,
    tolerance: f32,
    cycles: u32,
}

struct Hemi {
    south: f32,
    north: f32,
    pad0: f32,
    pad1: f32,
}

struct Row {
    diag: f32,
    w: f32,
    inv: f32,
    b: f32,
    area: f32,
}

struct SolveState {
    started: u32,
    done: u32,
    cycles: u32,
    pad: u32,
    limit: f32,
    last: f32,
    residual: f32,
    pad1: f32,
}

@group(0) @binding(0) var<uniform> L: Level;
@group(0) @binding(1) var<uniform> H: Hemi;
@group(0) @binding(2) var<storage, read> cols: array<u32>;
@group(0) @binding(3) var<storage, read> wts: array<f32>;
@group(0) @binding(4) var<storage, read_write> rows: array<Row>;
@group(0) @binding(5) var<storage, read_write> x: array<f32>;
@group(0) @binding(6) var<storage, read_write> x_out: array<f32>;
@group(0) @binding(7) var<storage, read> ccols: array<u32>;
@group(0) @binding(8) var<storage, read> cwts: array<f32>;
@group(0) @binding(9) var<storage, read_write> crows: array<Row>;
@group(0) @binding(10) var<storage, read_write> cx: array<f32>;
@group(0) @binding(11) var<storage, read> table: array<vec4<u32>>;
@group(0) @binding(12) var<storage, read_write> partials: array<f32>;
@group(0) @binding(13) var<storage, read_write> solve: SolveState;
@group(0) @binding(14) var<storage, read_write> args: array<u32>;
@group(0) @binding(15) var<storage, read> full_args: array<u32>;

const NONE: u32 = 0xffffffffu;

// The weights of row `i` of the fine level, at the factors of `H`.
fn row_weights(i: u32) -> array<f32, 13> {
    var out: array<f32, 13>;
    let info = cols[i * 14u + 13u];
    let kind = info & 3u;
    if kind == 2u {
        let base = L.count * 13u + (info >> 2u) * 26u;
        for (var k = 0u; k < 13u; k++) {
            out[k] = H.south * wts[base + k] + (H.north - H.south) * wts[base + 13u + k];
        }
    } else {
        let f = select(H.south, H.north, kind == 1u);
        for (var k = 0u; k < 13u; k++) {
            out[k] = wts[i * 13u + k] * f;
        }
    }
    return out;
}

// The weight of the cell itself in row `i` of the coarse level.
fn coarse_diagonal(i: u32) -> f32 {
    let info = ccols[i * 14u + 13u];
    let kind = info & 3u;
    if kind == 2u {
        let base = L.coarse_count * 13u + (info >> 2u) * 26u;
        return H.south * cwts[base] + (H.north - H.south) * cwts[base + 13u];
    }
    return cwts[i * 13u] * select(H.south, H.north, kind == 1u);
}

// `(A x)_i` on the fine level.
fn apply_x(i: u32) -> f32 {
    let w = row_weights(i);
    var sum = 0.0;
    for (var k = 0u; k < 13u; k++) {
        let j = cols[i * 14u + k];
        sum += w[k] * rows[j].w * x[j];
    }
    return rows[i].diag * x[i] - L.c * sum;
}

// The inverse of the diagonal of the operator on the fine level, and x = 0.
@compute @workgroup_size(64)
fn prepare_fine(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= L.count {
        return;
    }
    let r = rows[i];
    rows[i].inv = 1.0 / (r.diag - L.c * r.w * row_weights(i)[0]);
    x[i] = 0.0;
}

// The fine cell `(dx, dy)` of coarse cell `i`.
fn child(i: u32, dx: u32, dy: u32) -> u32 {
    let nc = L.n / 2u;
    let face = i / (nc * nc);
    let cx_ = i % nc;
    let cy_ = i / nc % nc;
    return (face * L.n + 2u * cy_ + dy) * L.n + 2u * cx_ + dx;
}

// The diagonal and `w` of each coarse cell, the area-weighted means of its
// four fine cells, the inverse of the diagonal of its operator, and x = 0.
@compute @workgroup_size(64)
fn prepare_coarse(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= L.coarse_count {
        return;
    }
    var diag = 0.0;
    var w = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let f = rows[child(i, k % 2u, k / 2u)];
        diag += f.area * f.diag;
        w += f.area * f.w;
    }
    let a = crows[i].area;
    diag /= a;
    w /= a;
    crows[i].diag = diag;
    crows[i].w = w;
    crows[i].inv = 1.0 / (diag - L.c * w * coarse_diagonal(i));
    cx[i] = 0.0;
}

// One weighted Jacobi sweep from `x` to `x_out`.
@compute @workgroup_size(64)
fn sweep(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= L.count {
        return;
    }
    let r = rows[i];
    x_out[i] = x[i] + L.omega * r.inv * (r.b - apply_x(i));
}

// The area-weighted mean of the residual of the four fine cells of each
// coarse cell, as the right side of the coarse level, and x = 0 there.
@compute @workgroup_size(64)
fn restrict_residual(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= L.coarse_count {
        return;
    }
    var sum = 0.0;
    for (var k = 0u; k < 4u; k++) {
        let f = child(i, k % 2u, k / 2u);
        sum += rows[f].area * (rows[f].b - apply_x(f));
    }
    crows[i].b = sum / crows[i].area;
    cx[i] = 0.0;
}

// Adds the bilinear interpolation of the coarse correction to each fine
// cell. `table` holds its coarse cell, the two coarse neighbors on its side,
// and the diagonal cell, or `NONE` at a corner of the cube.
@compute @workgroup_size(64)
fn prolong(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= L.count {
        return;
    }
    let t = table[i];
    if t.w == NONE {
        x[i] += 0.5 * cx[t.x] + 0.25 * (cx[t.y] + cx[t.z]);
    } else {
        x[i] += (9.0 * cx[t.x] + 3.0 * (cx[t.y] + cx[t.z]) + cx[t.w]) / 16.0;
    }
}

var<workgroup> scratch: array<f32, 256>;
var<workgroup> stopped: u32;

// The sum of the squares of the residual of the cells of each workgroup.
@compute @workgroup_size(256)
fn norm(@builtin(global_invocation_id) id: vec3<u32>, @builtin(local_invocation_index) lid: u32, @builtin(workgroup_id) group: vec3<u32>) {
    let i = id.x;
    var value = 0.0;
    if i < L.count {
        let r = rows[i].b - apply_x(i);
        value = r * r;
    }
    scratch[lid] = value;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            scratch[lid] += scratch[lid + s];
        }
        workgroupBarrier();
    }
    if lid == 0u {
        partials[group.x] = scratch[0];
    }
}

// Sums the partial norms and decides whether the solve goes on. The first
// call sets the limit from the norm of `b`, because x = 0 there. A solve
// stops below the limit, at the cap of cycles, or when a cycle reduces the
// residual by less than a tenth. A stopped solve sets all its dispatch
// arguments to 0.
@compute @workgroup_size(256)
fn gate(@builtin(local_invocation_index) lid: u32) {
    if lid == 0u {
        stopped = solve.done;
    }
    let done = workgroupUniformLoad(&stopped);
    if done != 0u {
        return;
    }
    let groups = (L.count + 255u) / 256u;
    var value = 0.0;
    for (var g = lid; g < groups; g += 256u) {
        value += partials[g];
    }
    scratch[lid] = value;
    workgroupBarrier();
    for (var s = 128u; s > 0u; s >>= 1u) {
        if lid < s {
            scratch[lid] += scratch[lid + s];
        }
        workgroupBarrier();
    }
    if lid != 0u {
        return;
    }
    let r = sqrt(scratch[0]);
    if solve.started == 0u {
        solve.started = 1u;
        solve.limit = L.tolerance * r;
        solve.last = r;
    }
    solve.residual = r;
    var stop = r < solve.limit || solve.cycles >= L.cycles || solve.limit == 0.0;
    if solve.cycles > 0u && r > 0.9 * solve.last {
        stop = true;
    }
    solve.last = r;
    if stop {
        solve.done = 1u;
        for (var k = 0u; k < arrayLength(&args); k++) {
            args[k] = 0u;
        }
    } else {
        solve.cycles += 1u;
    }
}

// Restores the dispatch arguments and clears the state of the solve.
@compute @workgroup_size(64)
fn reset(@builtin(global_invocation_id) id: vec3<u32>) {
    let k = id.x;
    if k < arrayLength(&args) {
        args[k] = full_args[k];
    }
    if k == 0u {
        solve.started = 0u;
        solve.done = 0u;
        solve.cycles = 0u;
        solve.limit = 0.0;
        solve.last = 0.0;
        solve.residual = 0.0;
    }
}

// BiCGSTAB with a Jacobi preconditioner on the coarsest level, in one
// workgroup, as `isotherm_sim::solver::Bicgstab`.
const CN: u32 = 384u;
const WG: u32 = 128u;
var<workgroup> vr: array<f32, CN>;
var<workgroup> vrh: array<f32, CN>;
var<workgroup> vp: array<f32, CN>;
var<workgroup> vv: array<f32, CN>;
var<workgroup> vs: array<f32, CN>;
var<workgroup> vt: array<f32, CN>;
var<workgroup> vy: array<f32, CN>;
var<workgroup> vz: array<f32, CN>;
var<workgroup> red: array<f32, WG>;

fn wsum(lid: u32, value: f32) -> f32 {
    red[lid] = value;
    workgroupBarrier();
    for (var s = WG / 2u; s > 0u; s >>= 1u) {
        if lid < s {
            red[lid] += red[lid + s];
        }
        workgroupBarrier();
    }
    let total = workgroupUniformLoad(&red[0]);
    workgroupBarrier();
    return total;
}

fn apply_y(i: u32) -> f32 {
    let w = row_weights(i);
    var sum = 0.0;
    for (var k = 0u; k < 13u; k++) {
        let j = cols[i * 14u + k];
        sum += w[k] * rows[j].w * vy[j];
    }
    return rows[i].diag * vy[i] - L.c * sum;
}

fn apply_z(i: u32) -> f32 {
    let w = row_weights(i);
    var sum = 0.0;
    for (var k = 0u; k < 13u; k++) {
        let j = cols[i * 14u + k];
        sum += w[k] * rows[j].w * vz[j];
    }
    return rows[i].diag * vz[i] - L.c * sum;
}

@compute @workgroup_size(128)
fn coarse_solve(@builtin(local_invocation_index) lid: u32) {
    let n = L.count;
    var bb = 0.0;
    for (var i = lid; i < n; i += WG) {
        let b = rows[i].b;
        x[i] = 0.0;
        vr[i] = b;
        vrh[i] = b;
        vp[i] = 0.0;
        vv[i] = 0.0;
        bb += b * b;
    }
    let limit = L.tolerance * sqrt(wsum(lid, bb));
    if limit == 0.0 {
        return;
    }
    var rho = 1.0;
    var alpha = 1.0;
    var omega = 1.0;
    for (var it = 0u; it < L.max_iterations; it++) {
        var part = 0.0;
        for (var i = lid; i < n; i += WG) {
            part += vrh[i] * vr[i];
        }
        let rho_new = wsum(lid, part);
        if rho_new == 0.0 || omega == 0.0 {
            break;
        }
        let beta = rho_new / rho * (alpha / omega);
        rho = rho_new;
        for (var i = lid; i < n; i += WG) {
            vp[i] = vr[i] + beta * (vp[i] - omega * vv[i]);
            vy[i] = rows[i].inv * vp[i];
        }
        workgroupBarrier();
        part = 0.0;
        for (var i = lid; i < n; i += WG) {
            let v = apply_y(i);
            vv[i] = v;
            part += vrh[i] * v;
        }
        let den = wsum(lid, part);
        if den == 0.0 {
            break;
        }
        alpha = rho / den;
        part = 0.0;
        for (var i = lid; i < n; i += WG) {
            let s = vr[i] - alpha * vv[i];
            vs[i] = s;
            part += s * s;
        }
        if sqrt(wsum(lid, part)) < limit {
            for (var i = lid; i < n; i += WG) {
                x[i] += alpha * vy[i];
            }
            return;
        }
        for (var i = lid; i < n; i += WG) {
            vz[i] = rows[i].inv * vs[i];
        }
        workgroupBarrier();
        var ts = 0.0;
        var tt = 0.0;
        for (var i = lid; i < n; i += WG) {
            let t = apply_z(i);
            vt[i] = t;
            ts += t * vs[i];
            tt += t * t;
        }
        let sum_ts = wsum(lid, ts);
        let sum_tt = wsum(lid, tt);
        if sum_tt == 0.0 {
            for (var i = lid; i < n; i += WG) {
                x[i] += alpha * vy[i];
            }
            return;
        }
        omega = sum_ts / sum_tt;
        part = 0.0;
        for (var i = lid; i < n; i += WG) {
            x[i] += alpha * vy[i] + omega * vz[i];
            let r = vs[i] - omega * vt[i];
            vr[i] = r;
            part += r * r;
        }
        if sqrt(wsum(lid, part)) < limit {
            return;
        }
    }
}
