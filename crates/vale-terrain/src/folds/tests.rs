use super::*;
use crate::cube::{Elevation, face_of};
use crate::math::{cross, dot};
use crate::rock::RockLayer;

const N: usize = 1024;
const RADIUS: f64 = 24.0;
const TEXEL: f64 = FRAC_PI_2 / N as f64;

fn spec() -> FoldsSpec {
    FoldsSpec {
        radius: RADIUS * TEXEL,
        intensity: FOLDS_INTENSITY,
        length: FOLDS_LENGTH,
        skew: 0.3,
        asymmetry: FOLDS_ASYMMETRY,
        height_m: FOLDS_HEIGHT_M,
        fold_m: FOLDS_FOLD_M,
        erosion: FOLDS_EROSION,
        taper: Taper::ROUND,
        rock: RockSet::default(),
        seed: 5,
        limits: Limits::default(),
        rain: Rain::default(),
        channel: ChannelShape::default(),
    }
}

/// Ends of `length` radii, with a curve for the width and one for the height.
fn ends(length: f64) -> Taper {
    Taper {
        length,
        width: TaperCurve::new(&[[0.0, 0.1], [0.5, 0.4]]),
        height: TaperCurve::new(&[[0.0, 0.0], [0.3, 0.5]]),
    }
}

fn plain() -> Heightmap {
    let mut map = Heightmap::new(N, 0);
    map.fill(map.elevation().level(400.0));
    map.set_rock_detail(Some(1));
    map
}

fn plain_level() -> u16 {
    Elevation::default().level(400.0)
}

fn rock_of(map: &Heightmap) -> &RockMap {
    map.rock().expect("the rock layers are on")
}

/// A curved line around a direction, `length` radii long.
fn line(center: V3, length: f64) -> Vec<V3> {
    let east = normalize(cross([0.0, 0.0, 1.0], center));
    let north = cross(center, east);
    let count = (length * 12.0) as usize;
    (0..=count)
        .map(|k| {
            let t = (k as f64 / count as f64 - 0.5) * length;
            let (x, y) = (t * spec().radius, 0.4 * (t * 1.3).sin() * spec().radius);
            normalize(add(center, add(scale(east, x), scale(north, y))))
        })
        .collect()
}

/// Paints a line on the map, with steps after each `batch` points.
fn paint(map: &mut Heightmap, spec: FoldsSpec, line: &[V3], batch: usize) {
    let mut stroke = FoldsStroke::new(spec, map.snapshot(), CoarseHeights::new(map));
    let mut run = |stroke: &mut FoldsStroke| {
        while let Some(parts) = stroke.step() {
            for (face, rect, levels) in parts {
                map.store_rect(face, rect, &levels);
            }
        }
    };
    for points in line.chunks(batch) {
        points.iter().for_each(|&p| stroke.push(p));
        run(&mut stroke);
    }
    assert!(!stroke.done());
    stroke.end();
    run(&mut stroke);
    assert!(stroke.done());
    assert!((0..FACES).all(|face| face_levels(map, face) == face_levels(&stroke.ground, face)));
    map.set_rock(stroke.rock());
}

fn face_levels(map: &Heightmap, face: usize) -> Vec<u16> {
    let mut levels = Vec::new();
    let all = TexelRect {
        x0: 0,
        y0: 0,
        x1: N,
        y1: N,
    };
    map.read_rect(face, all, &mut levels);
    levels
}

fn levels(map: &Heightmap) -> Vec<u16> {
    (0..FACES).flat_map(|face| face_levels(map, face)).collect()
}

const MIDDLE: V3 = [1.0, 0.0, 0.0];

#[test]
fn equal_strokes_are_equal_in_all_batches_and_threads() {
    let line = line(MIDDLE, 4.0);
    let painted = |batch: usize| {
        let mut map = plain();
        paint(&mut map, spec(), &line, batch);
        map
    };
    let first = painted(1);
    // A task of a pair has a share of the threads.
    let mut others = par::tasks(2, |k| painted([7, line.len()][k]));
    others.push(painted(1));
    for other in others {
        assert!(levels(&other) == levels(&first));
        assert!(other.rock() == first.rock());
    }
    assert!(levels(&first) != levels(&plain()));
}

