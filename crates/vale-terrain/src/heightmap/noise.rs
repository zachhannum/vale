//! The noise, the coast, and the inlet functions of the brushes, and the coverage of a brush.

use super::shore::ProfileTable;
use super::*;

/// The height above sea level, in meters, where the noise mode has its full
/// effect at each relief setting.
pub const NOISE_RELIEF_M: f64 = 2000.0;

/// The level of 0 m in `elevation`, and the levels of `NOISE_RELIEF_M`, for
/// the relief of the noise mode. The level of 0 m can be out of the range.
pub(crate) fn noise_relief(elevation: Elevation) -> (f64, f64) {
    let per_level = elevation.meters_per_level();
    (-elevation.min / per_level, NOISE_RELIEF_M / per_level)
}

/// The most octaves of the noise mode.
pub const NOISE_OCTAVES: u32 = 8;

/// The offset of the warp mode and of the push mode is zero at this number of
/// texel steps from the brush edge. Each texel that a warp stamp or a push
/// stamp reads is then in the brush.
pub(super) const WARP_MARGIN: f64 = 3.0;

/// The slope of an angle on a world, in 16-bit steps for each texel step.
/// The texel step is the one at the center of a face.
pub fn talus_levels(
    angle_deg: f64,
    face_size: usize,
    world_radius_m: f64,
    elevation: Elevation,
) -> f64 {
    let texel_m = world_radius_m * FRAC_PI_2 / face_size as f64;
    angle_deg.to_radians().tan() * texel_m / elevation.meters_per_level()
}

/// The brush effect at a texel is the mean of the falloff over the area of
/// the texel. Where the falloff band of a brush is narrower than this number
/// of texels, the brush takes a grid of samples in each texel that the band
/// crosses. A wider band takes the sample at the texel center, because the
/// mean is then within about 0.4 percent of that sample. The band is the part
/// of the radius between the hard core and the edge. The texel size is the
/// one at the center of a face.
pub(super) const COVERAGE_BAND: f64 = 8.0;

/// The number of samples along each side of a texel. The samples are at the
/// centers of a grid of equal cells in the texel.
pub(super) const COVERAGE_SAMPLES: usize = 4;

/// The number of samples along each side of a texel for a brush with a
/// radius of less than `SMALL_BRUSH` texels. With 4 by 4 samples, the effect
/// of a thin stroke changes by up to 4 percent from texel to texel.
pub(super) const SMALL_BRUSH_SAMPLES: usize = 8;

/// The radius of a small brush, in texels.
pub(super) const SMALL_BRUSH: f64 = 2.0;

/// The distance from a texel center to its farthest sample is less than this
/// part of the texel size. A texel is no larger than one at a face center.
pub(super) const COVERAGE_REACH: f64 = 0.75;

/// A hash of a lattice point. The shader has the same steps on 32-bit whole
/// numbers, so it gives the same bits.
pub(crate) fn hash(ix: u32, iy: u32, iz: u32, seed: u32) -> u32 {
    let mut h = seed
        ^ 0x9e37_79b9
        ^ ix.wrapping_mul(0x8da6_b343)
        ^ iy.wrapping_mul(0xd816_3841)
        ^ iz.wrapping_mul(0xcb1a_b31f);
    h ^= h >> 16;
    h = h.wrapping_mul(0x7feb_352d);
    h ^= h >> 15;
    h = h.wrapping_mul(0x846c_a68b);
    h ^ (h >> 16)
}

/// The largest whole number at `v` or below it. A call of `f64::floor` takes
/// as long as the rest of a lattice point of a noise.
#[inline(always)]
pub(crate) fn floor(v: f64) -> f64 {
    let whole = v as i64 as f64;
    if whole > v { whole - 1.0 } else { whole }
}

/// A noise vector at a point, with each part from -1 to 1. Each lattice
/// point with whole coordinates has a vector from `hash`, and the noise
/// changes smoothly between the 8 lattice points around the point.
pub(crate) fn noise3(p: V3, seed: u32) -> V3 {
    lattice(p, seed)
}

/// The first part of `noise3`.
pub(crate) fn noise3x(p: V3, seed: u32) -> f64 {
    let [x] = lattice(p, seed);
    x
}

#[inline(always)]
fn lattice<const N: usize>(p: V3, seed: u32) -> [f64; N] {
    let cell = p.map(floor);
    let [ix, iy, iz] = cell.map(|c| c as i32 as u32);
    let [tx, ty, tz] = [0, 1, 2].map(|k| {
        let t = p[k] - cell[k];
        t * t * (3.0 - 2.0 * t)
    });
    let corner = |dx: u32, dy: u32, dz: u32| -> [f64; N] {
        let h = hash(
            ix.wrapping_add(dx),
            iy.wrapping_add(dy),
            iz.wrapping_add(dz),
            seed,
        );
        // Three numbers of 10 bits each.
        std::array::from_fn(|k| (f64::from((h >> (10 * k)) & 1023) - 511.5) / 511.5)
    };
    let between = |a: [f64; N], b: [f64; N], t: f64| -> [f64; N] {
        std::array::from_fn(|k| a[k] + (b[k] - a[k]) * t)
    };
    let along_x = |dy: u32, dz: u32| between(corner(0, dy, dz), corner(1, dy, dz), tx);
    let along_y = |dz: u32| between(along_x(0, dz), along_x(1, dz), ty);
    between(along_y(0), along_y(1), tz)
}

/// The bend of the shape mode at a shape of -1 or 1.
pub const SHAPE_BEND: f64 = 4.0;

/// The target of the shape mode for a texel at `old`, with `low` and `high`
/// the lowest level and the highest level near it. The curve goes from `low`
/// to `high`. A bend below 1 raises its middle, and a bend above 1 lowers it.
/// The slope of the curve is the inverse of the bend at `low` and the bend at
/// `high`. The target is on the side of sea level of `old`.
pub(crate) fn shape_level(old: f64, low: f64, high: f64, bend: f64, sea: f64) -> f64 {
    let span = high - low;
    if span <= 0.0 {
        return old;
    }
    let t = (old - low) / span;
    let target = low + span * t / (t + bend * (1.0 - t));
    if old < sea {
        target.min(sea - 1.0)
    } else {
        target.max(sea)
    }
}

/// The step level of the terrace mode that is nearest to `old`. The step
/// levels are `sea` and each multiple of `step` above and below it. A tie
/// goes to the higher step, as on the GPU. Sea level is land, so the target
/// of a texel below sea level is one level below it at most.
pub(crate) fn terrace_level(old: f64, sea: f64, step: u16) -> f64 {
    let step = f64::from(step.max(1));
    let level = sea + ((old - sea) / step + 0.5).floor() * step;
    if old < sea {
        level.min(sea - 1.0)
    } else {
        level
    }
}

