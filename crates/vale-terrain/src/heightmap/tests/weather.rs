//! The tests of the weather, the warp, and the push modes.

use super::*;

#[test]
fn weather_moves_ground_to_the_lower_neighbors() {
    let mut map = Heightmap::with_tile_size(64, 16, 1000);
    map.set(0, 32, 32, 9000);
    map.stamp(&weather(map.texel_dir(0, 32, 32), 0.2, 10.0));
    // The drop is 8000 levels, and 10 levels of it stay. Each pair moves
    // one eighth of the rest.
    let moved = (8000 - 10) / 8;
    assert_eq!(map.get(0, 32, 32), 9000 - 4 * moved);
    for (x, y) in [(31, 32), (33, 32), (32, 31), (32, 33)] {
        assert_eq!(map.get(0, x, y), 1000 + moved, "{x} {y}");
    }
    assert_eq!(map.get(0, 33, 33), 1000);
}

#[test]
fn weather_keeps_the_sum_of_the_levels() {
    let mut map = Heightmap::with_tile_size(64, 16, 20_000);
    // Four tiles meet at this texel.
    map.stamp(&Stamp {
        hardness: 0.2,
        strength: 6000.0,
        ..raise(map.texel_dir(0, 32, 32), 0.2)
    });
    let before = all_levels(&map);
    for step in 0..5 {
        map.stamp(&Stamp {
            hardness: 0.3,
            flow: 0.7,
            ..weather(map.texel_dir(0, 30 + step, 33), 0.25, 20.0)
        });
    }
    let after = all_levels(&map);
    assert_eq!(sum(&after), sum(&before));
    // The stamps change texels on each side of the tile edge.
    let changed = |x: usize| (0..64).any(|y| after[y * 64 + x] != before[y * 64 + x]);
    assert!(changed(31) && changed(32));
}

#[test]
fn weather_leaves_a_gentle_slope() {
    let n = 64;
    let mut map = Heightmap::with_tile_size(n, 16, 20_000);
    // Face 0 is a ramp of 30 levels for each texel step.
    let ramp: Vec<u16> = (0..n * n).map(|i| 20_000 + 30 * (i % n) as u16).collect();
    map.store_rect(0, face_rect(n), &ramp);
    let tiles = map.allocated_tiles();
    map.begin_stroke();
    for face in 0..2 {
        let stamp = weather(face_dir(face, 0.0, 0.0), 0.25, 40.0);
        assert!(map.stamp(&stamp) > 0);
    }
    assert!(!map.end_stroke());
    assert!(face_levels(&map) == ramp);
    assert_eq!(map.allocated_tiles(), tiles);
}

#[test]
fn one_angle_gives_one_slope_at_each_face_size() {
    let world = 4000.0;
    for n in [64, 128, 8192] {
        let slope = talus_levels(15.0, n, world, Elevation::default());
        assert_eq!(
            talus_levels(15.0, 2 * n, world, Elevation::default()) * 2.0,
            slope
        );
    }
    // A world with a slope of 20 degrees to the north on face 0. Returns
    // `true` if a weather stamp with the angle changes it.
    let changes = |n: usize, angle: f64| {
        let mut map = Heightmap::new(n, 0);
        let ramp: Vec<u16> = (0..n * n)
            .map(|i| {
                let (_, lat) = dir_to_lonlat(map.texel_dir(0, i % n, i / n));
                Elevation::default().level(20f64.to_radians().tan() * world * lat.to_radians())
            })
            .collect();
        map.store_rect(0, face_rect(n), &ramp);
        map.stamp(&Stamp {
            hardness: 0.5,
            ..weather(
                lonlat_to_dir(0.0, 0.0),
                0.1,
                talus_levels(angle, n, world, Elevation::default()),
            )
        });
        face_levels(&map) != ramp
    };
    for n in [64, 128] {
        assert!(changes(n, 15.0), "{n}");
        assert!(!changes(n, 25.0), "{n}");
    }
}

