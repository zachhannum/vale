// The stochastic geomorphological transport, the mirror of `transport.rs`.
//
// Each product goes through `m`, which XORs its bits with `u.fence`, a zero
// that the compiler cannot see. Thus no product fuses with a sum. The
// constants of the math come from the uniforms, so that the compiler cannot
// fold them and rewrite an expression. Each operation thus rounds as on the
// CPU.

struct U {
    n: u32,
    samples: u32,
    max_steps: u32,
    fence: u32,
    seed: u32,
    key: u32,
    // The offsets of the velocity of time t and of time t + Δt in `vel`.
    cur: u32,
    next: u32,
    cell_m: f32,
    half_cell: f32,
    inv_cell: f32,
    dt_s: f32,
    gravity: f32,
    tau_per_v2: f32,
    friction_8: f32,
    viscosity_dx2: f32,
    viscosity_center: f32,
    rain: f32,
    evaporation: f32,
    erosion: f32,
    deposition: f32,
    uplift: f32,
    blend: f32,
    keep: f32,
    weight: f32,
    min_depth: f32,
    min_speed: f32,
    min_speed2: f32,
    max_change: f32,
    max_speed: f32,
    max_speed2: f32,
    creep: f32,
    // The fixed-point scale of this transport, and its inverse.
    scale: vec2<f32>,
    inv_scale: vec2<f32>,
    // The offset in `vel` of the velocity that carries the samples.
    trace_vel: u32,
    pad0: u32,
    pad1: u32,
    pad2: u32,
    // The constants of `exact`, in the order of `K_*`.
    k: array<vec4<f32>, 5>,
}

const K_LOG2E = 0u;
const K_LN2 = 1u;
const K_SQRT_HALF = 2u;
const K_HALF = 3u;
const K_THREE_HALVES = 4u;
const K_ONE = 5u;
const K_TWO = 6u;
const K_FOUR = 7u;
const K_EXP = 8u;

const TINY: f32 = 0x1p-100f;
const MIN_ATTENUATION: f32 = 0x1p-17f;

@group(0) @binding(0) var<uniform> u: U;
@group(0) @binding(1) var<storage, read_write> z: array<f32>;
@group(0) @binding(2) var<storage, read_write> vel: array<vec2<f32>>;
@group(0) @binding(3) var<storage, read_write> src: array<vec2<f32>>;
@group(0) @binding(4) var<storage, read_write> dec: array<vec2<f32>>;
@group(0) @binding(5) var<storage, read_write> acc: array<atomic<u32>>;
@group(0) @binding(6) var<storage, read_write> mass: array<vec2<f32>>;
@group(0) @binding(7) var<storage, read_write> rate: array<vec2<f32>>;

fn kc(i: u32) -> f32 {
    return u.k[i / 4u][i % 4u];
}

fn m(a: f32, b: f32) -> f32 {
    return bitcast<f32>(bitcast<u32>(a * b) ^ u.fence);
}

fn recip(x: f32) -> f32 {
    var y = bitcast<f32>(0x7ef311c3u - bitcast<u32>(x));
    for (var i = 0; i < 3; i++) {
        y = m(y, kc(K_TWO) - m(x, y));
    }
    return y;
}

fn rsqrt(x: f32) -> f32 {
    let half = m(kc(K_HALF), x);
    var y = bitcast<f32>(0x5f3759dfu - (bitcast<u32>(x) >> 1u));
    for (var i = 0; i < 3; i++) {
        y = m(y, kc(K_THREE_HALVES) - m(m(half, y), y));
    }
    return y;
}

fn exp_neg(x: f32) -> f32 {
    if x >= 87.0 {
        return 0.0;
    }
    let t = m(x, kc(K_LOG2E));
    let k = floor(t);
    let y = m(kc(K_HALF) - (t - k), kc(K_LN2));
    var p = kc(K_EXP + 8u);
    for (var i = 7; i >= 0; i--) {
        p = m(p, y) + kc(K_EXP + u32(i));
    }
    let two_k = bitcast<f32>((127u - u32(k)) << 23u);
    return m(m(p, kc(K_SQRT_HALF)), two_k);
}

