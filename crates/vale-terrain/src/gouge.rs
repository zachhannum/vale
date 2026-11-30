//! The gouge brush.
//!
//! The brush cuts a groove along the stroke, as a slide or a debris flow
//! cuts a scar or a channel into a slope of the sea floor. It is a line
//! brush, as the scarp brush is: each texel near the line gets a place on
//! it, and the cut is a function of that place. The groove has a round
//! floor and rough walls, and levees of debris lie along both sides. A
//! seeded field changes the depth and the width along the line. A plan lays
//! the groove on the ground from before the stroke, so a second pass over a
//! place in one stroke does not cut it again.

use std::f64::consts::FRAC_PI_2;
use std::ops::{Deref, RangeInclusive};

use crate::cube::Elevation;
use crate::heightmap::{Heightmap, Limits, MAX_BRUSH_RADIUS, falloff, noise3};
use crate::hotspot::place_seed;
use crate::line::{LinePlan, LinePoint, StrokeLine, smoothstep};
use crate::math::{V3, normalize, scale};
use crate::scarp::LINE_RADIUS;

/// The default depth of a groove, in meters.
pub const GOUGE_DEPTH_M: f64 = 300.0;

/// The depth of a groove, in meters.
pub const GOUGE_DEPTH_RANGE: RangeInclusive<f64> = 10.0..=3000.0;

/// The default width of a groove, in kilometers.
pub const GOUGE_WIDTH_KM: f64 = 5.0;

/// The width of a groove, in kilometers.
pub const GOUGE_WIDTH_RANGE: RangeInclusive<f64> = 0.5..=100.0;

/// The change of the depth along the line, as a part of the depth at most.
const DEPTH_CHANGE: f64 = 0.5;
/// The change of the width along the line, as a part of the width at most.
const WIDTH_CHANGE: f64 = 0.4;
/// The roughness of the walls, as a part of the depth at most.
const ROUGH: f64 = 0.18;
/// The part of the half width past the rim where the roughness ends.
const ROUGH_REACH: f64 = 0.3;
/// The height of a levee, as a part of the depth.
const LEVEE: f64 = 0.2;
/// The width of a levee, as a part of the width of the groove.
const LEVEE_WIDTH: f64 = 0.6;
/// The change of the height of a levee, as a part of that height at most.
const LUMP: f64 = 0.5;
/// The narrowest groove, in texel steps.
const MIN_WIDTH_TEXELS: f64 = 4.0;

/// The salts of the hashes of the field.
const SALT_DEPTH: u32 = 0x6006_0001;
const SALT_WIDTH: u32 = 0x6006_0002;
const SALT_ROUGH: u32 = 0x6006_0003;
const SALT_LUMP: u32 = 0x6006_0004;

/// The settings of a gouge stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Gouge {
    /// The depth of the groove, in meters.
    pub depth_m: f64,
    /// The width of the groove, in kilometers. It is the brush radius at
    /// most.
    pub width_km: f64,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    /// The seed of the field. The first point of the stroke also goes into
    /// the seed of a stroke.
    pub seed: u32,
    pub limits: Limits,
}

/// The texels that new points of a gouge stroke change, and the segments of
/// the line that give the levels there.
#[derive(Clone, Debug)]
pub struct GougePlan {
    /// The settings, inside their limits.
    pub spec: Gouge,
    /// The brush radius, in radians.
    pub radius: f64,
    /// The part of the radius with the full depth.
    pub hardness: f64,
    /// The width of the groove, in radians, from 4 texel steps to the brush
    /// radius.
    pub width: f64,
    /// The seed of the stroke.
    pub seed: u32,
    /// The elevation range of the heightmap.
    pub elevation: Elevation,
    pub line: LinePlan,
}

impl Deref for GougePlan {
    type Target = LinePlan;

    fn deref(&self) -> &LinePlan {
        &self.line
    }
}

/// The line of one gouge stroke.
#[derive(Clone, Debug)]
pub struct GougeStroke {
    spec: Gouge,
    face_size: usize,
    elevation: Elevation,
    line: Option<StrokeLine>,
    hardness: f64,
    seed: u32,
    /// The number of points that the plans so far cover.
    from: usize,
}