/// Face 2 is high and face 0 is low, with a spike on face 0 at the
/// shared edge.
#[test]
fn weather_moves_no_ground_across_a_face_edge() {
    let n = 64;
    let mut map = Heightmap::with_tile_size(n, 16, 0);
    map.store_rect(2, face_rect(n), &vec![10_000; n * n]);
    map.set(0, n - 1, n / 2, 5000);
    let before = all_levels(&map);
    let stamp = weather(lonlat_to_dir(45.0, 0.0), 0.2, 1.0);
    let plan = map.stamp_plan(&stamp);
    assert!(plan.rects[0].is_some() && plan.rects[2].is_some());
    map.stamp(&stamp);
    let after = all_levels(&map);
    let face = |levels: &[u16], face: usize| levels[face * n * n..(face + 1) * n * n].to_vec();
    assert!(map.get(0, n as i64 - 1, n as i64 / 2) < 5000);
    assert_eq!(sum(&face(&after, 0)), sum(&face(&before, 0)));
    assert!(face(&after, 2) == face(&before, 2));
}

/// Ground with a level for each texel that has no relation to the levels
/// of the texels around it.
fn rough_ground(n: usize) -> Heightmap {
    ground(n, |face, x, y, _| {
        (hash(face as u32, x as u32, y as u32, 3) >> 16) as u16
    })
}

fn difference(a: V3, b: V3) -> f64 {
    length(add(a, scale(b, -1.0)))
}

#[test]
fn hash_and_noise_results_do_not_change() {
    assert_eq!(hash(0, 0, 0, 0), 0x1fce552);
    assert_eq!(hash(1, 2, 3, 4), 0x752b3909);
    assert_eq!(hash(-5i32 as u32, 7, -1i32 as u32, 99), 0xd66cffde);
    let noise = noise3([0.3, -1.6, 2.25], 7);
    let expected = [0.320083100684262, 0.03464712805474082, -0.02267717693059611];
    assert!(difference(noise, expected) < 1e-12, "{noise:?}");
    // At a lattice point, the noise is the vector of that point.
    let h = hash(-2i32 as u32, 5, -7i32 as u32, 7);
    let corner = [h, h >> 10, h >> 20].map(|k| (f64::from(k & 1023) - 511.5) / 511.5);
    assert!(difference(noise3([-2.0, 5.0, -7.0], 7), corner) < 1e-12);
    // The noise has no step at a lattice plane, also at zero.
    for k in 0..3 {
        for plane in [0.0, -3.0, 5.0] {
            let mut p = [0.4, -3.7, 12.1];
            p[k] = plane - 1e-9;
            let below = noise3(p, 7);
            p[k] = plane + 1e-9;
            assert!(difference(noise3(p, 7), below) < 1e-6, "{k} {plane}");
        }
    }
}

#[test]
fn a_warped_level_is_the_ground_at_the_offset_place() {
    let n = 256;
    let step = FRAC_PI_2 / n as f64;
    for (place, center) in warp_places() {
        let mut map = smooth_ground(n);
        let stamp = warp_stamp(center, 0.2);
        let plan = map.stamp_plan(&stamp);
        map.stamp(&stamp);
        let mut moved = 0;
        for (face, x, y) in plan_texels(&plan) {
            let p = map.texel_dir(face, x, y);
            let offset = warp_offset(&plan.stamp, n, p);
            let expected = smooth_level(normalize(add(p, offset)));
            let level = f64::from(map.get(face, x as i64, y as i64));
            // The ground has whole levels, and it bends between the
            // texel centers. The largest error on this ground is 1.3.
            assert!(
                (level - expected).abs() < 2.0,
                "{place}: {level} at {face} {x} {y}, and not {expected}"
            );
            moved += usize::from(length(offset) > 2.0 * step);
        }
        assert!(moved > 1000, "{place}: {moved}");
    }
}