/// The weight of each octave of the noise of the coastline mode, as a part
/// of the weight of the octave before it. A coast is rougher than the
/// noise of the noise mode.
pub const COAST_GAIN: f64 = 0.65;

/// The least and the largest weight of each octave of the coastline mode, as
/// a part of the weight of the octave before it. `Stamp::relief` sets it.
pub const COAST_DETAIL: [f64; 2] = [0.5, 0.85];

/// The most octaves of the coastline mode. Its smallest octave has features
/// of 2 texel steps at any scale.
pub const COAST_OCTAVES: u32 = 16;

/// The weight of each octave of a coastline stamp, as a part of the weight
/// of the octave before it. A relief of 0 gives `COAST_GAIN`.
pub(crate) fn coast_gain(stamp: &Stamp) -> f64 {
    if stamp.relief > 0.0 {
        stamp.relief.clamp(COAST_DETAIL[0], COAST_DETAIL[1])
    } else {
        COAST_GAIN
    }
}

/// The factor of the fractal noise in the move of the shore. The sum of the
/// octaves is seldom near 1, and the shore uses the full Land and Sea.
pub(crate) const COAST_SPAN: f64 = 2.2;

/// The size of the features of the warp of the coast noise and its largest
/// offset, as parts of the scale. The warp gives hooked capes and bays.
const COAST_WARP_SCALE: f64 = 0.7;
const COAST_WARP: f64 = 0.35;

/// The size of the calm and the broken stretches of a coast, as a multiple
/// of the scale, and the least weight of the small features on a calm one.
const COAST_CALM_SCALE: f64 = 2.5;
const COAST_CALM: f64 = 0.25;

/// The salts of the seeds of the warp and of the calm stretches.
const COAST_WARP_SALT: u32 = 0x1b87_3593;
const COAST_CALM_SALT: u32 = 0x3c6e_f372;

/// The noise of the coastline mode at a unit direction, about from -1 to 1.
/// The small features are strong on some stretches of the coast and weak on
/// the others.
pub(crate) fn coast_noise(p: V3, stamp: &Stamp, octaves: u32) -> f64 {
    let size = stamp.scale;
    let warp = noise3(
        p.map(|c| c / (COAST_WARP_SCALE * size)),
        stamp.seed ^ COAST_WARP_SALT,
    );
    let calm = noise3x(
        p.map(|c| c / (COAST_CALM_SCALE * size)),
        stamp.seed ^ COAST_CALM_SALT,
    );
    let rough = COAST_CALM + (1.0 - COAST_CALM) * smoothstep(calm, -0.35, 0.25);
    let p = add(p, scale(warp, COAST_WARP * size));
    let broad = fractal_with(p, stamp, octaves.min(2), stamp.relief);
    let all = fractal_with(p, stamp, octaves, stamp.relief);
    // The part of the weight of all octaves in the first two.
    let g = stamp.relief;
    let part = if octaves > 2 {
        (1.0 - g * g) / (1.0 - g.powi(octaves as i32))
    } else {
        1.0
    };
    broad * part + (all - broad * part) * rough
}

/// The part of the largest move of the shore, from -1 to 1, for the fractal
/// noise `value`.
/// It has no flat ends, because long stretches at the largest move give a
/// coast straight steps.
fn coast_curve(value: f64) -> f64 {
    let v = COAST_SPAN * value;
    v / (1.0 + (v * v * v).abs()).cbrt()
}

/// The level of a texel at `start` after the shore moves by `shift` radians.
/// A shift above 0 moves the shore toward the sea. The new shore is where the
/// distance to the old shore is `-shift`, at any slope. New land and new sea
/// floor get the mean slopes of `shore`. The ground that stays on its side
/// changes only within the length of the shift.
pub(crate) fn coast_level(start: f64, sea: f64, shore: Option<Shore>, shift: f64) -> f64 {
    let Some(shore) = shore.filter(|_| shift != 0.0) else {
        return start;
    };
    let old = shore.distance;
    let new = old + shift;
    let height = start - sea;
    let plain = new * if new > 0.0 { shore.land } else { shore.sea };
    // The ground keeps its relief where the shore comes nearer to it.
    let near = height * (new / old);
    let (past, goal) = match (shift > 0.0, old > 0.0) {
        (true, true) => (old, height.max(plain)),
        (true, false) if new <= 0.0 => (-new, near),
        (false, false) => (-old, height.min(plain)),
        (false, true) if new > 0.0 => (new, near),
        _ => (0.0, plain),
    };
    let t = (past / shift.abs()).min(1.0);
    let level = height + (goal - height) * (1.0 - t * t) * (1.0 - t * t);
    // The rounding of the level does not move the shore.
    sea + if new > 0.0 {
        level.max(0.0)
    } else {
        level.min(-1.0)
    }
}

/// How much the noise changes the distance to the shore that the profile reads,
/// so the edge of a shelf is not parallel to the shore.
pub(crate) const PROFILE_NOISE: f64 = 0.3;
/// The part of the width of a side where the profile starts to go over into
/// the ground of the start of the stroke.
const PROFILE_FADE: f64 = 0.6;
/// The part of the width where the profile starts to stop at the old ground. So
/// its end does not make a trench in the sea floor or a wall on the land.
const PROFILE_FREE: f64 = 0.3;

/// The level after the profile of the coast. `level` is the result of
/// `coast_level` for the same `shift`, and `value` is the noise from -1 to 1.
/// The ground stays on its side of the shore.
fn coast_profile(
    level: f64,
    sea: f64,
    shore: Option<Shore>,
    shift: f64,
    value: f64,
    profile: &ProfileTable,
) -> f64 {
    let Some(shore) = shore else { return level };
    let distance = shore.distance + shift;
    let side = usize::from(distance <= 0.0);
    let width = f64::from(profile.widths[side]);
    if width <= 0.0 {
        return level;
    }
    let x = distance.abs() * (1.0 + PROFILE_NOISE * value) / width;
    if x >= 1.0 {
        return level;
    }
    let old = (level - sea).abs();
    let goal = profile.height(side, x);
    let goal = goal + (goal.min(old) - goal) * smoothstep(x, PROFILE_FREE, PROFILE_FADE);
    let weight = 1.0 - smoothstep(x, PROFILE_FADE, 1.0);
    let height = old + (goal - old) * weight;
    sea + if side == 0 { height } else { -height.max(1.0) }
}