impl GougeStroke {
    /// Starts a stroke on a heightmap with `face_size` texels along one side
    /// of a face and the range `elevation`.
    pub fn new(spec: Gouge, face_size: usize, elevation: Elevation) -> GougeStroke {
        let clamp = |x: f64, range: RangeInclusive<f64>| x.clamp(*range.start(), *range.end());
        let spec = Gouge {
            depth_m: clamp(spec.depth_m, GOUGE_DEPTH_RANGE),
            width_km: clamp(spec.width_km, GOUGE_WIDTH_RANGE),
            world_km: spec.world_km.max(1.0),
            ..spec
        };
        GougeStroke {
            spec,
            face_size,
            elevation,
            line: None,
            hardness: 0.0,
            seed: spec.seed,
            from: 0,
        }
    }

    /// The number of points of the line.
    pub fn len(&self) -> usize {
        self.line.as_ref().map_or(0, StrokeLine::len)
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Adds a pen sample at unit direction `center`, with a radius in
    /// radians, a hardness, and a flow from 0 to 1, and returns the plan of
    /// the texels that change. The first sample sets the radius and the
    /// hardness of the stroke. The flow sets the depth along the line. The
    /// groove shows once the line has two points.
    pub fn stamp(
        &mut self,
        _map: &Heightmap,
        center: V3,
        radius: f64,
        hardness: f64,
        flow: f64,
    ) -> GougePlan {
        self.push(center, radius, hardness, flow);
        self.next_plan()
    }

    /// Adds pen samples at once, as `stamp` adds one, and returns the plans
    /// of the texels that change. A plan covers 16 new points at most.
    pub fn stamps(
        &mut self,
        _map: &Heightmap,
        centers: &[V3],
        radius: f64,
        hardness: f64,
        flow: f64,
    ) -> Vec<GougePlan> {
        for &center in centers {
            self.push(center, radius, hardness, flow);
        }
        let mut plans = vec![self.next_plan()];
        while self.from < self.len() {
            plans.push(self.next_plan());
        }
        plans
    }

    /// Adds a point to the line. The first call makes the line and the seed
    /// of the stroke.
    fn push(&mut self, center: V3, radius: f64, hardness: f64, flow: f64) {
        let n = self.face_size;
        let step = FRAC_PI_2 / n as f64;
        if self.line.is_none() {
            let radius = radius.max(4.0 * step).min(MAX_BRUSH_RADIUS / 2.0);
            self.hardness = hardness.clamp(0.0, 0.999);
            self.line = Some(StrokeLine::new(radius * LINE_RADIUS, n));
            self.seed = place_seed(self.spec.seed, normalize(center));
        }
        let line = self.line.as_mut().expect("the line is there");
        line.push(center, flow.clamp(0.0, 1.0));
    }

    /// The plan of the points from the end of the plans before it.
    fn next_plan(&mut self) -> GougePlan {
        let line = self.line.as_ref().expect("a stamp makes the line");
        let plan = line.plan(self.from);
        self.from = plan.end;
        let radius = line.radius() / LINE_RADIUS;
        let step = FRAC_PI_2 / self.face_size as f64;
        let width = (self.spec.width_km / self.spec.world_km)
            .max(MIN_WIDTH_TEXELS * step)
            .min(radius);
        GougePlan {
            spec: self.spec,
            radius,
            hardness: self.hardness,
            width,
            seed: self.seed,
            elevation: self.elevation,
            line: plan,
        }
    }
}

impl GougePlan {
    /// Whether the plan changes nothing.
    pub fn is_empty(&self) -> bool {
        self.line.rects.iter().all(Option::is_none)
    }

    /// The depth in 16-bit steps.
    pub(crate) fn depth_levels(&self) -> f64 {
        self.spec.depth_m / self.elevation.meters_per_level()
    }

    /// The depth at a unit direction, in 16-bit steps. The fields of the
    /// depth and the width are in the space of the sphere, not along the
    /// line: away from the line, the distance along the line jumps where the
    /// nearest segment changes.
    pub(crate) fn depth(&self, p: V3) -> f64 {
        let q = scale(p, 1.0 / self.radius);
        let seed = self.seed ^ SALT_DEPTH;
        let change = 0.7 * noise3(q, seed)[0] + 0.3 * noise3(scale(q, 2.0), seed)[1];
        self.depth_levels() * (1.0 + DEPTH_CHANGE * change)
    }

