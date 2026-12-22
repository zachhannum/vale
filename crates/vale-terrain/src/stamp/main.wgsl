// The change of the level of a texel from one weather stamp. Each pair of
// texels that are side by side moves a whole number of levels from the higher
// texel to the lower one. The limits bound the move. The steps are those of
// `Heightmap::weather_face`.
fn weather(stamp: Stamp, at: vec2<i32>, old: f32) -> f32 {
    // The texel, then its four neighbors. One call of `amount_at` in the
    // source gives the same bits for a texel in each pass that reads it, so
    // the two texels of a pair get the same flux.
    var steps = array<vec2<i32>, 5>(
        vec2<i32>(0, 0),
        vec2<i32>(-1, 0),
        vec2<i32>(1, 0),
        vec2<i32>(0, -1),
        vec2<i32>(0, 1),
    );
    let low = f32(group.limits & 0xffffu);
    let high = f32(group.limits >> 16u);
    var own = 0.0;
    var change = 0.0;
    for (var i = 0; i < 5; i++) {
        let p = at + steps[i];
        let amount = amount_at(stamp, p);
        if i == 0 {
            own = amount;
            continue;
        }
        // A pair with a texel outside the rectangle has no weight. The
        // rectangle is inside the face.
        let weight = min(min(own, amount), 1.0);
        if weight <= 0.0 {
            continue;
        }
        let other = f32(tile_level(i32(group.face), p));
        let drop = old - other;
        let over = abs(drop) - stamp.talus;
        // The steps are those of `Limits::pair_room`.
        let held = min(old, other) >= low && max(old, other) <= high;
        if over > 0.0 && held {
            let down = max(old, other) - low;
            let up = high - min(old, other);
            let room = floor(min(down, up) * 0.25);
            change -= sign(drop) * min(floor(weight * over * 0.125), room);
        }
    }
    return change;
}

