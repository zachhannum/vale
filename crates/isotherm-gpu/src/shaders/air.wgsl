// The parts of a model step on the GPU that the dry core, the physics, the
// coupling, and the surface do not have: the carry of the surface step into
// the lowest level, the fixers of the water and of the energy of the air, and
// the sums of the month (as `Model::finish_step` of the CPU).

struct Params {
    nc: u32, l: u32, nm: u32, check: u32,
    share: f32, dp_a: f32, dp_b: f32, g: f32,
    cp: f32, lv: f32, factor: f32, shift: f32,
    day: f32, light_ext: f32, freezing: f32, pad: f32,
}

@group(0) @binding(0) var<uniform> P: Params;
// 32 values of each core cell, see `coupling.wgsl`.
@group(0) @binding(1) var<storage, read> blk: array<f32>;
@group(0) @binding(2) var<storage, read_write> cps: array<f32>;
@group(0) @binding(3) var<storage, read_write> ct: array<f32>;
@group(0) @binding(4) var<storage, read_write> cq: array<f32>;
// The coefficients `A` and `B` of the half levels: `p = A + B ps`.
@group(0) @binding(5) var<storage, read> ab: array<vec2<f32>>;
@group(0) @binding(6) var<storage, read> mstate: array<f32>;
@group(0) @binding(7) var<storage, read_write> mwater: array<vec4<f32>>;
@group(0) @binding(8) var<storage, read> mterr: array<f32>;
@group(0) @binding(9) var<storage, read_write> air: array<f32>;
@group(0) @binding(10) var<storage, read> sout: array<f32>;
@group(0) @binding(11) var<storage, read_write> osums: array<f32>;
@group(0) @binding(12) var<storage, read_write> health: array<atomic<u32>, 2>;

const B: u32 = 32u;
const B_CE: u32 = 29u;
const B_CW: u32 = 30u;
const T: u32 = 12u;

const A_QA: u32 = 2u;
const A_SLP: u32 = 10u;
const A_CLOUD: u32 = 11u;
const A_PRECIP: u32 = 12u;
const A_WIND: u32 = 19u;
const A_STRESS: u32 = 22u;
const O_T2M: u32 = 0u;
const O_SNOWFALL: u32 = 1u;
const O_RUNOFF: u32 = 2u;

fn gid(id: vec3<u32>) -> u32 { return id.x + id.y * 4194240u; }

fn level_dp(k: u32, ps: f32) -> f32 {
    return (ab[k + 1u].x - ab[k].x) + (ab[k + 1u].y - ab[k].y) * ps;
}

// The share `P.share` of the carry of the model step goes into the lowest
// level: the heat, with the latent heat of its water, and the water. A
// negative water takes what it needs from the levels above.
@compute @workgroup_size(64)
fn apply_carry(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = gid(id);
    if i >= P.nc { return; }
    let ce = blk[i * B + B_CE] * P.share;
    let cw = blk[i * B + B_CW] * P.share;
    if ce == 0.0 && cw == 0.0 { return; }
    let l = P.l;
    let ps = cps[i];
    let dp = ps * P.dp_b - P.dp_a;
    let last = i * l + l - 1u;
    ct[last] += (ce - P.lv * cw) * P.g / (P.cp * dp);
    cq[last] += cw * P.g / dp;
    var k = l - 1u;
    loop {
        if cq[i * l + k] >= 0.0 || k == 0u { break; }
        let deficit = -cq[i * l + k] * level_dp(k, ps);
        cq[i * l + k] = 0.0;
        k -= 1u;
        cq[i * l + k] -= deficit / level_dp(k, ps);
    }
}

@compute @workgroup_size(64)
fn scale_q(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.nc * P.l { return; }
    cq[x] = cq[x] * P.factor;
}

@compute @workgroup_size(64)
fn shift_t(@builtin(global_invocation_id) id: vec3<u32>) {
    let x = gid(id);
    if x >= P.nc * P.l { return; }
    ct[x] = ct[x] + P.shift;
}