    /// The width of the groove at a unit direction, in radians, from 4 texel
    /// steps to the brush radius.
    pub(crate) fn width_at(&self, p: V3) -> f64 {
        let q = scale(p, 1.0 / self.radius);
        let seed = self.seed ^ SALT_WIDTH;
        let change = 0.6 * noise3(q, seed)[1] + 0.4 * noise3(scale(q, 2.0), seed)[2];
        let step = FRAC_PI_2 / self.line.face_size as f64;
        (self.width * (1.0 + WIDTH_CHANGE * change)).clamp(MIN_WIDTH_TEXELS * step, self.radius)
    }

    /// The roughness of the walls at a unit direction, from -1 to 1. The
    /// cells of its noise are a quarter of the width.
    pub(crate) fn rough(&self, p: V3) -> f64 {
        noise3(scale(p, 4.0 / self.width), self.seed ^ SALT_ROUGH)[0]
    }

    /// The change of the height of the levees at a unit direction, from -1
    /// to 1. The cells of its noise are half the width.
    pub(crate) fn lump(&self, p: V3) -> f64 {
        noise3(scale(p, 2.0 / self.width), self.seed ^ SALT_LUMP)[1]
    }

    /// The cut of the ground at a place on the line, in 16-bit steps. A
    /// raise is below zero. `depth` and `width` are the depth and the width
    /// at the place, and `rough` and `lump` its roughness and the change of
    /// its levee. Past the ends of the line, the cut tapers with the falloff
    /// of the brush.
    pub(crate) fn change(
        &self,
        at: LinePoint,
        depth: f64,
        width: f64,
        rough: f64,
        lump: f64,
    ) -> f64 {
        let r = self.radius;
        if at.past >= r {
            return 0.0;
        }
        let side = 1.0 - smoothstep(r, 2.0 * r, at.across.abs());
        let weight = at.flow * falloff(at.past / r, self.hardness) * side;
        if weight <= 0.0 {
            return 0.0;
        }
        weight * depth * self.profile(at.across, width, rough, lump)
    }

    /// The cut at the distance `s` across the trace, as a part of the depth,
    /// for a groove of the width `width`. The floor is a parabola. The
    /// roughness is zero at the center and largest at the rim, and it ends
    /// a little past the rim. A levee lies outside each rim.
    pub(crate) fn profile(&self, s: f64, width: f64, rough: f64, lump: f64) -> f64 {
        let c = 0.5 * width;
        let t = s / c;
        let a = t.abs();
        let floor = (1.0 - t * t).max(0.0);
        let wall = t * t * (1.0 - smoothstep(1.0, 1.0 + ROUGH_REACH, a));
        let band = (LEVEE_WIDTH * width).min(self.radius - c);
        let v = (s.abs() - c) / band;
        let levee = if v > 0.0 && v < 1.0 {
            6.75 * v * (1.0 - v) * (1.0 - v)
        } else {
            0.0
        };
        floor + ROUGH * rough * wall - LEVEE * (1.0 + LUMP * lump) * levee
    }

    /// The new level of a texel with the level `start` from before the
    /// stroke, at a place on the line and at the unit direction `p`.
    pub(crate) fn level(&self, start: u16, at: LinePoint, p: V3) -> u16 {
        let change = self.change(
            at,
            self.depth(p),
            self.width_at(p),
            self.rough(p),
            self.lump(p),
        );
        if change == 0.0 {
            return start;
        }
        let old = f64::from(start);
        let new = (old + (0.5 - change).floor()).clamp(0.0, 65535.0);
        self.spec.limits.apply(old, new) as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::{Elevation, FACES};
    use crate::math::{angle, lonlat_to_dir};

    const WORLD_KM: f64 = 1000.0;
    const RADIUS: f64 = 0.05;

    fn spec() -> Gouge {
        Gouge {
            depth_m: 300.0,
            width_km: 20.0,
            world_km: WORLD_KM,
            seed: 3,
            limits: Limits::default(),
        }
    }

    fn flat(n: usize) -> Heightmap {
        Heightmap::new(n, Elevation::default().level(-2000.0))
    }

    /// Paints a stroke through `points` in one undo step.
    fn paint(map: &mut Heightmap, spec: Gouge, points: &[V3], radius: f64, flow: f64) {
        let mut stroke = GougeStroke::new(spec, map.face_size(), map.elevation());
        map.begin_stroke();
        for &p in points {
            let plan = stroke.stamp(map, p, radius, 0.5, flow);
            map.gouge(&plan);
        }
        map.end_stroke();
    }

    /// Points from `a` to `b` in degrees of longitude and latitude.
    fn points(a: (f64, f64), b: (f64, f64), count: usize) -> Vec<V3> {
        (0..count)
            .map(|i| {
                let t = i as f64 / (count - 1) as f64;
                lonlat_to_dir(a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            })
            .collect()
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        let n = map.face_size();
        let mut out = Vec::new();
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    out.push(map.get(face, x as i64, y as i64));
                }
            }
        }
        out
    }

