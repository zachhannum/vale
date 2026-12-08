//! The pressure settings of the brush: the curve from pen pressure to the
//! part of a setting, and the settings that pressure changes.

use vale_terrain::Mode;

/// The most points of a pressure curve.
pub const MAX_CURVE_POINTS: usize = 8;
/// The least distance between the x values of two points of a curve.
pub const MIN_GAP: f64 = 0.05;

/// A curve from the pressure of a pen to a part from 0 to 1. It goes through
/// 2 to `MAX_CURVE_POINTS` points. The first point is at x = 0 and the last
/// at x = 1. The x values grow by at least `MIN_GAP` from point to point,
/// and the y values are from 0 to 1 and never drop. Between the points, the
/// curve is a monotone cubic (Fritsch and Carlson, 1980), so it never drops
/// and never goes past a point. A curve of two points is a straight line.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PressureCurve {
    /// The points, and zeros after the last point.
    points: [[f64; 2]; MAX_CURVE_POINTS],
    len: u8,
}

impl PressureCurve {
    /// The straight line from (0, 0) to (1, 1).
    pub const LINEAR: PressureCurve = PressureCurve::fixed([[0.0, 0.0], [1.0, 1.0]]);
    /// A curve that reaches 1 at half the pressure.
    pub const KNEE: PressureCurve = PressureCurve::fixed([[0.0, 0.0], [0.5, 1.0], [1.0, 1.0]]);

    const fn fixed<const N: usize>(fixed: [[f64; 2]; N]) -> PressureCurve {
        let mut points = [[0.0; 2]; MAX_CURVE_POINTS];
        let mut i = 0;
        while i < N {
            points[i] = fixed[i];
            i += 1;
        }
        PressureCurve {
            points,
            len: N as u8,
        }
    }

    /// The curve through `points`, or `None` if the points break a rule of
    /// `PressureCurve`.
    pub fn from_points(points: &[[f64; 2]]) -> Option<PressureCurve> {
        let (first, last) = (points.first()?, points.last()?);
        let good = (2..=MAX_CURVE_POINTS).contains(&points.len())
            && first[0] == 0.0
            && last[0] == 1.0
            && points.iter().all(|p| (0.0..=1.0).contains(&p[1]))
            && points
                .windows(2)
                .all(|w| w[1][0] - w[0][0] >= MIN_GAP - 1e-9 && w[1][1] >= w[0][1]);
        good.then(|| {
            let mut curve = PressureCurve {
                points: [[0.0; 2]; MAX_CURVE_POINTS],
                len: points.len() as u8,
            };
            curve.points[..points.len()].copy_from_slice(points);
            curve
        })
    }

    pub fn points(&self) -> &[[f64; 2]] {
        &self.points[..usize::from(self.len)]
    }

    /// The value of the curve at `x`. An `x` outside 0 to 1 gives the value
    /// at the nearest end.
    pub fn eval(&self, x: f64) -> f64 {
        let p = self.points();
        let x = if x >= 0.0 { x.min(1.0) } else { 0.0 };
        let k = (0..p.len() - 1)
            .find(|&k| x <= p[k + 1][0])
            .unwrap_or(p.len() - 2);
        let m = self.tangents();
        let ([x0, y0], [x1, y1]) = (p[k], p[k + 1]);
        let h = x1 - x0;
        let t = (x - x0) / h;
        let (t2, t3) = (t * t, t * t * t);
        let y = (2.0 * t3 - 3.0 * t2 + 1.0) * y0
            + (t3 - 2.0 * t2 + t) * h * m[k]
            + (-2.0 * t3 + 3.0 * t2) * y1
            + (t3 - t2) * h * m[k + 1];
        y.clamp(y0, y1)
    }

    /// The slope of the curve at each point, by the method of Fritsch and
    /// Carlson. The slope at an end is the slope of the line to the next
    /// point.
    fn tangents(&self) -> [f64; MAX_CURVE_POINTS] {
        let p = self.points();
        let n = p.len();
        let mut d = [0.0; MAX_CURVE_POINTS];
        for k in 0..n - 1 {
            d[k] = (p[k + 1][1] - p[k][1]) / (p[k + 1][0] - p[k][0]);
        }
        let mut m = [0.0; MAX_CURVE_POINTS];
        (m[0], m[n - 1]) = (d[0], d[n - 2]);
        for k in 1..n - 1 {
            m[k] = if d[k - 1] * d[k] > 0.0 {
                (d[k - 1] + d[k]) * 0.5
            } else {
                0.0
            };
        }
        for k in 0..n - 1 {
            if d[k] == 0.0 {
                (m[k], m[k + 1]) = (0.0, 0.0);
                continue;
            }
            let (a, b) = (m[k] / d[k], m[k + 1] / d[k]);
            let s = a * a + b * b;
            if s > 9.0 {
                let tau = 3.0 / s.sqrt();
                (m[k], m[k + 1]) = (tau * a * d[k], tau * b * d[k]);
            }
        }
        m
    }

