// The link of the column physics to the dry core, on the GPU: the state of
// the core goes to the columns (the temperature, the humidity, the surface
// pressure, and the wind of the cells from the winds of the edges), and the
// tendencies of the columns go back to the edges, to be added in each core
// step as the CPU core does with `physics_mut`.

struct C { n: u32, ne: u32, l: u32, pad: u32, dt: f32, p1: f32, p2: f32, p3: f32 }

struct CellA {
    edges: vec4<u32>, nbr: vec4<u32>, divw: vec4<f32>, lapw: vec4<f32>,
    misc: vec4<f32>, sl: vec4<f32>,
}
struct CellB { rc: array<vec4<f32>, 4>, rn: array<vec4<f32>, 4> }
struct EdgeT {
    cv: vec4<u32>, a: vec4<f32>, b: vec4<f32>,
    s: vec4<f32>, t: vec4<f32>, mxt: vec4<f32>, slot: vec4<u32>,
}

@group(0) @binding(0) var<uniform> P: C;
@group(0) @binding(1) var<storage, read_write> cps: array<f32>;
@group(0) @binding(2) var<storage, read_write> ct: array<f32>;
@group(0) @binding(3) var<storage, read_write> cq: array<f32>;
@group(0) @binding(4) var<storage, read_write> cu: array<f32>;
@group(0) @binding(5) var<storage, read_write> cA: array<CellA>;
@group(0) @binding(6) var<storage, read_write> cB: array<CellB>;
@group(0) @binding(7) var<storage, read_write> eT: array<EdgeT>;
@group(0) @binding(8) var<storage, read_write> lev: array<vec4<f32>>;
@group(0) @binding(9) var<storage, read_write> pps: array<f32>;
@group(0) @binding(10) var<storage, read_write> ptt: array<f32>;
@group(0) @binding(11) var<storage, read_write> pqq: array<f32>;
@group(0) @binding(12) var<storage, read_write> pww: array<vec4<f32>>;
@group(0) @binding(13) var<storage, read_write> ptend_t: array<f32>;
@group(0) @binding(14) var<storage, read_write> ptend_q: array<f32>;
@group(0) @binding(15) var<storage, read_write> ptend_w: array<vec4<f32>>;
@group(0) @binding(16) var<storage, read_write> ptend_u: array<f32>;

fn gid(id: vec3<u32>) -> u32 { return id.x + id.y * 4194240u; }

// The state of the core in the columns. The temperature of the core is the
// difference from the mean of its level, which `lev` holds.
@compute @workgroup_size(64)
fn gather_cells(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    let i = x / P.l;
    let k = x % P.l;
    let l = P.l;
    ptt[x] = ct[x] + lev[3u * k + 2u].x;
    pqq[x] = cq[x];
    if k == 0u { pps[i] = cps[i]; }
    let e = cA[i].edges;
    let v = cB[i].rc[0].xyz * cu[e.x * l + k]
        + cB[i].rc[1].xyz * cu[e.y * l + k]
        + cB[i].rc[2].xyz * cu[e.z * l + k]
        + cB[i].rc[3].xyz * cu[e.w * l + k];
    pww[x] = vec4<f32>(v, 0.0);
}

// The wind tendency of the cells goes to the edges as the mean of its two
// cells along the edge.
@compute @workgroup_size(64)
fn scatter_edges(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    let e = x / P.l;
    let k = x % P.l;
    let v1 = ptend_w[eT[e].cv.x * P.l + k].xyz;
    let v2 = ptend_w[eT[e].cv.y * P.l + k].xyz;
    ptend_u[x] = 0.5 * dot(v1 + v2, eT[e].t.xyz);
}

// The tendencies of the physics, added to the state for one core step.
@compute @workgroup_size(64)
fn add_cells(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.n * P.l { return; }
    ct[x] = ct[x] + P.dt * ptend_t[x];
    cq[x] = cq[x] + P.dt * ptend_q[x];
}

@compute @workgroup_size(64)
fn add_edges(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.ne * P.l { return; }
    cu[x] = cu[x] + P.dt * ptend_u[x];
}
