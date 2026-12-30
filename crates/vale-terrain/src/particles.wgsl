// The run of the particles of water, the mirror of `Particles::run` in
// `particles.rs`. Each cell gets the same bits as on the CPU.
//
// `fence` hides the result of each product and each sum behind a zero that
// the compiler does not know. Thus the compiler cannot fuse a product with a
// sum, and it cannot change the order of the sums. A quotient and a root get
// their last bits from whole numbers, because a GPU rounds them in its own
// way.

struct Settings {
    side: u32,
    cells: u32,
    zero: u32,
    // 0: no momentum, 1: local, 2: shared.
    momentum: u32,
    cell_km: f32,
    rain: f32,
    push: f32,
    confine: f32,
    turn_km: f32,
    keep_scale: f32,
    width_km: f32,
    least_km: f32,
    sea_km: f32,
    far_edge: f32,
    pad0: u32,
    pad1: u32,
}

// The numbers of one pass.
struct Pass {
    // The planes of a blur, and the place and the reach of its bell.
    src: u32,
    dst: u32,
    bell: u32,
    reach: u32,
    // The number of a list, of a blur, or of a row of `args`.
    k: u32,
    // The moves of a trace, or the number of the run.
    count: u32,
    // The width of the bell before and of this bell, or the blend.
    width: f32,
    wider: f32,
}

struct Place {
    slope: vec2<f32>,
    level: f32,
    fill: f32,
    area: f32,
    keep: f32,
    along: vec2<f32>,
}

struct Walker {
    at: vec2<f32>,
    d: vec2<f32>,
    area: f32,
    low: f32,
    sea: f32,
    // The moves without a new lowest level, and 1 << 31 if the particle
    // follows the outlet.
    lost: u32,
    nearest: u32,
    idle: u32,
    pad0: u32,
    pad1: u32,
}

@group(0) @binding(0) var<uniform> u: Settings;
@group(0) @binding(1) var<uniform> p: Pass;
// The planes of the maps, each with one number for each cell.
@group(0) @binding(2) var<storage, read_write> maps: array<f32>;
// The receiver of each cell, the rank of each cell, and then the bells.
@group(0) @binding(3) var<storage, read> links: array<u32>;
@group(0) @binding(4) var<storage, read_write> places: array<Place>;
@group(0) @binding(5) var<storage, read_write> sums: array<atomic<u32>>;
@group(0) @binding(6) var<storage, read_write> walkers: array<Walker>;
// The words of `C_*`, and then two lists of the particles that still move.
@group(0) @binding(7) var<storage, read_write> control: array<atomic<u32>>;
@group(1) @binding(0) var<storage, read_write> args: array<u32>;

const LEVEL = 0u;
const FILL = 1u;
const NOISE = 2u;
const AREA = 3u;
const EAST = 4u;
const SOUTH = 5u;
const SUM = 6u;
const ALL = 9u;
const TEMP = 12u;
const OUT = 15u;
const WIDTH = 18u;
const OLD = 19u;
// The planes `OLD` and `POWER` are one. The widths are known before the
// powers.
const POWER = 19u;

const C_COUNT = 0u;
const C_WIDER = 2u;
const C_LAST = 3u;
const C_DONE = 4u;
const C_LISTS = 8u;

const REFERENCE_KM2 = 100000.0;
const STRIDE = 0.75;
const LOST = 6u;
const LEAD = 0x80000000u;
const AHEAD = 4u;
const EDGE = 0xffffffffu;
const SINK_FILL = -1.0;
const LARGEST = 0x1.fffffep+127f;

fn fence(x: f32) -> f32 {
    return bitcast<f32>(bitcast<u32>(x) ^ u.zero);
}

fn mul(a: f32, b: f32) -> f32 {
    return fence(a * b);
}

fn add(a: f32, b: f32) -> f32 {
    return fence(a + b);
}

fn sub(a: f32, b: f32) -> f32 {
    return fence(a - b);
}

fn flush(x: f32) -> f32 {
    return select(x, 0.0, abs(x) < 1e-18);
}

