//! The frame break region of a map frame: the frame shape and the parts of an
//! area near the shape that draw outside it. All geometry is in page
//! millimeters.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};
use kurbo::{Point, Rect};

/// The spaces around the area of a frame break, in millimeters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spacing {
    /// The width of the neatline, or 0 if it is off.
    pub neatline_mm: f64,
    /// The space between the area and the ends of the neatline.
    pub gap_mm: f64,
    /// Half the width of the stroke on the edge of the area. Each kept part
    /// grows by it, so that the stroke draws whole.
    pub coast_mm: f64,
}

/// The longest segment of a round join, in millimeters.
const ARC_STEP_MM: f64 = 0.1;

/// A part with less area than this, in square millimeters, is empty.
const EMPTY_MM2: f64 = 1e-6;

/// The least growth of the gap, in millimeters, so that the edge of the
/// shape under the area is inside the gap.
const MIN_GAP_MM: f64 = 1e-3;

/// A piece of the neatline, in page millimeters.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Line {
    pub points: Vec<Point>,
    /// The piece is a whole ring of the shape.
    pub closed: bool,
}

/// The frame break region of a frame. Each set of rings is even-odd and has
/// no crossings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    /// The shape and the kept parts of the area.
    pub region: Vec<Vec<Point>>,
    /// The part of the region outside the shape.
    pub outside: Vec<Vec<Point>>,
    /// `outside` grown by the gap. The neatline is cut where the edge of
    /// the shape is in it, and an edge label there does not draw.
    pub gap: Vec<Vec<Point>>,
    /// The edge of the shape less the cuts. Each end reaches into its cut,
    /// so that `trim` ends it on the edge of the area.
    pub neatline: Vec<Line>,
    /// Where the neatline does not draw: `gap`, and near each cut, the area
    /// grown by the gap.
    pub trim: Vec<Vec<Point>>,
    /// The box of `region`.
    pub bbox: Rect,
}

type Rings = Vec<Vec<[f64; 2]>>;
type Shapes = Vec<Vec<Vec<[f64; 2]>>>;

/// The frame break region of a shape. `shape` is even-odd rings. Each part is
/// a polygon: an outer ring and its holes. A part that meets the shape is
/// cut at `distance` from the shape. With `whole_features`, a part that is
/// fully within `distance` draws whole, even if it does not meet the shape.
/// Each kept part grows by the coast of `spacing` before the cut.
pub fn region(
    shape: &[Vec<Point>],
    distance: f64,
    parts: &[Vec<Vec<Point>>],
    whole_features: bool,
    spacing: Spacing,
) -> Region {
    let shape = union(&to_rings(shape));
    let shape_flat = flat(&shape);
    let reach = outline(&shape, distance);
    let reach_flat = flat(&reach);
    let reach_box = bbox(&reach_flat);
    let shape_box = bbox(&shape_flat);
    let mut kept: Rings = shape_flat.clone();
    let mut area_rings: Rings = Vec::new();
    for part in parts {
        let p = to_rings(part);
        let b = bbox(&p);
        if !meets(b, reach_box) {
            continue;
        }
        let touches = meets(b, shape_box)
            && area(&p.overlay(&shape_flat, OverlayRule::Intersect, FillRule::EvenOdd)) > EMPTY_MM2;
        let whole = !touches
            && whole_features
            && area(&p.overlay(&reach_flat, OverlayRule::Difference, FillRule::EvenOdd))
                <= EMPTY_MM2;
        if !touches && !whole {
            continue;
        }
        let p = match spacing.coast_mm > 0.0 {
            true => flat(&outline(&union(&p), spacing.coast_mm)),
            false => flat(&union(&p)),
        };
        match touches {
            true => {
                let cut = p.overlay(&reach_flat, OverlayRule::Intersect, FillRule::EvenOdd);
                area_rings.extend(flat(&cut));
                kept.extend(flat(&cut));
            }
            false => {
                area_rings.extend(p.iter().cloned());
                kept.extend(p);
            }
        }
    }
    // The kept parts overlap each other and the shape, so union them.
    let empty: Rings = Vec::new();
    let region = flat(&kept.overlay(&empty, OverlayRule::Union, FillRule::NonZero));
    let outside = region.overlay(&shape_flat, OverlayRule::Difference, FillRule::EvenOdd);
    if area(&outside) <= EMPTY_MM2 {
        return Region {
            bbox: bbox(&region),
            region: to_points(&region),
            ..Default::default()
        };
    }
    let grow_by = spacing.gap_mm.max(MIN_GAP_MM);
    let gap = flat(&outline(&outside, grow_by));
    let (neatline, trim) = match spacing.neatline_mm > 0.0 {
        true => {
            let gap_points = to_points(&gap);
            // Each end reaches far enough into its cut to meet an edge of
            // the area at 30° or more to the edge of the shape.
            let reach = spacing.neatline_mm + spacing.gap_mm;
            let (lines, ends) = cut_edge(&to_points(&shape_flat), &gap_points, reach);
            let half = reach + spacing.neatline_mm;
            let windows: Rings = (ends.iter())
                .map(|p| {
                    let (x0, y0, x1, y1) = (p.x - half, p.y - half, p.x + half, p.y + half);
                    vec![[x0, y0], [x1, y0], [x1, y1], [x0, y1]]
                })
                .collect();
            let near = flat(&outline(&union(&area_rings), grow_by));
            let windows =
                flat(&windows.overlay(&Rings::new(), OverlayRule::Union, FillRule::NonZero));
            let near = near.overlay(&windows, OverlayRule::Intersect, FillRule::EvenOdd);
            let trim = gap.overlay(&flat(&near), OverlayRule::Union, FillRule::EvenOdd);
            (lines, to_points(&flat(&trim)))
        }
        false => (Vec::new(), Vec::new()),
    };
    Region {
        bbox: bbox(&region),
        region: to_points(&region),
        outside: to_points(&flat(&outside)),
        gap: to_points(&gap),
        neatline,
        trim,
    }
}

