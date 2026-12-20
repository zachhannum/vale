//! The tests of the coastline mode and its inlets.

use super::*;

/// A coastline stamp with a band of 300 meters, on a face with `n` texels
/// along one side.
fn coast_stamp(n: usize, center: V3) -> Stamp {
    let band = 300.0 / Elevation::default().meters_per_level();
    Stamp {
        mode: Mode::Coastline,
        strength: band,
        lower: band,
        seed: 7,
        ..raise(center, 0.2)
    }
    .with_scale_for(n)
}

impl Stamp {
    /// The stamp with features of 16 texel steps on a face with `n`
    /// texels along one side.
    fn with_scale_for(self, n: usize) -> Stamp {
        Stamp {
            scale: 16.0 * FRAC_PI_2 / n as f64,
            ..self
        }
    }
}

#[test]
fn a_coastline_stamp_moves_each_texel_to_its_target() {
    let n = 256;
    for (place, center) in warp_places() {
        let mut map = ground_at(n, 20.0);
        let old = f64::from(map.get(0, 0, 0));
        let sea = f64::from(Elevation::default().sea_level());
        let stamp = coast_stamp(n, center);
        let plan = map.stamp_plan(&stamp);
        let octaves = noise_octaves(plan.stamp.scale, n);
        map.stamp(&stamp);
        let (mut land, mut water) = (0, 0);
        for (face, x, y) in plan_texels(&plan) {
            let falloff = Falloff::new(face, &plan.stamp, n);
            let amount = falloff.texel(x, y, &map.flat).unwrap_or(0.0);
            let p = map.texel_dir(face, x, y);
            let target = coast_level(
                old,
                sea,
                fractal_with(p, &plan.stamp, octaves, plan.stamp.relief),
                &plan.stamp,
            );
            let expected = (old + (target - old) * amount.min(1.0)).round();
            let level = f64::from(map.get(face, x as i64, y as i64));
            assert_eq!(level, expected, "{place}: {face} {x} {y}");
            if amount >= 1.0 {
                land += usize::from(level >= sea);
                water += usize::from(level < sea);
            }
        }
        // The coast gets new land and new sea.
        assert!(land > 100 && water > 100, "{place}: {land} {water}");
    }
}

#[test]
fn a_coastline_stamp_leaves_high_land_and_the_deep_floor() {
    let n = 128;
    let center = lonlat_to_dir(10.0, 10.0);
    for meters in [601.0, 2000.0, -601.0, -4000.0] {
        let mut map = ground_at(n, meters);
        let before = all_levels(&map);
        assert!(!stroke(&mut map, coast_stamp(n, center)), "{meters}");
        assert!(all_levels(&map) == before, "{meters}");
    }
}

/// The stamp of `coast_stamp` moves the shore by 300 m at most. Land
/// higher than that does not rise, and sea floor deeper than that does
/// not drop.
#[test]
fn a_coastline_stamp_does_not_raise_the_land_behind_the_coast() {
    let n = 128;
    let center = lonlat_to_dir(10.0, 10.0);
    for meters in [301.0, 450.0, 599.0, -301.0, -450.0, -599.0] {
        let mut map = ground_at(n, meters);
        let old = map.get(0, 0, 0);
        map.stamp(&coast_stamp(n, center));
        let levels = all_levels(&map);
        if meters > 0.0 {
            assert!(levels.iter().all(|&l| l <= old), "{meters}");
        } else {
            assert!(levels.iter().all(|&l| l >= old), "{meters}");
        }
    }
}

#[test]
fn a_held_coastline_stroke_does_not_add_up() {
    let n = 128;
    let stamp = Stamp {
        flow: 0.3,
        ..coast_stamp(n, lonlat_to_dir(10.0, 10.0))
    };
    let mut map = ground_at(n, 20.0);
    let start = f64::from(map.get(0, 0, 0));
    let sea = f64::from(Elevation::default().sea_level());
    let plan = map.stamp_plan(&stamp);
    let octaves = noise_octaves(plan.stamp.scale, n);
    map.begin_stroke();
    for _ in 0..100 {
        map.stamp(&stamp);
    }
    assert!(map.end_stroke());
    // Each texel is between its start and its target.
    let mut reached = 0;
    for (face, x, y) in plan_texels(&plan) {
        let p = map.texel_dir(face, x, y);
        let target = coast_level(
            start,
            sea,
            fractal_with(p, &plan.stamp, octaves, plan.stamp.relief),
            &plan.stamp,
        );
        let level = f64::from(map.get(face, x as i64, y as i64));
        let (low, high) = (start.min(target), start.max(target));
        assert!((low - 1.0..=high + 1.0).contains(&level), "{face} {x} {y}");
        reached += usize::from((level - target).abs() <= 1.0 && level != start);
    }
    assert!(reached > 100, "{reached}");
}

