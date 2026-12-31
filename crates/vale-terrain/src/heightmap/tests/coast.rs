//! The tests of the coastline mode and its inlets.

use super::*;
use crate::heightmap::noise::{ISLAND_BELT, coast_islands};

/// The largest move of the shore by the stamps of `coast_stamp`, in texel
/// steps: toward the sea and toward the land.
const MOVES: [f64; 2] = [12.0, 9.0];

/// A coastline stamp with a shore that moves by `MOVES` at most, on a face
/// with `n` texels along one side.
fn coast_stamp(n: usize, center: V3) -> Stamp {
    let step = FRAC_PI_2 / n as f64;
    Stamp {
        mode: Mode::Coastline,
        strength: MOVES[0] * step,
        lower: MOVES[1] * step,
        scale: 16.0 * step,
        seed: 7,
        ..raise(center, 0.2)
    }
}

/// Ground with a slope of `slope` levels for each texel step, and with a wavy
/// shore through the place at longitude `lon` and latitude `lat`.
fn sloped_coast(n: usize, (lon, lat): (f64, f64), slope: f64) -> Heightmap {
    let mut map = Heightmap::with_tile_size(n, 32, 0);
    let sea = f64::from(Elevation::default().sea_level());
    let center = lonlat_to_dir(lon, lat);
    let north = lonlat_to_dir(lon, lat + 90.0);
    let east = cross(north, center);
    let step = FRAC_PI_2 / n as f64;
    for face in 0..FACES {
        for y in 0..n {
            for x in 0..n {
                let p = map.texel_dir(face, x, y);
                let wave = 0.04 * (dot(p, east) * 20.0).sin();
                let d = (dot(p, north) + wave) / step;
                let level = (sea + slope * d).round().clamp(0.0, 65535.0);
                map.set(face, x, y, level as u16);
            }
        }
    }
    map
}

/// The distance to the shore at a texel of the field of `plan`, in texel
/// steps, or `None` with no shore near it.
fn shore_of(map: &Heightmap, plan: &StampPlan, face: usize, x: usize, y: usize) -> Option<Shore> {
    let field = plan.shore.as_ref().expect("a coastline stamp has a shore");
    let tile = field.tile(map.tile_index(face, x, y))?;
    Some(field.shore(tile, map.offset(x, y)))
}

#[test]
fn a_coastline_stamp_moves_the_shore_by_a_distance_at_any_slope() {
    let n = 256;
    let sea = Elevation::default().sea_level() as u16;
    for place in [(10.0, 10.0), (45.0, 0.0), (45.0, 35.264)] {
        let stamp = coast_stamp(n, lonlat_to_dir(place.0, place.1));
        let mut shores = Vec::new();
        for slope in [2.0, 20.0, 400.0] {
            let mut map = sloped_coast(n, place, slope);
            let before = map.snapshot();
            let plan = map.stamp_plan(&stamp);
            map.begin_stroke();
            for _ in 0..3 {
                map.stamp(&stamp);
            }
            let (mut land, mut water) = (0, 0);
            let mut shore = Vec::new();
            for (face, x, y) in plan_texels(&plan) {
                let (old, new) = (before.texel(face, x, y), map.texel(face, x, y));
                shore.push(new >= sea);
                if (old >= sea) == (new >= sea) {
                    continue;
                }
                let d = shore_of(&map, &plan, face, x, y).expect("a shore near it");
                let steps = d.distance.abs() / (FRAC_PI_2 / n as f64);
                let most = if new >= sea { MOVES[0] } else { MOVES[1] };
                assert!(steps <= most + 0.01, "{place:?} {slope}: {steps}");
                land += usize::from(new >= sea);
                water += usize::from(new < sea);
            }
            assert!(land > 50 && water > 50, "{place:?} {slope}: {land} {water}");
            shores.push(shore);
        }
        // The shore of a gentle slope and that of a steep slope are the same,
        // except where the levels of the ground round it.
        for other in &shores[1..] {
            let count = shores[0].iter().zip(other).filter(|(a, b)| a != b).count();
            assert!(count * 100 < shores[0].len(), "{place:?}: {count}");
        }
    }
}