/// The rings of `shape` less their parts inside the even-odd `gap`. Each
/// piece reaches `reach` farther along its ring into the cut. Also returns
/// the ends of each cut.
fn cut_edge(shape: &[Vec<Point>], gap: &[Vec<Point>], reach: f64) -> (Vec<Line>, Vec<Point>) {
    let edges: Vec<(Point, Point)> = (gap.iter())
        .flat_map(|r| (0..r.len()).map(|i| (r[i], r[(i + 1) % r.len()])))
        .collect();
    let mut lines = Vec::new();
    let mut ends = Vec::new();
    for ring in shape {
        let n = ring.len();
        if n < 2 {
            continue;
        }
        // The distance along the ring at each vertex, and back at the start.
        let mut at = vec![0.0];
        for i in 0..n {
            at.push(at[i] + ring[i].distance(ring[(i + 1) % n]));
        }
        let length = at[n];
        // The cut intervals, by distance along the ring.
        let mut cuts: Vec<(f64, f64)> = Vec::new();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            let seg = Rect::from_points(a, b);
            let mut ts = vec![0.0, 1.0];
            for &(c, d) in &edges {
                if !meets(seg, Rect::from_points(c, d)) {
                    continue;
                }
                if let Some(t) = crossing(a, b, c, d) {
                    ts.push(t);
                }
            }
            ts.sort_by(f64::total_cmp);
            for w in ts.windows(2) {
                let (t0, t1) = (w[0], w[1]);
                if t1 - t0 < 1e-12 || !contains(gap, a.lerp(b, (t0 + t1) / 2.0)) {
                    continue;
                }
                let (s0, s1) = (
                    at[i] + t0 * (at[i + 1] - at[i]),
                    at[i] + t1 * (at[i + 1] - at[i]),
                );
                match cuts.last_mut() {
                    Some(last) if s0 - last.1 < 1e-9 => last.1 = s1,
                    _ => cuts.push((s0, s1)),
                }
            }
        }
        if cuts.is_empty() {
            lines.push(Line {
                points: ring.clone(),
                closed: true,
            });
            continue;
        }
        // A cut over the start of the ring.
        if cuts.len() > 1 && cuts[0].0 < 1e-9 && length - cuts[cuts.len() - 1].1 < 1e-9 {
            let first = cuts.remove(0);
            cuts.last_mut().unwrap().1 = length + first.1;
        }
        if cuts.len() == 1 && cuts[0].1 - cuts[0].0 >= length - 1e-9 {
            continue;
        }
        let point_at = |s: f64| {
            let s = s.rem_euclid(length);
            let i = at.partition_point(|&x| x <= s).clamp(1, n) - 1;
            let span = at[i + 1] - at[i];
            let t = if span > 0.0 { (s - at[i]) / span } else { 0.0 };
            ring[i].lerp(ring[(i + 1) % n], t)
        };
        ends.extend(cuts.iter().flat_map(|&(a, b)| [point_at(a), point_at(b)]));
        let short: Vec<(f64, f64)> = (cuts.iter())
            .map(|&(a, b)| (a + reach, b - reach))
            .filter(|(a, b)| a < b)
            .collect();
        if short.is_empty() {
            lines.push(Line {
                points: ring.clone(),
                closed: true,
            });
            continue;
        }
        for k in 0..short.len() {
            let from = short[k].1;
            let to = match short.get(k + 1) {
                Some(next) => next.0,
                None => short[0].0 + length,
            };
            // The vertices between the two ends, on the unrolled ring.
            let mut points = vec![point_at(from)];
            let turns = [0.0, length, 2.0 * length];
            for turn in turns {
                for (i, &s) in at[..n].iter().enumerate() {
                    let s = s + turn;
                    if s > from && s < to {
                        points.push(ring[i]);
                    }
                }
            }
            points.push(point_at(to));
            lines.push(Line {
                points,
                closed: false,
            });
        }
    }
    (lines, ends)
}

