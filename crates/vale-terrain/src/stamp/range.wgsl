// The numbers of `range.rs`. A `vec2` has the number of a varied range and
// that of an even range where the Rust constant is such a pair.
const RANGE_BREAK_JITTER = vec2<f32>(0.35, 0.2);
const RANGE_OVERLAP = 0.15;
const RANGE_SHIFT = vec2<f32>(0.25, 0.15);
const RANGE_HALF_LEAST = vec2<f32>(0.45, 0.6);
const RANGE_HALF_MOST = vec2<f32>(0.7, 0.6);
const RANGE_LOW_PIECE = vec2<f32>(0.45, 0.75);
const RANGE_BEND_SIZE = vec2<f32>(2.8, 1.1);
const RANGE_BEND = vec2<f32>(0.9, 0.25);
const RANGE_SADDLE = 0.45;
const RANGE_FORM_SIZE = 0.9;
const RANGE_CORE_MOVE = 0.25;
const RANGE_CORE_CHANGE = 0.4;
const RANGE_NARROW = 0.28;
const RANGE_LOW = 0.35;
const RANGE_CORE_FLAT = 0.15;
const RANGE_CORE = 0.55;
const RANGE_CORE_SHARE = 0.55;
const RANGE_BASE_LEAST = vec2<f32>(0.12, 0.2);
const RANGE_BASE_MOST = vec2<f32>(0.45, 0.2);
const RANGE_KNOB_SIZE = 0.42;
const RANGE_KNOB = 0.3;
const RANGE_KNOB_TEXELS = vec2<f32>(3.0, 7.0);
const RANGE_SALT_KNOB = 0x2e64f10du;
const RANGE_BREAK = 0u;
const RANGE_SHIFT_CHANNEL = 1u;
const RANGE_HEIGHT = 2u;
const RANGE_PHASE = 4u;
const RANGE_WIDTH = 5u;
const RANGE_SALT_BEND = vec2<u32>(0x3b470c19u, 0x71d29e65u);
const RANGE_SALT_FORM = vec2<u32>(0x1f83a6d1u, 0x5ac07b2fu);

// `RangePlan::mix`.
fn range_mix(pair: vec2<f32>) -> f32 {
    return pair.x + (pair.y - pair.x) * ridge.range_even;
}

// The hash of piece `j` of ridge `k`. The seed has the salt of the range.
fn range_hash(k: i32, j: i32, c: u32) -> u32 {
    return hash(vec3<u32>(bitcast<u32>(k), bitcast<u32>(j), c), ridge.seed);
}

// `RangePlan::start`, from the start of cell `cell`.
fn range_start(k: i32, j: i32, cell: i32, phase: f32) -> f32 {
    let jitter = range_mix(RANGE_BREAK_JITTER) * (2.0 * unit(range_hash(k, j, RANGE_BREAK)) - 1.0);
    return (f32(j - cell) + phase + jitter) * ridge.range_piece;
}

// `RangePlan::ridge_part`. The distance along the line is `rest` from the
// start of cell `cell`.
fn range_part(cell: i32, rest: f32, across: f32) -> f32 {
    let spacing = ridge.range_spacing;
    let piece = ridge.range_piece;
    let o = RANGE_OVERLAP * piece;
    let low = range_mix(RANGE_LOW_PIECE);
    let least = range_mix(RANGE_HALF_LEAST);
    let most = range_mix(RANGE_HALF_MOST);
    let k0 = i32(round(across / spacing));
    var part = 0.0;
    for (var k = k0 - 2; k <= k0 + 2; k++) {
        let phase = unit(range_hash(k, 0, RANGE_PHASE));
        let j0 = cell + i32(floor(rest / piece - phase));
        for (var j = j0 - 1; j <= j0 + 1; j++) {
            let b0 = range_start(k, j, cell, phase);
            let b1 = range_start(k, j + 1, cell, phase);
            let along = smooth_between(b0 - o, b0 + o, rest)
                * (1.0 - smooth_between(b1 - o, b1 + o, rest));
            let shift = range_mix(RANGE_SHIFT) * (2.0 * unit(range_hash(k, j, RANGE_SHIFT_CHANNEL)) - 1.0);
            let center = spacing * (f32(k) + shift) + ridge.range_tilt * (rest - 0.5 * (b0 + b1));
            let height = low + (1.0 - low) * unit(range_hash(k, j, RANGE_HEIGHT));
            let half = spacing * (least
                + (most - least) * unit(range_hash(k, j, RANGE_WIDTH)));
            part = max(part, height * along * bump(abs(across - center) / half));
        }
    }
    return part;
}