/// The largest ratio between the slopes of the land and of the sea floor in
/// `coast_step`.
const COAST_RATIO: f64 = 100.0;

/// The level of a texel at `old` after a stamp takes `part` of the way to
/// `target`. The way is in distances from the shore, from the mean slopes of
/// `shore`. So a part of the way moves the shore by that part, also where a
/// deep sea floor is next to low land.
pub(crate) fn coast_step(old: f64, target: f64, sea: f64, shore: Option<Shore>, part: f64) -> f64 {
    let ratio = match shore {
        Some(shore) if shore.land > 0.0 && shore.sea > 0.0 => {
            (shore.land / shore.sea).clamp(1.0 / COAST_RATIO, COAST_RATIO)
        }
        _ => 1.0,
    };
    let way = |level: f64| (level - sea) * if level < sea { ratio } else { 1.0 };
    let (from, to) = (way(old), way(target));
    let at = from + (to - from) * part;
    sea + if at < 0.0 { at / ratio } else { at }
}

/// The curves of `lines` that can have an inlet at a texel in `bin`: those
/// near the bins of the `inlet_ring` around it. `texel` is the angle of one
/// texel step.
pub(crate) fn inlet_curves(
    stamp: &Stamp,
    lines: &ChannelLines,
    bin: usize,
    texel: f64,
) -> Vec<u32> {
    let ring = inlet_ring(stamp, lines.largest_area(), lines.bin_angle(), texel);
    let mut near = lines.ring_curves(bin, ring);
    // A texel of the bin is less than one bin angle from its center. A curve
    // farther from the center than that and its widest inlet has no inlet
    // in the bin.
    let center = lines.bin_center(bin);
    let reference = inlet_reference(stamp);
    near.retain(|&k| {
        let curve = &lines.curves()[k as usize];
        let widest = curve.areas.into_iter().fold(0.0, f64::max);
        let reach = inlet_width(&stamp.inlet, widest, reference, texel) * INLET_EDGE;
        curve.nearest(center).0 <= reach + lines.bin_angle()
    });
    near
}

/// The numbers of the shape of a kind of inlet. The lengths are parts of the
/// width.
struct InletShape {
    /// The width at the head, as a part of the width at the mouth.
    head: f64,
    /// The largest move of the walls by their noise.
    wall: f64,
    /// The largest move of the walls by the relief, and the height of the
    /// ground above the river that moves them in by that much, as a part of
    /// the depth of the inlet.
    relief: f64,
    rise: f64,
    /// The width of the flat floor.
    floor: f64,
    /// The power of the growth of the width from the head to the mouth. A
    /// high power gives a funnel.
    flare: i32,
}

const RIA: InletShape = InletShape {
    head: 0.3,
    wall: 0.8,
    relief: 0.5,
    rise: 2.0,
    floor: 0.35,
    flare: 2,
};

const FJORD: InletShape = InletShape {
    head: 0.15,
    wall: 0.7,
    relief: 0.45,
    rise: 1.5,
    floor: 0.6,
    flare: 1,
};

/// The target level of a coastline stamp at the texel at `p`, with the
/// fractal noise `value` and the inlets of the curves `near` of `lines`. The
/// noise moves the shore, the profile shapes the ground, and then each inlet
/// cuts it. Fjords also get islands. `texel` is the angle of one texel step.
#[allow(clippy::too_many_arguments)]
pub(crate) fn coast_target(
    start: f64,
    sea: f64,
    value: f64,
    shore: Option<Shore>,
    stamp: &Stamp,
    lines: Option<(&ChannelLines, &[u32])>,
    p: V3,
    texel: f64,
    profile: Option<&ProfileTable>,
) -> f64 {
    let level_at = |shift: f64| {
        let level = coast_level(start, sea, shore, shift);
        let noise = (COAST_SPAN * value).clamp(-1.0, 1.0);
        profile.map_or(level, |p| coast_profile(level, sea, shore, shift, noise, p))
    };
    let part = coast_curve(value);
    let size = if part > 0.0 {
        stamp.strength
    } else {
        stamp.lower
    };
    let islands = |level: f64, shift: f64, closed: f64| match shore {
        Some(shore) if stamp.inlet.kind == InletKind::Fjord => {
            coast_islands(level, sea, shore.distance + shift, closed, stamp, p)
        }
        _ => level,
    };
    let Some((lines, near)) = lines else {
        return islands(level_at(size * part), size * part, 0.0);
    };
    let inlet = &stamp.inlet;
    let shape = match inlet.kind {
        InletKind::Fjord => FJORD,
        _ => RIA,
    };
    let reference = inlet_reference(stamp);
    let (mut floor, mut most) = (start, 0.0f64);
    // The noise of the walls, only where an inlet reaches.
    let mut noise = None;
    for curve in near.iter().map(|&k| &lines.curves()[k as usize]) {
        let (d, [level, area, _]) = curve.nearest(p);
        let size = inlet_size(area, reference);
        let width = inlet_width(inlet, area, reference, texel);
        if d >= INLET_EDGE * width {
            continue;
        }
        let part = inlet_part(size, curve.chance);
        // 1 at the mouth and 0 where the river is `reach` above the sea.
        let reach = (inlet.reach * part).max(1.0);
        let k = (1.0 - smoothstep(level - sea, 0.0, reach)) * smoothstep(part, 0.0, INLET_FULL);
        if k <= 0.0 {
            continue;
        }
        // The inlet narrows to its head.
        let width = (width * (shape.head + (1.0 - shape.head) * k.powi(shape.flare))).max(texel);
        // Noise and the relief move the walls: the water goes farther into
        // low ground and side valleys. The middle stays open, so the inlet
        // always reaches the sea.
        let wall = *noise.get_or_insert_with(|| inlet_wall(p, stamp));
        let rise = ((start - level.max(sea)) / (shape.rise * inlet.depth).max(1.0)).clamp(0.0, 1.0);
        let push = shape.wall * wall + shape.relief * (2.0 * rise - 1.0);
        let d = d + width * push * smoothstep(d, INLET_CORE[0] * width, INLET_CORE[1] * width);
        let across = 1.0 - smoothstep(d, shape.floor * width, width);
        let bottom = level - (level - sea + inlet.depth * (0.5 + 0.5 * size)) * k;
        let weight = across * (2.0 * k).min(1.0);
        most = most.max(weight);
        // The trough ends in front of the old shore.
        let past = shore.map_or(0.0, |shore| (-shore.distance).max(0.0));
        let weight = weight * (1.0 - smoothstep(past, 0.0, INLET_PAST * width));
        floor = floor.min(start - (start - bottom).max(0.0) * weight);
    }
    let open = shore.map_or(0.0, |shore| shore.open);
    // The inlet of a river that ends in a pit goes on to the open sea.
    if shore.is_some_and(|shore| shore.distance > 0.0) {
        let bottom = sea - INLET_GAP * inlet.depth;
        floor = floor.min(start - (start - bottom).max(0.0) * open);
    }
    // New land does not grow into an inlet, and it does not close the mouth.
    let part = if part > 0.0 {
        part * (1.0 - most) * (1.0 - open)
    } else {
        part
    };
    let level = level_at(size * part);
    let level = level.min((level - (start - floor)).max(floor));
    islands(level, size * part, most.max(open))
}