/// Where the segment `a`–`b` crosses the segment `c`–`d`, as a fraction of
/// `a`–`b`.
fn crossing(a: Point, b: Point, c: Point, d: Point) -> Option<f64> {
    let (r, s) = (b - a, d - c);
    let den = r.cross(s);
    if den.abs() < 1e-15 {
        return None;
    }
    let t = (c - a).cross(s) / den;
    let u = (c - a).cross(r) / den;
    ((0.0..=1.0).contains(&t) && (0.0..=1.0).contains(&u)).then_some(t)
}

/// Even-odd `rings` grown by `d`, with round joins.
pub fn grow(rings: &[Vec<Point>], d: f64) -> Vec<Vec<Point>> {
    to_points(&flat(&outline(&union(&to_rings(rings)), d)))
}

/// The union of two sets of even-odd rings.
pub fn union_of(a: &[Vec<Point>], b: &[Vec<Point>]) -> Vec<Vec<Point>> {
    let union = to_rings(a).overlay(&to_rings(b), OverlayRule::Union, FillRule::EvenOdd);
    to_points(&flat(&union))
}

/// The polygons of even-odd `rings`: each outer ring with its holes.
pub fn parts(rings: &[Vec<Point>]) -> Vec<Vec<Vec<Point>>> {
    union(&to_rings(rings)).iter().map(to_points).collect()
}

fn to_rings(rings: &[Vec<Point>]) -> Rings {
    (rings.iter())
        .map(|r| r.iter().map(|p| [p.x, p.y]).collect())
        .collect()
}

fn to_points(rings: &Rings) -> Vec<Vec<Point>> {
    (rings.iter())
        .map(|r| r.iter().map(|&[x, y]| Point::new(x, y)).collect())
        .collect()
}

fn flat(shapes: &Shapes) -> Rings {
    shapes.iter().flatten().cloned().collect()
}

/// Even-odd rings as shapes with no crossings, for an outline.
fn union(rings: &Rings) -> Shapes {
    let empty: Rings = Vec::new();
    rings.overlay(&empty, OverlayRule::Union, FillRule::EvenOdd)
}

/// `shapes` grown by `d`, with round joins.
fn outline(shapes: &Shapes, d: f64) -> Shapes {
    if d <= 0.0 {
        return shapes.clone();
    }
    let step = (ARC_STEP_MM / d).clamp(0.02, 0.5);
    shapes.outline(&OutlineStyle::new(d).line_join(LineJoin::Round(step)))
}

/// The area of shapes: each outer ring less its holes.
fn area(shapes: &Shapes) -> f64 {
    let ring = |r: &Vec<[f64; 2]>| {
        let n = r.len();
        (0..n)
            .map(|i| {
                let ([x0, y0], [x1, y1]) = (r[i], r[(i + 1) % n]);
                x0 * y1 - x1 * y0
            })
            .sum::<f64>()
            .abs()
            / 2.0
    };
    (shapes.iter())
        .map(|s| {
            let mut rings = s.iter();
            let outer = rings.next().map_or(0.0, ring);
            outer - rings.map(ring).sum::<f64>()
        })
        .sum()
}

