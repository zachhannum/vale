//! The stroke test: a fixed stroke that gives the numbers of the debug panel.
//! The ridge test draws one fixed Ocean ridge stroke, applies it, and gives
//! the time from pen up to the end of the stroke.

use std::time::Instant;

use vale_terrain::Mode;

use super::brush::{BrushSettings, SIZE_POINTS, slerp};
use super::math::{V3, lonlat_to_dir};

/// One stroke of the test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Part {
    pub mode: Mode,
    pub size_points: f32,
    /// True: the pen moves 24 times as fast, so that one frame makes more
    /// stamps than one pass holds.
    pub fast: bool,
    /// The radius of the brush in radians. `None`: the radius of the size
    /// at the zoom of the view.
    pub radius: Option<f64>,
}

const fn part(mode: Mode, size_points: f32, fast: bool) -> Part {
    Part {
        mode,
        size_points,
        fast,
        radius: None,
    }
}

/// The kind of a test.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Kind {
    /// The strokes of `PARTS`. A slow stroke is this many seconds long.
    Brush(f64),
    /// The stroke of `RIDGE_PARTS`.
    Ridge,
}

/// The strokes of the test: slow strokes with the largest brush, and then
/// fast strokes with the smallest brush.
pub const PARTS: [Part; 4] = [
    part(Mode::Raise, *SIZE_POINTS.end(), false),
    part(Mode::Smooth, *SIZE_POINTS.end(), false),
    part(Mode::Raise, *SIZE_POINTS.start(), true),
    part(Mode::Smooth, *SIZE_POINTS.start(), true),
];
/// The stroke of the ridge test. Its radius does not follow the zoom, so
/// each run draws the same ridge.
pub const RIDGE_PARTS: [Part; 1] = [Part {
    mode: Mode::OceanRidge,
    size_points: 36.0,
    fast: false,
    radius: Some(0.05),
}];
/// The length of a slow stroke, in seconds.
pub const SECONDS: f64 = 2.0;
/// The length of a fast stroke, as a part of the length of a slow stroke.
const FAST_TIME: f64 = 0.25;
/// The number of times that a fast stroke goes along the arc.
const FAST_CROSSINGS: usize = 6;
/// Pen samples in one second.
const RATE: f64 = 120.0;
/// The ends of the stroke, as longitude and latitude. The arc is 60 degrees
/// long, and it crosses the face edge at the longitude of 45 degrees.
const ENDS: [(f64, f64); 2] = [(13.0, 20.0), (77.0, 20.0)];

pub struct StrokeTest {
    /// The brush from before the test.
    pub saved: BrushSettings,
    /// The settings of the brush of each stroke, other than its mode and
    /// size.
    base: BrushSettings,
    parts: &'static [Part],
    /// The time of the pen up of the stroke that has not ended.
    pen_up: Option<Instant>,
    /// The seconds from pen up to the end of each stroke that ended.
    times: Vec<(Part, f64)>,
    /// The length of a slow stroke, in seconds.
    seconds: f64,
    /// The number of samples in the stroke.
    samples: usize,
    /// The number of times that the stroke goes along the arc.
    crossings: usize,
    /// The number of strokes that are complete.
    strokes: usize,
    started: Option<Instant>,
    sent: usize,
}

impl StrokeTest {
    pub fn new(saved: BrushSettings, kind: Kind) -> StrokeTest {
        // The ridge test has the default settings, so that each run draws
        // the same ridge.
        let (base, parts, seconds) = match kind {
            Kind::Brush(seconds) => (saved, &PARTS[..], seconds),
            Kind::Ridge => (BrushSettings::default(), &RIDGE_PARTS[..], SECONDS),
        };
        StrokeTest {
            saved,
            base,
            parts,
            pen_up: None,
            times: Vec::new(),
            seconds,
            samples: 0,
            crossings: 1,
            strokes: 0,
            started: None,
            sent: 0,
        }
    }

    /// True between the first and the last sample of a stroke.
    pub fn drawing(&self) -> bool {
        self.started.is_some()
    }

    /// The next stroke, or `None` after the last stroke.
    pub fn next(&self) -> Option<Part> {
        self.parts.get(self.strokes).copied()
    }

    /// The number of strokes of the test.
    pub fn count(&self) -> usize {
        self.parts.len()
    }

    /// The number of strokes that are complete.
    pub fn count_done(&self) -> usize {
        self.strokes
    }

    /// The modes of the strokes.
    pub fn modes(&self) -> impl Iterator<Item = Mode> + use<> {
        self.parts.iter().map(|part| part.mode)
    }

    /// The fixed radius of the stroke that the pen draws.
    pub fn radius(&self) -> Option<f64> {
        let part = self.parts.get(self.strokes)?;
        part.radius.filter(|_| self.drawing())
    }

    /// True after the pen up of a stroke, until `finish`.
    pub fn waiting(&self) -> bool {
        self.pen_up.is_some()
    }

    /// The brush of a stroke.
    pub fn brush(&self, part: Part) -> BrushSettings {
        BrushSettings {
            mode: part.mode,
            size_points: part.size_points,
            lock: None,
            ..self.base
        }
    }

    pub fn begin(&mut self, now: Instant, part: Part) {
        let (time, crossings) = match part.fast {
            true => (FAST_TIME, FAST_CROSSINGS),
            false => (1.0, 1),
        };
        self.samples = ((self.seconds * time * RATE).round() as usize).max(2);
        self.crossings = crossings;
        self.started = Some(now);
        self.sent = 0;
    }

