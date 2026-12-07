//! The area that the pen paints for a brush mode, as the Polygon brush paints
//! a polygon. Each stroke paints a band, and the band joins the area or cuts
//! into it.

use super::line::DEFAULT_SMOOTHING;
use super::math::{V3, scale};
use super::polygon::{MIN_AREA, dirs, overlay, signed_area};
use super::snap::PathVertex;
use super::sweep::{MIN_PRESSURE, inside_rings, sweep};

/// The brush radius of the band in the units of `sweep`. The band is as
/// wide on the ground as the brush.
const BAND_POINTS: f32 = 60.0;

/// The rings of an area, with the inside on the left.
pub type Rings = Vec<Vec<PathVertex>>;

/// The band that a brush of `radius` radians covers along the points of a
/// stroke. Each point has its place and its pressure, from 0 to 1. The band
/// fills the loops of the stroke, so it has no holes.
pub fn band(points: &[(V3, f64)], radius: f64) -> Rings {
    let Some(&(first, _)) = points.first() else {
        return Vec::new();
    };
    let samples: Vec<V3> = points.iter().map(|p| p.0).collect();
    let pressure: Vec<f32> = (points.iter())
        .map(|p| (p.1 as f32).clamp(MIN_PRESSURE, 1.0))
        .collect();
    let per_radian = f64::from(BAND_POINTS) / radius.max(1e-9);
    let Some(sweep) = sweep(
        &samples,
        &pressure,
        BAND_POINTS,
        per_radian,
        DEFAULT_SMOOTHING,
    ) else {
        return Vec::new();
    };
    // The middle of a loop is a hole of the sweep, with the inside on the
    // right of its ring.
    let outer: Rings = (sweep.rings.into_iter())
        .filter(|r| signed_area(&dirs(r)) > 0.0)
        .collect();
    let reference = scale(first, -1.0);
    filled(&outer, reference, min_area(radius))
}

/// The smallest area of a ring of a band of a brush of `radius` radians.
fn min_area(radius: f64) -> f64 {
    MIN_AREA * (radius / f64::from(BAND_POINTS)).powi(2)
}

/// A point is inside at least one of the rings.
fn inside_any(rings: &[Vec<V3>], p: V3, reference: V3) -> bool {
    rings
        .iter()
        .any(|r| inside_rings(std::slice::from_ref(r), p, reference))
}

/// The outer rings of an area with the inside on the left: the rings that
/// are not holes.
fn outer_rings(rings: &[Vec<PathVertex>]) -> Rings {
    (rings.iter())
        .filter(|r| signed_area(&dirs(r)) > 0.0)
        .cloned()
        .collect()
}

/// The area inside any of the rings, with no holes. A ring inside another
/// one joins it.
fn filled(rings: &[Vec<PathVertex>], reference: V3, min_area: f64) -> Rings {
    if rings.len() < 2 {
        return rings.to_vec();
    }
    let all: Vec<Vec<V3>> = rings.iter().map(|r| dirs(r)).collect();
    let joined = overlay(rings, |p| inside_any(&all, p, reference));
    let joined: Rings = joined
        .into_iter()
        .filter(|r| signed_area(&dirs(r)).abs() > min_area)
        .collect();
    outer_rings(&joined)
}