// The quotient of two normal numbers, rounded to the nearest number.
fn div(a: f32, b: f32) -> f32 {
    let x = bitcast<u32>(a);
    let y = bitcast<u32>(b);
    let sign = (x ^ y) & 0x80000000u;
    let ex = (x >> 23u) & 0xffu;
    if ex == 0u {
        return bitcast<f32>(sign);
    }
    var e = i32(ex) - i32((y >> 23u) & 0xffu) + 127;
    var mx = (x & 0x7fffffu) | 0x800000u;
    let my = (y & 0x7fffffu) | 0x800000u;
    if mx < my {
        mx <<= 1u;
        e -= 1;
    }
    // The rest is small, so its low 32 bits are enough.
    var q = u32(f32(mx) / f32(my) * 8388608.0);
    var rest = i32((mx << 23u) - q * my);
    for (var i = 0; i < 32; i++) {
        if rest < 0 {
            q -= 1u;
            rest += i32(my);
        } else if rest >= i32(my) {
            q += 1u;
            rest -= i32(my);
        } else {
            break;
        }
    }
    if 2 * rest > i32(my) {
        q += 1u;
    }
    if e <= 0 {
        return bitcast<f32>(sign);
    }
    return bitcast<f32>(sign | ((u32(e) << 23u) + (q - 0x800000u)));
}

// The square root, rounded to the nearest number. 0 for 0 and below.
fn root(x: f32) -> f32 {
    let bits = bitcast<u32>(x);
    if x <= 0.0 || (bits >> 23u) == 0u {
        return 0.0;
    }
    var e = i32(bits >> 23u) - 127;
    var m = (bits & 0x7fffffu) | 0x800000u;
    if (e & 1) != 0 {
        m <<= 1u;
        e -= 1;
    }
    var s = u32(sqrt(f32(m) / 8388608.0) * 8388608.0);
    var rest = i32((m << 23u) - s * s);
    for (var i = 0; i < 32; i++) {
        if rest < 0 {
            s -= 1u;
            rest += i32(2u * s + 1u);
        } else if rest > i32(2u * s) {
            rest -= i32(2u * s + 1u);
            s += 1u;
        } else {
            break;
        }
    }
    if rest > i32(s) {
        s += 1u;
    }
    return bitcast<f32>((u32(e / 2 + 127) << 23u) + (s - 0x800000u));
}

fn log_2(x: f32) -> f32 {
    let bits = bitcast<u32>(x);
    let up = bitcast<i32>(bits - 0x3f3504f3u) >> 23u;
    let m = bitcast<f32>(bits - (bitcast<u32>(up) << 23u));
    let t = div(sub(m, 1.0), add(m, 1.0));
    let square = mul(t, t);
    var s = 0.3205989;
    s = add(mul(s, square), 0.41219858);
    s = add(mul(s, square), 0.577078);
    s = add(mul(s, square), 0.9617967);
    s = add(mul(s, square), 2.88539);
    return add(f32(up), mul(s, t));
}

fn exp_2(x: f32) -> f32 {
    if x < -126.0 {
        return 0.0;
    }
    let whole = floor(add(x, 0.5));
    let f = sub(x, whole);
    var s = 1.5252734e-5;
    s = add(mul(s, f), 1.540353e-4);
    s = add(mul(s, f), 1.3333558e-3);
    s = add(mul(s, f), 9.618129e-3);
    s = add(mul(s, f), 5.550411e-2);
    s = add(mul(s, f), 0.2402265);
    s = add(mul(s, f), 0.6931472);
    s = add(mul(s, f), 1.0);
    return mul(s, bitcast<f32>(bitcast<u32>(i32(whole) + 127) << 23u));
}

fn at_plane(plane: u32, i: u32) -> f32 {
    return maps[plane * u.cells + i];
}

fn keep_of(river: f32) -> f32 {
    if u.momentum == 0u {
        return 0.0;
    }
    let turn = mul(u.turn_km, exp_2(mul(0.4, log_2(div(river, REFERENCE_KM2)))));
    return exp_2(div(u.keep_scale, max(turn, 1e-3)));
}