/// Inlets that reach far up the valley of `valley`, about two texels
/// wide.
fn test_inlet(kind: InletKind) -> Inlet {
    let level = Elevation::default().meters_per_level();
    Inlet {
        kind,
        width: 0.008,
        depth: 200.0 / level,
        reach: 3000.0 / level,
    }
}

/// A coastline stamp with inlets on `valley`, centered on the river at
/// longitude `lon`.
fn inlet_stamp(kind: InletKind, lon: f64, radius: f64) -> Stamp {
    Stamp {
        inlet: test_inlet(kind),
        radius,
        ..coast_stamp(256, lonlat_to_dir(lon, RIVER_LAT))
    }
}

/// The target of each texel of a coastline stamp on `map`, from the
/// levels in `start` and the rivers of `map`.
fn coast_targets(map: &Heightmap, stamp: &Stamp, start: &[u16]) -> Vec<(usize, f64)> {
    let n = map.face_size();
    let plan = map.stamp_plan(stamp);
    let octaves = noise_octaves(plan.stamp.scale, n);
    let sea = f64::from(Elevation::default().sea_level());
    let channels = map.channels().map(|c| &**c);
    let window = map.window().map(|w| &**w);
    let mut targets = Vec::new();
    for (face, x, y) in plan_texels(&plan) {
        assert_eq!(face, 0, "the stamp is on face 0");
        let p = map.texel_dir(face, x, y);
        let value = fractal_with(p, &plan.stamp, octaves, plan.stamp.relief);
        let texel = FRAC_PI_2 / n as f64;
        let fjord = stamp.inlet.kind == InletKind::Fjord;
        let lines = lines_at(channels, window, (face, x, y, n), p, fjord);
        let near = lines.map(|(l, bin)| (l, inlet_curves(&plan.stamp, l, bin, texel)));
        let lines = near.as_ref().map(|(l, near)| (*l, &near[..]));
        let start = f64::from(start[y * n + x]);
        let target = coast_target(start, sea, value, &plan.stamp, lines, p, texel);
        targets.push((y * n + x, target));
    }
    targets
}

#[test]
fn a_coastline_stamp_with_no_inlets_or_no_rivers_keeps_its_result() {
    let stamp = inlet_stamp(InletKind::None, -28.0, 0.2);
    let mut plain = valley_land(256);
    plain.stamp(&stamp);
    let mut none = valley();
    none.stamp(&stamp);
    assert!(face_levels(&none) == face_levels(&plain));
    for kind in [InletKind::Ria, InletKind::Fjord] {
        let mut map = valley();
        map.set_channels(None);
        map.stamp(&Stamp {
            inlet: test_inlet(kind),
            ..stamp
        });
        assert!(face_levels(&map) == face_levels(&plain), "{kind:?}");
    }
}

#[test]
fn a_coastline_stamp_with_inlets_moves_each_texel_to_its_target() {
    let n = 256;
    for kind in [InletKind::Ria, InletKind::Fjord] {
        let mut map = valley();
        let before = face_levels(&map);
        let stamp = inlet_stamp(kind, -25.0, 0.2);
        let targets = coast_targets(&map, &stamp, &before);
        let plan = map.stamp_plan(&stamp);
        let falloff = Falloff::new(0, &plan.stamp, n);
        map.stamp(&stamp);
        let after = face_levels(&map);
        let sea = f64::from(Elevation::default().sea_level());
        let mut cut = 0;
        for (i, target) in targets {
            let amount = falloff.texel(i % n, i / n, &map.flat).unwrap_or(0.0);
            let old = f64::from(before[i]);
            let expected = (old + (target - old) * amount.min(1.0)).round();
            assert_eq!(f64::from(after[i]), expected, "{kind:?} {i}");
            cut += usize::from(old > sea && f64::from(after[i]) < sea);
        }
        assert!(cut > 3, "{kind:?}: {cut}");
    }
}

#[test]
fn a_held_coastline_stroke_with_inlets_does_not_pass_its_target() {
    for kind in [InletKind::Ria, InletKind::Fjord] {
        let mut map = valley();
        let start = face_levels(&map);
        let stamp = Stamp {
            flow: 0.3,
            ..inlet_stamp(kind, -25.0, 0.2)
        };
        let targets = coast_targets(&map, &stamp, &start);
        map.begin_stroke();
        for _ in 0..100 {
            map.stamp(&stamp);
        }
        assert!(map.end_stroke());
        let after = face_levels(&map);
        let mut reached = 0;
        for (i, target) in targets {
            let (old, level) = (f64::from(start[i]), f64::from(after[i]));
            let (low, high) = (old.min(target), old.max(target));
            assert!((low - 1.0..=high + 1.0).contains(&level), "{kind:?} {i}");
            reached += usize::from((level - target).abs() <= 1.0 && level != old);
        }
        assert!(reached > 100, "{kind:?}: {reached}");
    }
}