#[test]
fn the_warp_offset_follows_the_strength_and_the_scale() {
    let n = 256;
    let map = Heightmap::new(n, 0);
    let center = lonlat_to_dir(44.0, 30.0);
    let stamp = Stamp {
        hardness: 1.0,
        strength: 0.02,
        ..warp_stamp(center, 0.2)
    };
    let plan = map.stamp_plan(&stamp);
    let twice = map.stamp_plan(&Stamp {
        strength: 0.04,
        ..stamp
    });
    let mut largest = 0.0f64;
    for (face, x, y) in plan_texels(&plan) {
        let p = map.texel_dir(face, x, y);
        let offset = warp_offset(&plan.stamp, n, p);
        assert!(dot(offset, p).abs() < 1e-12);
        largest = largest.max(length(offset));
        // The limit near the brush edge does not act here.
        if angle(p, center) < 0.1 {
            let double = warp_offset(&twice.stamp, n, p);
            assert!(difference(double, scale(offset, 2.0)) < 1e-12);
        }
    }
    assert!(largest <= 0.02 + 1e-12 && largest > 0.9 * 0.02, "{largest}");

    // Places on all parts of the sphere.
    let places = (0..20_000).map(|i| (0.37 * f64::from(i), 0.009 * f64::from(i) - 90.0));
    let at = |p: V3| noise3(p.map(|c| c / stamp.scale), stamp.seed);
    // With the full effect of the brush, the mean offset is 0.47 of the
    // strength.
    let along = |p: V3| length(add(at(p), scale(p, -dot(at(p), p)))).min(1.0);
    let offsets = places
        .clone()
        .map(|(lon, lat)| along(lonlat_to_dir(lon, lat)));
    let mean = offsets.sum::<f64>() / 20_000.0;
    assert!((0.42..0.52).contains(&mean), "{mean}");
    // The mean change of the noise between two places that are `apart`
    // radians from each other.
    let change = |apart: f64| {
        let pairs = places.clone().map(|(lon, lat)| {
            let (p, q) = (
                lonlat_to_dir(lon, lat),
                lonlat_to_dir(lon, lat + apart.to_degrees()),
            );
            difference(at(p), at(q))
        });
        pairs.sum::<f64>() / 20_000.0
    };
    let (near, far) = (change(stamp.scale / 8.0), change(4.0 * stamp.scale));
    assert!(near < 0.25 * far, "{near} {far}");
}

#[test]
fn the_warp_plan_limits_the_strength_and_the_scale() {
    let map = Heightmap::new(256, 0);
    let stamp = Stamp {
        strength: 5.0,
        scale: 0.0,
        ..warp_stamp(lonlat_to_dir(10.0, 5.0), 0.1)
    };
    let plan = map.stamp_plan(&stamp).stamp;
    assert_eq!(plan.strength, 0.1);
    let texel_steps = plan.scale / (FRAC_PI_2 / 256.0);
    assert!((texel_steps - 2.0).abs() < 1e-6, "{texel_steps}");
    // The other modes keep the strength.
    let raise = Stamp {
        mode: Mode::Raise,
        ..stamp
    };
    assert_eq!(map.stamp_plan(&raise).stamp.strength, 5.0);
}

#[test]
fn the_warp_offset_is_zero_at_the_brush_edge() {
    let n = 256;
    let margin = WARP_MARGIN * FRAC_PI_2 / n as f64;
    for (place, center) in warp_places() {
        let mut map = smooth_ground(n);
        let before = all_levels(&map);
        // The strength is more than the limit near the brush edge.
        let stamp = Stamp {
            strength: 0.2,
            hardness: 0.95,
            ..warp_stamp(center, 0.2)
        };
        let plan = map.stamp_plan(&stamp);
        map.stamp(&stamp);
        let after = all_levels(&map);
        let mut near_edge = 0;
        for (face, x, y) in plan_texels(&plan) {
            let p = map.texel_dir(face, x, y);
            let limit = (0.2 - angle(p, center) - margin).max(0.0);
            let offset = length(warp_offset(&plan.stamp, n, p));
            assert!(offset <= limit + 1e-9, "{place}: {offset} {limit}");
            near_edge += usize::from(limit < 0.02 && offset > 0.0);
            if limit == 0.0 {
                let i = (face * n + y) * n + x;
                assert_eq!(after[i], before[i], "{place}: {face} {x} {y}");
            }
        }
        assert!(near_edge > 100, "{place}: {near_edge}");
        assert!(after != before, "{place}");
    }
}

#[test]
fn warp_leaves_flat_ground_flat() {
    let mut map = Heightmap::new(256, 30000);
    map.begin_stroke();
    for (_, center) in warp_places() {
        for radius in [0.06, 0.3] {
            let stamp = Stamp {
                strength: radius,
                ..warp_stamp(center, radius)
            };
            assert!(map.stamp(&stamp) > 0);
        }
    }
    assert!(!map.end_stroke());
    assert_eq!(map.allocated_tiles(), 0);
    assert!(!map.has_changes());
}