#[test]
fn a_light_stroke_moves_the_shore_as_far_beside_a_deep_sea_floor() {
    let n = 256;
    let e = Elevation::default();
    let sea = e.sea_level() as u16;
    let place = (10.0, 10.0);
    let stamp = Stamp {
        flow: 0.3,
        ..coast_stamp(n, lonlat_to_dir(place.0, place.1))
    };
    let shores = [1.0, 40.0].map(|deep| {
        let mut map = sloped_coast(n, place, 4.0);
        let plan = map.stamp_plan(&stamp);
        for (face, x, y) in plan_texels(&plan) {
            let level = map.texel(face, x, y);
            if level < sea {
                let depth = f64::from(sea - level) * deep;
                map.set(face, x, y, (f64::from(sea) - depth).max(0.0) as u16);
            }
        }
        map.begin_stroke();
        for _ in 0..4 {
            map.stamp(&stamp);
        }
        let texels = plan_texels(&plan).into_iter();
        let shore: Vec<bool> = texels.map(|(f, x, y)| map.texel(f, x, y) >= sea).collect();
        shore
    });
    let count = shores[0]
        .iter()
        .zip(&shores[1])
        .filter(|(a, b)| a != b)
        .count();
    assert!(
        count * 50 < shores[0].len(),
        "{count} of {}",
        shores[0].len()
    );
}

#[test]
fn the_shore_field_has_the_distance_to_the_nearest_shore_across_a_face_edge() {
    let n = 128;
    let step = FRAC_PI_2 / n as f64;
    let sea = Elevation::default().sea_level() as u16;
    for place in [(45.0, 0.0), (45.0, 35.264), (0.0, 0.0)] {
        // A round island on level sea.
        let center = lonlat_to_dir(place.0, place.1);
        let mut map = Heightmap::with_tile_size(n, 32, sea - 100);
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    if angle(map.texel_dir(face, x, y), center) < 6.0 * step {
                        map.set(face, x, y, sea + 99);
                    }
                }
            }
        }
        let plan = map.stamp_plan(&coast_stamp(n, center));
        let mut count = 0;
        for (face, x, y) in plan_texels(&plan) {
            let Some(shore) = shore_of(&map, &plan, face, x, y) else {
                continue;
            };
            let real = 6.0 - angle(map.texel_dir(face, x, y), center) / step;
            // A texel step is shorter at the side of a face.
            if real.abs() < 2.0 * MOVES[0] {
                let d = shore.distance / step;
                assert!((d - real).abs() < 1.0, "{place:?}: {d} {real}");
                count += 1;
            }
        }
        assert!(count > 200, "{place:?}: {count}");
    }
}

#[test]
fn a_coastline_stamp_leaves_ground_with_no_shore_near_it() {
    let n = 128;
    let center = lonlat_to_dir(10.0, 10.0);
    for meters in [2.0, 2000.0, -2.0, -4000.0] {
        let mut map = ground_at(n, meters);
        let before = all_levels(&map);
        assert!(!stroke(&mut map, coast_stamp(n, center)), "{meters}");
        assert!(all_levels(&map) == before, "{meters}");
    }
}

/// A side of a profile that is `width` texels wide and rises evenly to
/// `height` levels.
fn even_side(n: usize, width: f64, height: f64) -> CoastSide {
    CoastSide {
        width: width * FRAC_PI_2 / n as f64,
        height,
        curve: TaperCurve::new(&[[0.0, 0.0]]),
    }
}

#[test]
fn a_profile_gives_the_ground_its_heights_and_keeps_the_shore() {
    let n = 256;
    let place = (10.0, 10.0);
    let sea = Elevation::default().sea_level() as u16;
    let (land, water) = (even_side(n, 20.0, 1000.0), even_side(n, 30.0, 3000.0));
    for (on_land, on_sea) in [(true, true), (true, false), (false, true)] {
        let mut map = sloped_coast(n, place, 400.0);
        let before = map.snapshot();
        let stamp = Stamp {
            strength: 0.0,
            lower: 0.0,
            hardness: 1.0,
            flow: 1.0,
            profile: Some(CoastProfile {
                land: on_land.then_some(land),
                sea: on_sea.then_some(water),
            }),
            ..coast_stamp(n, lonlat_to_dir(place.0, place.1))
        };
        let plan = map.stamp_plan(&stamp);
        map.stamp(&stamp);
        let mut shaped = [0, 0];
        for (face, x, y) in plan_texels(&plan) {
            let (old, new) = (before.texel(face, x, y), map.texel(face, x, y));
            assert_eq!(old >= sea, new >= sea, "the shore moved");
            let side = usize::from(old < sea);
            if !([on_land, on_sea][side]) {
                assert_eq!(old, new, "a side that is off changed");
                continue;
            }
            let p = map.texel_dir(face, x, y);
            if old == new || angle(p, stamp.center) > 0.95 * stamp.radius {
                continue;
            }
            let Some(shore) = shore_of(&map, &plan, face, x, y) else {
                continue;
            };
            let s = [land, water][side];
            let part = shore.distance.abs() / s.width;
            // The noise moves the place on the curve by 30 percent at most.
            if part < 0.45 {
                let height = f64::from(new.abs_diff(sea));
                let (low, high) = (0.69 * part * s.height, 1.31 * part * s.height);
                assert!(
                    (low - 2.0..=high + 2.0).contains(&height),
                    "{part}: {height}"
                );
                shaped[side] += 1;
            }
        }
        assert_eq!(shaped.map(|s| s > 100), [on_land, on_sea], "{shaped:?}");
    }
}

