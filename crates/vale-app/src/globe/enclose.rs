//! The Lines to polygons operation. The lines of one or more layers divide
//! the sphere, and each area that they close is a polygon. Two neighbors
//! share the vertices of their border.
//!
//! A line end that is no farther than the gap from another line, or from
//! the outline of the limit, goes on to the nearest point of it. The
//! outline of the limit divides the areas too, and only the areas inside
//! the limit stay. Without a limit, the largest area of each group of
//! connected lines is outside.

use vale_store::{
    Feature, Geometry, GeometryKind, Layer, LayerId, LonLat, Project, Raster, RasterId,
};
use vale_terrain::{Heightmap, Trace, polygonize};

use super::line::chains;
use super::mask::Region;
use super::math::{V3, angle, dir_to_lonlat};
use super::polygon::{SAME, bounds, enclosed, to_polygons_many};
use super::reshape::outlines;
use super::snap::{PathVertex, append, project};

/// The area that holds the output.
pub enum Limit<'a> {
    None,
    /// The polygons of a layer.
    Polygons(&'a Layer),
    /// The area of a raster layer at or above a level, from 0 to 65,535.
    Raster {
        map: &'a Heightmap,
        level: f64,
    },
}

pub struct Inputs<'a> {
    pub lines: Vec<&'a Layer>,
    /// Each polygon takes the attributes of the one point of this layer
    /// inside it.
    pub points: Option<&'a Layer>,
    pub limit: Limit<'a>,
    /// The largest gap that a line end closes, in radians.
    pub gap: f64,
}

/// The polygon features of the areas that the lines close.
pub fn lines_to_polygons(inputs: &Inputs) -> Vec<Feature> {
    let mut lines: Vec<Vec<PathVertex>> = Vec::new();
    for layer in &inputs.lines {
        for f in &layer.features {
            let Geometry::Lines(parts) = &f.geometry else {
                continue;
            };
            for chain in chains(parts) {
                let mut path = Vec::new();
                for &k in &chain {
                    append(&mut path, parts[k].iter().map(|&p| PathVertex::Exact(p)));
                }
                if path.len() >= 2 {
                    lines.push(path);
                }
            }
        }
    }
    let (rings, region, whole) = limit_outline(&inputs.limit);
    if lines.is_empty() && rings.is_empty() {
        return Vec::new();
    }
    close_gaps(&mut lines, &rings, inputs.gap);
    let holds = |p: V3| region.as_ref().is_some_and(|r| r.holds(lonlat(p)));
    let everywhere = |_: V3| true;
    let keep: Option<&dyn Fn(V3) -> bool> = match (&inputs.limit, whole) {
        (Limit::None, _) => None,
        (_, true) => Some(&everywhere),
        _ => Some(&holds),
    };
    if matches!(inputs.limit, Limit::Raster { .. }) && !whole && region.is_none() {
        // No pixel is at or above the level.
        return Vec::new();
    }
    let points: Vec<(LonLat, &Feature)> = (inputs.points.iter())
        .flat_map(|l| &l.features)
        .flat_map(|f| match &f.geometry {
            Geometry::Points(ps) => ps.iter().map(|&p| (p, f)).collect(),
            _ => Vec::new(),
        })
        .collect();
    enclosed(&lines, &rings, keep)
        .iter()
        .map(|area| to_polygons_many(area))
        .filter(|polygons| !polygons.is_empty())
        .map(|polygons| {
            let region = Region::new(&polygons);
            let mut inside = points.iter().filter(|(p, _)| region.holds(*p));
            let attributes = match (inside.next(), inside.next()) {
                (Some((_, f)), None) => f.attributes.clone(),
                _ => Default::default(),
            };
            Feature::new(Geometry::Polygons(polygons), attributes)
        })
        .collect()
}

/// The limit that the user chose.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum LimitChoice {
    #[default]
    None,
    /// A polygon layer.
    Polygons(LayerId),
    /// A raster layer, and the value of a color stop in its unit.
    Raster { raster: RasterId, value: f64 },
}

/// The inputs of a run on the layers of a project.
#[derive(Clone, Debug, PartialEq)]
pub struct Params {
    pub lines: Vec<LayerId>,
    pub points: Option<LayerId>,
    pub limit: LimitChoice,
    /// The largest gap that a line end closes, in kilometers.
    pub gap_km: f64,
}