/// The area with the band of a brush of `radius` radians joined to it, or
/// with the band cut out of it. `anchor` is in the area or near it. Add
/// fills each gap that the band closes, so a hole of the area comes only
/// from Subtract.
pub fn combine(
    area: &[Vec<PathVertex>],
    (band, radius): (&[Vec<PathVertex>], f64),
    subtract: bool,
    anchor: V3,
) -> Rings {
    if band.is_empty() {
        return area.to_vec();
    }
    if area.is_empty() {
        return if subtract { Vec::new() } else { band.to_vec() };
    }
    let (a, b): (Vec<Vec<V3>>, Vec<Vec<V3>>) = (
        area.iter().map(|r| dirs(r)).collect(),
        band.iter().map(|r| dirs(r)).collect(),
    );
    // An area does not reach the far side of the world.
    let reference = scale(anchor, -1.0);
    let min_area = min_area(radius);
    let mut paths = area.to_vec();
    paths.extend(band.iter().cloned());
    let keep = |r: &Vec<PathVertex>| signed_area(&dirs(r)).abs() > min_area;
    let inside = |p: V3| {
        (
            inside_rings(&a, p, reference),
            inside_rings(&b, p, reference),
        )
    };
    if subtract {
        let cut = overlay(&paths, |p| matches!(inside(p), (true, false)));
        return cut.into_iter().filter(keep).collect();
    }
    let joined: Rings = overlay(&paths, |p| {
        let (x, y) = inside(p);
        x || y
    })
    .into_iter()
    .filter(keep)
    .collect();
    // The holes of the area before the band stay where the band does not
    // cover them. Each other gap fills.
    let holes: Rings = (area.iter())
        .filter(|r| signed_area(&dirs(r)) < 0.0)
        .cloned()
        .collect();
    let outer = outer_rings(&joined);
    if holes.is_empty() {
        return filled(&outer, reference, min_area);
    }
    let (o, h): (Vec<Vec<V3>>, Vec<Vec<V3>>) = (
        outer.iter().map(|r| dirs(r)).collect(),
        holes.iter().map(|r| dirs(r)).collect(),
    );
    let mut paths = joined.clone();
    paths.extend(holes.iter().cloned());
    overlay(&paths, |p| {
        let (x, y) = inside(p);
        inside_any(&o, p, reference) && (x || y || !inside_any(&h, p, reference))
    })
    .into_iter()
    .filter(keep)
    .collect()
}