    /// Adds a point at `x`, with `y` kept between the y values of its
    /// neighbors. Returns its index, or `None` if the curve is full or `x`
    /// is less than `MIN_GAP` from another point or outside the curve.
    pub fn insert(&mut self, x: f64, y: f64) -> Option<usize> {
        let n = usize::from(self.len);
        if n >= MAX_CURVE_POINTS || !(x > 0.0 && x < 1.0) {
            return None;
        }
        let i = self.points().iter().position(|p| p[0] > x)?;
        let (prev, next) = (self.points[i - 1], self.points[i]);
        if x - prev[0] < MIN_GAP || next[0] - x < MIN_GAP {
            return None;
        }
        self.points.copy_within(i..n, i + 1);
        self.points[i] = [x, y.clamp(prev[1], next[1])];
        self.len += 1;
        Some(i)
    }

    /// Moves point `i` toward (`x`, `y`). Its x value stays at least
    /// `MIN_GAP` from its neighbors, and its y value stays between theirs.
    /// The end points keep their x values.
    pub fn move_point(&mut self, i: usize, x: f64, y: f64) {
        let n = usize::from(self.len);
        if i >= n {
            return;
        }
        let x = if i == 0 || i == n - 1 {
            self.points[i][0]
        } else {
            x.clamp(
                self.points[i - 1][0] + MIN_GAP,
                self.points[i + 1][0] - MIN_GAP,
            )
        };
        let low = if i == 0 { 0.0 } else { self.points[i - 1][1] };
        let high = if i == n - 1 {
            1.0
        } else {
            self.points[i + 1][1]
        };
        self.points[i] = [x, y.clamp(low, high)];
    }

    /// Removes the inner point `i`. Returns false for an end point.
    pub fn remove(&mut self, i: usize) -> bool {
        let n = usize::from(self.len);
        if i == 0 || i + 1 >= n {
            return false;
        }
        self.points.copy_within(i + 1..n, i);
        self.points[n - 1] = [0.0; 2];
        self.len -= 1;
        true
    }
}

impl Default for PressureCurve {
    fn default() -> PressureCurve {
        PressureCurve::LINEAR
    }
}

/// A setting that the pressure of a pen can change during a stroke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PressureTarget {
    Size,
    Hardness,
    Flow,
    Opacity,
    Raise,
    Lower,
    Grain,
    Density,
    Height,
    Hills,
    Width,
}

/// The least part of the size that a pen gives.
pub const SIZE_FLOOR: f64 = 0.15;

impl PressureTarget {
    pub const ALL: [PressureTarget; 11] = [
        PressureTarget::Size,
        PressureTarget::Hardness,
        PressureTarget::Flow,
        PressureTarget::Opacity,
        PressureTarget::Raise,
        PressureTarget::Lower,
        PressureTarget::Grain,
        PressureTarget::Density,
        PressureTarget::Height,
        PressureTarget::Hills,
        PressureTarget::Width,
    ];

    pub fn label(self) -> &'static str {
        match self {
            PressureTarget::Size => "Size",
            PressureTarget::Hardness => "Hardness",
            PressureTarget::Flow => "Flow",
            PressureTarget::Opacity => "Opacity",
            PressureTarget::Raise => "Raise",
            PressureTarget::Lower => "Lower",
            PressureTarget::Grain => "Grain",
            PressureTarget::Density => "Density",
            PressureTarget::Height => "Height",
            PressureTarget::Hills => "Hills",
            PressureTarget::Width => "Width",
        }
    }

    /// The name in a file.
    pub fn key(self) -> &'static str {
        match self {
            PressureTarget::Size => "size",
            PressureTarget::Hardness => "hardness",
            PressureTarget::Flow => "flow",
            PressureTarget::Opacity => "opacity",
            PressureTarget::Raise => "raise",
            PressureTarget::Lower => "lower",
            PressureTarget::Grain => "grain",
            PressureTarget::Density => "density",
            PressureTarget::Height => "height",
            PressureTarget::Hills => "hills",
            PressureTarget::Width => "width",
        }
    }

    pub fn from_key(key: &str) -> Option<PressureTarget> {
        PressureTarget::ALL.into_iter().find(|t| t.key() == key)
    }

    /// The part of the setting at no pressure.
    pub fn floor(self) -> f64 {
        match self {
            PressureTarget::Size => SIZE_FLOOR,
            _ => 0.0,
        }
    }

    fn bit(self) -> u16 {
        1 << self as u16
    }
}