fn bbox(rings: &Rings) -> Rect {
    let mut b: Option<Rect> = None;
    for &[x, y] in rings.iter().flatten() {
        let p = Point::new(x, y);
        b = Some(b.map_or(Rect::from_points(p, p), |b| b.union_pt(p)));
    }
    b.unwrap_or(Rect::ZERO)
}

fn meets(a: Rect, b: Rect) -> bool {
    a.x0 <= b.x1 && a.x1 >= b.x0 && a.y0 <= b.y1 && a.y1 >= b.y0
}

/// True if `p` is inside the even-odd `rings`.
pub fn contains(rings: &[Vec<Point>], p: Point) -> bool {
    let mut inside = false;
    for ring in rings {
        let n = ring.len();
        for i in 0..n {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            if (a.y > p.y) != (b.y > p.y) && p.x < a.x + (p.y - a.y) / (b.y - a.y) * (b.x - a.x) {
                inside = !inside;
            }
        }
    }
    inside
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rect(x0: f64, y0: f64, x1: f64, y1: f64) -> Vec<Point> {
        vec![
            Point::new(x0, y0),
            Point::new(x1, y0),
            Point::new(x1, y1),
            Point::new(x0, y1),
        ]
    }

    /// A 100 × 100 mm frame.
    fn shape() -> Vec<Vec<Point>> {
        vec![rect(0.0, 0.0, 100.0, 100.0)]
    }

    const SPACING: Spacing = Spacing {
        neatline_mm: 0.5,
        gap_mm: 0.5,
        coast_mm: 0.0,
    };

    fn reach(r: &Region) -> f64 {
        r.bbox.x1
    }

    #[test]
    fn a_part_across_the_edge_is_cut_at_the_distance() {
        let part = vec![rect(50.0, 40.0, 200.0, 60.0)];
        let r = region(&shape(), 10.0, &[part], false, SPACING);
        assert!((reach(&r) - 110.0).abs() < 0.01, "{}", reach(&r));
        assert!(contains(&r.region, Point::new(105.0, 50.0)));
        assert!(!contains(&r.region, Point::new(105.0, 30.0)));
        assert!(contains(&r.outside, Point::new(105.0, 50.0)));
        assert!(!contains(&r.outside, Point::new(50.0, 50.0)));
        // The gap covers the edge where the part crosses it.
        assert!(contains(&r.gap, Point::new(100.0, 50.0)));
        assert!(!contains(&r.gap, Point::new(100.0, 20.0)));
    }

    #[test]
    fn an_island_within_the_distance_draws_only_with_whole_features() {
        let island = vec![rect(103.0, 40.0, 108.0, 60.0)];
        let r = region(
            &shape(),
            10.0,
            std::slice::from_ref(&island),
            false,
            SPACING,
        );
        assert!(r.outside.is_empty());
        assert!(!contains(&r.region, Point::new(105.0, 50.0)));
        let r = region(&shape(), 10.0, &[island], true, SPACING);
        assert!(contains(&r.region, Point::new(105.0, 50.0)));
        assert!(contains(&r.outside, Point::new(105.0, 50.0)));
    }

    #[test]
    fn a_whole_feature_that_meets_the_shape_draws_whole_within_the_distance() {
        let part = vec![rect(50.0, 40.0, 105.0, 60.0)];
        let r = region(&shape(), 10.0, &[part], true, SPACING);
        assert!((reach(&r) - 105.0).abs() < 0.01, "{}", reach(&r));
    }

    #[test]
    fn a_part_away_from_the_shape_and_past_the_distance_is_dropped() {
        let part = vec![rect(105.0, 40.0, 130.0, 60.0)];
        let r = region(&shape(), 10.0, std::slice::from_ref(&part), false, SPACING);
        assert!(r.outside.is_empty());
        let r = region(&shape(), 10.0, &[part], true, SPACING);
        assert!(r.outside.is_empty());
        assert!(!contains(&r.region, Point::new(107.0, 50.0)));
    }

    #[test]
    fn the_region_holds_the_shape() {
        let part = vec![rect(-50.0, -50.0, 20.0, 20.0)];
        let r = region(&shape(), 5.0, &[part], false, SPACING);
        for p in [(1.0, 1.0), (50.0, 50.0), (99.0, 99.0), (99.0, 1.0)] {
            assert!(contains(&r.region, Point::new(p.0, p.1)), "{p:?}");
        }
        assert!(contains(&r.region, Point::new(-3.0, -3.0)));
        assert!(!contains(&r.region, Point::new(-6.0, 10.0)));
    }

    #[test]
    fn the_gap_grows_with_its_setting() {
        let part = vec![rect(50.0, 40.0, 200.0, 60.0)];
        let r = region(&shape(), 10.0, std::slice::from_ref(&part), false, SPACING);
        assert!(contains(&r.gap, Point::new(100.0, 39.6)));
        assert!(!contains(&r.gap, Point::new(100.0, 39.4)));
        let wide = Spacing {
            gap_mm: 2.0,
            ..SPACING
        };
        let r = region(&shape(), 10.0, &[part], false, wide);
        assert!(contains(&r.gap, Point::new(100.0, 38.1)));
        assert!(!contains(&r.gap, Point::new(100.0, 37.9)));
    }

    #[test]
    fn the_neatline_is_cut_at_the_gap_and_reaches_into_the_cut() {
        let part = vec![rect(50.0, 40.0, 200.0, 60.0)];
        let r = region(&shape(), 10.0, &[part], false, SPACING);
        // The cut is from 39.5 to 60.5 mm down the right edge, and each end
        // reaches 1 mm into it.
        assert_eq!(r.neatline.len(), 1);
        let line = &r.neatline[0];
        assert!(!line.closed);
        let ends = [line.points[0], line.points[line.points.len() - 1]];
        let near = |p: Point, q: Point| p.distance(q) < 1e-6;
        assert!(near(ends[0], Point::new(100.0, 59.5)), "{ends:?}");
        assert!(near(ends[1], Point::new(100.0, 40.5)), "{ends:?}");
        // The ends draw up to the area grown by the gap, on both sides of the
        // edge, and only near the cut.
        assert!(contains(&r.trim, Point::new(100.3, 39.8)));
        assert!(contains(&r.trim, Point::new(99.0, 39.8)));
        assert!(!contains(&r.trim, Point::new(99.0, 39.3)));
        assert!(!contains(&r.trim, Point::new(97.0, 39.8)));
    }

    #[test]
    fn a_ring_with_no_cut_stays_closed() {
        let part = vec![rect(50.0, 40.0, 200.0, 60.0)];
        let shape = vec![rect(0.0, 0.0, 100.0, 100.0), rect(20.0, 20.0, 30.0, 30.0)];
        let r = region(&shape, 10.0, &[part], false, SPACING);
        let closed: Vec<_> = r.neatline.iter().filter(|l| l.closed).collect();
        assert_eq!(r.neatline.len(), 2);
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[0].points.len(), 4);
        let no_neatline = Spacing {
            neatline_mm: 0.0,
            ..SPACING
        };
        let part = vec![rect(50.0, 40.0, 200.0, 60.0)];
        let r = region(&shape, 10.0, &[part], false, no_neatline);
        assert!(r.neatline.is_empty() && r.trim.is_empty());
    }

    #[test]
    fn each_kept_part_grows_by_the_coast() {
        let part = vec![rect(50.0, 40.0, 200.0, 60.0)];
        let island = vec![rect(103.0, 70.0, 108.0, 80.0)];
        let parts = [part, island];
        let r = region(&shape(), 10.0, &parts, true, SPACING);
        assert!(!contains(&r.region, Point::new(105.0, 60.3)));
        assert!(!contains(&r.region, Point::new(105.0, 80.3)));
        let coast = Spacing {
            coast_mm: 0.5,
            ..SPACING
        };
        let r = region(&shape(), 10.0, &parts, true, coast);
        assert!(contains(&r.region, Point::new(105.0, 60.3)));
        assert!(contains(&r.region, Point::new(105.0, 80.3)));
        // The cut stays at the distance.
        assert!((reach(&r) - 110.0).abs() < 0.01, "{}", reach(&r));
    }

    #[test]
    fn a_hole_of_a_part_stays_a_hole() {
        let part = vec![
            rect(90.0, 20.0, 120.0, 80.0),
            rect(102.0, 40.0, 106.0, 60.0),
        ];
        let r = region(&shape(), 10.0, &[part], false, SPACING);
        assert!(contains(&r.region, Point::new(101.0, 50.0)));
        assert!(!contains(&r.region, Point::new(104.0, 50.0)));
    }
}