#[test]
fn a_warped_level_is_between_the_levels_under_the_brush() {
    let n = 128;
    for (place, center) in warp_places() {
        for radius in [0.01, 0.06, 0.3] {
            for hardness in [0.0, 0.5, 0.95] {
                let name = format!("{place}, radius {radius}, hardness {hardness}");
                let mut map = rough_ground(n);
                let before = all_levels(&map);
                let stamp = Stamp {
                    strength: radius,
                    hardness,
                    ..warp_stamp(center, radius)
                };
                let plan = map.stamp_plan(&stamp);
                // The texels under the brush.
                let mut under = vec![false; before.len()];
                for (face, x, y) in plan_texels(&plan) {
                    let falloff = Falloff::new(face, &plan.stamp, n);
                    let amount = falloff.amount(map.flat[x], map.flat[y]);
                    under[(face * n + y) * n + x] = amount.is_some();
                }
                let old = || before.iter().zip(&under).filter(|(_, under)| **under);
                let lo = old().map(|(level, _)| *level).min();
                let hi = old().map(|(level, _)| *level).max();
                map.stamp(&stamp);
                let after = all_levels(&map);
                for (i, &level) in after.iter().enumerate() {
                    if under[i] {
                        assert!(lo <= Some(level) && Some(level) <= hi, "{name}");
                    } else {
                        assert_eq!(level, before[i], "{name}");
                    }
                }
                // A brush of 3 texel steps has no offset.
                assert_eq!(after != before, radius > 0.05, "{name}");
            }
        }
    }
}

#[test]
fn the_seed_sets_the_warp() {
    let warped = |seed: u32| {
        let mut map = smooth_ground(64);
        map.stamp(&Stamp {
            seed,
            ..warp_stamp(lonlat_to_dir(44.0, 34.0), 0.25)
        });
        all_levels(&map)
    };
    assert!(warped(7) == warped(7));
    assert!(warped(7) != warped(8));
}

/// Each face reads the levels from before the stamp, so the stamp on a
/// copy of the ground gives the same levels.
#[test]
fn a_warp_stamp_reads_no_level_that_it_wrote() {
    let n = 64;
    let mut map = smooth_ground(n);
    let old = smooth_ground(n);
    let stamp = Stamp {
        strength: 0.3,
        ..warp_stamp(lonlat_to_dir(45.0, 35.264), 0.3)
    };
    let plan = map.stamp_plan(&stamp);
    map.stamp(&stamp);
    let mut faces = 0;
    for (face, rect) in plan.rects.into_iter().enumerate() {
        let Some(rect) = rect else { continue };
        let mut new = Vec::new();
        map.read_rect(face, rect, &mut new);
        assert!(new == old.offset_face(face, rect, &plan.stamp), "{face}");
        faces += 1;
    }
    assert_eq!(faces, 3);
}

#[test]
fn warp_leaves_no_seam_at_a_face_edge() {
    let n = 256;
    let mut map = smooth_ground(n);
    let before = all_levels(&map);
    // Face 0 and face 2 meet at longitude 45.
    for i in 0..16 {
        map.stamp(&Stamp {
            seed: i,
            ..warp_stamp(lonlat_to_dir(41.0 + 0.5 * f64::from(i), 2.0), 0.15)
        });
    }
    let after = all_levels(&map);
    for m in (118..150).step_by(4) {
        // The texels at the edge, on each face.
        let changed = [(m + 1) * n - 1, (2 * n + n - 1) * n + m].map(|i| after[i] != before[i]);
        assert!(changed[0] && changed[1], "{m}");
        assert_no_seam(&map, 0, m);
    }
}

#[test]
fn warp_leaves_no_seam_at_a_cube_corner() {
    let n = 256;
    let mut map = smooth_ground(n);
    // Faces 0, 2, and 4 meet at this corner.
    let corner = lonlat_to_dir(45.0, 35.264);
    for seed in 0..4 {
        map.stamp(&Stamp {
            seed,
            ..warp_stamp(corner, 0.2)
        });
    }
    for face in [0, 2, 4] {
        for m in [236, 243, 249] {
            assert_no_seam(&map, face, m);
        }
    }
}

/// The stamps of a push stroke from `from` to `to`, a quarter of the
/// radius apart. The first stamp has no motion.
fn push_stroke(map: &mut Heightmap, from: V3, to: V3, stamp: Stamp) {
    let parts = (angle(from, to) / (0.25 * stamp.radius)).ceil() as usize;
    let at = |i: usize| {
        let t = i as f64 / parts as f64;
        normalize(add(scale(from, 1.0 - t), scale(to, t)))
    };
    map.begin_stroke();
    for i in 0..=parts {
        let motion = if i == 0 {
            [0.0; 3]
        } else {
            arc_motion(at(i - 1), at(i))
        };
        map.stamp(&Stamp {
            center: at(i),
            motion,
            ..stamp
        });
    }
    map.end_stroke();
}