@fragment
fn fs_main(@builtin(position) position: vec4<f32>) -> @location(0) vec4<u32> {
    let at = vec2<i32>(floor(position.xy)) + group.origin;
    // The level after each stamp is a whole number, as it is in the texture
    // between two passes.
    var value = f32(tile_level(i32(group.face), at));
    if group.mode == ERODE {
        // The levels stay in 0 to 65535. A texel does not go past the floor
        // or the ceiling, and a texel outside the limits stays.
        let change = drop_at(at);
        let drop = floor(max(change.x, channel_drop(at)) - change.y + 0.5);
        if drop != 0.0 {
            value = limited(value, clamp(value - drop, 0.0, 65535.0));
        }
    }
    if group.mode == OCEAN_RIDGE {
        let p = normalize(texel_dir(group.face, at));
        let point = ridge_place(p);
        if point.on {
            value = limited(value, ridge_level(point, ridge_noise(p), value));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == SEAMOUNTS {
        return vec4<u32>(u32(seamounts_level(at)), 0u, 0u, 0u);
    }
    if group.mode == PLATEAU {
        return vec4<u32>(u32(plateau_level(at)), 0u, 0u, 0u);
    }
    if group.mode == ABYSSAL {
        // The pass lays the hills on the ground from before the stroke.
        let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
        let p = normalize(texel_dir(group.face, at));
        let point = ridge_place(p);
        if point.on && abyssal_keeps(point, p) {
            return vec4<u32>(u32(value), 0u, 0u, 0u);
        }
        value = start;
        if point.on {
            value = limited(start, abyssal_level(point, p, start));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == SCARP {
        // The pass lays the scarp on the ground from before the stroke.
        let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
        let p = normalize(texel_dir(group.face, at));
        let point = ridge_place(p);
        value = start;
        if point.on {
            value = limited(start, scarp_level(point, p, start));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == MARGIN {
        // The stamp reads the ground from before the stroke, as a seamounts
        // pass does.
        let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
        let p = normalize(texel_dir(group.face, at));
        value = limited(value, margin_level(p, start, value));
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == HOTSPOT {
        let p = normalize(texel_dir(group.face, at));
        let point = ridge_place(p);
        if point.on {
            value = limited(value, hotspot_level(point, p, value));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == TRENCH {
        let p = normalize(texel_dir(group.face, at));
        let point = ridge_place(p);
        if point.on {
            value = limited(value, trench_level(point, p, value));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    if group.mode == RANGE {
        let point = ridge_place(normalize(texel_dir(group.face, at)));
        if point.on {
            value = limited(value, range_level(point, value));
        }
        return vec4<u32>(u32(value), 0u, 0u, 0u);
    }
    // The distance to the river and its size. The window comes first. With
    // no river near, the size is 0.
    var river = vec2<f32>(0.0);
    var lines = vec3<u32>(0u);
    var p = vec3<f32>(0.0);
    if group.mode == CARVE || group.mode == COASTLINE {
        lines = lines_at(at);
        p = normalize(texel_dir(group.face, at));
    }
    if group.mode == RIDGE {
        let in_window = window_river_at(at);
        if in_window.z > 0.0 {
            river = in_window.xy;
        } else {
            river = river_at(at);
        }
    }
    // The fill level. The window comes first.
    var fill = 0.0;
    if group.mode == DEPOSIT {
        let in_window = window_fill_at(at);
        if in_window.y > 0.0 {
            fill = in_window.x;
        } else {
            fill = fill_at(at);
        }
    }
    // The noise of the uplift mode. The stamps of a stroke with one radius
    // share it.
    var rough = 0.0;
    var rough_scale = 0.0;
    for (var i = 0u; i < group.count; i++) {
        let stamp = group.stamps[i];
        if group.mode == WEATHER {
            // The change is a whole number, and the new level is between
            // the old levels of the pair texels.
            value += weather(stamp, at, value);
            continue;
        }
        if group.mode == WARP {
            value = limited(value, warp_level(stamp, at, value));
            continue;
        }
        if group.mode == PUSH {
            value = limited(value, push_level(stamp, at, value));
            continue;
        }
        // With no effect, each mode keeps the level.
        let amount = amount_at(stamp, at);
        if amount == 0.0 {
            continue;
        }
        let old = value;
        // The change of the level. A sum of the old level and a small change
        // has too few digits after the point for the rounding step.
        var change = 0.0;
        switch group.mode {
            case RAISE {
                change = amount * stamp.strength;
            }
            case UPLIFT {
                // The steps are those of `uplift_rate`.
                if rough_scale != stamp.scale {
                    rough = fractal(normalize(texel_dir(group.face, at)), stamp);
                    rough_scale = stamp.scale;
                }
                change = amount * stamp.strength * (1.0 + stamp.relief * rough);
            }
            case LOWER {
                change = -amount * stamp.strength;
            }
            case SMOOTH {
                let r = group.reach;
                let sum = level_before(at + vec2<i32>(-r, -r))
                    + level_before(at + vec2<i32>(0, -r))
                    + level_before(at + vec2<i32>(r, -r))
                    + level_before(at + vec2<i32>(-r, 0))
                    + level_before(at + vec2<i32>(r, 0))
                    + level_before(at + vec2<i32>(-r, r))
                    + level_before(at + vec2<i32>(0, r))
                    + level_before(at + vec2<i32>(r, r))
                    + old;
                change = (sum - 9.0 * old) / 9.0 * min(amount, 1.0);
            }
            case CARVE {
                // With no channel near, the level stays.
                if lines.z > 0u {
                    let rate = amount * stamp.strength;
                    change = lowered(lines.x, lines.y, p, old, rate, stamp.strength) - old;
                }
            }
            case RIDGE {
                // The sea floor stays. The distance is 32 times the byte of
                // the texel, and the largest byte is 255.
                if old >= f32(group.sea) {
                    change = amount * stamp.strength * (river.x * 32.0 / 255.0);
                }
            }
            case DEPOSIT {
                // The sea floor stays, and so does ground at or above the
                // fill level.
                if old >= f32(group.sea) {
                    change = max(fill - old, 0.0) * min(amount, 1.0);
                }
            }
            case NOISE {
                let p = normalize(texel_dir(group.face, at));
                let height = clamp((old - stamp.relief_base) / stamp.relief_span, 0.0, 1.0);
                let gain = 1.0 - stamp.relief + stamp.relief * height;
                let value = fractal(p, stamp);
                let size = select(stamp.lower, stamp.strength, value > 0.0);
                change = amount * size * value * gain;
            }
            case TERRACE {
                // The steps are those of `terrace_level`.
                let sea = f32(group.sea);
                let step = max(stamp.level, 1.0);
                var nearest = sea + floor((old - sea) / step + 0.5) * step;
                if old < sea {
                    nearest = min(nearest, sea - 1.0);
                }
                change = (nearest - old) * min(amount, 1.0);
            }
            case SHAPE {
                // The same samples and curve as `shape_level`. The strength
                // is the bend.
                let r = group.reach;
                var low = old;
                var high = old;
                for (var j = -4; j <= 4; j++) {
                    for (var i = -4; i <= 4; i++) {
                        let level = level_before(at + vec2<i32>(i * r / 4, j * r / 4));
                        low = min(low, level);
                        high = max(high, level);
                    }
                }
                let span = high - low;
                if span > 0.0 {
                    let t = (old - low) / span;
                    var curve = low + span * t / (t + stamp.strength * (1.0 - t));
                    let sea = f32(group.sea);
                    if old < sea {
                        curve = min(curve, sea - 1.0);
                    } else {
                        curve = max(curve, sea);
                    }
                    change = (curve - old) * min(amount, 1.0);
                }
            }
            case PAINT {
                // The texel moves toward its level at the start of the stroke
                // plus the opacity times the change to the target. The
                // strength is the opacity.
                let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
                let cap = start + (stamp.level - start) * stamp.strength;
                change = (cap - old) * min(amount, 1.0);
            }
            case COASTLINE {
                // The target is that of `coast_level`, from the level at the
                // start of the stroke.
                let start = f32(tile_level_of(i32(group.face), at, tiles.levels));
                // The relief of a coastline stamp is the weight of each
                // octave.
                let value = fractal_with(p, stamp, stamp.relief);
                // The floor and the fade of the inlets, as in `coast_target`.
                var cut = vec3<f32>(start, 0.0, 0.0);
                if stamp.inlet != 0u && lines.z > 0u {
                    cut = inlet_cut(lines.x, lines.y, p, start, stamp);
                }
                let floor = cut.x;
                let size = select(stamp.lower, stamp.strength, value > 0.0);
                let islands = 1.0 + (FJORD_ISLANDS - 1.0) * cut.z;
                let shift = size * value * islands * (1.0 - cut.y);
                let goal = floor + coast_change(floor, f32(group.sea), shift);
                change = (goal - old) * min(amount, 1.0);
            }
            default {
                change = (stamp.level - old) * min(amount, 1.0);
            }
        }
        // Round half up, as Rust `round` does for a positive number. The old
        // level is a whole number, so the rounding of the change is enough.
        value = clamp(old + floor(change + 0.5), 0.0, 65535.0);
        if group.mode == CARVE {
            // Land does not go below sea level.
            value = max(value, min(old, f32(group.sea)));
        }
        value = limited(old, value);
    }
    // A copy moves each texel of the rectangle to the tiles, so a texel with
    // no change keeps its level here.
    return vec4<u32>(u32(value), 0u, 0u, 0u);
}
