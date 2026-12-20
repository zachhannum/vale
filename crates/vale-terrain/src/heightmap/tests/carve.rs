//! The tests of the carve and the ridge modes along rivers.

use super::*;

#[test]
fn carve_lowers_the_ground_along_a_river() {
    let mut map = valley();
    let before = face_levels(&map);
    map.stamp(&carve(0.0, RIVER_LAT, 0.05));
    let after = face_levels(&map);
    assert!(after.iter().zip(&before).all(|(new, old)| new <= old));
    let lowered = |lat: f64| {
        let at = place(&map, 0.0, lat);
        before[at] - after[at]
    };
    // The stamp lowers the ground by 1000 steps at most. The ground
    // 2 degrees from the large river is in the brush, on a small river.
    let (river, side) = (lowered(RIVER_LAT), lowered(RIVER_LAT + 2.0));
    assert!(river > 600 && river <= 1000, "{river}");
    assert!(side > 0 && side + 200 < river, "{side} {river}");
}

#[test]
fn carve_does_not_lower_land_below_sea_level() {
    let mut map = valley();
    let sea = Elevation::default().sea_level() as u16;
    let before = face_levels(&map);
    // The river is about 1300 steps above the sea at this place. The
    // bed of the smallest channel is a quarter of the strength deep.
    for _ in 0..5 {
        map.stamp(&Stamp {
            strength: 8000.0,
            ..carve(-28.0, RIVER_LAT, 0.05)
        });
    }
    let after = face_levels(&map);
    for (new, old) in after.iter().zip(&before) {
        assert_eq!(*new >= sea, *old >= sea);
    }
    let at = place(&map, -28.0, RIVER_LAT);
    assert!(before[at] > sea + 1000);
    assert_eq!(after[at], sea);
}

#[test]
fn carve_leaves_the_sea_and_ground_far_from_a_river() {
    let mut map = valley();
    let sea = Elevation::default().sea_level() as u16;
    let before = face_levels(&map);
    // The brush covers the mouth of the river and the sea next to it.
    map.stamp(&carve(-30.0, RIVER_LAT, 0.05));
    let after = face_levels(&map);
    assert!(after != before);
    for (new, old) in after.iter().zip(&before) {
        assert!(*old >= sea || new == old);
    }

    // At the top of the slope, too little land drains for a river.
    let far = carve(28.0, 19.0, 0.01);
    let channels = map.channels().expect("the map has channels").clone();
    assert_eq!(channels.at(far.center).1, 0);
    assert!(map.stamp(&far) > 0);
    assert!(face_levels(&map) == after);
}

/// The distance from a direction to the nearest curve of `lines` that
/// drains `min_area` or more, and the level and the area of that curve
/// there.
fn nearest_curve(lines: &ChannelLines, p: V3, min_area: f64) -> (f64, f64, f64) {
    let large = lines.curves().iter().filter(|c| c.areas[1] >= min_area);
    let (d, [level, area, _]) = large
        .map(|curve| curve.nearest(p))
        .min_by(|a, b| a.0.total_cmp(&b.0))
        .expect("the lines have curves");
    (d, level, area)
}

/// Half of the largest drained area of the curves near `p`. The curves
/// that drain this area or more are the main river there.
fn main_river(lines: &ChannelLines, p: V3) -> f64 {
    let near = lines.curves().iter().filter(|c| c.nearest(p).0 < 0.01);
    0.5 * near.map(|c| c.areas[1]).fold(0.0, f64::max)
}

/// A carve stroke along the river of `valley`, from `from` to `to`
/// degrees of longitude.
fn carve_along(map: &mut Heightmap, from: f64, to: f64, shape: ChannelShape, strength: f64) {
    let steps = ((to - from) / 0.5).round() as i32;
    for step in 0..=steps {
        map.stamp(&Stamp {
            channel: shape,
            strength,
            ..carve(from + 0.5 * f64::from(step), RIVER_LAT, 0.05)
        });
    }
}

/// A shape with no floodplain whose channel is `width` radians wide at
/// the area of the river at `p`.
fn shape_at(lines: &ChannelLines, p: V3, width: f64) -> ChannelShape {
    ChannelShape {
        width,
        reference: nearest_curve(lines, p, main_river(lines, p)).2,
        floodplain: 0.0,
    }
}