#[test]
fn a_second_pass_in_a_coastline_stroke_adds_no_more_change() {
    let n = 128;
    let center = lonlat_to_dir(10.0, 10.0);
    let mut map = sloped_coast(n, (10.0, 10.0), 20.0);
    let stamp = Stamp {
        profile: Some(CoastProfile {
            land: Some(even_side(n, 10.0, 600.0)),
            sea: Some(even_side(n, 15.0, 900.0)),
        }),
        ..coast_stamp(n, center)
    };
    let before = all_levels(&map);
    map.begin_stroke();
    for _ in 0..100 {
        map.stamp(&stamp);
    }
    let once = all_levels(&map);
    for _ in 0..100 {
        map.stamp(&stamp);
    }
    assert!(once != before);
    // The rounding of the levels can stop a texel one level short.
    let changed = once
        .iter()
        .zip(all_levels(&map))
        .filter(|(a, b)| a.abs_diff(*b) > 1);
    assert_eq!(changed.count(), 0);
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
    let octaves = mode_octaves(Mode::Coastline, plan.stamp.scale, n);
    let sea = f64::from(Elevation::default().sea_level());
    let channels = map.channels().map(|c| &**c);
    let window = map.window().map(|w| &**w);
    let mut targets = Vec::new();
    for (face, x, y) in plan_texels(&plan) {
        assert_eq!(face, 0, "the stamp is on face 0");
        let p = map.texel_dir(face, x, y);
        let value = coast_noise(p, &plan.stamp, octaves);
        let shore = shore_of(map, &plan, face, x, y);
        let texel = FRAC_PI_2 / n as f64;
        let fjord = stamp.inlet.kind == InletKind::Fjord;
        let lines = lines_at(channels, window, (face, x, y, n), p, fjord);
        let near = lines.map(|(l, bin)| (l, inlet_curves(&plan.stamp, l, bin, texel)));
        let lines = near.as_ref().map(|(l, near)| (*l, &near[..]));
        let start = f64::from(start[y * n + x]);
        let target = coast_target(start, sea, value, shore, &plan.stamp, lines, p, texel, None);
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
    // Fjords also have islands, and those need no river.
    let mut map = valley();
    map.set_channels(None);
    map.stamp(&Stamp {
        inlet: test_inlet(InletKind::Ria),
        ..stamp
    });
    assert!(face_levels(&map) == face_levels(&plain));
}

#[test]
fn islands_rise_near_the_shore_and_never_in_an_inlet() {
    let stamp = inlet_stamp(InletKind::Fjord, -28.0, 0.2);
    let sea = f64::from(Elevation::default().sea_level());
    let width = stamp.inlet.width;
    let (mut islands, mut straits) = (0, 0);
    for i in 0..4000 {
        let p = lonlat_to_dir(-40.0 + 0.3 * f64::from(i % 80), 0.3 * f64::from(i / 80));
        let at = |level: f64, distance: f64, closed: f64| {
            coast_islands(level, sea, distance, closed, &stamp, p)
        };
        let floor = sea - 10.0;
        islands += usize::from(at(floor, -width, 0.0) > sea);
        straits += usize::from(at(sea + 10.0, 0.5 * width, 0.0) < sea);
        assert!(at(floor, -width, 1.0) <= floor, "an island closes an inlet");
        let far = ISLAND_BELT * width;
        assert_eq!(at(floor, -far, 0.0), floor);
        assert_eq!(at(sea + 10.0, far, 0.0), sea + 10.0);
    }
    assert!(islands > 0 && straits > 0, "{islands}, {straits}");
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
            let shore = shore_of(&map, &plan, 0, i % n, i / n);
            let expected = coast_step(old, target, sea, shore, amount.min(1.0)).round();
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

/// The texels of face 0 that a coastline stamp with no move
/// of the shore takes from land to the sea, and those that it lowers from more
/// than 300 meters above sea level.
fn inlet_cuts(kind: InletKind, lon: f64) -> (usize, usize) {
    let mut map = valley();
    let before = face_levels(&map);
    map.stamp(&Stamp {
        strength: 0.0,
        lower: 0.0,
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
fn a_hole_inland_becomes_low_land_and_new_water_at_the_sea_stays() {
    let mut map = coast_ground();
    let e = Elevation::default();
    map.begin_stroke();
    // A hole far from the sea, and a bay that joins the sea.
    set_block(&mut map, 0, block(60, 60, 66, 64), -10.0);
    set_block(&mut map, 0, block(16, 30, 24, 34), -10.0);
    let rects = map.fill_coast_holes();
    assert!(!rects.is_empty());
    let low = map.get(0, 62, 62);
    assert!(
        (e.sea_level() as u16..=e.level(20.0)).contains(&low),
        "{low}"
    );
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
    assert!(u32::from(map.get(0, 127, 40)) >= e.sea_level());
    assert!(u32::from(map.texel(face, x, y)) >= e.sea_level());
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

#[test]
fn a_small_part_of_the_sea_that_new_land_cuts_off_becomes_land() {
    let mut map = coast_ground();
    let e = Elevation::default();
    map.begin_stroke();
    // A bar of land in front of a bay of 6 by 10 texels. The sea of the face
    // stays on the other side of the bar.
    set_block(&mut map, 0, block(8, 40, 10, 52), 10.0);
    set_block(&mut map, 0, block(10, 40, 16, 41), 10.0);
    set_block(&mut map, 0, block(10, 51, 16, 52), 10.0);
    map.fill_coast_holes();
    assert!(u32::from(map.get(0, 12, 46)) >= e.sea_level());
    assert_eq!(map.get(0, 4, 46), e.level(-100.0));
    assert!(map.end_stroke());
    assert!(map.undo());
    assert!(all_levels(&map) == all_levels(&coast_ground()));
}

#[test]
fn an_inlet_of_a_river_that_ends_in_a_pit_goes_on_to_the_sea() {
    for kind in [InletKind::Ria, InletKind::Fjord] {
        // The sea is a pit of a few texels at the end of the river, and the
        // open sea is a few texels away.
        let mut map = valley();
        let n = map.face_size();
        let sea = Elevation::default().sea_level() as u16;
        let channels = map.channels().unwrap().clone();
        let lines = match kind {
            InletKind::Fjord => channels.straight_lines(),
            _ => channels.lines(),
        };
        let ends = lines
            .curves()
            .iter()
            .filter(|c| c.levels[2] < f64::from(sea));
        let end = ends
            .max_by(|a, b| a.areas[2].total_cmp(&b.areas[2]))
            .unwrap();
        let (face, x, y) = map.texel_of(end.points[2]);
        assert_eq!(face, 0);
        for v in y - 3..=y + 3 {
            for u in x - 3..=x + 3 {
                if u.abs_diff(x) > 1 || v.abs_diff(y) > 1 {
                    map.set(0, u, v, sea + 20);
                } else {
                    map.set(0, u, v, sea - 1);
                }
            }
        }
        let joined = |map: &Heightmap| {
            let mut seen = vec![false; n * n];
            let mut way = vec![(x, y)];
            seen[y * n + x] = true;
            let mut count = 0;
            while let Some((u, v)) = way.pop() {
                count += 1;
                for (a, b) in [(u + 1, v), (u - 1, v), (u, v + 1), (u, v - 1)] {
                    let inside = a > 0 && b > 0 && a < n - 1 && b < n - 1;
                    if inside && !seen[b * n + a] && map.get(0, a as i64, b as i64) < sea {
                        seen[b * n + a] = true;
                        way.push((a, b));
                    }
                }
            }
            count
        };
        assert_eq!(joined(&map), 9);
        let stamp = Stamp {
            center: end.points[2],
            strength: 0.03,
            lower: 0.0,
            ..inlet_stamp(kind, 0.0, 0.2)
        };
        map.stamp(&stamp);
        assert!(joined(&map) > 256, "{kind:?}: {}", joined(&map));
    }
}

#[test]
fn a_river_has_one_chance_of_an_inlet_along_its_course() {
    let map = valley();
    let channels = map.channels().unwrap();
    let curves = channels.lines().curves();
    let mut joints = 0;
    for a in curves {
        // The next curve starts where this one ends.
        let next = curves.iter().find(|b| {
            let gap = add(b.points[0], scale(a.points[2], -1.0));
            dot(gap, gap) < 1e-20
        });
        if let Some(next) = next {
            assert_eq!(a.chance, next.chance);
            joints += 1;
        }
    }
    assert!(joints > 10, "{joints}");
}