/// The rings of an area as directions, for `MountainArea`.
pub fn ring_dirs(rings: &[Vec<PathVertex>]) -> Vec<Vec<V3>> {
    rings.iter().map(|r| dirs(r)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::globe::math::lonlat_to_dir;

    const KM: f64 = 6371.0;

    /// The points of a stroke along the equator, from `from` to `to`
    /// degrees.
    fn stroke(from: f64, to: f64) -> Vec<(V3, f64)> {
        let steps = ((to - from).abs() * 4.0).ceil() as usize;
        (0..=steps)
            .map(|k| {
                let lon = from + (to - from) * k as f64 / steps as f64;
                (lonlat_to_dir(lon, 0.0), 1.0)
            })
            .collect()
    }

    const RADIUS: f64 = 150.0 / KM;

    fn inside_area(rings: &[Vec<PathVertex>], p: V3, reference: V3) -> bool {
        inside_rings(&ring_dirs(rings), p, reference)
    }

    #[test]
    fn the_band_holds_each_point_within_the_radius() {
        let band = band(&stroke(0.0, 8.0), RADIUS);
        assert!(!band.is_empty());
        let reference = lonlat_to_dir(180.0, 0.0);
        let r = RADIUS.to_degrees();
        assert!(inside_area(&band, lonlat_to_dir(4.0, 0.9 * r), reference));
        assert!(inside_area(
            &band,
            lonlat_to_dir(8.0 + 0.9 * r, 0.0),
            reference
        ));
        assert!(!inside_area(&band, lonlat_to_dir(4.0, 1.2 * r), reference));
        // A light pen paints a narrower band.
        let light: Vec<(V3, f64)> = stroke(0.0, 8.0)
            .into_iter()
            .map(|(p, _)| (p, 0.3))
            .collect();
        let narrow = super::band(&light, RADIUS);
        assert!(!inside_area(
            &narrow,
            lonlat_to_dir(4.0, 0.6 * r),
            reference
        ));
    }

    /// The points of a scribble of straight segments that crosses itself
    /// many times, about `size` degrees wide, around `center` degrees of
    /// longitude.
    fn scribble(center: f64, size: f64) -> Vec<(V3, f64)> {
        let corners = [
            (0.0, 0.0),
            (1.0, 0.9),
            (0.1, 0.8),
            (0.9, 0.0),
            (0.5, 1.0),
            (0.2, 0.1),
            (1.0, 0.5),
            (0.0, 0.4),
            (0.8, 1.0),
            (0.6, 0.0),
            (0.0, 1.0),
        ];
        let place = |(x, y): (f64, f64)| (center + size * (x - 0.5), size * (y - 0.5));
        let mut out = Vec::new();
        for w in corners.windows(2) {
            let (a, b) = (place(w[0]), place(w[1]));
            for k in 0..12 {
                let t = f64::from(k) / 12.0;
                let (lon, lat) = (a.0 + t * (b.0 - a.0), a.1 + t * (b.1 - a.1));
                out.push((lonlat_to_dir(lon, lat), 1.0));
            }
        }
        out
    }

    #[test]
    fn a_scribble_and_a_stroke_over_it_give_one_ring_with_no_holes() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let reference = lonlat_to_dir(180.0, 0.0);
        let radius = 30.0 / KM;
        let first = scribble(0.0, 8.0);
        let band = band(&first, radius);
        assert_eq!(band.len(), 1);
        let second = scribble(1.0, 7.0);
        let mut area = combine(&[], (&band, radius), false, anchor);
        area = combine(
            &area,
            (&super::band(&second, radius), radius),
            false,
            anchor,
        );
        assert_eq!(area.len(), 1);
        assert!(area.iter().all(|r| signed_area(&dirs(r)) > 0.0));
        for &(p, _) in first.iter().chain(&second) {
            assert!(inside_area(&area, p, reference));
        }
        // A hole comes from Subtract, and it stays through a later Add.
        let cut = super::band(&[(lonlat_to_dir(0.0, 0.0), 1.0)], radius);
        let holed = combine(&area, (&cut, radius), true, anchor);
        assert_eq!(holed.len(), 2);
        assert!(!inside_area(&holed, lonlat_to_dir(0.0, 0.0), reference));
        let more = super::band(&stroke(3.0, 8.0), radius);
        let grown = combine(&holed, (&more, radius), false, anchor);
        assert!(!inside_area(&grown, lonlat_to_dir(0.0, 0.0), reference));
        assert!(inside_area(&grown, lonlat_to_dir(7.0, 0.0), reference));
    }

    #[test]
    fn add_joins_the_band_and_subtract_cuts_it_out() {
        let anchor = lonlat_to_dir(0.0, 0.0);
        let reference = lonlat_to_dir(180.0, 0.0);
        let first = combine(
            &[],
            (&band(&stroke(0.0, 6.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        let more = combine(
            &first,
            (&band(&stroke(5.0, 12.0), RADIUS), RADIUS),
            false,
            anchor,
        );
        for lon in [1.0, 6.0, 11.0] {
            assert!(
                inside_area(&more, lonlat_to_dir(lon, 0.0), reference),
                "{lon}"
            );
        }
        let cut = combine(
            &more,
            (&band(&stroke(9.0, 14.0), RADIUS), RADIUS),
            true,
            anchor,
        );
        assert!(inside_area(&cut, lonlat_to_dir(3.0, 0.0), reference));
        assert!(!inside_area(&cut, lonlat_to_dir(11.0, 0.0), reference));
        // Subtract with no area leaves no area, and a cut over the whole
        // area leaves nothing.
        assert!(
            combine(
                &[],
                (&band(&stroke(0.0, 6.0), RADIUS), RADIUS),
                true,
                anchor
            )
            .is_empty()
        );
        let all = combine(
            &first,
            (&band(&stroke(-4.0, 10.0), 2.0 * RADIUS), 2.0 * RADIUS),
            true,
            anchor,
        );
        assert!(all.is_empty());
    }
}