fn width_of(area: f32) -> f32 {
    let width = mul(u.width_km, root(div(max(area, 0.0), REFERENCE_KM2)));
    return max(width, u.least_km);
}

// The surface that steers the water, before its blur.
@compute @workgroup_size(64)
fn surface(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= u.cells {
        return;
    }
    let top = max(at_plane(LEVEL, i), at_plane(FILL, i));
    maps[ALL * u.cells + i] = add(top, at_plane(NOISE, i));
}

// One blur is `blur_x` and then `blur_y`. The number of the group along z
// gives the plane after the first one.
@compute @workgroup_size(64)
fn blur_x(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= u.cells {
        return;
    }
    let row = i32(i / u.side) * i32(u.side);
    let begin = i32(i % u.side) - i32(p.reach);
    let last = i32(u.side) - 1;
    let src = i32((p.src + id.z) * u.cells) + row;
    var sum = 0.0;
    for (var k = 0; k <= i32(2u * p.reach); k++) {
        let v = maps[src + clamp(begin + k, 0, last)];
        sum = add(sum, mul(v, bitcast<f32>(links[p.bell + u32(k)])));
    }
    maps[(TEMP + id.z) * u.cells + i] = sum;
}

@compute @workgroup_size(64)
fn blur_y(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= u.cells {
        return;
    }
    let side = i32(u.side);
    let x = i32(i % u.side);
    let begin = i32(i / u.side) - i32(p.reach);
    let src = i32((TEMP + id.z) * u.cells) + x;
    var sum = 0.0;
    for (var k = 0; k <= i32(2u * p.reach); k++) {
        let v = maps[src + clamp(begin + k, 0, side - 1) * side];
        sum = add(sum, mul(v, bitcast<f32>(links[p.bell + u32(k)])));
    }
    maps[(p.dst + id.z) * u.cells + i] = flush(sum);
}

// What the particles read at each cell. The blurred surface is in `OUT`.
@compute @workgroup_size(64)
fn prepare(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= u.cells {
        return;
    }
    let n = u.side;
    let x = i % n;
    let y = i / n;
    let x0 = max(x, 1u) - 1u;
    let x1 = min(x + 1u, n - 1u);
    let y0 = max(y, 1u) - 1u;
    let y1 = min(y + 1u, n - 1u);
    // The distance is 1 or 2 cells, so its reciprocal is exact.
    let east = sub(at_plane(OUT, y * n + x1), at_plane(OUT, y * n + x0));
    let south = sub(at_plane(OUT, y1 * n + x), at_plane(OUT, y0 * n + x));
    var place: Place;
    place.slope = vec2(
        mul(east, select(1.0, 0.5, x1 - x0 == 2u)),
        mul(south, select(1.0, 0.5, y1 - y0 == 2u)),
    );
    place.level = at_plane(LEVEL, i);
    place.fill = at_plane(FILL, i);
    place.area = at_plane(AREA, i);
    place.along = vec2(at_plane(EAST, i), at_plane(SOUTH, i));
    place.keep = keep_of(max(place.area, u.rain));
    places[i] = place;
}

// Sets the groups of the next trace, and empties the list after it.
@compute @workgroup_size(1)
fn arm_trace() {
    let count = atomicLoad(&control[C_COUNT + p.k]);
    atomicStore(&control[C_COUNT + 1u - p.k], 0u);
    args[0] = (count + 63u) / 64u;
    args[1] = 1u;
    args[2] = 1u;
}