#[test]
fn the_canvas_shows_the_belt_at_the_pen_and_ends_as_the_steps_do() {
    let line = line(MIDDLE, 4.0);
    let mut stepped = plain();
    paint(&mut stepped, spec(), &line, 1);

    let mut canvas = plain();
    let mut stroke = FoldsStroke::new(spec(), canvas.snapshot(), CoarseHeights::new(&canvas));
    let mut show = |stroke: &mut FoldsStroke| {
        while let Some(parts) = stroke.step_live() {
            for (face, rect, levels) in parts {
                canvas.store_rect(face, rect, &levels);
            }
        }
        levels(&canvas)
    };
    let half = line.len() / 2;
    line[..half].iter().for_each(|&p| stroke.push(p));
    let first = show(&mut stroke);
    let behind = levels(&stroke.ground);
    assert!(first.iter().zip(&behind).all(|(a, b)| a >= b));
    assert!(first != behind);
    line[half..].iter().for_each(|&p| stroke.push(p));
    stroke.end();
    let last = show(&mut stroke);
    assert!(stroke.done());
    assert!(last == levels(&stepped));
    assert!(stroke.rock().as_ref() == stepped.rock());
}

#[test]
fn a_curve_goes_through_its_points_and_not_past_them() {
    let points = [[0.0, 0.2], [0.3, 0.8], [0.6, 0.1]];
    let curve = TaperCurve::new(&points);
    for [x, y] in points.into_iter().chain([[1.0, 1.0]]) {
        assert!((curve.at(x) - y).abs() < 1e-9, "{x}");
    }
    let all = (0..=1000).map(|k| curve.at(f64::from(k) / 1000.0));
    let (low, high) = all.fold((1.0f64, 0.0f64), |(low, high), y| (low.min(y), high.max(y)));
    assert!(low >= 0.1 - 1e-9 && high <= 1.0 + 1e-9);
}

#[test]
fn a_curve_adds_moves_and_removes_points() {
    let mut curve = TaperCurve::new(&[[0.0, 0.0]]);
    assert_eq!(curve.add(0.5), Some(1));
    assert_eq!(curve.points(), [[0.0, 0.0], [0.5, 0.5]]);
    // A point does not pass the points beside it, and the tip stays.
    curve.move_to(1, [2.0, 2.0]);
    assert_eq!(curve.points()[1], [1.0 - POINT_GAP, 1.0]);
    curve.move_to(0, [0.4, 0.2]);
    assert_eq!(curve.points()[0], [0.0, 0.2]);
    curve.remove(1);
    curve.remove(0);
    assert_eq!(curve, TaperCurve::new(&[[0.0, 0.2]]));
    let added = (1..20).filter_map(|k| curve.add(f64::from(k) / 20.0));
    assert_eq!(added.count(), MOST_POINTS - 2);
}

#[test]
fn equal_strokes_with_a_taper_are_equal_in_all_batches() {
    let spec = FoldsSpec {
        taper: ends(2.5),
        ..spec()
    };
    // The two fades are 5 radii long. The first line is shorter, the second
    // line is a little longer, and the steps of the third line start before
    // the pen goes up.
    for length in [3.0, 5.3, 8.0] {
        let line = line(MIDDLE, length);
        let painted = par::tasks(3, |k| {
            let mut map = plain();
            paint(&mut map, spec, &line, [1, 7, line.len()][k]);
            map
        });
        for other in &painted[1..] {
            assert!(levels(other) == levels(&painted[0]), "{length}");
            assert!(other.rock() == painted[0].rock(), "{length}");
        }
    }
}