/// The level of a value of a raster layer, from 0 to 65,535.
pub fn level_of(raster: &Raster, value: f64) -> f64 {
    let span = raster.value_max - raster.value_min;
    ((value - raster.value_min) / span).clamp(0.0, 1.0) * 65535.0
}

/// The polygon features of a run on the layers of a project. `map` is the
/// whole heightmap of the raster layer of the limit. `None` if an input is
/// missing or has the wrong kind.
pub fn run_project(
    project: &Project,
    map: Option<&Heightmap>,
    params: &Params,
) -> Option<Vec<Feature>> {
    let kind =
        |id: LayerId, kind: GeometryKind| project.layer(id).filter(|l| l.geometry() == Some(kind));
    let lines = (params.lines.iter())
        .map(|&id| kind(id, GeometryKind::Line))
        .collect::<Option<Vec<_>>>()?;
    let points = match params.points {
        Some(id) => Some(kind(id, GeometryKind::Point)?),
        None => None,
    };
    let limit = match &params.limit {
        LimitChoice::None => Limit::None,
        LimitChoice::Polygons(id) => Limit::Polygons(kind(*id, GeometryKind::Polygon)?),
        LimitChoice::Raster { raster, value } => Limit::Raster {
            map: map?,
            level: level_of(project.raster(*raster)?, *value),
        },
    };
    let gap = params.gap_km.max(0.0) / project.world.radius_km;
    Some(lines_to_polygons(&Inputs {
        lines,
        points,
        limit,
        gap,
    }))
}

/// The name of a new output layer: the name of the first line layer and
/// "polygons".
pub fn output_name(project: &Project, params: &Params) -> String {
    let first = params.lines.first().and_then(|id| project.layer(*id));
    format!("{} polygons", first.map_or("Lines", |l| l.name.as_str()))
}

/// The closed rings of the outline of a limit, with the limit on the left,
/// the region of the limit, and true if the limit holds the whole sphere.
fn limit_outline(limit: &Limit) -> (Vec<Vec<PathVertex>>, Option<Region>, bool) {
    match limit {
        Limit::None => (Vec::new(), None, false),
        Limit::Polygons(layer) => {
            let mut rings = Vec::new();
            let mut all = Vec::new();
            for f in &layer.features {
                let Geometry::Polygons(polygons) = &f.geometry else {
                    continue;
                };
                rings.extend(outlines(polygons).into_iter().flatten().map(|o| o.ring));
                all.extend(polygons.iter().cloned());
            }
            (rings, (!all.is_empty()).then(|| Region::new(&all)), false)
        }
        Limit::Raster { map, level } => {
            let trace = Trace {
                sigma: 0.0,
                tolerance: 0.5,
            };
            let Some(contours) = polygonize(map, &[*level], trace, &|_| true) else {
                return (Vec::new(), None, false);
            };
            if contours.is_whole(1) {
                return (Vec::new(), None, true);
            }
            let rings: Vec<Vec<PathVertex>> = (contours.limits[0].iter())
                .map(|r| r.iter().map(|&d| PathVertex::Free(d)).collect())
                .collect();
            let land = super::polygon::sphere_polygons(contours.band_rings(1));
            let region = (!land.is_empty()).then(|| Region::new(&land));
            (rings, region, false)
        }
    }
}