/// The distance from the shore where a coast with fjords has islands, as a
/// multiple of the width of the fjords.
pub(super) const ISLAND_BELT: f64 = 4.0;

/// The sizes of the largest features of the noise of the skerries, of the
/// straits, and of the stretches of coast with islands, as multiples of the
/// width of the fjords.
const SKERRY_SCALE: f64 = 1.2;
const STRAIT_SCALE: f64 = 2.2;
const ISLAND_PATCH_SCALE: f64 = 8.0;

/// The noise values where a stretch of coast starts to have islands and
/// where it has all of them.
const ISLAND_PATCH: [f64; 2] = [-0.55, -0.1];

/// The noise that a skerry needs to rise from the sea beside the shore, and
/// how much more it needs at the edge of the belt and on a stretch of coast
/// with no islands.
const SKERRY_LEAST: f64 = -0.19;
const SKERRY_FADE: f64 = 0.28;
const SKERRY_PATCH: f64 = 0.3;

/// The height of a skerry for a noise value of 1, as a part of the depth of
/// the fjords.
const SKERRY_HEIGHT: f64 = 0.8;

/// The noise value at the wall of a strait beside the shore.
const STRAIT_WIDTH: f64 = 0.22;
/// The least width of a strait between skerries, as a part of its width beside
/// the shore.
const STRAIT_SEA: f64 = 0.55;
/// A strait with its wall below this noise value is shallower.
const STRAIT_FULL: f64 = 0.04;

const SKERRY_OCTAVES: u32 = 6;
const STRAIT_OCTAVES: u32 = 4;
const SKERRY_SALT: u32 = 0x2c91_b6e3;
const STRAIT_SALTS: [u32; 2] = [0x71d4_0f59, 0x18ab_e327];
const ISLAND_PATCH_SALT: u32 = 0x4be6_529d;

/// The level at `p` after the islands of a coast with fjords. `distance` is
/// the distance to the new shore, above 0 on land. Skerries rise in the sea
/// near the shore, and straits cut the outer land into islands. `closed` is
/// how much of the texel an inlet has, from 0 to 1. No skerry rises there.
pub(super) fn coast_islands(
    level: f64,
    sea: f64,
    distance: f64,
    closed: f64,
    stamp: &Stamp,
    p: V3,
) -> f64 {
    let inlet = &stamp.inlet;
    let x = distance.abs() / (ISLAND_BELT * inlet.width);
    if x >= 1.0 {
        return level;
    }
    let noise = |scale: f64, salt: u32, octaves: u32| {
        let of = Stamp {
            scale: scale * inlet.width,
            seed: stamp.seed ^ salt,
            ridged: false,
            invert: false,
            grain: 0.0,
            ..*stamp
        };
        fractal_with(p, &of, octaves, COAST_GAIN)
    };
    let patch = noise(ISLAND_PATCH_SCALE, ISLAND_PATCH_SALT, 1);
    let patch = smoothstep(patch, ISLAND_PATCH[0], ISLAND_PATCH[1]);
    if patch <= 0.0 {
        return level;
    }
    let mut level = level;
    if distance <= 0.0 {
        let least = SKERRY_LEAST + SKERRY_FADE * x + SKERRY_PATCH * (1.0 - patch) + closed;
        let rise = noise(SKERRY_SCALE, SKERRY_SALT, SKERRY_OCTAVES) - least;
        level = level.max(sea + SKERRY_HEIGHT * inlet.depth * rise);
    }
    // Two sets of lines cross, so the straits make a net.
    let line = noise(STRAIT_SCALE, STRAIT_SALTS[0], STRAIT_OCTAVES)
        .abs()
        .min(noise(STRAIT_SCALE, STRAIT_SALTS[1], STRAIT_OCTAVES).abs());
    // The straits end sooner on land, so they do not make closed ponds. In
    // the sea they get narrow, so they leave more of the skerries.
    let fade = if distance > 0.0 {
        (1.0 - x) * (1.0 - x)
    } else {
        (1.0 - 4.0 * x).max(STRAIT_SEA)
    };
    let wall = STRAIT_WIDTH * patch * (1.0 - x) * fade;
    let cut = (1.0 - smoothstep(line, 0.4 * wall, wall)) * (wall / STRAIT_FULL).min(1.0);
    let bottom = sea - INLET_GAP * inlet.depth;
    level - (level - bottom).max(0.0) * cut
}

/// The drained area where the inlets of a stamp have their width, in
/// steradians.
fn inlet_reference(stamp: &Stamp) -> f64 {
    stamp.channel.reference * INLET_REFERENCE_KM2 / REFERENCE_AREA_KM2
}

/// The size of the inlet of a river that drains `area` steradians: 0 at a
/// thousandth of the reference area, and 1 at the reference area.
fn inlet_size(area: f64, reference: f64) -> f64 {
    (1.0 + (area.max(1e-30) / reference).log10() / 3.0).clamp(0.0, 1.0)
}

/// The width of the inlet of a river that drains `area` steradians, in
/// radians. It is one texel step `texel` at least.
fn inlet_width(inlet: &Inlet, area: f64, reference: f64, texel: f64) -> f64 {
    let grow = (area.max(0.0) / reference)
        .powf(0.25)
        .max(INLET_LEAST_WIDTH);
    (inlet.width * grow).max(texel)
}

/// The number of bins around the bin of a texel that hold each curve whose
/// inlet reaches the texel. `largest` is the largest drained area of the
/// lines, and `bin` is the angle of one bin.
pub(crate) fn inlet_ring(stamp: &Stamp, largest: f64, bin: f64, texel: f64) -> usize {
    if bin <= 0.0 {
        return 0;
    }
    let widest = inlet_width(&stamp.inlet, largest, inlet_reference(stamp), texel);
    (widest * INLET_EDGE / (bin * SMALLEST_STEP)).ceil() as usize + 1
}