    /// The plan of a stroke of two points along the equator.
    fn plan(spec: Gouge) -> GougePlan {
        let map = flat(1024);
        let mut stroke = GougeStroke::new(spec, 1024, map.elevation());
        stroke.stamp(&map, lonlat_to_dir(0.0, 0.0), RADIUS, 0.5, 1.0);
        stroke.stamp(&map, lonlat_to_dir(1.0, 0.0), RADIUS, 0.5, 1.0)
    }

    /// The place at the distance `ur` along the line in brush radii and at
    /// the distance `s` to the left of the trace, inside the line.
    fn at(plan: &GougePlan, ur: f64, s: f64) -> LinePoint {
        LinePoint {
            u: ur * plan.radius,
            across: s,
            past: 0.0,
            flow: 1.0,
            end: 1.0,
        }
    }

    /// The direction of a place on a stroke along the equator.
    fn dir(ur: f64, s: f64) -> V3 {
        lonlat_to_dir((ur * RADIUS).to_degrees(), s.to_degrees())
    }

    /// The cut at a place with the mean depth and width and no roughness.
    fn smooth_cut(plan: &GougePlan, at: LinePoint) -> f64 {
        plan.change(at, plan.depth_levels(), plan.width, 0.0, 0.0)
    }

    /// The cut at a place on a stroke along the equator, with the fields of
    /// the plan there.
    fn field_cut(plan: &GougePlan, ur: f64, s: f64) -> f64 {
        let p = dir(ur, s);
        let place = at(plan, ur, s);
        plan.change(
            place,
            plan.depth(p),
            plan.width_at(p),
            plan.rough(p),
            plan.lump(p),
        )
    }

    #[test]
    fn the_depth_and_the_width_set_the_groove() {
        let one = plan(spec());
        let deep = plan(Gouge {
            depth_m: 600.0,
            ..spec()
        });
        let wide = plan(Gouge {
            width_km: 40.0,
            ..spec()
        });
        assert!((one.width - 0.02).abs() < 1e-12, "{}", one.width);
        assert!((wide.width - 0.04).abs() < 1e-12, "{}", wide.width);
        let depth = one.depth_levels();
        let full = 300.0 / Elevation::default().meters_per_level();
        assert!((depth - full).abs() < 1e-9);
        let c = 0.5 * one.width;
        for i in 0..100 {
            let ur = 0.1 * f64::from(i);
            // The trace has the full depth, with any roughness.
            let center = one.change(at(&one, ur, 0.0), depth, one.width, 1.0, 0.0);
            assert!((center - depth).abs() < 1e-9, "{center} for {depth}");
            let center_deep = smooth_cut(&deep, at(&deep, ur, 0.0));
            assert!((center_deep - 2.0 * depth).abs() < 1e-9);
            // The groove ends at the half width, on both sides.
            for sign in [-1.0, 1.0] {
                let inside = smooth_cut(&one, at(&one, ur, sign * 0.9 * c));
                assert!(inside > 0.15 * depth, "{inside} inside the rim");
                assert!(smooth_cut(&one, at(&one, ur, sign * c)).abs() < 1e-9);
                let half = smooth_cut(&one, at(&one, ur, sign * 0.5 * c));
                assert!((half - 0.75 * depth).abs() < 1e-9, "{half}");
                let wide_half = smooth_cut(&wide, at(&wide, ur, sign * c));
                assert!((wide_half - 0.75 * depth).abs() < 1e-9, "{wide_half}");
            }
        }
        // The mean depth over the field is about the depth.
        let mut mean = 0.0;
        for i in 0..400 {
            mean += one.depth(dir(0.1 * f64::from(i), 0.0)) / 400.0;
        }
        assert!((mean - depth).abs() < 0.2 * depth, "a mean depth of {mean}");
        // The width is the brush radius at most, and 4 texel steps at least.
        let widest = plan(Gouge {
            width_km: 100.0,
            ..spec()
        });
        assert_eq!(widest.width, RADIUS);
        let narrow = plan(Gouge {
            width_km: 0.5,
            ..spec()
        });
        assert_eq!(narrow.width, MIN_WIDTH_TEXELS * FRAC_PI_2 / 1024.0);
    }