/// The width of the bed of the channel across the river at longitude 0,
/// in radians, and the drained area there. The bed is the ground below
/// the floodplain level by more than half of the depth of the channel.
/// `lines` are the lines that cut the channel there.
fn bed_width(map: &Heightmap, before: &[u16], lines: &ChannelLines, strength: f64) -> (f64, f64) {
    let n = map.face_size();
    let after = face_levels(map);
    let column = place(map, 0.0, RIVER_LAT) % n;
    let main = main_river(lines, lonlat_to_dir(0.0, RIVER_LAT));
    let near = |y: usize| nearest_curve(lines, map.texel_dir(0, column, y), main);
    let middle = place(map, 0.0, RIVER_LAT) / n;
    let middle = (middle - 20..middle + 20)
        .min_by(|&a, &b| near(a).0.total_cmp(&near(b).0))
        .unwrap();
    let in_bed = |y: usize| {
        let (_, level, area) = near(y);
        let at = y * n + column;
        let half = level - 0.5 * strength * channel_size(area);
        after[at] < before[at] && f64::from(after[at]) <= half
    };
    let up = (middle..n).take_while(|&y| in_bed(y)).count();
    let down = (0..middle).rev().take_while(|&y| in_bed(y)).count();
    assert!(up + down > 2, "{up} {down}");
    ((up + down) as f64 * FRAC_PI_2 / n as f64, near(middle).2)
}

#[test]
fn the_channel_has_one_width_in_km_at_each_cell_size() {
    let strength = 3000.0;
    let width = 0.012;
    let mut results = Vec::new();
    // A global map with cells of 2 texels.
    let mut map = valley_land(1024);
    let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
    let river = lonlat_to_dir(0.0, RIVER_LAT);
    let shape = shape_at(channels.lines(), river, width);
    map.set_channels(Some(Arc::new(channels)));
    let before = face_levels(&map);
    carve_along(&mut map, -3.0, 3.0, shape, strength);
    let lines = map.channels().unwrap().lines().clone();
    results.push((bed_width(&map, &before, &lines, strength), 1024));

    // A global map with cells of 16 texels, and a window with cells of
    // one texel.
    let mut map = valley_land(2048);
    let flow = FlowMap::new(&CoarseHeights::from_fn(128, |d| map.sample(d)));
    map.set_channels(Some(Arc::new(flow.channels(6371.0))));
    let before = face_levels(&map);
    carve_along(&mut map, -3.0, 3.0, shape, strength);
    let lines = map.channels().unwrap().lines().clone();
    results.push((bed_width(&map, &before, &lines, strength), 2048));
    map.store_rect(0, face_rect(2048), &before);
    let window = Window::centered(river, 2048, 1, 512);
    let channels = window_channels(&WindowHeights::new(&map, window), &flow, 6371.0);
    let lines = channels.lines().clone();
    map.set_window(Some(Arc::new(channels)));
    carve_along(&mut map, -3.0, 3.0, shape, strength);
    results.push((bed_width(&map, &before, &lines, strength), 2048));

    for &((measured, area), n) in &results {
        // The bed reaches half a texel past its edge, on each side.
        let texel = FRAC_PI_2 / n as f64;
        let expected = shape.width_at(area) + texel;
        assert!((measured - expected).abs() <= texel, "{results:?}");
        let first = results[0].0.1;
        assert!(area / first > 0.7 && area / first < 1.4, "{results:?}");
    }
}

#[test]
fn the_cut_width_follows_the_channel_width_setting() {
    let strength = 3000.0;
    let mut widths = Vec::new();
    for width in [0.006, 0.012, 0.024] {
        let mut map = valley_land(1024);
        let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
        let shape = shape_at(channels.lines(), lonlat_to_dir(0.0, RIVER_LAT), width);
        map.set_channels(Some(Arc::new(channels)));
        let before = face_levels(&map);
        carve_along(&mut map, -3.0, 3.0, shape, strength);
        let lines = map.channels().unwrap().lines().clone();
        let (measured, area) = bed_width(&map, &before, &lines, strength);
        widths.push((measured, shape.width_at(area)));
    }
    let texel = FRAC_PI_2 / 1024.0;
    for &(measured, expected) in &widths {
        assert!((measured - expected - texel).abs() <= texel, "{widths:?}");
    }
    assert!(widths[2].0 > 3.0 * widths[0].0, "{widths:?}");
}