/// The distance from a curve where its inlet can have an effect, as a
/// multiple of the width. The noise of the walls moves them out to it.
pub(crate) const INLET_EDGE: f64 = 2.8;

/// The distances from the line of the river where the walls start to move and
/// where they move in full, as parts of the width.
const INLET_CORE: [f64; 2] = [0.15, 0.5];

/// The distance from the old shore where the trough of an inlet ends in the
/// sea, as a multiple of the width.
const INLET_PAST: f64 = 2.0;

/// The depth of an inlet between a pit where its river ends and the sea, as
/// a part of the depth of the inlet.
const INLET_GAP: f64 = 0.5;

/// The number of octaves of the noise of the walls of an inlet.
const INLET_WALL_OCTAVES: u32 = 7;

/// The factor of the noise of the walls. The sum of the octaves is seldom
/// near 1.
const INLET_WALL_SPAN: f64 = 2.0;

/// The size of the largest features of the noise of the walls of an inlet,
/// as a multiple of `Inlet::width`.
const INLET_WALL_SCALE: f64 = 2.0;

/// The length of an inlet, as a factor of the reach, grows with the size of
/// its river, and the chance of the river moves it. These are the growth, the move, the
/// length with no river, and the largest length.
const INLET_SIZE: f64 = 1.6;
const INLET_VARY: f64 = 0.9;
const INLET_BASE: f64 = -0.1;
const INLET_LONGEST: f64 = 1.6;

/// The length where an inlet has its full depth. A shorter one is shallower.
const INLET_FULL: f64 = 0.15;

/// The salt of the seed of the noise of the walls.
const INLET_WALL_SALT: u32 = 0x5f3a_c71d;

/// The noise of the walls of the inlets of a stamp at `p`, from -1 to 1.
pub(super) fn inlet_wall(p: V3, stamp: &Stamp) -> f64 {
    let wall = Stamp {
        scale: INLET_WALL_SCALE * stamp.inlet.width,
        seed: stamp.seed ^ INLET_WALL_SALT,
        ridged: false,
        invert: false,
        grain: 0.0,
        ..*stamp
    };
    (INLET_WALL_SPAN * fractal_with(p, &wall, INLET_WALL_OCTAVES, COAST_GAIN)).clamp(-1.0, 1.0)
}

/// The length of the inlet of a river with the `inlet_size` `size`, as a
/// factor of the reach. A large river gets a long inlet. Most small rivers
/// get none.
fn inlet_part(size: f64, chance: f64) -> f64 {
    (INLET_BASE + INLET_SIZE * size + INLET_VARY * chance).clamp(0.0, INLET_LONGEST)
}

/// The width in radians and the weight of the inlet at the end of a curve
/// that ends in the sea.
pub(super) fn inlet_mouth(stamp: &Stamp, curve: &ChannelCurve, texel: f64) -> (f64, f64) {
    let area = curve.areas[2];
    let size = inlet_size(area, inlet_reference(stamp));
    let part = inlet_part(size, curve.chance);
    (
        inlet_width(&stamp.inlet, area, inlet_reference(stamp), texel),
        smoothstep(part, 0.0, INLET_FULL),
    )
}

/// The channel lines and the bin of texel `x`, `y` of a face with
/// `face_size` texels along one side, at direction `p`. The window comes
/// first where it covers the texel. With `straight`, the lines are the
/// straightened lines.
pub(super) fn lines_at<'a>(
    channels: Option<&'a ChannelMap>,
    window: Option<&'a ChannelWindow>,
    (face, x, y, face_size): (usize, usize, usize, usize),
    p: V3,
    straight: bool,
) -> Option<(&'a ChannelLines, usize)> {
    let in_window = window.and_then(|channels| {
        let window = channels.window();
        let (u, v) = if window.face == face {
            window.channel_of_texel(x as i64, y as i64)
        } else {
            window.channel_of_dir(p)?
        };
        if !window.covers(u, v) {
            return None;
        }
        let lines = if straight {
            channels.straight_lines()
        } else {
            channels.lines()
        };
        Some((lines, lines.window_bin(0.5 * (u + 0.5), 0.5 * (v + 0.5))?))
    });
    in_window.or_else(|| {
        let channels = channels?;
        let lines = if straight {
            channels.straight_lines()
        } else {
            channels.lines()
        };
        Some((lines, lines.texel_bin(face, x, y, face_size)?))
    })
}

/// The number of octaves of the noise mode on a face with `n` texels along
/// one side. The smallest octave has features of 2 texel steps or more.
pub(crate) fn noise_octaves(scale: f64, n: usize) -> u32 {
    octaves_to(scale, n, NOISE_OCTAVES)
}

/// The most octaves of the noise of the uplift mode. The smallest octave has
/// features of several cells of the erosion, so the rivers follow it.
pub const UPLIFT_OCTAVES: u32 = 4;

/// The size of the largest spurs and bays of an irregular outline, in brush
/// radii.
const OUTLINE_SCALE: f64 = 1.1;

/// The move of the outline for a noise of 1, and the limit that a large move
/// comes near to, in brush radii.
const OUTLINE_MOVE: f64 = 2.2;
const OUTLINE_MOST: f64 = 0.9;

/// The part of the radius that the outline goes in, so that most spurs stay
/// in the brush circle.
const OUTLINE_INWARD: f64 = 0.05;

/// The distance from the center, in brush radii, where the spurs start to
/// fade out before the brush circle. The fade is some stamps wide, so a stroke
/// has no ripples.
const OUTLINE_FADE: f64 = 0.65;

const OUTLINE_SALT: u32 = 0x4d1f_83a7;

/// Below this effect of the brush circle, an irregular stamp has no effect.
const OUTLINE_LEAST: f64 = 1e-4;

/// The noise where a gap starts, for an `openness` of 0 and of 1.
const GAP_FROM: [f64; 2] = [0.5, -0.08];

const GAP_SALT: u32 = 0x2b7e_1516;

/// How much the ends of a long brush are narrower than an ellipse.
const LONG_POINT: f64 = 1.0;

/// The size of the changes of the width of a long brush, in brush radii, and
/// how much the width changes.
const WIDTH_SCALE: f64 = 1.7;
const WIDTH_CHANGE: f64 = 0.9;
const WIDTH_SALT: u32 = 0x71c9_33b5;

