//! The abyssal hills brush.
//!
//! The brush paints the abyssal hills of the Ocean ridge flank on any sea
//! floor. It is a line brush, as the Ocean ridge brush is: the pen draws a
//! line, and each texel near the line gets a place on it, the distance
//! along the line and the distance across it. The hills are a function of
//! that place, so the faults run along the stroke and bend with it. The
//! line field of the Ocean ridge mode bends that place, so the faults also
//! bend at each scale on a straight stroke, and they are as long as the
//! faults of a ridge. A plan
//! lays the hills on the ground from before the stroke, so a later plan can
//! lay the part near the new points again. A step takes all the points since
//! the last step.

use std::f64::consts::FRAC_PI_2;
use std::ops::Deref;

use crate::cube::Elevation;
use crate::heightmap::{Limits, MAX_BRUSH_RADIUS, falloff};
use crate::line::{LinePlan, LinePoint, REACH, StrokeLine, TAPER, smoothstep};
use crate::line_field::LineField;
use crate::math::V3;
use crate::ridge::{
    Faulting, HILL_LENGTH_RANGE, HILL_WARP_RANGE, LINE_ALONG_FINE, LINE_ALONG_SLOPE, LINE_COARSE,
    LINE_SLOPE, RIDGE_HILL_LENGTH, RidgePlan, TAPER_WIDTH, fit_of, hill_place, patch_noise,
    patch_of,
};
use crate::seamount::PenPlace;

const SALT_LINE: u32 = 0x6162_6c66;

/// The settings of an abyssal hills stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AbyssalHills {
    /// The full spreading rate of the floor, in millimeters per year. It
    /// sets the height, the width, the spacing, and the length of the
    /// hills, as on the flank of an ocean ridge.
    pub rate: f64,
    /// The height of the hills, from 0 to 2. At 1 it is the height of real
    /// sea floor at the spreading rate.
    pub hills: f64,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    /// The seed of the hills.
    pub seed: u32,
    pub limits: Limits,
    /// Whether the hills grow to the texel size of the map, as for
    /// `Ridge::fit`.
    pub fit: bool,
    /// The size of the hills, from 1 to 10 times their real size, as for
    /// `Ridge::scale`.
    pub scale: f64,
    /// The length and the warp of the hills, as for `Ridge::length` and
    /// `Ridge::warp`.
    pub length: f64,
    pub warp: f64,
}

/// One part of the texels that new points of an abyssal hills stroke change,
/// and the segments of the line that give the levels there.
#[derive(Clone, Debug)]
pub struct AbyssalPlan {
    /// The settings, inside their limits.
    pub spec: AbyssalHills,
    /// The brush radius, in radians: half of the width of the hills.
    pub radius: f64,
    /// The part of the radius with the full height.
    pub hardness: f64,
    pub line: LinePlan,
    pub(crate) faulting: Faulting,
}

impl Deref for AbyssalPlan {
    type Target = LinePlan;

    fn deref(&self) -> &LinePlan {
        &self.line
    }
}

/// The line of one abyssal hills stroke.
#[derive(Clone, Debug)]
pub struct AbyssalStroke {
    spec: AbyssalHills,
    face_size: usize,
    elevation: Elevation,
    line: Option<StrokeLine>,
    hardness: f64,
    /// The number of points that the plans so far cover.
    from: usize,
}