#[test]
fn a_taper_changes_only_the_ends_of_a_long_belt() {
    // With no erosion, the ground has only the folds.
    let painted = |taper: Taper| {
        let mut map = plain();
        let spec = FoldsSpec {
            erosion: 0.0,
            taper,
            ..spec()
        };
        paint(&mut map, spec, &line(MIDDLE, 10.0), 5);
        map
    };
    let (round, long) = (painted(Taper::ROUND), painted(ends(4.0)));
    let mut axis = Axis::new(spec().radius / R);
    line(MIDDLE, 10.0).into_iter().for_each(|p| axis.push(p));
    axis.end();
    let length = axis.length();
    let equal = |from: f64, to: f64| {
        let points = axis.points_in(axis.len(), 1, from, to);
        assert!(!points.is_empty());
        (points.into_iter())
            .map(|p| texel_at(N, p))
            .all(|(face, x, y)| {
                let at = |map: &Heightmap| map.get(face, x as i64, y as i64);
                at(&round) == at(&long)
            })
    };
    assert!(equal(4.5 * R, length - 4.5 * R));
    assert!(!equal(0.0, 3.0 * R));
    assert!(!equal(length - 3.0 * R, length));
}

#[test]
fn a_stroke_across_a_face_edge_has_no_gap() {
    let edge = normalize([1.0, 1.0, 0.0]);
    let line = line(edge, 4.0);
    let mut map = plain();
    paint(&mut map, spec(), &line, 1);
    let mut faces = std::collections::BTreeSet::new();
    let middle = &line[line.len() / 3..line.len() * 2 / 3];
    for pair in middle.windows(2) {
        let left = normalize(cross(pair[0], pair[1]));
        for k in -8..=8 {
            let p = normalize(add(pair[0], scale(left, f64::from(k) * TEXEL)));
            faces.insert(face_of(p).0);
            assert!(!rock_of(&map).pieces_at(p).is_empty(), "{k} at {p:?}");
        }
    }
    assert_eq!(faces.len(), 2);
}

#[test]
fn a_height_of_zero_changes_only_the_rock() {
    let mut map = plain();
    let flat = FoldsSpec {
        height_m: 0.0,
        fold_m: 0.0,
        ..spec()
    };
    paint(&mut map, flat, &line(MIDDLE, 3.0), 3);
    assert!(levels(&map) == levels(&plain()));
    assert!(!rock_of(&map).is_empty());
}

#[test]
fn the_sign_of_the_asymmetry_sets_the_high_side() {
    let line = line(MIDDLE, 3.0);
    let left = normalize(cross(line[0], line[line.len() - 1]));
    // The sum of the ground on the left less the sum on the right.
    let lean = |asymmetry: f64| {
        let mut map = plain();
        let spec = FoldsSpec {
            asymmetry,
            erosion: 0.0,
            ..spec()
        };
        paint(&mut map, spec, &line, 3);
        let mut lean = 0;
        for y in 300..700 {
            for x in 300..700 {
                let up = i64::from(map.get(0, x, y)) - i64::from(plain_level());
                let dir = map.texel_dir(0, x as usize, y as usize);
                lean += up * if dot(dir, left) > 0.0 { 1 } else { -1 };
            }
        }
        lean
    };
    assert!(lean(1.0) < 0);
    assert!(lean(-1.0) > 0);
}

#[test]
fn a_stroke_stays_in_its_limits() {
    let elevation = plain().elevation();
    let limits = Limits {
        floor: elevation.level(390.0),
        ceiling: elevation.level(600.0),
    };
    let mut map = plain();
    paint(
        &mut map,
        FoldsSpec { limits, ..spec() },
        &line(MIDDLE, 3.0),
        3,
    );
    let after = levels(&map);
    assert!(after != levels(&plain()));
    assert!(after.iter().all(|&level| limits.holds(f64::from(level))));

    // Ground outside the limits stays.
    let limits = Limits {
        floor: elevation.level(500.0),
        ceiling: elevation.level(900.0),
    };
    let mut map = plain();
    paint(
        &mut map,
        FoldsSpec { limits, ..spec() },
        &line(MIDDLE, 3.0),
        3,
    );
    assert!(levels(&map) == levels(&plain()));
}