    #[test]
    fn the_groove_has_a_round_floor_rough_walls_and_debris_on_its_sides() {
        let plan = plan(spec());
        let depth = plan.depth_levels();
        let mut rough_most = 0.0f64;
        for i in 0..200 {
            let ur = 0.1 * f64::from(i);
            let local = 0.5 * plan.width_at(dir(ur, 0.0));
            let band = (2.0 * LEVEE_WIDTH * local).min(RADIUS - local);
            // The floor curves up on both sides of the center.
            let h = 0.05 * local;
            for k in -4..=4 {
                let s = f64::from(k) * h;
                let ground = |s: f64| -field_cut(&plan, ur, s);
                let curve = ground(s - h) - 2.0 * ground(s) + ground(s + h);
                assert!(curve > 0.0, "a curve of {curve} at {s} along {ur}");
            }
            // The walls are rough, and the center is not.
            let p = dir(ur, 0.0);
            let smooth = |s: f64| {
                let q = dir(ur, s);
                plan.change(at(&plan, ur, s), plan.depth(q), plan.width_at(q), 0.0, 0.0)
            };
            assert!((field_cut(&plan, ur, 0.0) - smooth(0.0)).abs() < 1e-9);
            for k in 0..10 {
                let s = (0.6 + 0.04 * f64::from(k)) * local;
                rough_most = rough_most.max((field_cut(&plan, ur, s) - smooth(s)).abs());
            }
            // The ground goes up past the rim on both sides.
            for sign in [-1.0, 1.0] {
                let s = sign * (local + band / 3.0);
                let raise = -field_cut(&plan, ur, s);
                assert!(raise > 0.05 * plan.depth(p), "a levee of {raise}");
            }
            // Far from the groove, the ground does not change.
            assert_eq!(field_cut(&plan, ur, local + band + 0.01), 0.0);
        }
        assert!(rough_most > 0.05 * depth, "a roughness of {rough_most}");
        assert!(rough_most < ROUGH * (1.0 + DEPTH_CHANGE) * depth);
    }