/// The size of the places where taps have about the same axis, in brush
/// radii.
const AXIS_SCALE: f64 = 2.5;
const AXIS_SALT: u32 = 0x58d1_0e2f;

/// How much smaller than the brush circle a flat brush is, so that its steep
/// edge has room for spurs.
const FLAT_INWARD: f64 = 1.25;

/// The largest gain of the edge of a flat brush.
const FLAT_MOST: f64 = 3.0;

/// The numbers of an `UpliftShape`.
pub(crate) struct UpliftForm {
    /// How much longer than wide the brush is, along the move of the pen.
    pub long: f64,
    /// The bend of the outline, as a part of its largest bend.
    pub bend: f64,
    /// How steep the edge is: the power of the distance from the center.
    pub edge: f64,
    /// The change of the rate from place to place, as a part of the relief.
    pub relief: f64,
    /// The rise, as a part of the strength.
    pub rise: f64,
    /// Whether a stroke gets the same rise at its sides as in its middle.
    pub flat: bool,
    /// The part of the uplift that stays in a gap.
    pub floor: f64,
    /// How open the gaps are at an irregularity of 0 and of 1. Below 0, there
    /// are no gaps.
    pub gaps: [f64; 2],
    /// The size of the largest pieces between the gaps, in brush radii.
    pub piece: f64,
    /// How fast a gap gets deep.
    pub depth: f64,
    /// The erosion, as a part of the erosion of the brush.
    pub erosion: f64,
}

impl UpliftShape {
    pub(crate) fn form(self) -> UpliftForm {
        let round = UpliftForm {
            long: 0.0,
            bend: 1.0,
            edge: 1.0,
            relief: 1.0,
            rise: 1.0,
            flat: false,
            floor: 0.25,
            gaps: [-1.0, 1.0],
            piece: 0.5,
            depth: 12.0,
            erosion: 1.0,
        };
        match self {
            UpliftShape::Round => round,
            UpliftShape::Range => UpliftForm {
                long: 0.8,
                bend: 0.6,
                ..round
            },
            UpliftShape::Plateau => UpliftForm {
                bend: 1.3,
                edge: 4.0,
                relief: 0.12,
                rise: 0.6,
                erosion: 0.22,
                flat: true,
                floor: 0.5,
                ..round
            },
            UpliftShape::Swell => UpliftForm {
                bend: 0.7,
                relief: 0.3,
                rise: 0.35,
                floor: 0.6,
                erosion: 0.3,
                ..round
            },
            UpliftShape::Hills => UpliftForm {
                bend: 0.6,
                rise: 0.8,
                floor: 0.0,
                gaps: [0.9, 1.3],
                piece: 0.36,
                depth: 40.0,
                erosion: 0.6,
                ..round
            },
        }
    }

    /// The rise of the shape, as a part of the strength.
    pub fn rise(self) -> f64 {
        self.form().rise
    }

    /// The erosion of the shape, as a part of the erosion of the brush.
    pub fn erosion(self) -> f64 {
        self.form().erosion
    }

    /// Whether the shape follows the direction of the stroke.
    pub fn follows(self) -> bool {
        let form = self.form();
        form.long > 0.0 || form.flat
    }
}

/// How open the gaps of an uplift stamp are, from 0 to about 1.
pub(crate) fn openness(stamp: &Stamp) -> f64 {
    let [from, to] = stamp.shape.form().gaps;
    (from + (to - from) * irregularity_of(stamp.irregularity)).max(0.0)
}

/// Whether an uplift stamp raises the ground as a raise stamp does.
pub(crate) fn uplift_is_plain(stamp: &Stamp) -> bool {
    stamp.shape == UpliftShape::Round && stamp.relief <= 0.0 && stamp.irregularity <= 0.0
}

/// The irregularity of a stamp in its limits.
pub(crate) fn irregularity_of(irregularity: f64) -> f64 {
    irregularity.clamp(0.0, 1.0)
}

/// The uplift at one place. It does not follow the center of the brush, so the
/// stamps of a stroke agree on each massif, each spur, and each bay.
#[derive(Clone, Copy, Default)]
pub(crate) struct UpliftRate {
    /// The rate, as a part of the strength. Its mean is about 1.
    rate: f64,
    /// The move of the outline, in radians. It is square to the direction of
    /// the place.
    bend: V3,
    /// The part of the uplift that a gap leaves, up to 1.
    low: f64,
    /// The length of a long brush as a part of its width.
    long: f64,
}

impl UpliftRate {
    /// The uplift of `stamp` at a unit direction. `Stamp::relief` sets how much
    /// the rate changes from place to place.
    pub(crate) fn new(p: V3, stamp: &Stamp, octaves: u32) -> UpliftRate {
        let form = stamp.shape.form();
        let mut found = UpliftRate {
            rate: 1.0,
            bend: [0.0; 3],
            low: 1.0,
            long: 1.0,
        };
        if stamp.relief > 0.0 {
            found.rate += form.relief * stamp.relief.min(1.0) * fractal(p, stamp, octaves);
        }
        found.rate *= form.rise;
        if form.long > 0.0 {
            let size = WIDTH_SCALE * stamp.radius;
            let wide = noise3x(p.map(|c| c / size), stamp.seed ^ WIDTH_SALT);
            found.long = ((1.0 + form.long) * (WIDTH_CHANGE * wide).exp()).max(1.0);
        }
        let amount = irregularity_of(stamp.irregularity);
        if amount > 0.0 {
            let (mut sum, mut total) = ([0.0; 3], 0.0);
            let (mut size, mut weight) = (OUTLINE_SCALE * stamp.radius, 1.0);
            for octave in 0..octaves {
                let salt = OUTLINE_SALT ^ (octave + 1).wrapping_mul(0x6d2b_79f5);
                let v = noise3(p.map(|c| c / size), stamp.seed ^ salt);
                sum = add(sum, scale(v, weight));
                total += weight;
                size *= 0.5;
                weight *= 0.5;
            }
            let across = add(sum, scale(p, -dot(sum, p)));
            let far = OUTLINE_MOVE * length(across) / total / OUTLINE_MOST;
            let by = OUTLINE_MOVE / total / (1.0 + far * far).sqrt();
            found.bend = scale(across, by * amount * form.bend * stamp.radius);
        }
        let broken = openness(stamp);
        if broken > 0.0 {
            let (mut sum, mut total) = (0.0, 0.0);
            let (mut size, mut weight) = (form.piece * stamp.radius, 1.0);
            for octave in 0..octaves {
                let salt = GAP_SALT ^ (octave + 1).wrapping_mul(0x6d2b_79f5);
                sum += weight * noise3x(p.map(|c| c / size), stamp.seed ^ salt);
                total += weight;
                size *= 0.5;
                weight *= 0.5;
            }
            let from = GAP_FROM[0] + (GAP_FROM[1] - GAP_FROM[0]) * broken;
            let over = (sum / total - from).max(0.0);
            let gap = smoothstep(form.depth * over * over, 0.0, 1.0);
            found.low = 1.0 - (1.0 - form.floor) * gap;
        }
        found
    }