// Adds `value` to the sum `k` of a cell, a number of 64 bits with 16 bits
// after the point.
fn add_sum(i: u32, k: u32, value: f32) {
    let bits = bitcast<u32>(value);
    // The place of the last bit of the mantissa.
    let e = i32((bits >> 23u) & 0xffu) - 150 + 16;
    if e <= -24 {
        return;
    }
    let m = (bits & 0x7fffffu) | 0x800000u;
    var low: u32;
    var high = 0u;
    if e <= 0 {
        low = m >> u32(-e);
    } else if e < 32 {
        low = m << u32(e);
        high = m >> u32(32 - e);
    } else {
        low = 0u;
        high = m << u32(e - 32);
    }
    if (bits >> 31u) != 0u {
        low = ~low + 1u;
        high = ~high + select(0u, 1u, low == 0u);
    }
    let at = 2u * (k * u.cells + i);
    let old = atomicAdd(&sums[at], low);
    high += select(0u, 1u, old + low < old);
    if high != 0u {
        atomicAdd(&sums[at + 1u], high);
    }
}

// A sum as a number, rounded as the CPU rounds it.
fn read_sum(at: u32) -> f32 {
    var low = atomicLoad(&sums[at]);
    var high = atomicLoad(&sums[at + 1u]);
    let sign = high & 0x80000000u;
    if sign != 0u {
        low = ~low + 1u;
        high = ~high + select(0u, 1u, low == 0u);
    }
    if high == 0u && low < 0x1000000u {
        return bitcast<f32>(bitcast<u32>(mul(f32(low), 0x1p-16f)) | sign);
    }
    var top = firstLeadingBit(low);
    if high != 0u {
        top = 32u + firstLeadingBit(high);
    }
    // The mantissa has 24 bits, and `rest` has the bits below it from the
    // highest bit down.
    let shift = top - 23u;
    var m: u32;
    var rest: u32;
    var more = false;
    if shift == 0u {
        m = low;
        rest = 0u;
    } else if shift < 32u {
        m = (low >> shift) | (high << (32u - shift));
        rest = low << (32u - shift);
    } else if shift == 32u {
        m = high;
        rest = low;
    } else {
        m = high >> (shift - 32u);
        rest = high << (64u - shift);
        more = low != 0u;
    }
    let half = 0x80000000u;
    if rest > half || (rest == half && (more || (m & 1u) == 1u)) {
        m += 1u;
    }
    // A mantissa of 25 bits goes up by one power of 2.
    let bits = ((top + 127u - 16u) << 23u) + (m - 0x800000u);
    return bitcast<f32>(bits | sign);
}

struct Unit {
    v: vec2<f32>,
    ok: bool,
}

fn unit(v: vec2<f32>) -> Unit {
    let length = root(add(mul(v.x, v.x), mul(v.y, v.y)));
    if length <= 1e-9 {
        return Unit(vec2(0.0), false);
    }
    let scale = div(1.0, length);
    return Unit(vec2(flush(mul(v.x, scale)), flush(mul(v.y, scale))), true);
}

fn mix_of(a: f32, b: f32, f: f32) -> f32 {
    return add(mul(a, sub(1.0, f)), mul(b, f));
}

fn gradient(at: vec2<f32>) -> vec2<f32> {
    let n = u.side;
    let s = clamp(sub(at.x, 0.5), 0.0, u.far_edge);
    let t = clamp(sub(at.y, 0.5), 0.0, u.far_edge);
    let a = u32(s);
    let b = u32(t);
    let fs = sub(s, f32(a));
    let ft = sub(t, f32(b));
    let i = b * n + a;
    let c0 = places[i].slope;
    let c1 = places[i + 1u].slope;
    let c2 = places[i + n].slope;
    let c3 = places[i + n + 1u].slope;
    return vec2(
        mix_of(mix_of(c0.x, c1.x, fs), mix_of(c2.x, c3.x, fs), ft),
        mix_of(mix_of(c0.y, c1.y, fs), mix_of(c2.y, c3.y, fs), ft),
    );
}

