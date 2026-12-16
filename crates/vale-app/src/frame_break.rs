//! The frame break region of a map frame: the frame shape and the parts of an
//! area near the shape that draw outside it. All geometry is in page
//! millimeters.

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use i_overlay::mesh::float::outline::offset::OutlineOffset;
use i_overlay::mesh::float::style::{LineJoin, OutlineStyle};
use kurbo::{Point, Rect};

use crate::atlas::FrameTarget;
use crate::mask::PageMask;

/// The spaces around the area of a frame break, in millimeters.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Spacing {
    /// The band of paper around the area where it covers the neatline and
    /// the border.
    pub gap_mm: f64,
    /// Half the width of the stroke on the edge of the area. Each kept part
    /// grows by it, so that the stroke draws whole.
    pub coast_mm: f64,
}

/// The longest segment of a round join, in millimeters.
const ARC_STEP_MM: f64 = 0.1;

/// A part with less area than this, in square millimeters, is empty.
const EMPTY_MM2: f64 = 1e-6;

/// The frame break region of a frame. Each set of rings is even-odd and has
/// no crossings.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Region {
    /// The shape and the kept parts of the area.
    pub region: Vec<Vec<Point>>,
    /// The part of the region outside the shape.
    pub outside: Vec<Vec<Point>>,
    /// The kept parts that reach outside the shape, grown by the gap. They
    /// draw over the neatline and the border, so these do not draw in it.
    pub cover: Vec<Vec<Point>>,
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
    rule: Rule,
    spacing: Spacing,
) -> Region {
    region_in(shape, distance, parts, rule, spacing, None)
}

/// Which parts of the area draw outside the shape.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rule {
    /// A part that does not meet the shape draws whole when it is fully
    /// within the distance.
    pub whole_features: bool,
    /// Outside the shape, each piece of a part that meets the shape draws
    /// whole when it is fully within the distance, and not at all when it
    /// reaches past the distance.
    pub whole_parts: bool,
}