    /// The part of the uplift that the gaps leave.
    pub(crate) fn low(&self) -> f64 {
        self.low
    }

    /// The rise at the unit direction `p` of this place, as a part of the
    /// strength times the effect of the brush circle of `stamp`.
    pub(crate) fn at(&self, p: V3, stamp: &Stamp) -> f64 {
        let amount = irregularity_of(stamp.irregularity);
        let form = stamp.shape.form();
        if amount <= 0.0 && stamp.shape == UpliftShape::Round {
            return self.rate;
        }
        let angle = dot(p, stamp.center).clamp(-1.0, 1.0).acos();
        let k = angle / stamp.radius;
        let hard = stamp.hardness.clamp(0.0, 0.999);
        let circle = if k < 1.0 { falloff(k, hard) } else { 0.0 };
        if circle < OUTLINE_LEAST {
            return 0.0;
        }
        // The distance from the center to the moved place, from the cosine
        // rule. A difference of two directions is not exact on the GPU.
        let chord = 2.0 * (0.5 * angle).sin();
        let bend = self.bend;
        let square = chord * chord - 2.0 * dot(stamp.center, bend) + dot(bend, bend);
        // A long brush is a lens along the move of the pen.
        let inward = stamp.radius * (1.0 - OUTLINE_INWARD * amount);
        let square = square.max(0.0) / (inward * inward);
        let (mut bent, mut even) = (square.sqrt(), 1.0);
        if let Some(side) = uplift_side(stamp) {
            let across = (dot(add(p, bend), side) / inward).powi(2);
            if form.long > 0.0 {
                let along = (square - across).max(0.0);
                let long = self.long * (1.0 + LONG_POINT * along);
                bent = (along + across * long * long).sqrt();
            }
            if form.flat {
                // Fewer stamps of a stroke reach its sides.
                even = (1.0 - across).max(FLAT_MOST.powi(-2)).sqrt().recip();
            }
        }
        if form.flat {
            bent *= FLAT_INWARD;
        }
        let bent = bent.powf(form.edge);
        if bent >= 1.0 {
            return 0.0;
        }
        let fade = 1.0 - smoothstep(k, OUTLINE_FADE, 1.0);
        self.rate * self.low * even * falloff(bent, hard) * fade / circle
    }
}

/// The part of the uplift that the gaps of a stamp leave at a unit direction.
pub(crate) fn gap_part(p: V3, stamp: &Stamp, map: &Heightmap) -> f64 {
    if openness(stamp) <= 0.0 {
        return 1.0;
    }
    let octaves = mode_octaves(Mode::Uplift, stamp.scale, map.face_size());
    UpliftRate::new(p, stamp, octaves).low()
}

/// The unit direction across an uplift stamp that follows the stroke, or
/// `None`. A stamp with no move gets an axis from its place and the seed.
pub(crate) fn uplift_side(stamp: &Stamp) -> Option<V3> {
    if !stamp.shape.follows() {
        return None;
    }
    let unit = |side: V3| {
        let len = length(side);
        (len > 1e-12).then(|| scale(side, 1.0 / len))
    };
    unit(cross(stamp.center, stamp.motion)).or_else(|| {
        // A flat brush with no move has no sides.
        if stamp.shape.form().long <= 0.0 {
            return None;
        }
        let size = AXIS_SCALE * stamp.radius;
        let v = noise3(stamp.center.map(|c| c / size), stamp.seed ^ AXIS_SALT);
        unit(cross(stamp.center, v))
    })
}

/// The part of its strength that an uplift stamp has at a unit direction, on
/// a heightmap of `face_size`. The relief has no effect on it.
pub fn uplift_shape(p: V3, stamp: &Stamp, face_size: usize) -> f64 {
    let k = dot(p, stamp.center).clamp(-1.0, 1.0).acos() / stamp.radius;
    if k >= 1.0 {
        return 0.0;
    }
    let stamp = Stamp {
        relief: 0.0,
        ..*stamp
    };
    let octaves = mode_octaves(Mode::Uplift, stamp.scale, face_size);
    let circle = falloff(k, stamp.hardness.clamp(0.0, 0.999));
    circle * UpliftRate::new(p, &stamp, octaves).at(p, &stamp)
}

/// The number of octaves of a stamp of `mode`, as `noise_octaves` gives
/// them. The coastline mode has up to `COAST_OCTAVES`.
pub(crate) fn mode_octaves(mode: Mode, scale: f64, n: usize) -> u32 {
    match mode {
        Mode::Coastline => octaves_to(scale, n, COAST_OCTAVES),
        Mode::Uplift => octaves_to(scale, n, UPLIFT_OCTAVES),
        _ => noise_octaves(scale, n),
    }
}

fn octaves_to(scale: f64, n: usize, most: u32) -> u32 {
    let step = FRAC_PI_2 / n as f64;
    let count = (scale / (2.0 * step)).log2().floor() as i64 + 1;
    count.clamp(1, i64::from(most)) as u32
}

/// The fractal noise of a noise stamp at a unit direction, from -1 to 1. It
/// is a sum of `octaves` noises. Each octave has features of half the size
/// and half the weight of the one before it. In the ridged variant, each
/// octave is folded at zero, so its value is high where the noise is near
/// zero. The inverted ridged noise is the ridged noise times -1.
pub(crate) fn fractal(p: V3, stamp: &Stamp, octaves: u32) -> f64 {
    fractal_with(p, stamp, octaves, 0.5)
}

/// The fractal noise of `fractal`, where the weight of each octave is `gain`
/// times the weight of the one before it.
pub(crate) fn fractal_with(p: V3, stamp: &Stamp, octaves: u32, gain: f64) -> f64 {
    let p = match grain_axis(stamp) {
        Some(axis) => {
            // The part of `p` in the plane of the great circle shrinks, and
            // the part across it stays.
            let g = 1.0 + stamp.grain;
            add(
                scale(p, 1.0 / g),
                scale(axis, (1.0 - 1.0 / g) * dot(p, axis)),
            )
        }
        None => p,
    };
    let (mut sum, mut total) = (0.0, 0.0);
    let (mut size, mut weight) = (stamp.scale, 1.0);
    for octave in 0..octaves {
        let seed = stamp.seed ^ octave.wrapping_add(1).wrapping_mul(0x6d2b_79f5);
        let v = noise3x(p.map(|c| c / size), seed);
        let v = if stamp.ridged { 1.0 - 2.0 * v.abs() } else { v };
        sum += weight * v;
        total += weight;
        size *= 0.5;
        weight *= gain;
    }
    if stamp.ridged && stamp.invert {
        -sum / total
    } else {
        sum / total
    }
}