// A value from `low` to `high` for a noise from -1 to 1.
fn range_between(low: f32, high: f32, v: f32) -> f32 {
    return low + (high - low) * (0.5 + 0.5 * v);
}

// The level of a texel on the range at the unit direction `p`. `old` is its
// level from before the stroke. The steps are those of `RangePlan::form` and
// `RangePlan::level`, without the limits.
fn range_level(at: RidgePoint, p: vec3<f32>, old: f32) -> f32 {
    let r = ridge.radius;
    let spacing = ridge.range_spacing;
    let varied = 1.0 - ridge.range_even;
    let outer = noise3(p / (0.45 * RANGE_FORM_SIZE * r), ridge.seed ^ RANGE_SALT_FORM.y);
    let shape = noise3(p / (RANGE_FORM_SIZE * r), ridge.seed ^ RANGE_SALT_FORM.x);
    let taper = smooth_between(0.0, TAPER * r, at.end);
    let end = r * (TAPER_WIDTH + (1.0 - TAPER_WIDTH) * taper);
    let foot = sqrt(at.across * at.across + at.past2)
        / (end * range_between(1.0 - varied * RANGE_NARROW, 1.0, outer.x));
    if foot >= 1.0 {
        return old;
    }
    let side = at.across - varied * RANGE_CORE_MOVE * end * shape.x;
    let core = sqrt(side * side + at.past2) / (end * (1.0 + varied * RANGE_CORE_CHANGE * shape.y));
    let core_part = (1.0 - smooth_between(0.7, 1.0, foot))
        * (1.0 - smooth_between(RANGE_CORE_FLAT, RANGE_CORE, core));
    let foot_part = 1.0 - smooth_between(0.0, 1.0, foot);
    let height = range_between(1.0 - varied * RANGE_LOW, 1.0, clamp(1.6 * shape.z, -1.0, 1.0));
    let envelope = height * (RANGE_CORE_SHARE * core_part + (1.0 - RANGE_CORE_SHARE) * foot_part);

    let wide = noise3(p / (RANGE_BEND_SIZE.x * spacing), ridge.seed ^ RANGE_SALT_BEND.x);
    let fine = noise3(p / (RANGE_BEND_SIZE.y * spacing), ridge.seed ^ RANGE_SALT_BEND.y);
    let bend = varied * spacing * (RANGE_BEND.x * wide.xy + RANGE_BEND.y * fine.xy);
    let crest = range_between(1.0 - varied * RANGE_SADDLE, 1.0, clamp(wide.z + 0.6 * fine.z, -1.0, 1.0));
    let base = range_between(range_mix(RANGE_BASE_LEAST), range_mix(RANGE_BASE_MOST), outer.y);
    let part = crest * range_part(i32(at.cell), at.rest + bend.y, at.across + bend.x);
    let ridges = base + (1.0 - base) * part;
    let size = RANGE_KNOB_SIZE * spacing;
    let coarse = smooth_between(RANGE_KNOB_TEXELS.x, RANGE_KNOB_TEXELS.y, size / ridge.texel);
    let knob = varied * RANGE_KNOB * coarse * noise3(p / size, ridge.seed ^ RANGE_SALT_KNOB).x;
    let change = ridge.range_height * at.flow * taper * envelope * ridges * (1.0 + knob);
    return clamp(old + floor(change + 0.5), 0.0, 65535.0);
}