#[test]
fn a_second_stroke_reads_the_rock_of_the_first() {
    let mut map = plain();
    paint(&mut map, spec(), &line(MIDDLE, 3.0), 3);
    let first = rock_of(&map).clone();
    let mut bare = map.snapshot();
    bare.clear_rock();
    let second = FoldsSpec { seed: 9, ..spec() };
    let beside = normalize([1.0, 0.0, 1.2 * RADIUS * TEXEL]);
    paint(&mut map, second, &line(beside, 3.0), 3);
    paint(&mut bare, second, &line(beside, 3.0), 3);
    assert!(*rock_of(&map) != first);
    assert!(levels(&map) != levels(&bare));
}

#[test]
fn a_stroke_with_one_point_or_none_does_nothing() {
    for points in [&[][..], &[MIDDLE][..], &[MIDDLE, MIDDLE][..]] {
        let map = plain();
        let mut stroke = FoldsStroke::new(spec(), map.snapshot(), CoarseHeights::new(&map));
        points.iter().for_each(|&p| stroke.push(p));
        assert!(stroke.step_live().is_none());
        stroke.end();
        assert!(stroke.step_live().is_none() && stroke.done());
        assert!(stroke.rock().unwrap().is_empty());
    }
}

#[test]
fn the_sides_of_the_axis_have_other_signs() {
    let mut axis = Axis::new(spec().radius / R);
    let line = line(MIDDLE, 2.0);
    line.iter().for_each(|&p| axis.push(p));
    axis.end();
    let pieces: Vec<usize> = (0..axis.len() - 1).collect();
    let left = normalize(cross(line[0], line[line.len() - 1]));
    for side in [1.0, -1.0] {
        let p = normalize(add(MIDDLE, scale(left, side * 0.5 * spec().radius)));
        assert!(axis.place(&pieces, p).d * side > 0.0);
        assert!(dot(p, left) * side > 0.0);
    }
}

#[test]
fn the_folds_stay_when_the_stroke_gets_longer() {
    // With no erosion, the ground has only the folds.
    let spec = FoldsSpec {
        erosion: 0.0,
        ..spec()
    };
    let long = line(MIDDLE, 7.0);
    let painted = |points: &[V3]| {
        let mut map = plain();
        paint(&mut map, spec, points, 5);
        map
    };
    let (short, long) = (painted(&long[..long.len() * 5 / 7]), painted(&long));
    // The end of the short belt fades, so only the places before it are equal.
    let mut axis = Axis::new(spec.radius / R);
    line(MIDDLE, 7.0).into_iter().for_each(|p| axis.push(p));
    axis.end();
    let mut folded = 0;
    for p in axis.points_in(axis.len(), 1, 0.0, 2.5 * R) {
        let (face, a, b) = texel_at(N, p);
        let at = |map: &Heightmap| map.get(face, a as i64, b as i64);
        assert_eq!(at(&short), at(&long));
        assert_eq!(rock_of(&short).pieces_at(p), rock_of(&long).pieces_at(p));
        folded += usize::from(at(&long) != at(&plain()));
    }
    assert!(folded > 0);
}

#[test]
fn one_undo_step_puts_back_the_ground_and_the_rock() {
    let mut map = plain();
    map.begin_stroke_with(crate::Mode::Folds.rock_rule(), 1, 0.0);
    paint(&mut map, spec(), &line(MIDDLE, 3.0), 3);
    let (ground, rock) = (levels(&map), rock_of(&map).clone());
    assert!(map.end_stroke());
    assert!(*rock_of(&map) == rock);
    assert!(map.undo());
    assert!(levels(&map) == levels(&plain()) && rock_of(&map).is_empty());
    assert!(map.redo());
    assert!(levels(&map) == ground && *rock_of(&map) == rock);
}

#[test]
fn a_layer_with_no_rock_layers_gets_the_same_ground() {
    let mut on = plain();
    let mut off = plain();
    off.set_rock_detail(None);
    paint(&mut on, spec(), &line(MIDDLE, 3.0), 3);
    paint(&mut off, spec(), &line(MIDDLE, 3.0), 3);
    assert!(off.rock().is_none());
    assert!(levels(&on) == levels(&off));
}