/// Ground at level 20000 with a round hill at a place.
fn hill_ground(n: usize, top: V3) -> Heightmap {
    ground(n, |_, _, _, d| {
        let k = angle(d, top) / 0.04;
        (20000.0 + 20000.0 * (-k * k).exp()).round() as u16
    })
}

/// The middle of the part of the ground above level 20000, as longitude
/// and latitude.
fn hill_middle(map: &Heightmap) -> (f64, f64) {
    let n = map.face_size();
    let mut sum = [0.0; 3];
    for (i, level) in all_levels(map).into_iter().enumerate() {
        let (face, x, y) = (i / (n * n), i % n, i / n % n);
        let w = f64::from(level.saturating_sub(20000));
        sum = add(sum, scale(map.texel_dir(face, x, y), w));
    }
    dir_to_lonlat(normalize(sum))
}

#[test]
fn a_pushed_level_is_the_ground_behind_it() {
    let n = 256;
    let step = FRAC_PI_2 / n as f64;
    for (place, center) in warp_places() {
        let mut map = smooth_ground(n);
        let stamp = push_stamp(center, 0.2);
        let plan = map.stamp_plan(&stamp);
        map.stamp(&stamp);
        let mut moved = 0;
        for (face, x, y) in plan_texels(&plan) {
            let p = map.texel_dir(face, x, y);
            let offset = push_offset(&plan.stamp, n, p);
            // The offset points back along the motion.
            assert!(dot(offset, stamp.motion) <= 0.0, "{place}");
            let expected = smooth_level(normalize(add(p, offset)));
            let level = f64::from(map.get(face, x as i64, y as i64));
            assert!(
                (level - expected).abs() < 2.0,
                "{place}: {level} at {face} {x} {y}, and not {expected}"
            );
            moved += usize::from(length(offset) > 2.0 * step);
        }
        assert!(moved > 1000, "{place}: {moved}");
    }
}

#[test]
fn the_push_offset_follows_the_motion_and_the_flow() {
    let n = 256;
    let center = lonlat_to_dir(10.0, 5.0);
    let stamp = push_stamp(center, 0.2);
    let len = length(stamp.motion);
    // The hardness is 0.5, so a texel near the center gets the full
    // effect.
    let near = lonlat_to_dir(11.0, 5.0);
    let at = |stamp: &Stamp| length(push_offset(stamp, n, near));
    assert!((at(&stamp) - len).abs() < 1e-3 * len);
    let half = Stamp { flow: 0.5, ..stamp };
    assert!((at(&half) - 0.5 * len).abs() < 1e-3 * len);
    let twice = Stamp {
        motion: scale(stamp.motion, 2.0),
        ..stamp
    };
    assert!((at(&twice) - 2.0 * len).abs() < 2e-3 * len);
    let still = Stamp {
        motion: [0.0; 3],
        ..stamp
    };
    assert_eq!(at(&still), 0.0);
}

#[test]
fn a_push_stroke_moves_a_hill_with_the_pen() {
    let n = 256;
    let middle = |from: f64, to: f64, flow: f64| {
        let mut map = hill_ground(n, lonlat_to_dir(10.0, 5.0));
        let stamp = Stamp {
            flow,
            ..push_stamp(lonlat_to_dir(0.0, 5.0), 0.15)
        };
        push_stroke(
            &mut map,
            lonlat_to_dir(from, 5.0),
            lonlat_to_dir(to, 5.0),
            stamp,
        );
        hill_middle(&map)
    };
    let (east, lat) = middle(6.0, 16.0, 1.0);
    assert!(east > 14.0, "{east}");
    assert!((lat - 5.0).abs() < 0.3, "{lat}");
    // Less flow moves the hill less.
    let (slow, _) = middle(6.0, 16.0, 0.3);
    assert!(slow > 10.5 && slow < east - 1.0, "{slow}");
    // A stroke to the west moves the hill west.
    let (west, _) = middle(14.0, 4.0, 1.0);
    assert!(west < 6.0, "{west}");
}