fn mean_attenuation(x: f32) -> f32 {
    if x < 0x1p-10f {
        return kc(K_ONE) - m(kc(K_HALF), x);
    }
    return m(kc(K_ONE) - exp_neg(x), recip(x));
}

fn flush(x: f32) -> f32 {
    return select(x, 0.0, abs(x) < TINY);
}

fn hash(v: u32) -> u32 {
    let state = v * 747796405u + 2891336453u;
    let word = ((state >> ((state >> 28u) + 4u)) ^ state) * 277803737u;
    return (word >> 22u) ^ word;
}

fn unit(h: u32) -> f32 {
    return m(f32(h >> 8u), 1.0 / 16777216.0);
}

// Adds `x` to the 64-bit integer at `at`, as its low and its high word.
fn add_fixed(at: u32, x: f32) {
    let r = floor(x + 0.5);
    var lo: u32;
    var hi: u32;
    if abs(r) < 2147483648.0 {
        let i = i32(r);
        lo = bitcast<u32>(i);
        hi = select(0u, 0xffffffffu, i < 0);
    } else {
        let h = floor(m(r, 1.0 / 4294967296.0));
        lo = u32(r - m(h, 4294967296.0));
        hi = bitcast<u32>(i32(h));
    }
    if lo == 0u && hi == 0u {
        return;
    }
    let old = atomicAdd(&acc[at], lo);
    let carry = select(0u, 1u, old + lo < old);
    let add_hi = hi + carry;
    if add_hi != 0u {
        atomicAdd(&acc[at + 1u], add_hi);
    }
}

fn from_fixed(lo: u32, hi: u32) -> f32 {
    let negative = bitcast<i32>(hi) < 0;
    var mlo = lo;
    var mhi = hi;
    if negative {
        mlo = ~lo + 1u;
        mhi = ~hi + select(0u, 1u, mlo == 0u);
    }
    let v = (m(f32(mhi), 4294967296.0) + m(f32(mlo >> 16u), 65536.0)) + f32(mlo & 0xffffu);
    return select(v, -v, negative);
}

fn velocity_at(base: u32, px: f32, py: f32) -> vec2<f32> {
    let n = u.n;
    let x = px - 0.5;
    let y = py - 0.5;
    let fx = floor(x);
    let fy = floor(y);
    let wx = x - fx;
    let wy = y - fy;
    let last = i32(n) - 1;
    let x0 = u32(clamp(i32(fx), 0, last));
    let y0 = u32(clamp(i32(fy), 0, last));
    let x1 = u32(clamp(i32(fx) + 1, 0, last));
    let y1 = u32(clamp(i32(fy) + 1, 0, last));
    let a = vel[base + y0 * n + x0];
    let b = vel[base + y0 * n + x1];
    let c = vel[base + y1 * n + x0];
    let e = vel[base + y1 * n + x1];
    var out: vec2<f32>;
    for (var k = 0; k < 2; k++) {
        let low = a[k] + m(wx, b[k] - a[k]);
        let high = c[k] + m(wx, e[k] - c[k]);
        out[k] = low + m(wy, high - low);
    }
    return out;
}

const EDGE_NUDGE: f32 = 0x1p-10f;

fn to_edge(p: f32, d: f32) -> f32 {
    let f = p - floor(p);
    if d > 0x1p-20f {
        return min(m(kc(K_ONE) - f, recip(d)), 1.0);
    } else if d < -0x1p-20f {
        return min(m(f, recip(-d)), 1.0);
    }
    return 1.0;
}