    #[test]
    fn the_seeded_field_changes_the_depth_and_the_width_along_the_stroke() {
        let other = plan(Gouge { seed: 4, ..spec() });
        let plan = plan(spec());
        // Places a texel apart along a line of 20 brush radii.
        let step = FRAC_PI_2 / 1024.0;
        let places: Vec<V3> = (0..(20.0 * RADIUS / step) as usize)
            .map(|i| lonlat_to_dir((i as f64 * step).to_degrees(), 1.0))
            .collect();
        let range = |v: &[f64]| {
            v.iter()
                .fold((f64::MAX, f64::MIN), |(a, b), &x| (a.min(x), b.max(x)))
        };
        let depths: Vec<f64> = places.iter().map(|&p| plan.depth(p)).collect();
        let (low, high) = range(&depths);
        assert!(high > 1.3 * low, "a depth from {low} to {high}");
        assert!(high <= (1.0 + DEPTH_CHANGE) * plan.depth_levels() + 1e-6);
        assert!(low >= (1.0 - DEPTH_CHANGE) * plan.depth_levels() - 1e-6);
        // The depth changes with no jumps.
        for pair in depths.windows(2) {
            let most = DEPTH_CHANGE * (0.7 * 3.0 + 0.3 * 6.0) * step / RADIUS;
            assert!((pair[1] - pair[0]).abs() < most * plan.depth_levels());
        }
        let widths: Vec<f64> = places.iter().map(|&p| plan.width_at(p)).collect();
        let (low, high) = range(&widths);
        assert!(high > 1.2 * low, "a width from {low} to {high}");
        assert!(high <= RADIUS && low >= MIN_WIDTH_TEXELS * step);
        // Another seed gives another field.
        let mut differ = 0;
        for &p in &places {
            differ += usize::from(plan.depth(p) != other.depth(p));
            differ += usize::from(plan.width_at(p) != other.width_at(p));
            differ += usize::from(plan.rough(p) != other.rough(p));
        }
        assert!(differ > 2 * places.len(), "{differ} places differ");
        // On the ground, the groove is deeper in some places than in others.
        let mut map = flat(512);
        let base = f64::from(map.base());
        paint(
            &mut map,
            spec(),
            &points((0.0, 0.0), (20.0, 0.0), 40),
            RADIUS,
            1.0,
        );
        let floors: Vec<f64> = (0..60)
            .map(|i| {
                let p = lonlat_to_dir(3.0 + 0.25 * f64::from(i), 0.0);
                let (face, x, y) = map.texel_of(p);
                base - f64::from(map.get(face, x as i64, y as i64))
            })
            .collect();
        let (low, high) = range(&floors);
        assert!(
            low > 0.0 && high > 1.3 * low,
            "a floor from {low} to {high}"
        );
    }

    #[test]
    fn a_second_pass_in_one_stroke_does_not_cut_again() {
        let mut once = flat(512);
        let mut twice = flat(512);
        let base = f64::from(once.base());
        let there = points((0.0, 0.0), (8.0, 0.0), 17);
        let mut back = there.clone();
        back.extend(there.iter().rev().skip(1));
        paint(&mut once, spec(), &there, RADIUS, 1.0);
        paint(&mut twice, spec(), &back, RADIUS, 1.0);
        let most =
            (1.0 + DEPTH_CHANGE) * spec().depth_m / Elevation::default().meters_per_level() + 1.0;
        let lowest = levels(&twice).into_iter().min().unwrap_or(0);
        assert!(base - f64::from(lowest) <= most, "{lowest} below {base}");
        // Away from the turn, the first pass gives each place.
        let n = once.face_size();
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    let p = once.texel_dir(face, x, y);
                    if angle(p, lonlat_to_dir(4.0, 0.0)) > 0.06 {
                        continue;
                    }
                    let (a, b) = (
                        once.get(face, x as i64, y as i64),
                        twice.get(face, x as i64, y as i64),
                    );
                    assert_eq!(a, b, "a second cut");
                }
            }
        }
    }

    #[test]
    fn the_change_reaches_past_the_brush_by_one_radius_at_most() {
        let spec = Gouge {
            width_km: 100.0,
            depth_m: 3000.0,
            ..spec()
        };
        let mut map = flat(512);
        let base = map.base();
        let line = points((0.0, 0.0), (10.0, 3.0), 11);
        paint(&mut map, spec, &line, RADIUS, 1.0);
        let fine = points((0.0, 0.0), (10.0, 3.0), 600);
        let n = map.face_size();
        let mut changed = 0;
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    if map.get(face, x as i64, y as i64) == base {
                        continue;
                    }
                    changed += 1;
                    let p = map.texel_dir(face, x, y);
                    let near = fine.iter().map(|&c| angle(c, p)).fold(f64::MAX, f64::min);
                    assert!(near < 2.0 * RADIUS, "a change at {near}");
                }
            }
        }
        assert!(changed > 1500, "{changed} texels changed");
    }

    #[test]
    fn equal_strokes_give_equal_levels_and_one_undo_puts_back_the_ground() {
        let mut a = flat(512);
        let mut b = flat(512);
        let before = levels(&a);
        let line = points((0.0, 0.0), (3.0, 1.0), 7);
        paint(&mut a, spec(), &line, RADIUS, 0.8);
        paint(&mut b, spec(), &line, RADIUS, 0.8);
        assert_eq!(levels(&a), levels(&b));
        assert_ne!(levels(&a), before);
        assert!(a.undo());
        assert_eq!(levels(&a), before);
    }
}