// Moves a particle one time. False: the particle stops.
fn move_walker(w: ptr<function, Walker>, water: f32) -> bool {
    let n = u.side;
    let x = (*w).at.x;
    let y = (*w).at.y;
    if x < 0.0 || y < 0.0 || x >= f32(n) || y >= f32(n) {
        return false;
    }
    let i = u32(y) * n + u32(x);
    let place = places[i];
    if place.fill == SINK_FILL {
        return false;
    }
    let top = max(place.level, place.fill);
    let pool = place.fill > add(place.level, 0.01);
    if top < sub((*w).low, 1e-4) {
        (*w).low = top;
        (*w).lost = 0u;
        (*w).nearest = EDGE;
        (*w).idle = 0u;
    } else {
        (*w).lost += 1u;
        if ((*w).lost & ~LEAD) > LOST {
            (*w).lost |= LEAD;
        }
    }
    let lead = ((*w).lost & LEAD) != 0u;
    let in_sea = place.level <= 0.0;
    var step = STRIDE;
    var d = (*w).d;
    if (pool || lead) && !in_sea {
        let to = links[i];
        if to == EDGE {
            return false;
        }
        let rank = links[u.cells + i];
        if rank < (*w).nearest {
            (*w).nearest = rank;
            (*w).idle = 0u;
        } else {
            (*w).idle += 1u;
        }
        let circles = (*w).idle > AHEAD;
        var goal = to;
        for (var k = 1u; k < select(AHEAD, 1u, circles); k++) {
            let next = links[goal];
            if next == EDGE {
                break;
            }
            goal = next;
        }
        let way = vec2(
            sub(f32(goal % n) + 0.5, x),
            sub(f32(goal / n) + 0.5, y),
        );
        step = root(add(mul(way.x, way.x), mul(way.y, way.y)));
        if !circles {
            step = min(step, STRIDE);
        }
        let ahead = unit(way);
        if ahead.ok {
            d = ahead.v;
        }
    } else {
        let slope = gradient((*w).at);
        var down = unit(-slope);
        if !down.ok {
            down = unit(d);
        }
        if !down.ok {
            return false;
        }
        let river = max(place.area, (*w).area);
        var keep = place.keep;
        if river != max(place.area, u.rain) {
            keep = keep_of(river);
        }
        var hold = 1.0;
        if u.confine > 0.0 {
            let side = abs(sub(mul(slope.x, d.y), mul(slope.y, d.x)));
            hold = div(1.0, add(1.0, mul(side, u.confine)));
        }
        keep = mul(keep, hold);
        var goal = down.v;
        if u.momentum == 2u {
            let m = place.along;
            let same = mul(max(add(mul(m.x, d.x), mul(m.y, d.y)), 0.0), hold);
            let push = mul(u.push, same);
            goal = vec2(
                add(goal.x, mul(push, m.x)),
                add(goal.y, mul(push, m.y)),
            );
        }
        let rest = sub(1.0, keep);
        let turned = unit(vec2(
            add(mul(keep, d.x), mul(rest, goal.x)),
            add(mul(keep, d.y), mul(rest, goal.y)),
        ));
        d = down.v;
        if turned.ok {
            d = turned.v;
        }
    }
    (*w).d = d;
    let part = mul(water, step);
    add_sum(i, 0u, part);
    add_sum(i, 1u, mul(part, d.x));
    add_sum(i, 2u, mul(part, d.y));
    if in_sea {
        (*w).sea = add((*w).sea, mul(step, u.cell_km));
        if (*w).sea > u.sea_km {
            return false;
        }
    }
    (*w).at = vec2(add(x, mul(d.x, step)), add(y, mul(d.y, step)));
    return true;
}

// Moves each particle of a list `count` times. The particles that still move
// go to the other list. Their order does not matter, because the sums are
// whole numbers.
@compute @workgroup_size(64)
fn trace(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= atomicLoad(&control[C_COUNT + p.k]) {
        return;
    }
    let size = arrayLength(&walkers);
    let k = atomicLoad(&control[C_LISTS + p.k * size + id.x]);
    var w = walkers[k];
    let water = div(w.area, u.cell_km);
    for (var i = 0u; i < p.count; i++) {
        if !move_walker(&w, water) {
            return;
        }
    }
    walkers[k] = w;
    let other = 1u - p.k;
    let slot = atomicAdd(&control[C_COUNT + other], 1u);
    atomicStore(&control[C_LISTS + other * size + slot], k);
}