/// Each line end that is no farther than `gap` from another line or from
/// a ring, and not on one, goes on to the nearest point of it. A line can
/// close on itself, but not on the part of it within twice the gap of the
/// end.
fn close_gaps(lines: &mut [Vec<PathVertex>], rings: &[Vec<PathVertex>], gap: f64) {
    if gap <= 0.0 {
        return;
    }
    // The arcs of all paths: the path, the arc, and its distance along the
    // line from the start.
    struct Arc {
        path: usize,
        a: V3,
        b: V3,
        along: (f64, f64),
        lo: [f64; 3],
        hi: [f64; 3],
    }
    let mut arcs: Vec<Arc> = Vec::new();
    let mut lengths = Vec::new();
    let paths = lines
        .iter()
        .map(|p| (p, false))
        .chain(rings.iter().map(|r| (r, true)));
    for (i, (path, closed)) in paths.enumerate() {
        let dirs: Vec<V3> = path.iter().map(PathVertex::dir).collect();
        let n = dirs.len();
        let mut along = 0.0;
        let count = if closed { n } else { n.saturating_sub(1) };
        for k in 0..count {
            let (a, b) = (dirs[k], dirs[(k + 1) % n]);
            let len = angle(a, b);
            let (lo, hi) = bounds(a, b);
            arcs.push(Arc {
                path: i,
                a,
                b,
                along: (along, along + len),
                lo,
                hi,
            });
            along += len;
        }
        lengths.push(along);
    }
    // A chord is a little shorter than its arc.
    let reach = gap + SAME;
    let mut extend: Vec<(usize, bool, V3)> = Vec::new();
    for (i, line) in lines.iter().enumerate() {
        for start in [true, false] {
            let p = match start {
                true => line[0].dir(),
                false => line[line.len() - 1].dir(),
            };
            let own = |arc: &Arc| {
                let from_end = match start {
                    true => arc.along.0,
                    false => lengths[i] - arc.along.1,
                };
                arc.path == i && from_end < 2.0 * gap
            };
            let near =
                |arc: &Arc| (0..3).all(|k| arc.lo[k] - reach <= p[k] && p[k] <= arc.hi[k] + reach);
            let best = (arcs.iter())
                .filter(|arc| near(arc) && !own(arc))
                .map(|arc| project(p, arc.a, arc.b))
                .min_by(|x, y| x.2.total_cmp(&y.2));
            // An end on a line is joined.
            if let Some((q, _, d)) = best
                && d >= SAME
                && d <= gap
            {
                extend.push((i, start, q));
            }
        }
    }
    for (i, start, q) in extend {
        let v = PathVertex::Free(q);
        match start {
            true => lines[i].insert(0, v),
            false => lines[i].push(v),
        }
    }
}