#[test]
fn the_rock_fits_the_ground() {
    let mut map = plain();
    paint(&mut map, spec(), &line(MIDDLE, 3.0), 3);
    paint(
        &mut map,
        FoldsSpec { seed: 8, ..spec() },
        &line(MIDDLE, 2.0),
        3,
    );
    let rock = rock_of(&map);
    let mut cells = 0;
    for y in 300..700 {
        for x in 300..700 {
            let pieces = rock.pieces_at(map.texel_dir(0, x, y));
            if !pieces.is_empty() {
                let sum: u32 = pieces.iter().map(|p| u32::from(p.1)).sum();
                let ground = map.elevation().meters(map.get(0, x as i64, y as i64));
                assert_eq!(sum, ground as u32, "at {x}, {y}");
                cells += 1;
            }
        }
    }
    assert!(cells > 0);
}

/// Layers of 300 m.
fn rock_set(hardness: &[f64]) -> RockSet {
    let layer = |&hardness: &f64| RockLayer {
        thickness_m: 300.0,
        hardness,
    };
    RockSet::new(&hardness.iter().map(layer).collect::<Vec<_>>()).unwrap()
}

/// The hardnesses of the layers at the middle of a belt.
fn hardness_at(map: &Heightmap, dir: V3) -> Vec<f64> {
    let rock = rock_of(map);
    let pieces = rock.pieces_at(dir);
    pieces.iter().map(|p| rock.types()[&p.0]).collect()
}

#[test]
fn two_strokes_with_different_sets_keep_their_own_layers() {
    let mut map = plain();
    let uncut = |rock| FoldsSpec {
        rock,
        erosion: 0.0,
        ..spec()
    };
    let far = normalize([1.0, 0.0, 6.0 * RADIUS * TEXEL]);
    paint(&mut map, uncut(rock_set(&[0.71])), &line(MIDDLE, 3.0), 3);
    let first = rock_of(&map).clone();
    paint(&mut map, uncut(rock_set(&[0.33])), &line(far, 3.0), 3);
    // Cracks and the edge have weak types, so a few places can differ.
    let shares = |map: &Heightmap, middle: V3, hardness: f64| {
        let line = line(middle, 1.5);
        let own = |&&p: &&V3| hardness_at(map, p) == [hardness];
        2 * line.iter().filter(own).count() > line.len()
    };
    assert!(shares(&map, MIDDLE, 0.71) && shares(&map, far, 0.33));
    for p in line(MIDDLE, 3.0) {
        assert_eq!(rock_of(&map).pieces_at(p), first.pieces_at(p));
    }
}

#[test]
fn a_set_leaves_the_list_of_types_with_the_undo_of_its_stroke() {
    let mut map = plain();
    let has = |map: &Heightmap| rock_of(map).types().values().any(|&h| h == 0.71);
    map.begin_stroke_with(crate::Mode::Folds.rock_rule(), 1, 0.0);
    let spec = FoldsSpec {
        rock: rock_set(&[0.71]),
        ..spec()
    };
    paint(&mut map, spec, &line(MIDDLE, 3.0), 3);
    assert!(map.end_stroke() && has(&map));
    assert!(map.undo() && !has(&map));
    assert!(map.redo() && has(&map));
}

#[test]
fn a_set_of_one_layer_fits_the_ground_below_older_layers() {
    let mut map = plain();
    paint(&mut map, spec(), &line(MIDDLE, 3.0), 3);
    let one = FoldsSpec {
        rock: rock_set(&[0.71]),
        seed: 8,
        ..spec()
    };
    paint(&mut map, one, &line(MIDDLE, 3.0), 3);
    for p in line(MIDDLE, 1.5) {
        let pieces = rock_of(&map).pieces_at(p);
        let sum: u32 = pieces.iter().map(|p| u32::from(p.1)).sum();
        let (face, x, y) = texel_at(N, p);
        let ground = map.elevation().meters(map.get(face, x as i64, y as i64));
        assert_eq!(sum, ground as u32);
    }
}