impl AbyssalStroke {
    /// Starts a stroke on a heightmap with `face_size` texels along one side
    /// of a face and the range `elevation`.
    pub fn new(spec: AbyssalHills, face_size: usize, elevation: Elevation) -> AbyssalStroke {
        let spec = AbyssalHills {
            rate: spec.rate.max(1.0),
            hills: spec.hills.clamp(0.0, 2.0),
            world_km: spec.world_km.max(1.0),
            scale: spec.scale.clamp(1.0, 10.0),
            length: spec
                .length
                .clamp(HILL_LENGTH_RANGE[0], HILL_LENGTH_RANGE[1]),
            warp: spec.warp.clamp(HILL_WARP_RANGE[0], HILL_WARP_RANGE[1]),
            ..spec
        };
        AbyssalStroke {
            spec,
            face_size,
            elevation,
            line: None,
            hardness: 0.0,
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

    /// Adds a place of the pen to the line. The first place sets the radius
    /// and the hardness of the stroke. The flow sets the height of the hills
    /// along the line. The hills show once the line has two points.
    pub fn push(&mut self, place: PenPlace) {
        self.line_of(place.radius, place.hardness)
            .push(place.center, place.flow.clamp(0.0, 1.0));
    }

    /// Whether the line has points that no plan covers yet.
    pub fn is_waiting(&self) -> bool {
        self.from < self.len()
    }

    /// The plans of the texels that change with the points since the last
    /// call. Each plan has one rectangle of at most `PART_TEXELS` texels. The
    /// number of points in each call does not change the hills.
    pub fn plans(&mut self) -> Vec<AbyssalPlan> {
        let Some(line) = &self.line else {
            return Vec::new();
        };
        let parts = line.parts(self.from);
        let radius = line.radius();
        self.from = line.len();
        let faulting = self.faulting();
        let plan = |line| AbyssalPlan {
            spec: self.spec,
            radius,
            hardness: self.hardness,
            line,
            faulting,
        };
        parts.into_iter().map(plan).collect()
    }

    /// The line of the stroke. The first call makes it.
    fn line_of(&mut self, radius: f64, hardness: f64) -> &mut StrokeLine {
        let n = self.face_size;
        let step = FRAC_PI_2 / n as f64;
        if self.line.is_none() {
            let radius = radius.max(4.0 * step).min(MAX_BRUSH_RADIUS / REACH);
            self.hardness = hardness.clamp(0.0, 0.999);
            self.line = Some(StrokeLine::new(radius, n));
        }
        self.line.as_mut().expect("the line is there")
    }

    /// The faults of the hills on this heightmap.
    fn faulting(&self) -> Faulting {
        let km = self.spec.world_km;
        let half_texel = 0.5 * FRAC_PI_2 / self.face_size as f64 * km;
        Faulting::new(
            self.spec.rate,
            0.0,
            self.spec.hills,
            [
                half_texel,
                fit_of(half_texel, self.spec.fit, self.spec.scale),
            ],
            1000.0 / self.elevation.meters_per_level(),
        )
    }
}

impl AbyssalPlan {
    /// Whether the plan changes nothing.
    pub fn is_empty(&self) -> bool {
        self.line.rects.iter().all(Option::is_none)
    }

    /// The height of the hills above their local mean, in 16-bit steps, at
    /// a place on the line and its unit direction `p`.
    pub(crate) fn hills(&self, at: LinePoint, p: V3) -> f64 {
        let f = &self.faulting;
        let (seed, km) = (self.spec.seed, self.spec.world_km);
        let bend = self.line_field().bend(p);
        let across = (at.across + bend[0]) * km;
        let shape = [self.spec.length * RIDGE_HILL_LENGTH, self.spec.warp, f.fit];
        let place = hill_place(seed, [(at.u + bend[1]) * km, across], across, shape);
        let patch = patch_of(patch_noise(p, km / f.fit.sqrt(), seed));
        let height = RidgePlan::hills(seed, f, 0, 0, place, patch)
            + RidgePlan::texture(seed, f, 0, 0, place, patch[0])
            - f.hill_mean * patch[0] * patch[1];
        height * f.level
    }

    /// The field that bends the hills, as the line field of a ridge.
    pub(crate) fn line_field(&self) -> LineField {
        let r = self.radius;
        LineField {
            seed: self.spec.seed ^ SALT_LINE,
            coarse: LINE_COARSE * r,
            texel: FRAC_PI_2 / self.line.face_size as f64,
            along_fine: LINE_ALONG_FINE * r,
            slope: LINE_SLOPE,
            along_slope: LINE_ALONG_SLOPE,
        }
    }

    /// The weight of the hills at a place on the line: the flow, times the
    /// falloff of the brush across the line, times the taper near an end.
    /// Near an end, the hills are also narrower.
    pub(crate) fn weight(&self, at: LinePoint) -> f64 {
        let r = self.radius;
        let taper = smoothstep(0.0, TAPER * r, at.end);
        let width = r * (TAPER_WIDTH + (1.0 - TAPER_WIDTH) * taper);
        let d = at.across.hypot(at.past) / width;
        if d >= 1.0 {
            return 0.0;
        }
        at.flow * taper * falloff(d, self.hardness)
    }

    /// The new level of a texel with the level `start` from before the
    /// stroke, at a place on the line and its unit direction `p`.
    pub(crate) fn level(&self, start: u16, at: LinePoint, p: V3) -> u16 {
        let weight = self.weight(at);
        if weight <= 0.0 {
            return start;
        }
        let change = self.hills(at, p) * weight;
        let old = f64::from(start);
        let new = (old + (change + 0.5).floor()).clamp(0.0, 65535.0);
        self.spec.limits.apply(old, new) as u16
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::FACES;
    use crate::heightmap::Heightmap;
    use crate::line::{LINE_SEGMENTS, PART_TEXELS};
    use crate::math::{angle, lonlat_to_dir, normalize};

    const WORLD_KM: f64 = 1000.0;

    fn spec() -> AbyssalHills {
        AbyssalHills {
            rate: 110.0,
            hills: 1.0,
            world_km: WORLD_KM,
            seed: 3,
            limits: Limits::default(),
            fit: false,
            scale: 1.0,
            length: 1.0,
            warp: 0.0,
        }
    }

    fn flat(n: usize) -> Heightmap {
        Heightmap::new(n, Elevation::default().level(-4000.0))
    }

    /// Paints a stroke through `points` in one undo step.
    fn paint(map: &mut Heightmap, spec: AbyssalHills, points: &[V3], radius: f64, flow: f64) {
        let mut stroke = AbyssalStroke::new(spec, map.face_size(), map.elevation());
        map.begin_stroke();
        for &p in points {
            stroke.push(place(p, radius, flow));
            for plan in stroke.plans() {
                map.abyssal(&plan);
            }
        }
        map.end_stroke();
    }

    fn place(center: V3, radius: f64, flow: f64) -> PenPlace {
        PenPlace {
            center,
            radius,
            hardness: 0.5,
            flow,
            joined: false,
        }
    }

    /// The first plan of a stroke through `points`.
    fn plan_through(spec: AbyssalHills, points: &[V3]) -> AbyssalPlan {
        let mut stroke = AbyssalStroke::new(spec, 512, Elevation::default());
        for &p in points {
            stroke.push(place(p, 0.05, 1.0));
        }
        stroke.plans().remove(0)
    }

    /// A scribble of 7 rows that are 0.35 brush radii apart, with points as
    /// far apart as the stamps of the app.
    fn scribble(radius: f64) -> Vec<V3> {
        let mut out = Vec::new();
        for row in 0..7 {
            for i in 0..=40 {
                let part = f64::from(i) / 40.0 - 0.5;
                let part = if row % 2 == 0 { part } else { -part };
                let (x, y) = (4.8 * part * radius, 0.35 * f64::from(row) * radius);
                out.push(lonlat_to_dir(x.to_degrees(), y.to_degrees()));
            }
        }
        out
    }

    /// The levels of a stroke whose steps take `each` points.
    fn in_steps(n: usize, line: &[V3], radius: f64, each: usize) -> Vec<u16> {
        let mut map = flat(n);
        let mut stroke = AbyssalStroke::new(spec(), n, map.elevation());
        map.begin_stroke();
        for points in line.chunks(each) {
            for &p in points {
                stroke.push(place(p, radius, 0.7));
            }
            assert!(stroke.is_waiting());
            for plan in stroke.plans() {
                map.abyssal(&plan);
            }
            assert!(!stroke.is_waiting());
        }
        map.end_stroke();
        levels(&map)
    }

    /// The levels that one plan with all segments of the line gives.
    fn whole(n: usize, line: &[V3], radius: f64) -> Vec<u16> {
        let mut map = flat(n);
        let mut stroke = AbyssalStroke::new(spec(), n, map.elevation());
        for &p in line {
            stroke.push(place(p, radius, 0.7));
        }
        let all = stroke.line.as_ref().unwrap();
        let line = all.plan_of(0, all.len() - 1);
        let plan = AbyssalPlan {
            line,
            ..stroke.plans().remove(0)
        };
        map.begin_stroke();
        map.abyssal(&plan);
        map.end_stroke();
        levels(&map)
    }

    #[test]
    fn the_steps_of_a_stroke_give_the_levels_of_the_whole_line() {
        let curve = arc((0..=60).map(|i| f64::from(i) * 5.0));
        let lines = [
            (scribble(0.1), 0.1),
            (scribble(0.02), 0.02),
            (curve, 0.05),
            (points((38.0, 30.0), (52.0, 40.0), 40), 0.06),
        ];
        for (i, (line, radius)) in lines.into_iter().enumerate() {
            let expected = whole(512, &line, radius);
            for each in [1, 7, line.len()] {
                let found = in_steps(512, &line, radius, each);
                let differ = found.iter().zip(&expected).filter(|(a, b)| a != b);
                assert_eq!(differ.count(), 0, "line {i}, {each} points in a step");
            }
        }
    }

    #[test]
    fn a_step_covers_only_the_ground_near_its_new_points() {
        let radius = 0.08;
        let mut stroke = AbyssalStroke::new(spec(), 8192, Elevation::default());
        let texels = |plans: &[AbyssalPlan]| -> usize {
            let rects = plans.iter().map(|plan| {
                let rects: Vec<_> = plan.rects.iter().flatten().collect();
                assert_eq!(rects.len(), 1);
                assert!(plan.segments.len() <= LINE_SEGMENTS);
                let texels = (rects[0].x1 - rects[0].x0) * (rects[0].y1 - rects[0].y0);
                assert!(texels <= PART_TEXELS, "{texels}");
                texels
            });
            rects.sum()
        };
        let mut most = 0;
        for &p in &scribble(radius) {
            stroke.push(place(p, radius, 1.0));
            most = most.max(texels(&stroke.plans()));
        }
        // The taper, one brush radius past each end, and the blocks at the
        // edge.
        let r = radius / (FRAC_PI_2 / 8192.0);
        assert!((most as f64) < 14.0 * r * r, "{most}");
        assert!(stroke.plans().is_empty());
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

    #[test]
    fn the_hills_appear_under_the_brush_and_not_past_it() {
        let (n, radius) = (512, 0.05);
        let mut map = flat(n);
        let base = map.base();
        let line = points((0.0, 0.0), (12.0, 0.0), 13);
        paint(&mut map, spec(), &line, radius, 1.0);
        let fine = points((0.0, 0.0), (12.0, 0.0), 600);
        let mut changed = 0;
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    let level = map.get(face, x as i64, y as i64);
                    let p = map.texel_dir(face, x, y);
                    let near = fine.iter().map(|&c| angle(c, p)).fold(f64::MAX, f64::min);
                    if near >= radius {
                        assert_eq!(level, base, "a texel past the brush");
                    }
                    changed += usize::from(level != base);
                }
            }
        }
        assert!(changed > 1500, "{changed} texels changed");
    }

    /// The points of an arc of radius 0.15 radians around the place of
    /// longitude and latitude 0, at angles in degrees.
    fn arc(angles: impl Iterator<Item = f64>) -> Vec<V3> {
        angles
            .map(|t| {
                let t = t.to_radians();
                normalize([1.0, 0.15 * t.cos(), 0.15 * t.sin()])
            })
            .collect()
    }

    #[test]
    fn equal_strokes_give_equal_levels_and_one_undo_puts_back_the_ground() {
        let mut a = flat(512);
        let mut b = flat(512);
        let before = levels(&a);
        let line = points((0.0, 0.0), (3.0, 1.0), 7);
        paint(&mut a, spec(), &line, 0.05, 0.8);
        paint(&mut b, spec(), &line, 0.05, 0.8);
        assert_eq!(levels(&a), levels(&b));
        assert_ne!(levels(&a), before);
        assert!(a.undo());
        assert_eq!(levels(&a), before);
    }

    #[test]
    fn the_hills_setting_scales_the_hills() {
        let plan = |hills: f64| {
            let line = [lonlat_to_dir(0.0, 0.0), lonlat_to_dir(1.0, 0.0)];
            plan_through(AbyssalHills { hills, ..spec() }, &line)
        };
        let (none, one, two) = (plan(0.0), plan(1.0), plan(2.0));
        for i in 0..50 {
            let at = LinePoint {
                n: [0.0, 0.0, 1.0],
                u: 0.0003 * f64::from(i),
                across: 0.01,
                past: 0.0,
                flow: 1.0,
                end: 1.0,
            };
            let p = lonlat_to_dir(0.02 * f64::from(i), 0.5);
            assert_eq!(none.hills(at, p), 0.0);
            assert!((two.hills(at, p) - 2.0 * one.hills(at, p)).abs() < 1e-9);
        }
    }

    /// A plan of two points with the Length and Warp settings.
    fn shaped_plan(length: f64, warp: f64) -> AbyssalPlan {
        let spec = AbyssalHills {
            length,
            warp,
            ..spec()
        };
        plan_through(spec, &[lonlat_to_dir(0.0, 0.0), lonlat_to_dir(1.0, 0.0)])
    }

    fn line_point(u: f64, across: f64) -> LinePoint {
        LinePoint {
            n: [0.0, 0.0, 1.0],
            u,
            across,
            past: 0.0,
            flow: 1.0,
            end: 1.0,
        }
    }

    #[test]
    fn half_the_length_gives_the_hills_of_twice_the_distance_along_the_line() {
        let (half, one) = (shaped_plan(0.5, 0.0), shaped_plan(1.0, 0.0));
        let mut differ = 0;
        for i in 0..50 {
            let (u, across) = (0.0003 * f64::from(i), 0.01);
            let p = lonlat_to_dir(0.02 * f64::from(i), 0.5);
            let short = half.hills(line_point(u, across), p);
            // The line field moves both places along the line by `b`.
            let b = one.line_field().bend(p)[1];
            let long = one.hills(line_point(2.0 * u + b, across), p);
            assert!((short - long).abs() < 1e-6, "{short} {long}");
            if short != one.hills(line_point(u, across), p) {
                differ += 1;
            }
        }
        assert!(differ > 40, "{differ} places differ");
    }

    #[test]
    fn the_warp_moves_the_hills_by_a_few_kilometers() {
        let (straight, bent) = (shaped_plan(1.0, 0.0), shaped_plan(1.0, 1.0));
        let km = WORLD_KM;
        let (mut differ, mut largest) = (0, 0.0_f64);
        for i in 0..200 {
            let at = [
                0.00037 * f64::from(i) * km,
                (0.0002 * f64::from(i % 17) - 0.0017) * km,
            ];
            let moved = hill_place(3, at, at[1], [1.0, 1.0, 1.0]);
            largest = largest
                .max((moved[0] - at[0]).abs())
                .max((moved[1] - at[1]).abs());
            let point = line_point(at[0] / km, at[1] / km);
            let p = lonlat_to_dir(0.01 * f64::from(i), 0.5);
            if straight.hills(point, p) != bent.hills(point, p) {
                differ += 1;
            }
        }
        assert!(differ > 150, "{differ} places differ");
        assert!(largest > 1.0 && largest <= 5.0, "largest move {largest} km");
    }

    #[test]
    fn the_start_values_leave_the_place_of_the_hills() {
        for i in 0..20 {
            let at = [13.7 * f64::from(i), -3.1 * f64::from(i)];
            assert_eq!(hill_place(9, at, at[1], [1.0, 0.0, 2.0]), at);
        }
    }

    #[test]
    fn the_stroke_keeps_the_length_and_the_warp_in_their_ranges() {
        let plan = shaped_plan(0.0, 9.0);
        assert_eq!((plan.spec.length, plan.spec.warp), (0.25, 2.0));
        let plan = shaped_plan(5.0, -1.0);
        assert_eq!((plan.spec.length, plan.spec.warp), (2.0, 0.0));
    }
}