#[test]
fn the_push_offset_is_zero_at_the_brush_edge() {
    let n = 256;
    let margin = WARP_MARGIN * FRAC_PI_2 / n as f64;
    for (place, center) in warp_places() {
        let mut map = smooth_ground(n);
        let before = all_levels(&map);
        // The motion is more than the limit near the brush edge.
        let stamp = Stamp {
            motion: scale(push_stamp(center, 0.2).motion, 4.0),
            hardness: 0.95,
            ..push_stamp(center, 0.2)
        };
        let plan = map.stamp_plan(&stamp);
        map.stamp(&stamp);
        let after = all_levels(&map);
        let mut near_edge = 0;
        for (face, x, y) in plan_texels(&plan) {
            let p = map.texel_dir(face, x, y);
            let limit = (0.2 - angle(p, center) - margin).max(0.0);
            let offset = length(push_offset(&plan.stamp, n, p));
            assert!(offset <= limit + 1e-9, "{place}: {offset} {limit}");
            near_edge += usize::from(limit < 0.02 && offset > 0.0);
            if limit == 0.0 {
                let i = (face * n + y) * n + x;
                assert_eq!(after[i], before[i], "{place}: {face} {x} {y}");
            }
        }
        assert!(near_edge > 100, "{place}: {near_edge}");
        assert!(after != before, "{place}");
    }
}

#[test]
fn push_leaves_flat_ground_flat() {
    let mut map = Heightmap::new(256, 30000);
    map.begin_stroke();
    for (_, center) in warp_places() {
        for radius in [0.06, 0.3] {
            assert!(map.stamp(&push_stamp(center, radius)) > 0);
        }
    }
    assert!(!map.end_stroke());
    assert_eq!(map.allocated_tiles(), 0);
    assert!(!map.has_changes());
}

#[test]
fn a_pushed_level_is_between_the_levels_under_the_brush() {
    let n = 128;
    for (place, center) in warp_places() {
        let mut map = rough_ground(n);
        let before = all_levels(&map);
        let stamp = push_stamp(center, 0.2);
        let plan = map.stamp_plan(&stamp);
        let mut under = vec![false; before.len()];
        for (face, x, y) in plan_texels(&plan) {
            let falloff = Falloff::new(face, &plan.stamp, n);
            let amount = falloff.amount(map.flat[x], map.flat[y]);
            under[(face * n + y) * n + x] = amount.is_some();
        }
        let old = || before.iter().zip(&under).filter(|(_, under)| **under);
        let lo = old().map(|(level, _)| *level).min();
        let hi = old().map(|(level, _)| *level).max();
        map.stamp(&stamp);
        let after = all_levels(&map);
        for (i, &level) in after.iter().enumerate() {
            if under[i] {
                assert!(lo <= Some(level) && Some(level) <= hi, "{place}");
            } else {
                assert_eq!(level, before[i], "{place}");
            }
        }
        assert!(after != before, "{place}");
    }
}

#[test]
fn push_leaves_no_seam_at_a_face_edge() {
    let n = 256;
    let mut map = smooth_ground(n);
    let before = all_levels(&map);
    // Face 0 and face 2 meet at longitude 45.
    let stamp = push_stamp(lonlat_to_dir(0.0, 2.0), 0.15);
    push_stroke(
        &mut map,
        lonlat_to_dir(38.0, 2.0),
        lonlat_to_dir(52.0, 2.0),
        stamp,
    );
    let after = all_levels(&map);
    for m in (118..150).step_by(4) {
        // The texels at the edge, on each face.
        let changed = [(m + 1) * n - 1, (2 * n + n - 1) * n + m].map(|i| after[i] != before[i]);
        assert!(changed[0] && changed[1], "{m}");
        assert_no_seam(&map, 0, m);
    }
}

#[test]
fn push_leaves_no_seam_at_a_cube_corner() {
    let n = 256;
    let mut map = smooth_ground(n);
    // Faces 0, 2, and 4 meet at this corner.
    let stamp = push_stamp(lonlat_to_dir(0.0, 0.0), 0.2);
    push_stroke(
        &mut map,
        lonlat_to_dir(38.0, 30.0),
        lonlat_to_dir(52.0, 40.0),
        stamp,
    );
    for face in [0, 2, 4] {
        for m in [236, 243, 249] {
            assert_no_seam(&map, face, m);
        }
    }
}

#[test]
fn one_undo_step_puts_back_a_push_stroke() {
    let n = 128;
    let mut map = hill_ground(n, lonlat_to_dir(10.0, 5.0));
    let before = all_levels(&map);
    let stamp = push_stamp(lonlat_to_dir(0.0, 5.0), 0.15);
    push_stroke(
        &mut map,
        lonlat_to_dir(6.0, 5.0),
        lonlat_to_dir(16.0, 5.0),
        stamp,
    );
    assert!(all_levels(&map) != before);
    assert!(map.undo());
    assert!(all_levels(&map) == before);
}