    /// The place of each sample that the pen made up to `now`.
    pub fn due(&mut self, now: Instant) -> Vec<V3> {
        let Some(started) = self.started else {
            return Vec::new();
        };
        let elapsed = now.duration_since(started).as_secs_f64();
        let due = ((elapsed * RATE) as usize + 1).min(self.samples);
        let [from, to] = ENDS.map(|(lon, lat)| lonlat_to_dir(lon, lat));
        let place = |i: usize| {
            // The pen goes along the arc and back.
            let along = i as f64 / (self.samples - 1) as f64 * self.crossings as f64;
            let (crossing, part) = (along.floor(), along.fract());
            let back = crossing as usize % 2 == 1;
            slerp(from, to, if back { 1.0 - part } else { part })
        };
        let out = (self.sent..due).map(place).collect();
        self.sent = self.sent.max(due);
        out
    }

    /// Ends the stroke after its last sample, at `now`. Returns `true` if
    /// it ended.
    pub fn end_if_complete(&mut self, now: Instant) -> bool {
        let complete = self.drawing() && self.sent == self.samples;
        if complete {
            self.started = None;
            self.pen_up = Some(now);
            self.strokes += 1;
        }
        complete
    }

    /// Notes that the stroke after the last pen up ended at `now`.
    pub fn finish(&mut self, now: Instant) {
        if let Some(pen_up) = self.pen_up.take() {
            let part = self.parts[self.strokes - 1];
            let seconds = now.duration_since(pen_up).as_secs_f64();
            self.times.push((part, seconds));
        }
    }

    /// The time from pen up to the end of each stroke, one line each.
    pub fn times_report(&self) -> String {
        let mut out = String::new();
        for (i, (part, seconds)) in self.times.iter().enumerate() {
            out.push_str(&format!(
                "Stroke {} ({:?}): {seconds:.2} s from pen up to done\n",
                i + 1,
                part.mode
            ));
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use vale_terrain::face_of;

    use super::*;
    use crate::globe::math::angle;

    #[test]
    fn a_stroke_gives_its_samples_in_time() {
        let mut test = StrokeTest::new(BrushSettings::default(), Kind::Brush(1.0));
        let t = Instant::now();
        assert!(test.due(t).is_empty());
        assert_eq!(test.next(), Some(PARTS[0]));
        test.begin(t, PARTS[0]);
        assert_eq!(test.due(t).len(), 1);
        assert_eq!(test.due(t + Duration::from_millis(500)).len(), 60);
        assert!(!test.end_if_complete(t));
        let rest = test.due(t + Duration::from_secs(3));
        assert_eq!(rest.len(), 59);
        assert!(test.end_if_complete(t));
        assert!(!test.drawing());
        assert_eq!(test.next(), Some(PARTS[1]));
        assert_eq!(test.brush(PARTS[1]).size_points, 160.0);
        assert_eq!(test.brush(PARTS[1]).mode, Mode::Smooth);
    }

    #[test]
    fn a_fast_stroke_goes_along_the_arc_six_times() {
        let mut test = StrokeTest::new(BrushSettings::default(), Kind::Brush(2.0));
        let t = Instant::now();
        assert_eq!(test.brush(PARTS[2]).size_points, 4.0);
        test.begin(t, PARTS[2]);
        let places = test.due(t + Duration::from_secs(1));
        assert_eq!(places.len(), 60);
        let length: f64 = places.windows(2).map(|w| angle(w[0], w[1])).sum();
        // The samples do not fall on the ends of the arc, so the path is a
        // little shorter than six arcs.
        assert!((330.0..=360.0).contains(&length.to_degrees()), "{length}");
        assert!(angle(places[0], places[59]) < 1e-6);
        assert!(test.end_if_complete(t));
    }

    #[test]
    fn the_stroke_crosses_a_face_edge() {
        let mut test = StrokeTest::new(BrushSettings::default(), Kind::Brush(1.0));
        let t = Instant::now();
        test.begin(t, PARTS[0]);
        let places = test.due(t + Duration::from_secs(1));
        let (first, last) = (places[0], places[places.len() - 1]);
        assert!((angle(first, last).to_degrees() - 60.0).abs() < 1.0);
        assert_ne!(face_of(first).0, face_of(last).0);
    }

    #[test]
    fn the_ridge_test_draws_one_fixed_ridge_and_times_it() {
        let saved = BrushSettings {
            size_points: 90.0,
            ..BrushSettings::default()
        };
        let mut test = StrokeTest::new(saved, Kind::Ridge);
        assert_eq!(test.count(), 1);
        let part = test.next().unwrap();
        let brush = test.brush(part);
        assert_eq!(brush.mode, Mode::OceanRidge);
        assert_eq!(brush.size_points, 36.0);
        let t = Instant::now();
        assert_eq!(test.radius(), None);
        test.begin(t, part);
        assert_eq!(test.radius(), Some(0.05));
        test.due(t + Duration::from_secs(3));
        assert!(test.end_if_complete(t + Duration::from_secs(2)));
        assert!(test.waiting());
        assert_eq!(test.radius(), None);
        assert_eq!(test.next(), None);
        test.finish(t + Duration::from_millis(5250));
        assert!(!test.waiting());
        let report = test.times_report();
        assert_eq!(
            report,
            "Stroke 1 (OceanRidge): 3.25 s from pen up to done\n"
        );
    }
}