#[test]
fn new_rivers_in_a_coastline_stroke_change_nothing() {
    let stamp = Stamp {
        flow: 0.3,
        ..inlet_stamp(InletKind::Fjord, -25.0, 0.2)
    };
    let mut kept = valley();
    let mut changed = valley();
    let mut plain = valley();
    plain.set_channels(None);
    for map in [&mut kept, &mut changed, &mut plain] {
        map.begin_stroke();
        map.stamp(&stamp);
    }
    changed.set_channels(None);
    for map in [&mut kept, &mut changed, &mut plain] {
        for _ in 0..5 {
            map.stamp(&stamp);
        }
        map.end_stroke();
    }
    assert!(face_levels(&kept) != face_levels(&valley()));
    assert!(face_levels(&changed) == face_levels(&kept));
    assert!(face_levels(&changed) != face_levels(&plain));
}

#[test]
fn fjords_follow_the_straightened_lines_and_rias_do_not() {
    let land = valley_land(256);
    let lines = || channel_map(&CoarseHeights::new(&land), 6371.0);
    let full = Arc::new(lines());
    let bare = Arc::new(lines().without_straight_lines());
    for kind in [InletKind::Ria, InletKind::Fjord] {
        let stamp = inlet_stamp(kind, -25.0, 0.2);
        let after = |channels: Option<Arc<ChannelMap>>| {
            let mut map = valley_land(256);
            map.set_channels(channels);
            map.stamp(&stamp);
            face_levels(&map)
        };
        let (with, without) = (after(Some(full.clone())), after(Some(bare.clone())));
        match kind {
            InletKind::Fjord => {
                assert!(with != without);
                assert!(without == after(None));
            }
            _ => assert!(with == without),
        }
    }
}

#[test]
fn inlets_read_the_window_where_it_covers_the_texel() {
    for kind in [InletKind::Ria, InletKind::Fjord] {
        inlets_read_the_window(kind);
    }
}

fn inlets_read_the_window(kind: InletKind) {
    let mut with = valley_with_window(48);
    let mut without = valley_with_window(48);
    without.set_window(None);
    let before = face_levels(&with);
    let stamp = inlet_stamp(kind, 0.0, 0.3);
    let targets = coast_targets(&with, &stamp, &before);
    with.stamp(&stamp);
    without.stamp(&stamp);
    let (a, b) = (face_levels(&with), face_levels(&without));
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
    assert!(inside > 20, "{inside}");
    // Each texel in the full part of the brush is at its target.
    let plan = with.stamp_plan(&stamp);
    let falloff = Falloff::new(0, &plan.stamp, 256);
    for (i, target) in targets {
        if falloff.texel(i % 256, i / 256, &with.flat) >= Some(1.0) {
            assert_eq!(f64::from(a[i]), target.round(), "texel {i}");
        }
    }
}

#[test]
fn one_undo_step_takes_back_a_coastline_stroke_with_inlets() {
    let mut map = valley();
    let before = face_levels(&map);
    map.begin_stroke();
    for lon in [-28.0, -26.0, -24.0] {
        map.stamp(&inlet_stamp(InletKind::Ria, lon, 0.1));
    }
    assert!(map.end_stroke());
    assert!(face_levels(&map) != before);
    assert!(map.undo());
    assert!(face_levels(&map) == before);
}

/// The texels of face 0 that a coastline stamp with a change of one
/// level takes from land to the sea, and those that it lowers from more
/// than 300 meters above sea level.
fn inlet_cuts(kind: InletKind, lon: f64) -> (usize, usize) {
    let mut map = valley();
    let before = face_levels(&map);
    map.stamp(&Stamp {
        strength: 1.0,
        lower: 1.0,
        ..inlet_stamp(kind, lon, 0.2)
    });
    let sea = Elevation::default().sea_level() as u16;
    let high = Elevation::default().level(300.0);
    let pairs = before.iter().zip(face_levels(&map));
    let (mut flooded, mut cut) = (0, 0);
    for (&old, new) in pairs {
        flooded += usize::from(old >= sea && new < sea);
        cut += usize::from(old > high && new < old);
    }
    (flooded, cut)
}