fn lonlat(p: V3) -> LonLat {
    let (lon, lat) = dir_to_lonlat(p);
    [lon, lat]
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeMap;

    use vale_sphere::measure::polygon_area;
    use vale_store::{GeometryKind, LayerId, LayerKind, Value};

    use super::super::line::to_parts;
    use super::super::math::lonlat_to_dir;
    use super::*;

    fn layer(kind: GeometryKind, features: Vec<Feature>) -> Layer {
        Layer {
            id: LayerId(1),
            name: "Layer".into(),
            kind: LayerKind::Vector(kind),
            visible: true,
            source: None,
            fields: Vec::new(),
            features,
            style: None,
        }
    }

    /// A line through the points, in parts as the line tool stores them,
    /// with a vertex at each degree on the straight line in longitude and
    /// latitude. A longitude past 180 goes on at -180.
    fn line(points: &[LonLat]) -> Feature {
        let mut path = Vec::new();
        for w in points.windows(2) {
            let (a, b) = (w[0], w[1]);
            let n = ((b[0] - a[0]).abs().max((b[1] - a[1]).abs()).ceil() as usize).max(1);
            for k in 0..n {
                let t = k as f64 / n as f64;
                path.push(lonlat_to_dir(
                    a[0] + t * (b[0] - a[0]),
                    a[1] + t * (b[1] - a[1]),
                ));
            }
        }
        let last = points[points.len() - 1];
        path.push(lonlat_to_dir(last[0], last[1]));
        Feature::new(Geometry::Lines(to_parts(&path)), BTreeMap::new())
    }

    /// The ring from (0, 0) to (30, 30), with a vertex at each degree.
    fn square_ring() -> Vec<LonLat> {
        let mut ring = Vec::new();
        for k in 0..30 {
            ring.push([k as f64, 0.]);
        }
        for k in 0..30 {
            ring.push([30., k as f64]);
        }
        for k in 0..30 {
            ring.push([30. - k as f64, 30.]);
        }
        for k in 0..=30 {
            ring.push([0., 30. - k as f64]);
        }
        ring
    }

    fn lines(features: Vec<Feature>) -> Layer {
        layer(GeometryKind::Line, features)
    }

    fn run(lines: &Layer, limit: Limit, gap: f64) -> Vec<Feature> {
        lines_to_polygons(&Inputs {
            lines: vec![lines],
            points: None,
            limit,
            gap,
        })
    }

    fn area(f: &Feature) -> f64 {
        let Geometry::Polygons(polygons) = &f.geometry else {
            panic!("a polygon");
        };
        polygons.iter().map(|p| polygon_area(p, 1.0)).sum()
    }

    fn holds(f: &Feature, p: LonLat) -> bool {
        let Geometry::Polygons(polygons) = &f.geometry else {
            panic!("a polygon");
        };
        Region::new(polygons).holds(p)
    }

    /// A square ring from (0, 0) to (30, 30), with two borders inside it
    /// that make three countries.
    fn three_countries(shift: f64) -> Layer {
        let s = |lon: f64, lat: f64| [lon + shift, lat];
        lines(vec![
            line(&[s(0., 0.), s(30., 0.), s(30., 30.), s(0., 30.), s(0., 0.)]),
            line(&[s(10., 0.), s(10., 30.)]),
            line(&[s(10., 15.), s(30., 15.)]),
        ])
    }

    /// The countries fill the ring with no gap and no overlap.
    fn assert_fills(out: &[Feature], whole: f64, inside: &[LonLat]) {
        let sum: f64 = out.iter().map(area).sum();
        assert!((sum - whole).abs() < 1e-9 * whole.max(1.0), "{sum} {whole}");
        for &p in inside {
            let n = out.iter().filter(|f| holds(f, p)).count();
            assert_eq!(n, 1, "{p:?}");
        }
    }

    fn square_area(shift: f64) -> f64 {
        let s = |lon: f64, lat: f64| [lon + shift, lat];
        let out = run(
            &lines(vec![line(&[
                s(0., 0.),
                s(30., 0.),
                s(30., 30.),
                s(0., 30.),
                s(0., 0.),
            ])]),
            Limit::None,
            0.0,
        );
        assert_eq!(out.len(), 1);
        area(&out[0])
    }

    #[test]
    fn the_closed_areas_of_lines_become_polygons_that_share_their_borders() {
        let out = run(&three_countries(0.0), Limit::None, 0.0);
        assert_eq!(out.len(), 3);
        assert_fills(
            &out,
            square_area(0.0),
            &[[5., 5.], [20., 5.], [20., 25.], [10.5, 7.]],
        );
        // Two neighbors share the vertices of their border.
        let vertices = |f: &Feature| -> Vec<[u64; 2]> {
            let Geometry::Polygons(p) = &f.geometry else {
                panic!()
            };
            p.iter()
                .flatten()
                .flatten()
                .map(|v| v.map(f64::to_bits))
                .collect()
        };
        let (a, b) = (vertices(&out[0]), vertices(&out[1]));
        assert!(a.iter().filter(|v| b.contains(v)).count() >= 2);
    }

    #[test]
    fn a_line_that_ends_just_short_of_another_line_closes_the_area() {
        let short = lines(vec![
            line(&[[0., 0.], [30., 0.], [30., 30.], [0., 30.], [0., 0.]]),
            line(&[[10., 0.5], [10., 29.5]]),
        ]);
        let gap = 1f64.to_radians();
        assert_eq!(run(&short, Limit::None, gap).len(), 2);
        assert_eq!(run(&short, Limit::None, gap / 4.0).len(), 1);
    }

    #[test]
    fn a_polygon_layer_limits_the_output() {
        // Borders that go past the coast into the sea.
        let borders = lines(vec![
            line(&[[10., -5.], [10., 35.]]),
            line(&[[20., -5.], [20., 35.]]),
        ]);
        let coast = layer(
            GeometryKind::Polygon,
            vec![Feature::new(
                Geometry::Polygons(vec![vec![square_ring()]]),
                BTreeMap::new(),
            )],
        );
        let out = run(&borders, Limit::Polygons(&coast), 0.0);
        assert_eq!(out.len(), 3);
        let land = polygon_area(&[square_ring()], 1.0);
        assert_fills(&out, land, &[[5., 15.], [15., 15.], [25., 15.]]);
        assert!(out.iter().all(|f| !holds(f, [15., -2.])));
    }

    #[test]
    fn a_border_that_ends_short_of_the_coast_closes_on_the_coast() {
        let borders = lines(vec![line(&[[15., 0.5], [15., 29.5]])]);
        let ring = square_ring();
        let coast = layer(
            GeometryKind::Polygon,
            vec![Feature::new(
                Geometry::Polygons(vec![vec![ring]]),
                BTreeMap::new(),
            )],
        );
        let out = run(&borders, Limit::Polygons(&coast), 1f64.to_radians());
        assert_eq!(out.len(), 2);
    }

    #[test]
    fn each_polygon_takes_the_attributes_of_the_one_point_inside_it() {
        let point = |p: LonLat, name: &str| {
            let attrs = BTreeMap::from([("name".to_string(), Value::Text(name.into()))]);
            Feature::new(Geometry::Points(vec![p]), attrs)
        };
        let points = layer(
            GeometryKind::Point,
            vec![
                point([5., 5.], "West"),
                point([20., 5.], "South"),
                point([20., 25.], "North"),
                point([21., 26.], "North 2"),
            ],
        );
        let borders = three_countries(0.0);
        let out = lines_to_polygons(&Inputs {
            lines: vec![&borders],
            points: Some(&points),
            limit: Limit::None,
            gap: 0.0,
        });
        let name = |p: LonLat| {
            let f = out.iter().find(|f| holds(f, p)).expect("a country");
            f.attributes.get("name").cloned()
        };
        assert_eq!(name([5., 15.]), Some(Value::Text("West".into())));
        assert_eq!(name([20., 10.]), Some(Value::Text("South".into())));
        // Two points: no attributes.
        assert_eq!(name([20., 20.]), None);
    }

    #[test]
    fn an_area_across_the_180_degree_meridian_is_correct() {
        let out = run(&three_countries(165.0), Limit::None, 0.0);
        assert_eq!(out.len(), 3);
        assert_fills(
            &out,
            square_area(0.0),
            &[[170., 5.], [-175., 5.], [-175., 25.], [175.5, 7.]],
        );
    }

    #[test]
    fn an_area_around_a_pole_is_correct() {
        // A ring of latitude 70 and a border from it over the pole.
        let ring: Vec<LonLat> = (0..=36).map(|k| [-180. + 10. * k as f64, 70.]).collect();
        let borders = lines(vec![
            line(&ring),
            line(&[[0., 70.], [0., 90.], [180., 70.]]),
        ]);
        let out = run(&borders, Limit::None, 0.0);
        assert_eq!(out.len(), 2);
        let cap = area(&run(&lines(vec![line(&ring)]), Limit::None, 0.0)[0]);
        assert_fills(&out, cap, &[[90., 80.], [-90., 80.], [90., 89.9]]);
    }

    #[test]
    fn a_ring_in_an_area_is_a_hole_and_an_area_of_its_own() {
        let borders = lines(vec![
            line(&[[0., 0.], [30., 0.], [30., 30.], [0., 30.], [0., 0.]]),
            line(&[[10., 10.], [20., 10.], [20., 20.], [10., 20.], [10., 10.]]),
        ]);
        let out = run(&borders, Limit::None, 0.0);
        assert_eq!(out.len(), 2);
        assert_fills(&out, square_area(0.0), &[[5., 5.], [15., 15.]]);
    }

    #[test]
    fn a_raster_limit_cuts_areas_across_a_face_edge() {
        // Land from -30 to 60 degrees of longitude and from -20 to 50 of
        // latitude. It crosses the face edge at 45 degrees and the edge of
        // the north face.
        let n = 64;
        let mut map = Heightmap::new(n, 0);
        for face in 0..6 {
            for y in 0..n {
                for x in 0..n {
                    let (lon, lat) = dir_to_lonlat(map.texel_dir(face, x, y));
                    if (-30.0..60.0).contains(&lon) && (-20.0..50.0).contains(&lat) {
                        map.set(face, x, y, 60000);
                    }
                }
            }
        }
        let limit = || Limit::Raster {
            map: &map,
            level: 30000.0,
        };
        let land = run(&lines(Vec::new()), limit(), 0.0);
        assert_eq!(land.len(), 1);
        let borders = lines(vec![
            line(&[[0., -40.], [0., 70.]]),
            line(&[[40., -40.], [50., 70.]]),
        ]);
        let out = run(&borders, limit(), 0.0);
        assert_eq!(out.len(), 3);
        assert_fills(
            &out,
            area(&land[0]),
            &[[-15., 10.], [20., 45.], [55., 10.], [55., 46.]],
        );
        assert!(out.iter().all(|f| !holds(f, [20., -30.])));
    }
}