#[test]
fn carve_with_a_floodplain_flattens_the_ground_beside_a_large_river() {
    let n = 1024;
    let texel = FRAC_PI_2 / n as f64;
    let land = valley_land(n);
    let channels = Arc::new(channel_map(&CoarseHeights::new(&land), 6371.0));
    let river = lonlat_to_dir(0.0, RIVER_LAT);
    let plain = channels.lines().curves().iter().map(|c| c.nearest(river));
    let (_, [_, _, part]) = plain.min_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    assert!(part > 0.9, "{part}");
    let floodplain = 30.0 * texel;
    let result = |floodplain: f64| {
        let mut map = land.snapshot();
        map.set_channels(Some(channels.clone()));
        let shape = ChannelShape {
            floodplain,
            ..shape_at(channels.lines(), river, 4.0 * texel)
        };
        carve_along(&mut map, -3.0, 3.0, shape, 2000.0);
        (face_levels(&map), shape)
    };
    let before = face_levels(&land);
    let (flat, shape) = result(floodplain);
    let (none, _) = result(0.0);
    let main = main_river(channels.lines(), river);
    let cut = ChannelCut {
        shape,
        depth: 2000.0,
        texel,
    };
    let (mut plain, mut beyond) = (0, 0);
    let places = (0..n * n).filter(|at| {
        let p = land.texel_dir(0, at % n, at / n);
        angle(p, river) < 2f64.to_radians() && dir_to_lonlat(p).0.abs() < 1.0
    });
    for at in places {
        let (column, y) = (at % n, at / n);
        let p = land.texel_dir(0, column, y);
        let (d, level, area) = nearest_curve(channels.lines(), p, main);
        // The texels that the cut of a stream reaches.
        let streams = channels
            .lines()
            .curves()
            .iter()
            .filter(|c| c.areas[1] < main);
        let stream = streams.into_iter().any(|c| cut.past_edge(c, p) <= texel);
        if stream {
            continue;
        }
        let h = 0.5 * shape.width_at(area);
        if d > h + 2.0 * texel && d < h + 0.5 * floodplain - texel {
            // The ground of the floodplain is at its level, and the
            // ground with no floodplain stays.
            assert!(before[at] > flat[at], "{column} {y}");
            assert!(
                (f64::from(flat[at]) - level).abs() <= 2.0,
                "{column} {y} {}",
                flat[at]
            );
            assert_eq!(none[at], before[at], "{column} {y}");
            plain += 1;
        } else if d > h + 0.5 * floodplain + texel {
            assert_eq!(flat[at], before[at], "{column} {y}");
            beyond += 1;
        }
    }
    assert!(plain > 200 && beyond > 100, "{plain} {beyond}");
}

#[test]
fn carve_on_the_coarse_copy_leaves_the_ground_past_the_floodplain() {
    let n = 2048;
    let mut map = valley_land(n);
    let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
    map.set_channels(Some(Arc::new(channels)));
    let before = face_levels(&map);
    let shape = ChannelShape::default();
    carve_along(&mut map, -10.0, 10.0, shape, 1000.0);
    let after = face_levels(&map);
    let lines = map.channels().unwrap().lines().clone();
    let texel = FRAC_PI_2 / n as f64;
    let cut = ChannelCut {
        shape,
        depth: 1000.0,
        texel,
    };
    let (mut changed, mut kept) = (0, 0);
    for (at, (new, old)) in after.iter().zip(&before).enumerate() {
        let (x, y) = (at % n, at / n);
        let p = map.texel_dir(0, x, y);
        let in_brush =
            (-10..=10).any(|lon| angle(p, lonlat_to_dir(f64::from(lon), RIVER_LAT)) < 0.04);
        if new == old {
            kept += usize::from(in_brush && *old > Elevation::default().level(SEA_LEVEL));
            continue;
        }
        changed += 1;
        let bin = lines.texel_bin(0, x, y, n).unwrap();
        let past = lines
            .near(bin)
            .map(|curve| cut.past_edge(curve, p))
            .fold(f64::INFINITY, f64::min);
        assert!(past <= texel * 1.001, "{x} {y}: {past} {texel}");
    }
    assert!(changed > 500 && kept > changed, "{changed} {kept}");
}

