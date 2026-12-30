//! The tests of the ocean ridge and the range lines.

use super::*;

/// Lays a ridge with no crack near the stroke between two places, each
/// in degrees of longitude and latitude.
fn lay_ridge(map: &mut Heightmap, from: (f64, f64), to: (f64, f64)) {
    let spec = Ridge {
        radius: 0.1,
        crest: 50000,
        segment: 50.0,
        offset: 0.03,
        spread: 12.5 / 6371.0,
        magma: 0.0,
        world_km: 6371.0,
        seed: 7,
        limits: Limits::default(),
        hills: 1.0,
        fit: false,
        scale: 1.0,
        length: 1.0,
        warp: 0.0,
    };
    let mut line = RidgeLine::new(spec, map.face_size(), map.elevation());
    map.begin_stroke();
    for i in 0..=20 {
        let k = f64::from(i) / 20.0;
        let (lon, lat) = (from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
        let before = line.len();
        line.push(lonlat_to_dir(lon, lat), 1.0);
        map.ridge(&line.plan(before));
    }
    map.end_stroke();
}

#[test]
fn a_ridge_leaves_no_seam_at_a_face_edge() {
    let n = 256;
    let mut map = smooth_ground(n);
    let before = all_levels(&map);
    // Face 0 and face 2 meet at longitude 45.
    lay_ridge(&mut map, (37.0, -6.0), (53.0, 10.0));
    let after = all_levels(&map);
    // A texel is wider than a trough, so a trace on the edge can make a
    // large jump at one line. The sum of the jumps over many lines shows
    // a seam.
    let (mut edge, mut inside) = (0, 0);
    for m in (118..150).step_by(4) {
        // The texels at the edge, on each face.
        let changed = [(m + 1) * n - 1, (2 * n + n - 1) * n + m].map(|i| after[i] != before[i]);
        assert!(changed[0] && changed[1], "{m}");
        let (e, i) = seam_jumps(&map, 0, m);
        (edge, inside) = (edge + e, inside + i);
    }
    assert!(2 * edge <= 3 * inside, "{edge} {inside}");
}

#[test]
fn a_ridge_leaves_no_seam_at_a_cube_corner() {
    let n = 256;
    let mut map = smooth_ground(n);
    // Faces 0, 2, and 4 meet at longitude 45 and latitude 35.264. A
    // texel is wider than a trough, so a trace that crosses the edge
    // can make a large jump at one line. The mean of the jumps over
    // many lines shows a seam.
    lay_ridge(&mut map, (38.0, 29.0), (52.0, 41.0));
    for face in [0, 2, 4] {
        let (mut edge, mut inside) = (0, 0);
        for m in 232..252 {
            let (e, i) = seam_jumps(&map, face, m);
            (edge, inside) = (edge + e, inside + i);
        }
        assert!(2 * edge <= 3 * inside, "face {face}: {edge} {inside}");
    }
}

#[test]
fn a_range_stamp_changes_nothing() {
    let mut map = smooth_ground(64);
    let before = all_levels(&map);
    map.begin_stroke();
    let stamp = Stamp {
        mode: Mode::Range,
        ..raise(lonlat_to_dir(10.0, 10.0), 0.2)
    };
    assert_eq!(map.stamp(&stamp), 0);
    assert!(!map.end_stroke());
    assert!(all_levels(&map) == before);
}

/// The line of a range between two places, each in degrees of
/// longitude and latitude.
fn range_line(n: usize, from: (f64, f64), to: (f64, f64)) -> RangeLine {
    let spec = RangeSpec {
        radius: 0.1,
        height: 20000.0,
        spacing: 0.04,
        uniformity: 0.0,
        seed: 7,
        limits: Limits::default(),
    };
    let mut line = RangeLine::new(spec, n);
    for i in 0..=20 {
        let k = f64::from(i) / 20.0;
        let (lon, lat) = (from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
        line.push(lonlat_to_dir(lon, lat), 1.0);
    }
    line
}

/// Lays a range near the stroke between two places, one plan for each
/// point.
fn lay_range(map: &mut Heightmap, from: (f64, f64), to: (f64, f64)) {
    let spec = range_line(map.face_size(), from, to).spec();
    let mut line = RangeLine::new(spec, map.face_size());
    map.begin_stroke();
    for i in 0..=20 {
        let k = f64::from(i) / 20.0;
        let (lon, lat) = (from.0 + (to.0 - from.0) * k, from.1 + (to.1 - from.1) * k);
        let before = line.len();
        line.push(lonlat_to_dir(lon, lat), 1.0);
        map.range(&line.plan(before));
    }
    map.end_stroke();
}

#[test]
fn a_range_leaves_no_seam_at_a_face_edge() {
    let n = 256;
    let mut map = smooth_ground(n);
    let before = all_levels(&map);
    // Face 0 and face 2 meet at longitude 45.
    lay_range(&mut map, (37.0, -6.0), (53.0, 10.0));
    let after = all_levels(&map);
    for m in (118..150).step_by(4) {
        // The texels at the edge, on each face.
        let changed = [(m + 1) * n - 1, (2 * n + n - 1) * n + m].map(|i| after[i] != before[i]);
        assert!(changed[0] && changed[1], "{m}");
        assert_no_seam(&map, 0, m);
    }
}

#[test]
fn a_range_leaves_no_seam_at_a_cube_corner() {
    let n = 256;
    let mut map = smooth_ground(n);
    // Faces 0, 2, and 4 meet at longitude 45 and latitude 35.264.
    lay_range(&mut map, (38.0, 29.0), (52.0, 41.0));
    for face in [0, 2, 4] {
        for m in [236, 243, 249] {
            assert_no_seam(&map, face, m);
        }
    }
}

#[test]
fn a_range_plan_twice_changes_nothing() {
    let n = 128;
    let mut map = smooth_ground(n);
    let line = range_line(n, (-10.0, 0.0), (10.0, 5.0));
    map.begin_stroke();
    let plan = line.plan(0);
    assert!(map.range(&plan) > 100);
    let once = all_levels(&map);
    assert_eq!(map.range(&plan), 0);
    assert!(all_levels(&map) == once);
    map.end_stroke();
}