@compute @workgroup_size(64)
fn trace(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x + id.y * 65535u * 64u;
    if i >= u.samples {
        return;
    }
    let n = u.n;
    let h = hash(i ^ hash(u.seed ^ hash(u.key)));
    let h1 = hash(h);
    let h2 = hash(h1);
    let h3 = hash(h2);
    let cell = h1 % (n * n);
    var px = f32(cell % n) + unit(h2);
    var py = f32(cell / n) + unit(h3);
    let source = src[cell];
    let s = vec2<f32>(m(source.x, u.weight), m(source.y, u.weight));
    if s.x == 0.0 && s.y == 0.0 {
        return;
    }
    var att = vec2<f32>(1.0, 1.0);
    var entry = vec2<f32>(1.0, 1.0);
    var depth = vec2<f32>(0.0, 0.0);
    var stay = 0.0;
    var cur = cell;
    var prev = 0xffffffffu;
    let size = f32(n);
    for (var k = 0u; k < u.max_steps; k++) {
        let v = velocity_at(u.trace_vel, px, py);
        let q = m(v.x, v.x) + m(v.y, v.y);
        if q < u.min_speed2 {
            break;
        }
        let r = rsqrt(q);
        let dir = vec2<f32>(m(v.x, r), m(v.y, r));
        let step = min(to_edge(px, dir.x), to_edge(py, dir.y)) + EDGE_NUDGE;
        let time = m(m(step, u.cell_m), r);
        let d = dec[cur];
        stay = stay + time;
        for (var c = 0; c < 2; c++) {
            let x = m(d[c], time);
            depth[c] = depth[c] + x;
            att[c] = m(att[c], exp_neg(x));
        }
        px = px + m(step, dir.x);
        py = py + m(step, dir.y);
        let inside = px >= 0.0 && py >= 0.0 && px < size && py < size;
        var next = 0xffffffffu;
        if inside {
            next = u32(floor(py)) * n + u32(floor(px));
        }
        if next != cur {
            if cur != cell {
                for (var c = 0u; c < 2u; c++) {
                    let mean = m(entry[c], mean_attenuation(depth[c]));
                    add_fixed(cur * 4u + 2u * c, m(m(m(s[c], mean), stay), u.scale[c]));
                }
            }
            if !inside || next == prev {
                break;
            }
            prev = cur;
            cur = next;
            entry = att;
            depth = vec2<f32>(0.0, 0.0);
            stay = 0.0;
        }
        if att.x < MIN_ATTENUATION && att.y < MIN_ATTENUATION {
            break;
        }
    }
}

fn finish(i: u32, velocity: vec2<f32>) -> vec2<f32> {
    let sums = vec2<f32>(
        m(from_fixed(atomicLoad(&acc[i * 4u]), atomicLoad(&acc[i * 4u + 1u])), u.inv_scale.x),
        m(from_fixed(atomicLoad(&acc[i * 4u + 2u]), atomicLoad(&acc[i * 4u + 3u])), u.inv_scale.y),
    );
    let speed = max(abs(velocity.x) + abs(velocity.y), u.min_speed);
    let time = m(u.half_cell, recip(speed));
    let source = src[i];
    let decay = dec[i];
    var out: vec2<f32>;
    for (var k = 0; k < 2; k++) {
        let own = m(m(source[k], time), mean_attenuation(m(decay[k], time)));
        out[k] = own + sums[k];
    }
    return out;
}

fn filtered(fresh: vec2<f32>, old: vec2<f32>) -> vec2<f32> {
    return vec2<f32>(
        flush(m(u.blend, fresh.x) + m(u.keep, old.x)),
        flush(m(u.blend, fresh.y) + m(u.keep, old.y)),
    );
}

fn capped(v: vec2<f32>) -> vec2<f32> {
    let q = m(v.x, v.x) + m(v.y, v.y);
    if q > u.max_speed2 {
        let f = m(u.max_speed, rsqrt(q));
        return vec2<f32>(m(v.x, f), m(v.y, f));
    }
    return v;
}

fn clear(i: u32) {
    for (var k = 0u; k < 4u; k++) {
        atomicStore(&acc[i * 4u + k], 0u);
    }
}

fn cell_id(id: vec3<u32>) -> u32 {
    return id.x + id.y * u.n;
}

fn downwind(c: f32, w: f32, e: f32, has_w: bool, has_e: bool, v: f32) -> f32 {
    var diff = 0.0;
    if has_w && has_e {
        if v > 0.0 {
            diff = e - c;
        } else if v < 0.0 {
            diff = c - w;
        } else {
            diff = m(kc(K_HALF), e - w);
        }
    } else if has_e {
        diff = e - c;
    } else if has_w {
        diff = c - w;
    }
    return m(diff, u.inv_cell);
}