/// The axis of the great circle of the move of a noise stamp, a unit vector,
/// or `None` if the stamp has no grain. The axis does not change along a
/// great circle, so the stamps of a straight stroke share one noise.
pub(crate) fn grain_axis(stamp: &Stamp) -> Option<V3> {
    if stamp.grain <= 0.0 {
        return None;
    }
    let axis = cross(stamp.center, stamp.motion);
    let len = length(axis);
    (len > 1e-12).then(|| scale(axis, 1.0 / len))
}

/// The offset of a warp stamp at a unit direction, on a face with `n` texels
/// along one side. The offset is square to the direction. Its length is the
/// angle in radians, and it is no more than the strength times the effect of
/// the brush. The offset is zero outside the brush and near the brush edge,
/// so the offset place is in the brush.
pub(super) fn warp_offset(stamp: &Stamp, n: usize, p: V3) -> V3 {
    let cos_angle = dot(stamp.center, p);
    if cos_angle <= stamp.radius.cos() {
        return [0.0; 3];
    }
    let angle = cos_angle.min(1.0).acos();
    let hard = stamp.hardness.clamp(0.0, 0.999);
    let amount = falloff(angle / stamp.radius, hard) * stamp.flow;
    let margin = WARP_MARGIN * FRAC_PI_2 / n as f64;
    let len = (stamp.strength * amount).min(stamp.radius - angle - margin);
    if len <= 0.0 {
        return [0.0; 3];
    }
    let v = noise3(p.map(|c| c / stamp.scale), stamp.seed);
    // The part of the noise vector along the ground.
    let t = add(v, scale(p, -dot(v, p)));
    scale(t, len / length(t).max(1.0))
}

/// The offset of a push stamp at a unit direction, on a face with `n` texels
/// along one side. The offset is square to the direction and points back
/// along the motion. Its length is the angle in radians: the length of the
/// motion times the effect of the brush. The offset is zero outside the
/// brush and near the brush edge, so the offset place is in the brush.
pub(super) fn push_offset(stamp: &Stamp, n: usize, p: V3) -> V3 {
    let cos_angle = dot(stamp.center, p);
    if cos_angle <= stamp.radius.cos() {
        return [0.0; 3];
    }
    let angle = cos_angle.min(1.0).acos();
    let hard = stamp.hardness.clamp(0.0, 0.999);
    let amount = falloff(angle / stamp.radius, hard) * stamp.flow;
    // The part of the motion along the ground at `p`.
    let t = add(stamp.motion, scale(p, -dot(stamp.motion, p)));
    let full = length(t);
    let margin = WARP_MARGIN * FRAC_PI_2 / n as f64;
    let len = (length(stamp.motion) * amount).min(stamp.radius - angle - margin);
    if len <= 0.0 || full == 0.0 {
        return [0.0; 3];
    }
    scale(t, -len / full)
}

/// The texel index for an equal-angle coordinate, on a face with `n` texels
/// along one side.
pub(super) fn texel_index(n: usize, s: f64) -> usize {
    (((s + 1.0) * 0.5 * n as f64).floor().max(0.0) as usize).min(n - 1)
}

/// The effect of a brush at `k` radii from its center, from 0 to 1. `hard`
/// is the part of the radius with full effect.
pub(crate) fn falloff(k: f64, hard: f64) -> f64 {
    if k <= hard {
        return 1.0;
    }
    let k = (k - hard) / (1.0 - hard);
    1.0 - k * k * (3.0 - 2.0 * k)
}

/// The texels of one face that a brush circle can touch. The face has `n`
/// texels along one side.
pub(crate) fn brush_rect(n: usize, face: usize, center: V3, radius: f64) -> Option<TexelRect> {
    let axis = face / 2;
    let sign = if face.is_multiple_of(2) { 1.0 } else { -1.0 };
    let (ua, va) = ((axis + 1) % 3, (axis + 2) % 3);
    // A face point is at most 54.74 degrees from the face center.
    if center[axis] * sign < (0.9554 + radius).cos() {
        return None;
    }
    // Two vectors that are square to the center and to each other.
    let other = if center[2].abs() < 0.9 {
        [0.0, 0.0, 1.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let e1 = normalize(cross(center, other));
    let e2 = cross(center, e1);
    let (sr, cr) = radius.sin_cos();
    let (mut a0, mut a1, mut b0, mut b1) = (f64::MAX, f64::MIN, f64::MAX, f64::MIN);
    const SAMPLES: usize = 32;
    for i in 0..=SAMPLES {
        // The last sample is the center.
        let p = if i == SAMPLES {
            center
        } else {
            let (s, c) = (i as f64 / SAMPLES as f64 * TAU).sin_cos();
            [
                center[0] * cr + (e1[0] * c + e2[0] * s) * sr,
                center[1] * cr + (e1[1] * c + e2[1] * s) * sr,
                center[2] * cr + (e1[2] * c + e2[2] * s) * sr,
            ]
        };
        let depth = (p[axis] * sign).max(0.02);
        let (a, b) = (p[ua] / depth, p[va] / depth);
        a0 = a0.min(a);
        a1 = a1.max(a);
        b0 = b0.min(b);
        b1 = b1.max(b);
    }
    // The samples cut the corners of the true outline, so add a margin.
    let margin = 0.02 * (a1 - a0).max(b1 - b0);
    let (a0, a1, b0, b1) = (a0 - margin, a1 + margin, b0 - margin, b1 + margin);
    if a0 > 1.0 || a1 < -1.0 || b0 > 1.0 || b1 < -1.0 {
        return None;
    }
    let lo = |a: f64| texel_index(n, warp(a.clamp(-1.0, 1.0))).saturating_sub(1);
    let hi = |a: f64| (texel_index(n, warp(a.clamp(-1.0, 1.0))) + 2).min(n);
    Some(TexelRect {
        x0: lo(a0),
        y0: lo(b0),
        x1: hi(a1),
        y1: hi(b1),
    })
}