// The sums of the particles as numbers.
@compute @workgroup_size(64)
fn read_sums(@builtin(global_invocation_id) id: vec3<u32>) {
    if id.x >= u.cells {
        return;
    }
    let i = id.z * u.cells + id.x;
    if i == 0u {
        atomicStore(&control[C_LAST], 0u);
    }
    maps[SUM * u.cells + i] = read_sum(2u * i);
}

fn more(i: u32, width: f32) -> f32 {
    return sub(width_of(mul(at_plane(OUT, i), max(width, u.cell_km))), width);
}

fn find_wider(old: f32) {
    if old > 0.0 {
        atomicStore(&control[C_WIDER], 1u);
    }
}

// The width of each river from the narrowest bell. The blurred flow is in
// `OUT`.
@compute @workgroup_size(64)
fn first_width(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= u.cells {
        return;
    }
    let old = more(i, p.width);
    maps[OLD * u.cells + i] = old;
    maps[WIDTH * u.cells + i] = p.width;
    find_wider(old);
}

@compute @workgroup_size(64)
fn next_width(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= u.cells {
        return;
    }
    let old = at_plane(OLD, i);
    var now = 0.0;
    if old > 0.0 {
        now = more(i, p.wider);
        var width = p.wider;
        if now <= 0.0 {
            let part = div(mul(sub(p.wider, p.width), old), sub(old, now));
            width = add(p.width, part);
        }
        maps[WIDTH * u.cells + i] = width;
        find_wider(now);
    }
    maps[OLD * u.cells + i] = now;
}

// Sets the groups of the next blur of the flow. It has none if each cell has
// its width.
@compute @workgroup_size(1)
fn arm_width() {
    let wider = atomicExchange(&control[C_WIDER], 0u);
    args[3] = select(0u, (u.cells + 63u) / 64u, wider != 0u);
    args[4] = 1u;
    args[5] = 1u;
}

// The water of each cell over the width of its river, and the number of the
// bell of that width.
@compute @workgroup_size(64)
fn weigh(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= u.cells {
        return;
    }
    let width = at_plane(WIDTH, i);
    let across = max(width, u.cell_km);
    for (var k = SUM; k < SUM + 3u; k++) {
        maps[k * u.cells + i] = mul(at_plane(k, i), across);
    }
    let power = log_2(div(width, u.least_km));
    maps[POWER * u.cells + i] = power;
    atomicMax(&control[C_LAST], u32(ceil(max(power, 0.0))));
}

// Sets the groups of the blurs of the water. The blurs of a bell that no
// river has get none.
@compute @workgroup_size(1)
fn arm_lay() {
    let last = atomicLoad(&control[C_LAST]);
    let groups = (u.cells + 63u) / 64u;
    for (var k = 0u; k < p.count; k++) {
        args[6u + 3u * k] = select(0u, groups, k <= last);
        args[7u + 3u * k] = 1u;
        args[8u + 3u * k] = 3u;
    }
}

@compute @workgroup_size(64)
fn lay(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= u.cells {
        return;
    }
    let part = max(sub(1.0, abs(sub(at_plane(POWER, i), f32(p.k)))), 0.0);
    var sum = mul(at_plane(SUM + id.z, i), part);
    if p.k < atomicLoad(&control[C_LAST]) {
        sum = add(at_plane(OUT + id.z, i), sum);
    }
    maps[(ALL + id.z) * u.cells + i] = sum;
}

// Puts the water of the run into the maps.
@compute @workgroup_size(64)
fn blend(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = id.x;
    if i >= u.cells {
        return;
    }
    let water = at_plane(OUT, i);
    let area = at_plane(AREA, i);
    maps[AREA * u.cells + i] = flush(add(area, mul(p.width, sub(water, area))));
    for (var k = 0u; k < 2u; k++) {
        let old = at_plane(EAST + k, i);
        let now = div(at_plane(OUT + 1u + k, i), max(water, 1e-6));
        maps[(EAST + k) * u.cells + i] = flush(add(old, mul(p.width, sub(now, old))));
    }
    if i == 0u {
        atomicStore(&control[C_DONE], p.count);
    }
}