fn snow_cover(snow_kg: f32, relief_m: f32) -> f32 {
    if snow_kg <= 0.0 {
        return 0.0;
    }
    return 0.95 * tanh(min(0.1 * snow_kg, 10.0)) * sqrt(snow_kg / (snow_kg + 0.15 * relief_m));
}

fn bad(x: f32) -> bool {
    return !(abs(x) < 3.0e38);
}

// The sums of the month, `[field * nm + cell]`: the temperature 2 m above the
// surface, the cover, the pressure at sea level, the wind east and north,
// the temperature of the sea, the humidity, the cloud, the rain, the snowfall,
// the soil water, the vegetation, the runoff, and the stress.
@compute @workgroup_size(64)
fn output(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = gid(id);
    let n = P.nm;
    if i >= n { return; }
    let b = i * 8u;
    let t = mstate[b];
    let g = mstate[b + 1u];
    let ice = mstate[b + 2u];
    let frac = mstate[b + 3u];
    let wt = mwater[i];
    let land = mterr[i * T] > 0.5;
    var cover = frac;
    if land {
        cover = 0.0;
        for (var k = 0u; k < 4u; k++) {
            cover += snow_cover(mstate[b + 4u + k], mterr[i * T + 1u + k]);
        }
        cover = cover / 4.0;
    }
    var sst = 0.0;
    if !land {
        sst = select(t, P.freezing, ice > 0.0) - 273.15;
    }
    var veg = 0.0;
    if land {
        veg = 1.0 - exp(-P.light_ext * wt.z);
    }
    let c = vec3<f32>(mterr[i * T + 8u], mterr[i * T + 9u], mterr[i * T + 10u]);
    var east = cross(vec3<f32>(0.0, 0.0, 1.0), c);
    if dot(east, east) > 1e-24 {
        east = normalize(east);
    } else {
        east = vec3<f32>(0.0, 1.0, 0.0);
    }
    let north = cross(c, east);
    let wind = vec3<f32>(air[(A_WIND) * n + i], air[(A_WIND + 1u) * n + i], air[(A_WIND + 2u) * n + i]);
    // The humidity 2 m above the surface, from the surface step.
    let qa = wt.x;
    osums[i] += sout[O_T2M * n + i] - 273.15;
    osums[n + i] += cover;
    osums[2u * n + i] += air[A_SLP * n + i] / 100.0;
    osums[3u * n + i] += dot(wind, east);
    osums[4u * n + i] += dot(wind, north);
    osums[5u * n + i] += sst;
    osums[6u * n + i] += qa * 1000.0;
    osums[7u * n + i] += air[A_CLOUD * n + i];
    osums[8u * n + i] += air[A_PRECIP * n + i] * P.day;
    osums[9u * n + i] += sout[O_SNOWFALL * n + i] * P.day;
    osums[10u * n + i] += wt.y;
    osums[11u * n + i] += veg;
    osums[12u * n + i] += sout[O_RUNOFF * n + i] * P.day;
    osums[13u * n + i] += air[A_STRESS * n + i];
    osums[14u * n + i] += air[(A_STRESS + 1u) * n + i];
    osums[15u * n + i] += air[(A_STRESS + 2u) * n + i];
    if P.check != 0u {
        let s = vec4<f32>(mstate[b + 4u], mstate[b + 5u], mstate[b + 6u], mstate[b + 7u]);
        var bits = 0u;
        bits |= select(0u, 1u, bad(t));
        bits |= select(0u, 2u, !bad(t) && t <= 0.0);
        bits |= select(0u, 4u, bad(g));
        bits |= select(0u, 8u, bad(ice) || bad(frac));
        bits |= select(0u, 16u, bad(s.x) || bad(s.y) || bad(s.z) || bad(s.w));
        let water_bad = bad(qa) || bad(wt.y) || bad(wt.z) || bad(wt.w) || any(wt < vec4(0.0)) || bad(sout[O_T2M * n + i]);
        bits |= select(0u, 32u, water_bad);
        if bits != 0u {
            atomicOr(&health[0], bits);
            atomicMax(&health[1], i + 1u);
        }
    }
}