// The erosion of time t, and the source and the decay of the momentum.
@compute @workgroup_size(8, 8)
fn prepare_momentum(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = u.n;
    if id.x >= n || id.y >= n {
        return;
    }
    let x = id.x;
    let y = id.y;
    let i = cell_id(id);
    let v = vel[u.cur + i];
    let ms = mass[i];

    let q = m(v.x, v.x) + m(v.y, v.y);
    let tau = m(u.tau_per_v2, q);
    let erosion = m(m(u.erosion, tau), tau);
    let depth = max(ms.x, u.min_depth);
    rate[i] = vec2<f32>(erosion, 0.0);

    let xl = select(x, x - 1u, x > 0u);
    let xr = min(x + 1u, n - 1u);
    let yd = select(y, y - 1u, y > 0u);
    let yu = min(y + 1u, n - 1u);
    let gx = downwind(z[i], z[y * n + xl], z[y * n + xr], x > 0u, x + 1u < n, v.x);
    let gy = downwind(z[i], z[yd * n + x], z[yu * n + x], y > 0u, y + 1u < n, v.y);
    let l = vel[u.cur + y * n + xl];
    let r = vel[u.cur + y * n + xr];
    let dn = vel[u.cur + yd * n + x];
    let up = vel[u.cur + yu * n + x];
    let g = vec2<f32>(gx, gy);
    var source: vec2<f32>;
    for (var k = 0; k < 2; k++) {
        let around = ((l[k] + r[k]) + dn[k]) + up[k];
        source[k] = m(u.viscosity_dx2, around) - m(u.gravity, g[k]);
    }
    var speed = 0.0;
    if q > 0.0 {
        speed = m(q, rsqrt(q));
    }
    let decay = m(m(u.friction_8, speed), recip(depth)) + u.viscosity_center;
    src[i] = source;
    dec[i] = vec2<f32>(decay, decay);
    clear(i);
}

@compute @workgroup_size(8, 8)
fn finish_momentum(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= u.n || id.y >= u.n {
        return;
    }
    let i = cell_id(id);
    let old = vel[u.cur + i];
    vel[u.next + i] = capped(filtered(finish(i, old), old));
}

// The source and the decay of the water and of the sediment.
@compute @workgroup_size(8, 8)
fn prepare_mass(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= u.n || id.y >= u.n {
        return;
    }
    let i = cell_id(id);
    let depth = max(mass[i].x, u.min_depth);
    src[i] = vec2<f32>(u.rain, rate[i].x);
    dec[i] = vec2<f32>(u.evaporation, m(u.deposition, recip(depth)));
    clear(i);
}

@compute @workgroup_size(8, 8)
fn finish_mass(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= u.n || id.y >= u.n {
        return;
    }
    let i = cell_id(id);
    let ms = filtered(finish(i, vel[u.next + i]), mass[i]);
    mass[i] = ms;
    // The sediment that the transport lost in the cell deposits.
    rate[i].y = flush(m(dec[i].y, ms.y));
}

@compute @workgroup_size(8, 8)
fn update_z(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = u.n;
    if id.x == 0u || id.y == 0u || id.x + 1u >= n || id.y + 1u >= n {
        return;
    }
    let i = cell_id(id);
    let r = rate[i];
    let change = m(u.dt_s, (u.uplift - r.x) + r.y);
    z[i] = z[i] + clamp(change, -u.max_change, u.max_change);
}

// The soil creep, from `z` to `src.x`, and then back.
@compute @workgroup_size(8, 8)
fn creep(@builtin(global_invocation_id) id: vec3<u32>) {
    let n = u.n;
    if id.x >= n || id.y >= n {
        return;
    }
    let i = cell_id(id);
    if id.x == 0u || id.y == 0u || id.x + 1u >= n || id.y + 1u >= n {
        src[i].x = z[i];
        return;
    }
    let around = ((z[i - 1u] + z[i + 1u]) + z[i - n]) + z[i + n];
    src[i].x = z[i] + m(u.creep, around - m(kc(K_FOUR), z[i]));
}

@compute @workgroup_size(8, 8)
fn copy_z(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= u.n || id.y >= u.n {
        return;
    }
    let i = cell_id(id);
    z[i] = src[i].x;
}
