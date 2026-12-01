// The batched multigrid of the implicit step: the Helmholtz problems
// `x - c_m L x = b` of all vertical modes at once. A cell holds the modes in
// groups of 4: `x[i * G + g]` is a vec4 of the modes `4 g .. 4 g + 3`.
//
// A level has the stencil `L` of its grid (13 entries for each cell). The
// smoother is the weighted Jacobi sweep with the sum of the absolute values
// of a row as its diagonal. The coarsest grid is solved with a dense inverse.

struct Lvl { n: u32, g: u32, nm: u32, pad: u32 }
struct Mode { trap: u32, pad0: u32, pad1: u32, pad2: u32 }

@group(0) @binding(0) var<uniform> lv: Lvl;
@group(0) @binding(1) var<storage, read> cols: array<array<u32, 13>>;
@group(0) @binding(2) var<storage, read> wts: array<array<f32, 13>>;
@group(0) @binding(3) var<storage, read> cm: array<vec4<f32>>;
@group(0) @binding(4) var<storage, read> b: array<vec4<f32>>;
@group(0) @binding(5) var<storage, read> xa: array<vec4<f32>>;
@group(0) @binding(6) var<storage, read_write> xb: array<vec4<f32>>;
@group(0) @binding(7) var<uniform> md: Mode;
@group(0) @binding(8) var<storage, read> child: array<vec4<u32>>;
@group(0) @binding(9) var<storage, read> cw: array<vec4<f32>>;
@group(0) @binding(10) var<storage, read_write> xc: array<vec4<f32>>;
@group(0) @binding(11) var<storage, read> ptab: array<vec4<u32>>;
@group(0) @binding(12) var<storage, read> dinv: array<f32>;

const OMEGA: f32 = 0.8;

fn gid(id: vec3<u32>) -> u32 { return id.x + id.y * 4194240u; }

// x - c L x of the cell i, from the array `xa`.
fn apply_a(i: u32, gr: u32, c: vec4<f32>) -> vec4<f32> {
    var lx = vec4<f32>(0.0);
    for (var j = 0u; j < 13u; j++) {
        lx += wts[i][j] * xa[cols[i][j] * lv.g + gr];
    }
    return xa[i * lv.g + gr] - c * lx;
}

// One Jacobi sweep, from `xa` to `xb`.
@compute @workgroup_size(64)
fn sweep(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= lv.n * lv.g { return; }
    let i = x / lv.g;
    let gr = x % lv.g;
    let c = cm[md.trap * lv.g + gr];
    var absw = 0.0;
    for (var j = 1u; j < 13u; j++) { absw += abs(wts[i][j]); }
    let denom = abs(vec4<f32>(1.0) - c * wts[i][0]) + abs(c) * absw;
    let r = b[x] - apply_a(i, gr, c);
    xb[x] = xa[x] + OMEGA * r / denom;
}

// The residual of the fine level, added up over the four children of each
// coarse cell by area, into the right-hand side of the coarse level. The
// coarse solution starts at 0.
@compute @workgroup_size(64)
fn resid_restrict(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= lv.n * lv.g { return; }
    let ic = x / lv.g;
    let gr = x % lv.g;
    let c = cm[md.trap * lv.g + gr];
    var acc = vec4<f32>(0.0);
    for (var f = 0u; f < 4u; f++) {
        let fi = child[ic][f];
        // The fine level has the sizes of its own uniform: `lv.g` is the same.
        acc += cw[ic][f] * (b[fi * lv.g + gr] - apply_a(fi, gr, c));
    }
    xb[x] = acc;
    xc[x] = vec4<f32>(0.0);
}

// The coarse correction added to the fine solution, by bilinear
// interpolation.
@compute @workgroup_size(64)
fn prolong_add(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= lv.n * lv.g { return; }
    let i = x / lv.g;
    let gr = x % lv.g;
    let t = ptab[i];
    let a = b[t.x * lv.g + gr];
    let bx = b[t.y * lv.g + gr];
    let by = b[t.z * lv.g + gr];
    var add = 0.5 * a + 0.25 * (bx + by);
    if t.w != 0xFFFFFFFFu {
        add = (9.0 * a + 3.0 * (bx + by) + b[t.w * lv.g + gr]) / 16.0;
    }
    xb[x] += add;
}

// The dense solve of the coarsest grid. `dinv` holds the transposed inverse
// of each mode and each of the two schemes: `dinv[((trap * nm + m) * n + j) * n + i]`
// is the entry (i, j).
@compute @workgroup_size(64)
fn coarse_dense(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= lv.n * lv.g { return; }
    let i = x % lv.n;
    let gr = x / lv.n;
    var r = vec4<f32>(0.0);
    for (var c = 0u; c < 4u; c++) {
        let m = gr * 4u + c;
        if m < lv.nm {
            let base = (md.trap * lv.nm + m) * lv.n * lv.n;
            var s = 0.0;
            for (var j = 0u; j < lv.n; j++) {
                s += dinv[base + j * lv.n + i] * b[j * lv.g + gr][c];
            }
            r[c] = s;
        }
    }
    xb[i * lv.g + gr] = r;
}