/// A set of pressure targets.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PressureTargets(u16);

impl PressureTargets {
    pub const NONE: PressureTargets = PressureTargets(0);

    pub fn of(targets: &[PressureTarget]) -> PressureTargets {
        PressureTargets(targets.iter().fold(0, |bits, t| bits | t.bit()))
    }

    pub fn contains(self, target: PressureTarget) -> bool {
        self.0 & target.bit() != 0
    }

    pub fn set(&mut self, target: PressureTarget, on: bool) {
        if on {
            self.0 |= target.bit();
        } else {
            self.0 &= !target.bit();
        }
    }

    pub fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The targets of the set, in the order of `PressureTarget::ALL`.
    pub fn iter(self) -> impl Iterator<Item = PressureTarget> {
        PressureTarget::ALL
            .into_iter()
            .filter(move |&t| self.contains(t))
    }
}

/// The pressure targets that a brush mode offers. The line modes and the
/// abyssal hills and scarp modes take their size and hardness from the
/// first sample, so they do not offer the size or the hardness.
/// In a mode that paints an area, the size is the width of the band.
pub fn pressure_targets(mode: Mode) -> &'static [PressureTarget] {
    use PressureTarget::*;
    match mode {
        Mode::Raise
        | Mode::Lower
        | Mode::Smooth
        | Mode::Flatten
        | Mode::Terrace
        | Mode::Shape
        | Mode::Carve
        | Mode::Ridge
        | Mode::Deposit
        | Mode::Erode
        | Mode::Weather
        | Mode::Uplift
        | Mode::Warp
        | Mode::Push => &[Size, Hardness, Flow],
        Mode::Noise => &[Size, Hardness, Flow, Raise, Lower, Grain],
        Mode::Paint => &[Size, Hardness, Flow, Opacity],
        Mode::Seamounts => &[Size, Hardness, Flow, Height, Density],
        Mode::Plateau | Mode::Margin => &[Size, Hardness, Flow],
        Mode::OceanRidge => &[Flow, Hills],
        Mode::Range | Mode::Hotspot | Mode::Trench | Mode::AbyssalHills | Mode::IslandChain => {
            &[Flow]
        }
        Mode::Scarp => &[Flow, Width],
        Mode::Basin | Mode::Mountains | Mode::Island => &[Size],
    }
}

/// The pressure targets of the Polygon brush.
pub const POLYGON_BRUSH_TARGETS: &[PressureTarget] = &[PressureTarget::Size];

/// The pressure settings of one brush: the settings that pressure changes,
/// and the curve.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Pressure {
    pub targets: PressureTargets,
    pub curve: PressureCurve,
}

impl Pressure {
    /// The default pressure settings of a brush mode.
    pub fn for_mode(mode: Mode) -> Pressure {
        let targets = pressure_targets(mode);
        let knee = matches!(
            mode,
            Mode::Paint
                | Mode::OceanRidge
                | Mode::Range
                | Mode::Hotspot
                | Mode::IslandChain
                | Mode::Trench
                | Mode::Basin
                | Mode::Mountains
                | Mode::Island
        );
        Pressure {
            targets: if targets.contains(&PressureTarget::Flow) {
                PressureTargets::of(&[PressureTarget::Flow])
            } else {
                PressureTargets::of(targets)
            },
            curve: if knee {
                PressureCurve::KNEE
            } else {
                PressureCurve::LINEAR
            },
        }
    }

    /// The default pressure settings of the Polygon brush.
    pub fn polygon_brush() -> Pressure {
        Pressure {
            targets: PressureTargets::of(&[PressureTarget::Size]),
            curve: PressureCurve::LINEAR,
        }
    }

