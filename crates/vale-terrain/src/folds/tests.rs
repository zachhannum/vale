use super::*;
use crate::cube::face_of;
use crate::math::{cross, dot};

const N: usize = 1024;
const RADIUS: f64 = 24.0;
const TEXEL: f64 = FRAC_PI_2 / N as f64;

fn spec() -> FoldsSpec {
    FoldsSpec {
        radius: RADIUS * TEXEL,
        intensity: FOLDS_INTENSITY,
        length: FOLDS_LENGTH,
        skew: 0.3,
        height_m: FOLDS_HEIGHT_M,
        fold_m: FOLDS_FOLD_M,
        erosion: FOLDS_EROSION,
        seed: 5,
        limits: Limits::default(),
        rain: Rain::default(),
        channel: ChannelShape::default(),
    }
}

fn plain() -> Heightmap {
    let mut map = Heightmap::with_tile_size(N, 64, 0);
    map.fill(map.elevation().level(400.0));
    map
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
        assert!(other.rock().equal(first.rock()));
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
    assert!(stroke.rock().equal(stepped.rock()));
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
            assert!(map.rock().layer(p, 400.0).is_some(), "{k} at {p:?}");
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
    assert!(!map.rock().is_empty());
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
    let first = map.rock().clone();
    let mut bare = map.snapshot();
    bare.set_rock(RockMap::default());
    let second = FoldsSpec { seed: 9, ..spec() };
    let beside = normalize([1.0, 0.0, 1.2 * RADIUS * TEXEL]);
    paint(&mut map, second, &line(beside, 3.0), 3);
    paint(&mut bare, second, &line(beside, 3.0), 3);
    assert!(!map.rock().equal(&first));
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
        assert!(stroke.rock().is_empty());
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