/// As `region`, with only the part of each part inside `keep`. The coast
/// grows the whole part, and then `keep` cuts it.
pub fn region_in(
    shape: &[Vec<Point>],
    distance: f64,
    parts: &[Vec<Vec<Point>>],
    rule: Rule,
    spacing: Spacing,
    keep: Option<&PageMask>,
) -> Region {
    let cut = |rings: Rings| -> Rings {
        let Some(keep) = keep else {
            return rings;
        };
        let points = to_points(&rings);
        let b = bbox(&rings);
        to_rings(&keep.clip(&points, b, FrameTarget::MM))
    };
    let shape = union(&to_rings(shape));
    let shape_flat = flat(&shape);
    let reach = outline(&shape, distance);
    let reach_flat = flat(&reach);
    let reach_box = bbox(&reach_flat);
    let shape_box = bbox(&shape_flat);
    let mut kept: Rings = shape_flat.clone();
    let mut cover: Rings = Vec::new();
    for part in parts {
        let whole_part = to_rings(part);
        let p = cut(whole_part.clone());
        if p.is_empty() {
            continue;
        }
        let b = bbox(&p);
        if !meets(b, reach_box) {
            continue;
        }
        let touches = meets(b, shape_box)
            && area(&p.overlay(&shape_flat, OverlayRule::Intersect, FillRule::EvenOdd)) > EMPTY_MM2;
        let whole = !touches
            && rule.whole_features
            && area(&p.overlay(&reach_flat, OverlayRule::Difference, FillRule::EvenOdd))
                <= EMPTY_MM2;
        if !touches && !whole {
            continue;
        }
        let p = match spacing.coast_mm > 0.0 {
            true => cut(flat(&outline(&union(&whole_part), spacing.coast_mm))),
            false => flat(&union(&p)),
        };
        match touches {
            true if rule.whole_parts => {
                let out = p.overlay(&shape_flat, OverlayRule::Difference, FillRule::EvenOdd);
                for piece in out {
                    let past =
                        piece.overlay(&reach_flat, OverlayRule::Difference, FillRule::EvenOdd);
                    if area(&past) <= EMPTY_MM2 {
                        cover.extend(piece.iter().cloned());
                        kept.extend(piece);
                    }
                }
            }
            true => {
                let cut = flat(&p.overlay(&reach_flat, OverlayRule::Intersect, FillRule::EvenOdd));
                let out = cut.overlay(&shape_flat, OverlayRule::Difference, FillRule::EvenOdd);
                if area(&out) > EMPTY_MM2 {
                    cover.extend(cut.iter().cloned());
                }
                kept.extend(cut);
            }
            false => {
                cover.extend(p.iter().cloned());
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
    Region {
        bbox: bbox(&region),
        region: to_points(&region),
        outside: to_points(&flat(&outside)),
        cover: to_points(&flat(&outline(&union(&cover), spacing.gap_mm))),
    }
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

/// The union of polygons, each an outer ring and its holes, as rings
/// that do not cross.
pub fn union_all(polygons: &[Vec<Vec<Point>>]) -> Vec<Vec<Point>> {
    let rings: Rings = (polygons.iter())
        .flat_map(|p| flat(&union(&to_rings(p))))
        .collect();
    let empty: Rings = Vec::new();
    to_points(&flat(&rings.overlay(
        &empty,
        OverlayRule::Union,
        FillRule::NonZero,
    )))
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
        gap_mm: 0.5,
        coast_mm: 0.0,
    };

    const NONE: Rule = Rule {
        whole_features: false,
        whole_parts: false,
    };

    const WHOLE: Rule = Rule {
        whole_features: true,
        whole_parts: false,
    };

    const PARTS: Rule = Rule {
        whole_features: false,
        whole_parts: true,
    };

    fn reach(r: &Region) -> f64 {
        r.bbox.x1
    }

    #[test]
    fn a_part_across_the_edge_is_cut_at_the_distance() {
        let part = vec![rect(50.0, 40.0, 200.0, 60.0)];
        let r = region(&shape(), 10.0, &[part], NONE, SPACING);
        assert!((reach(&r) - 110.0).abs() < 0.01, "{}", reach(&r));
        assert!(contains(&r.region, Point::new(105.0, 50.0)));
        assert!(!contains(&r.region, Point::new(105.0, 30.0)));
        assert!(contains(&r.outside, Point::new(105.0, 50.0)));
        assert!(!contains(&r.outside, Point::new(50.0, 50.0)));
        // The cover holds the part inside the shape too.
        assert!(contains(&r.cover, Point::new(100.0, 50.0)));
        assert!(contains(&r.cover, Point::new(60.0, 50.0)));
        assert!(!contains(&r.cover, Point::new(100.0, 20.0)));
    }

    #[test]
    fn an_island_within_the_distance_draws_only_with_whole_features() {
        let island = vec![rect(103.0, 40.0, 108.0, 60.0)];
        let r = region(&shape(), 10.0, std::slice::from_ref(&island), NONE, SPACING);
        assert!(r.outside.is_empty());
        assert!(!contains(&r.region, Point::new(105.0, 50.0)));
        let r = region(&shape(), 10.0, &[island], WHOLE, SPACING);
        assert!(contains(&r.region, Point::new(105.0, 50.0)));
        assert!(contains(&r.outside, Point::new(105.0, 50.0)));
    }

    #[test]
    fn a_whole_feature_that_meets_the_shape_draws_whole_within_the_distance() {
        let part = vec![rect(50.0, 40.0, 105.0, 60.0)];
        let r = region(&shape(), 10.0, &[part], WHOLE, SPACING);
        assert!((reach(&r) - 105.0).abs() < 0.01, "{}", reach(&r));
    }

    #[test]
    fn a_part_away_from_the_shape_and_past_the_distance_is_dropped() {
        let part = vec![rect(105.0, 40.0, 130.0, 60.0)];
        let r = region(&shape(), 10.0, std::slice::from_ref(&part), NONE, SPACING);
        assert!(r.outside.is_empty());
        let r = region(&shape(), 10.0, &[part], WHOLE, SPACING);
        assert!(r.outside.is_empty());
        assert!(!contains(&r.region, Point::new(107.0, 50.0)));
    }

    #[test]
    fn the_region_holds_the_shape() {
        let part = vec![rect(-50.0, -50.0, 20.0, 20.0)];
        let r = region(&shape(), 5.0, &[part], NONE, SPACING);
        for p in [(1.0, 1.0), (50.0, 50.0), (99.0, 99.0), (99.0, 1.0)] {
            assert!(contains(&r.region, Point::new(p.0, p.1)), "{p:?}");
        }
        assert!(contains(&r.region, Point::new(-3.0, -3.0)));
        assert!(!contains(&r.region, Point::new(-6.0, 10.0)));
    }

    #[test]
    fn the_gap_grows_with_its_setting() {
        let part = vec![rect(50.0, 40.0, 200.0, 60.0)];
        let flush = Spacing {
            gap_mm: 0.0,
            ..SPACING
        };
        let r = region(&shape(), 10.0, std::slice::from_ref(&part), NONE, flush);
        assert!(contains(&r.cover, Point::new(100.0, 40.1)));
        assert!(!contains(&r.cover, Point::new(100.0, 39.9)));
        let wide = Spacing {
            gap_mm: 2.0,
            ..SPACING
        };
        let r = region(&shape(), 10.0, &[part], NONE, wide);
        assert!(contains(&r.cover, Point::new(100.0, 38.1)));
        assert!(!contains(&r.cover, Point::new(100.0, 37.9)));
    }

    #[test]
    fn only_a_part_that_reaches_outside_the_shape_covers() {
        let parts = [
            vec![rect(50.0, 40.0, 200.0, 60.0)],
            vec![rect(50.0, 80.0, 99.9, 90.0)],
        ];
        let r = region(&shape(), 10.0, &parts, NONE, SPACING);
        assert!(contains(&r.cover, Point::new(99.0, 50.0)));
        assert!(!contains(&r.cover, Point::new(99.0, 85.0)));
    }

    #[test]
    fn each_kept_part_grows_by_the_coast() {
        let part = vec![rect(50.0, 40.0, 200.0, 60.0)];
        let island = vec![rect(103.0, 70.0, 108.0, 80.0)];
        let parts = [part, island];
        let r = region(&shape(), 10.0, &parts, WHOLE, SPACING);
        assert!(!contains(&r.region, Point::new(105.0, 60.3)));
        assert!(!contains(&r.region, Point::new(105.0, 80.3)));
        let coast = Spacing {
            coast_mm: 0.5,
            ..SPACING
        };
        let r = region(&shape(), 10.0, &parts, WHOLE, coast);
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
        let r = region(&shape(), 10.0, &[part], NONE, SPACING);
        assert!(contains(&r.region, Point::new(101.0, 50.0)));
        assert!(!contains(&r.region, Point::new(104.0, 50.0)));
    }

    #[test]
    fn with_whole_parts_a_piece_past_the_distance_does_not_draw() {
        // A land that leaves the right edge and goes on past the distance,
        // with a peninsula out of the top edge that ends within it.
        let part = vec![vec![
            Point::new(50.0, 40.0),
            Point::new(200.0, 40.0),
            Point::new(200.0, 60.0),
            Point::new(70.0, 60.0),
            Point::new(70.0, 106.0),
            Point::new(60.0, 106.0),
            Point::new(60.0, 60.0),
            Point::new(50.0, 60.0),
        ]];
        let r = region(&shape(), 10.0, std::slice::from_ref(&part), PARTS, SPACING);
        assert!(!contains(&r.region, Point::new(105.0, 50.0)));
        assert!(contains(&r.outside, Point::new(65.0, 105.0)));
        // The neatline draws where the dropped piece crosses it.
        assert!(!contains(&r.cover, Point::new(100.0, 50.0)));
        assert!(contains(&r.cover, Point::new(65.0, 100.0)));
        // Without the rule, the piece is cut at the distance.
        let r = region(&shape(), 10.0, &[part], NONE, SPACING);
        assert!(contains(&r.region, Point::new(105.0, 50.0)));
    }

    #[test]
    fn with_whole_parts_a_cape_that_comes_back_draws_whole() {
        // A cape that leaves the right edge and comes back in.
        let part = vec![vec![
            Point::new(80.0, 20.0),
            Point::new(108.0, 20.0),
            Point::new(108.0, 80.0),
            Point::new(80.0, 80.0),
            Point::new(80.0, 70.0),
            Point::new(104.0, 70.0),
            Point::new(104.0, 30.0),
            Point::new(80.0, 30.0),
        ]];
        let r = region(&shape(), 10.0, &[part], PARTS, SPACING);
        assert!(contains(&r.outside, Point::new(106.0, 50.0)));
        assert!(!contains(&r.region, Point::new(102.0, 50.0)));
        assert!((reach(&r) - 108.0).abs() < 0.01, "{}", reach(&r));
    }

    #[test]
    fn whole_parts_keep_islands_with_whole_features() {
        let island = vec![rect(103.0, 40.0, 108.0, 60.0)];
        let both = Rule {
            whole_features: true,
            whole_parts: true,
        };
        let r = region(
            &shape(),
            10.0,
            std::slice::from_ref(&island),
            PARTS,
            SPACING,
        );
        assert!(r.outside.is_empty());
        let r = region(&shape(), 10.0, &[island], both, SPACING);
        assert!(contains(&r.outside, Point::new(105.0, 50.0)));
    }
}