    /// The part of the setting `target` that a sample gives. `pen` is the
    /// pressure of a pen, or `None` for a mouse or a finger. With no pen or
    /// with `target` off, the part is 1. Else it goes along the curve from
    /// the floor of `target` to 1.
    pub fn scale(&self, target: PressureTarget, pen: Option<f64>) -> f64 {
        match pen {
            Some(p) if self.targets.contains(target) => {
                let floor = target.floor();
                floor + (1.0 - floor) * self.curve.eval(p)
            }
            _ => 1.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const MODES: [Mode; 29] = [
        Mode::Raise,
        Mode::Lower,
        Mode::Smooth,
        Mode::Flatten,
        Mode::Paint,
        Mode::Terrace,
        Mode::Shape,
        Mode::Carve,
        Mode::Ridge,
        Mode::Deposit,
        Mode::Erode,
        Mode::Weather,
        Mode::Uplift,
        Mode::Warp,
        Mode::OceanRidge,
        Mode::Range,
        Mode::Push,
        Mode::Noise,
        Mode::Basin,
        Mode::Seamounts,
        Mode::AbyssalHills,
        Mode::Margin,
        Mode::Hotspot,
        Mode::Plateau,
        Mode::Trench,
        Mode::Scarp,
        Mode::IslandChain,
        Mode::Mountains,
        Mode::Island,
    ];

    #[test]
    fn each_mode_lists_its_targets_and_has_its_default_on() {
        for mode in MODES {
            let list = pressure_targets(mode);
            let defaults = Pressure::for_mode(mode).targets;
            assert!(defaults.iter().all(|t| list.contains(&t)), "{mode:?}");
            if matches!(mode, Mode::Basin | Mode::Mountains | Mode::Island) {
                assert_eq!(list, [PressureTarget::Size]);
                assert_eq!(defaults, PressureTargets::of(&[PressureTarget::Size]));
            } else {
                assert!(list.contains(&PressureTarget::Flow), "{mode:?}");
                assert_eq!(defaults, PressureTargets::of(&[PressureTarget::Flow]));
            }
        }
        let polygon = Pressure::polygon_brush();
        assert_eq!(polygon.targets, PressureTargets::of(POLYGON_BRUSH_TARGETS));
        assert_eq!(polygon.curve, PressureCurve::LINEAR);
    }

    #[test]
    fn the_sea_floor_modes_and_the_noise_list_their_targets() {
        use PressureTarget::*;
        assert_eq!(
            pressure_targets(Mode::Noise),
            &[Size, Hardness, Flow, Raise, Lower, Grain]
        );
        for mode in [Mode::Seamounts, Mode::Plateau, Mode::Margin] {
            assert!(pressure_targets(mode).starts_with(&[Size, Hardness, Flow]));
        }
        for mode in [Mode::Range, Mode::Hotspot, Mode::Trench, Mode::AbyssalHills] {
            assert_eq!(pressure_targets(mode), &[Flow]);
        }
        let all = PressureTargets::of(&PressureTarget::ALL);
        assert_eq!(all.iter().count(), PressureTarget::ALL.len());
    }

    #[test]
    fn a_target_goes_from_its_floor_to_one() {
        let pressure = Pressure {
            targets: PressureTargets::of(&[PressureTarget::Size, PressureTarget::Flow]),
            curve: PressureCurve::LINEAR,
        };
        assert_eq!(pressure.scale(PressureTarget::Size, Some(0.0)), SIZE_FLOOR);
        assert_eq!(pressure.scale(PressureTarget::Size, Some(1.0)), 1.0);
        assert_eq!(pressure.scale(PressureTarget::Flow, Some(0.0)), 0.0);
        assert_eq!(pressure.scale(PressureTarget::Hardness, Some(0.0)), 1.0);
        assert_eq!(pressure.scale(PressureTarget::Size, None), 1.0);
        for t in PressureTarget::ALL {
            assert_eq!(PressureTarget::from_key(t.key()), Some(t));
        }
    }

    #[test]
    fn a_curve_of_two_points_is_a_line() {
        let curve = PressureCurve::from_points(&[[0.0, 0.2], [1.0, 0.7]]).unwrap();
        for i in 0..=100 {
            let x = f64::from(i) / 100.0;
            assert!((curve.eval(x) - (0.2 + 0.5 * x)).abs() < 1e-12);
        }
        assert_eq!(PressureCurve::LINEAR.eval(0.3), 0.3);
        assert_eq!(PressureCurve::LINEAR.eval(-1.0), 0.0);
        assert_eq!(PressureCurve::LINEAR.eval(2.0), 1.0);
    }

    /// A random valid curve from a simple generator of numbers.
    fn random_curve(state: &mut u64) -> PressureCurve {
        let mut next = || {
            *state = state
                .wrapping_mul(6_364_136_223_846_793_005)
                .wrapping_add(1_442_695_040_888_963_407);
            (*state >> 11) as f64 / (1u64 << 53) as f64
        };
        let n = 2 + (next() * 7.0) as usize;
        let mut xs: Vec<f64> = (0..n - 2).map(|_| next()).collect();
        xs.sort_by(f64::total_cmp);
        let mut points = vec![[0.0, next() * 0.3]];
        for x in xs {
            let x = x.clamp(0.05, 0.95);
            let last = *points.last().unwrap();
            if x - last[0] >= MIN_GAP && 1.0 - x >= MIN_GAP {
                points.push([x, last[1] + (1.0 - last[1]) * next() * next()]);
            }
        }
        let last = points.last().unwrap()[1];
        points.push([1.0, last + (1.0 - last) * next()]);
        PressureCurve::from_points(&points).unwrap()
    }

    #[test]
    fn a_curve_stays_in_range_and_never_drops() {
        let mut state = 7;
        for _ in 0..500 {
            let curve = random_curve(&mut state);
            let mut last = 0.0;
            for i in 0..=1000 {
                let y = curve.eval(f64::from(i) / 1000.0);
                assert!((0.0..=1.0).contains(&y), "{curve:?}");
                assert!(y >= last, "{curve:?}");
                last = y;
            }
        }
    }

    #[test]
    fn the_knee_passes_its_points() {
        let knee = PressureCurve::KNEE;
        assert_eq!(knee.eval(0.0), 0.0);
        assert!((knee.eval(0.5) - 1.0).abs() < 1e-12);
        assert_eq!(knee.eval(0.75), 1.0);
        assert_eq!(knee.eval(1.0), 1.0);
        assert!(knee.eval(0.25) > 0.25);
    }

    #[test]
    fn a_moved_point_stays_between_its_neighbors() {
        let mut curve = PressureCurve::LINEAR;
        assert_eq!(curve.insert(0.5, 0.5), Some(1));
        curve.move_point(1, 0.99, 2.0);
        assert_eq!(curve.points()[1], [1.0 - MIN_GAP, 1.0]);
        curve.move_point(1, -1.0, -1.0);
        assert_eq!(curve.points()[1], [MIN_GAP, 0.0]);
        // An end point keeps its x value.
        curve.move_point(0, 0.5, 0.0);
        curve.move_point(2, 0.5, 0.5);
        assert_eq!(curve.points(), &[[0.0, 0.0], [MIN_GAP, 0.0], [1.0, 0.5]]);
        // A point too near another one is not added.
        assert_eq!(curve.insert(0.06, 0.0), None);
        assert_eq!(curve.insert(-1.0, 0.0), None);
    }

    #[test]
    fn the_end_points_cannot_be_removed() {
        let mut curve = PressureCurve::KNEE;
        assert!(!curve.remove(0));
        assert!(!curve.remove(2));
        assert!(curve.remove(1));
        assert_eq!(curve, PressureCurve::LINEAR);
        assert!(!curve.remove(1));
    }

    #[test]
    fn a_curve_refuses_bad_points() {
        let bad: [&[[f64; 2]]; 7] = [
            &[[0.0, 0.0]],
            &[[0.1, 0.0], [1.0, 1.0]],
            &[[0.0, 0.0], [0.9, 1.0]],
            &[[0.0, 0.5], [1.0, 0.4]],
            &[[0.0, 0.0], [0.5, 0.5], [0.52, 0.6], [1.0, 1.0]],
            &[[0.0, 0.0], [1.0, 1.5]],
            &[[0.0, 0.0]; 9],
        ];
        for points in bad {
            assert_eq!(PressureCurve::from_points(points), None, "{points:?}");
        }
        let good = [[0.0, 0.0], [0.35, 0.6], [1.0, 1.0]];
        assert_eq!(PressureCurve::from_points(&good).unwrap().points(), &good);
    }
}