#[test]
fn inlets_take_the_ground_at_a_river_mouth_below_sea_level() {
    assert_eq!(inlet_cuts(InletKind::None, -28.0), (0, 0));
    for kind in [InletKind::Ria, InletKind::Fjord] {
        let (flooded, _) = inlet_cuts(kind, -28.0);
        assert!(flooded > 3, "{kind:?}: {flooded}");
    }
}

#[test]
fn a_fjord_cuts_ground_above_the_band() {
    assert_eq!(inlet_cuts(InletKind::None, -15.0), (0, 0));
    let (_, cut) = inlet_cuts(InletKind::Fjord, -15.0);
    assert!(cut > 10, "{cut}");
}

/// Land 20 m above sea level on faces of 128 texels in tiles of 32, with
/// sea on the texels of face 0 with `x` below 16.
fn coast_ground() -> Heightmap {
    let e = Elevation::default();
    let mut map = Heightmap::with_tile_size(128, 32, e.level(20.0));
    for y in 0..128 {
        for x in 0..16 {
            map.set(0, x, y, e.level(-100.0));
        }
    }
    map
}

/// Sets the texels of a rectangle of a face to `meters`.
fn set_block(map: &mut Heightmap, face: usize, rect: TexelRect, meters: f64) {
    let level = Elevation::default().level(meters);
    for y in rect.y0..rect.y1 {
        for x in rect.x0..rect.x1 {
            map.set(face, x, y, level);
        }
    }
}

fn block(x0: usize, y0: usize, x1: usize, y1: usize) -> TexelRect {
    TexelRect { x0, y0, x1, y1 }
}

#[test]
fn a_hole_inland_goes_back_to_sea_level_and_new_water_at_the_sea_stays() {
    let mut map = coast_ground();
    let e = Elevation::default();
    map.begin_stroke();
    // A hole far from the sea, and a bay that joins the sea.
    set_block(&mut map, 0, block(60, 60, 66, 64), -10.0);
    set_block(&mut map, 0, block(16, 30, 24, 34), -10.0);
    let rects = map.fill_coast_holes();
    assert!(!rects.is_empty());
    assert_eq!(map.get(0, 62, 62), e.sea_level() as u16);
    assert_eq!(map.get(0, 20, 32), e.level(-10.0));
    // One undo step takes back the stroke and the fill.
    assert!(map.end_stroke());
    assert!(map.undo());
    assert!(all_levels(&map) == all_levels(&coast_ground()));
}

#[test]
fn a_lake_from_before_the_stroke_stays() {
    let mut map = coast_ground();
    let e = Elevation::default();
    set_block(&mut map, 0, block(80, 80, 90, 90), -30.0);
    map.begin_stroke();
    // New water at the edge of the lake.
    set_block(&mut map, 0, block(90, 84, 94, 86), -5.0);
    map.fill_coast_holes();
    assert_eq!(map.get(0, 85, 85), e.level(-30.0));
    assert_eq!(map.get(0, 92, 85), e.level(-5.0));
    map.end_stroke();
}

#[test]
fn the_fill_crosses_a_face_edge() {
    let mut map = coast_ground();
    let e = Elevation::default();
    // The texel of the next face beside texel 127, 40 of face 0.
    let (face, x, y) = map.neighbor(0, 128, 40);
    assert_ne!(face, 0);
    map.begin_stroke();
    map.set(0, 127, 40, e.level(-10.0));
    map.set(face, x, y, e.level(-10.0));
    map.fill_coast_holes();
    assert_eq!(map.get(0, 127, 40), e.sea_level() as u16);
    assert_eq!(map.texel(face, x, y), e.sea_level() as u16);
    map.end_stroke();

    // New water beside water of the next face stays.
    let mut map = coast_ground();
    let next = |map: &Heightmap| map.neighbor(0, 128, 70);
    let (face, x, y) = next(&map);
    map.set(face, x, y, e.level(-100.0));
    map.begin_stroke();
    map.set(0, 127, 70, e.level(-10.0));
    map.fill_coast_holes();
    assert_eq!(map.get(0, 127, 70), e.level(-10.0));
    map.end_stroke();
}

#[test]
fn a_stroke_with_no_holes_has_no_fill() {
    let mut map = coast_ground();
    map.begin_stroke();
    set_block(&mut map, 0, block(16, 30, 24, 34), -10.0);
    set_block(&mut map, 0, block(60, 60, 66, 64), 50.0);
    let before = all_levels(&map);
    assert!(map.fill_coast_holes().is_empty());
    assert!(all_levels(&map) == before);
    map.end_stroke();
    // Outside a stroke, nothing changes.
    set_block(&mut map, 0, block(60, 60, 66, 64), -10.0);
    assert!(map.fill_coast_holes().is_empty());
}