#[test]
fn after_a_carve_the_flow_follows_the_channels() {
    let n = 1024;
    let texel = FRAC_PI_2 / n as f64;
    let mut map = valley_land(n);
    let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
    let river = lonlat_to_dir(0.0, RIVER_LAT);
    let shape = shape_at(channels.lines(), river, 4.0 * texel);
    map.set_channels(Some(Arc::new(channels)));
    carve_along(&mut map, -8.0, 8.0, shape, 2000.0);
    let lines = map.channels().unwrap().lines().clone();
    let cut = ChannelCut {
        shape,
        depth: 2000.0,
        texel,
    };
    let window = Window::centered(river, n, 1, 256);
    let heights = WindowHeights::new(&map, window);
    let flow = drain(&window, &heights.levels, &[], sea().into());
    let main = main_river(&lines, river);
    let (mut starts, mut steps) = (0, 0);
    for i in 0..window.cells * window.cells {
        let (cx, cy) = (i % window.cells, i / window.cells);
        let p = window.cell_dir(cx, cy);
        let (d, _, area) = nearest_curve(&lines, p, main);
        if d > 0.25 * shape.width_at(area) {
            continue;
        }
        if dir_to_lonlat(p).0.abs() > 6.0 {
            continue;
        }
        starts += 1;
        let mut at = i;
        loop {
            let p = window.cell_dir(at % window.cells, at / window.cells);
            if dir_to_lonlat(p).0 < -6.0 || heights.levels[at] < sea() {
                break;
            }
            let past = lines
                .curves()
                .iter()
                .map(|c| cut.past_edge(c, p))
                .fold(f64::INFINITY, f64::min);
            assert!(past <= texel, "{starts} {steps}: {past} {texel}");
            let to = flow.receiver[at];
            if to == OUT || to == NONE {
                break;
            }
            at = to as usize;
            steps += 1;
        }
    }
    assert!(starts > 50 && steps > 2000, "{starts} {steps}");
}

#[test]
fn a_channel_across_a_face_edge_has_no_seam() {
    let n = 1024;
    let texel = FRAC_PI_2 / n as f64;
    let mut map = Heightmap::new(n, Elevation::default().level(-1000.0));
    for face in [0, 2] {
        let data: Vec<u16> = (0..n * n)
            .map(|i| equator_valley(map.texel_dir(face, i % n, i / n)))
            .collect();
        map.store_rect(face, face_rect(n), &data);
    }
    let channels = channel_map(&CoarseHeights::new(&map), 6371.0);
    let edge = lonlat_to_dir(45.0, 0.4);
    let shape = shape_at(channels.lines(), edge, 6.0 * texel);
    map.set_channels(Some(Arc::new(channels)));
    for step in 0..=20 {
        map.stamp(&Stamp {
            channel: shape,
            strength: 2000.0,
            ..carve(40.0 + 0.5 * f64::from(step), 0.4, 0.05)
        });
    }
    // The bed and the middle of the cut at each place along the river.
    // The bed of the river is far below the beds of the streams.
    let profile = |lon: f64| {
        let lats = (0..400).map(|i| -1.6 + 0.01 * f64::from(i));
        let levels: Vec<(f64, u16)> = lats
            .map(|lat| (lat, map.sample(lonlat_to_dir(lon, lat))))
            .collect();
        let bed = levels.iter().map(|&(_, level)| level).min().unwrap();
        let in_bed = levels.iter().filter(|&&(_, level)| level <= bed + 200);
        let (sum, count) = in_bed.fold((0.0, 0.0), |(sum, count), &(lat, _)| {
            (sum + lat, count + 1.0)
        });
        (f64::from(bed), sum / count)
    };
    let mut last = profile(43.0);
    for i in 1..=200 {
        let lon = 43.0 + 0.02 * f64::from(i);
        let next = profile(lon);
        assert!((next.0 - last.0).abs() <= 25.0, "{lon}: {last:?} {next:?}");
        assert!((next.1 - last.1).abs() <= 0.05, "{lon}: {last:?} {next:?}");
        last = next;
    }
}

#[test]
fn carve_outside_the_window_uses_the_global_rivers() {
    let mut with = valley_with_window(48);
    let mut without = valley_with_window(48);
    without.set_window(None);
    // The first stamp is far from the window. The second stamp covers
    // the window and the ground around it.
    for stamp in [carve(-15.0, RIVER_LAT, 0.1), carve(0.0, RIVER_LAT, 0.3)] {
        let before = face_levels(&with);
        assert!(before == face_levels(&without));
        with.stamp(&stamp);
        without.stamp(&stamp);
        let (a, b) = (face_levels(&with), face_levels(&without));
        assert!(b != before);
        let window = with.window().expect("the map has a window").window();
        let mut inside = 0;
        for (i, (a, b)) in a.iter().zip(&b).enumerate() {
            let (u, v) = window.channel_of_texel((i % 256) as i64, (i / 256) as i64);
            if window.covers(u, v) {
                inside += usize::from(a != b);
            } else {
                assert_eq!(a, b, "texel {i}");
            }
        }
        assert_eq!(inside > 100, stamp.radius > 0.2, "{inside}");
        with.store_rect(0, face_rect(256), &before);
        without.store_rect(0, face_rect(256), &before);
    }
}

#[test]
fn carve_without_channels_changes_nothing() {
    let mut map = valley();
    map.set_channels(None);
    let before = face_levels(&map);
    assert!(map.stamp(&carve(0.0, RIVER_LAT, 0.05)) > 0);
    assert!(face_levels(&map) == before);
}

fn ridge(lon: f64, lat: f64, radius: f64) -> Stamp {
    Stamp {
        mode: Mode::Ridge,
        ..carve(lon, lat, radius)
    }
}

#[test]
fn ridge_raises_the_ground_by_more_at_a_larger_distance_from_a_river() {
    let mut map = valley();
    let before = face_levels(&map);
    let stamp = ridge(0.0, RIVER_LAT, 0.05);
    map.stamp(&stamp);
    let after = face_levels(&map);
    // The pairs are the ridge height and the change of each texel with
    // the full effect of the brush.
    let channels = map.channels().expect("the map has channels").clone();
    let falloff = Falloff::new(0, &stamp, 256);
    let mut pairs = Vec::new();
    for (i, (new, old)) in after.iter().zip(&before).enumerate() {
        let (x, y) = (i % 256, i / 256);
        let amount = falloff.texel(x, y, &map.flat);
        if amount.is_none() {
            assert_eq!(new, old);
        }
        if amount != Some(1.0) {
            continue;
        }
        let at = |x: usize| (x as f64 + 0.5) * channels.size() as f64 / 256.0 - 0.5;
        pairs.push((channels.ridge(0, at(x), at(y)), new - old));
    }
    pairs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    assert!(pairs.is_sorted_by_key(|&(_, change)| change));
    // The stamp raises the ground by 1000 steps at most.
    let (near, far) = (pairs[0], pairs[pairs.len() - 1]);
    assert!(near.0 < 0.1 && near.1 < 100, "{near:?}");
    assert!(far.0 > 0.4 && far.1 > 400 && far.1 <= 1000, "{far:?}");
    let on_river = after[place(&map, 0.0, RIVER_LAT)] - before[place(&map, 0.0, RIVER_LAT)];
    assert!(on_river < 150, "{on_river}");
}

#[test]
fn ridge_does_not_change_the_sea_floor() {
    let mut map = valley();
    let sea = Elevation::default().sea_level() as u16;
    let before = face_levels(&map);
    // The brush covers the mouth of the river and the sea next to it.
    map.stamp(&ridge(-30.0, RIVER_LAT, 0.05));
    let after = face_levels(&map);
    assert!(after != before);
    for (new, old) in after.iter().zip(&before) {
        assert!(new >= old);
        assert!(*old >= sea || new == old);
    }
}

#[test]
fn ridge_reads_the_window_where_the_window_covers_the_ground() {
    let mut with = valley_with_window(48);
    let mut without = valley_with_window(48);
    without.set_window(None);
    // The first stamp is far from the window. The second stamp covers
    // the window and the ground around it.
    for stamp in [ridge(-15.0, RIVER_LAT, 0.1), ridge(0.0, RIVER_LAT, 0.3)] {
        let before = face_levels(&with);
        with.stamp(&stamp);
        without.stamp(&stamp);
        let (a, b) = (face_levels(&with), face_levels(&without));
        assert!(b != before);
        let window = with.window().expect("the map has a window").window();
        let mut inside = 0;
        for (i, (a, b)) in a.iter().zip(&b).enumerate() {
            let (u, v) = window.channel_of_texel((i % 256) as i64, (i / 256) as i64);
            if window.covers(u, v) {
                inside += usize::from(a != b);
            } else {
                assert_eq!(a, b, "texel {i}");
            }
        }
        assert_eq!(inside > 100, stamp.radius > 0.2, "{inside}");
        with.store_rect(0, face_rect(256), &before);
        without.store_rect(0, face_rect(256), &before);
    }
}

#[test]
fn ridge_without_channels_raises_the_land_as_raise_does() {
    let mut map = valley();
    map.set_channels(None);
    let sea = Elevation::default().sea_level() as u16;
    let before = face_levels(&map);
    let stamp = ridge(-30.0, RIVER_LAT, 0.05);
    map.stamp(&stamp);
    let after = face_levels(&map);
    let mut raised = valley();
    raised.stamp(&Stamp {
        mode: Mode::Raise,
        ..stamp
    });
    let raised = face_levels(&raised);
    assert!(after != before);
    for ((new, old), raised) in after.iter().zip(&before).zip(&raised) {
        assert_eq!(new, if *old >= sea { raised } else { old });
    }
}
