//! The cross section of the rock layers: a line on the world, and the ground
//! and the layers below it.

use eframe::egui::Pos2;
use vale_terrain::{Heightmap, RockReader};

use super::brush::slerp;
use super::math::{Mat3, V3, dot};
use super::vertex::VertexPress;

/// The distance in points at which a pointer takes an end of the line.
pub const END_REACH: f32 = 22.0;
/// The distance in points at which a pointer takes the line.
pub const LINE_REACH: f32 = 16.0;
/// The largest angle between the two ends, in radians. The line between two
/// opposite places has no direction.
const LONGEST: f64 = 3.1;
/// The smallest angle between the two ends, in radians.
const SHORTEST: f64 = 1e-6;

/// The part of the line that a drag moves.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Grab {
    End(usize),
    /// The whole line.
    Line,
}

#[derive(Clone, Copy, Debug)]
enum Drag {
    /// A new line from this place.
    New(V3),
    End(usize),
    /// The whole line, from the place of the last move.
    Line(V3),
}

/// The line of the cross section, and the drag that changes it. The line is
/// temporary, so the project and the undo log do not store it.
#[derive(Default)]
pub struct Section {
    line: Option<[V3; 2]>,
    /// The first end of a new line that the user makes with two taps.
    start: Option<V3>,
    drag: Option<Drag>,
    /// The line from before the drag.
    before: Option<[V3; 2]>,
    pub press: VertexPress,
    reader: RockReader,
}

impl Section {
    pub fn line(&self) -> Option<[V3; 2]> {
        self.line
    }

    /// The first end of a line with no second end yet.
    pub fn start(&self) -> Option<V3> {
        self.start
    }

    pub fn is_empty(&self) -> bool {
        self.line.is_none() && self.start.is_none()
    }

    /// Sets the line. Returns false, and changes nothing, if the ends are at
    /// one place or at opposite places.
    pub fn set_line(&mut self, line: [V3; 2]) -> bool {
        let valid = (SHORTEST..LONGEST).contains(&angle(line[0], line[1]));
        if valid {
            self.line = Some(line);
            self.start = None;
        }
        valid
    }

    /// Removes the line, and frees the rock that it read.
    pub fn clear(&mut self) {
        *self = Section::default();
    }

    /// Frees the rock, while the section does not show.
    pub fn hide(&mut self) {
        if self.reader.open_tiles() > 0 {
            self.reader = RockReader::default();
        }
    }

    /// A tap sets the first end, and the next tap sets the second end.
    pub fn tap(&mut self, at: V3) {
        match (self.line, self.start) {
            (Some(_), _) => {}
            (None, Some(start)) => _ = self.set_line([start, at]),
            (None, None) => self.start = Some(at),
        }
    }

    /// Starts a drag. With no line, the drag draws a new one.
    pub fn drag_start(&mut self, grab: Option<Grab>, at: V3) {
        self.before = self.line;
        self.drag = match (self.line, grab) {
            (None, _) => Some(Drag::New(at)),
            (Some(_), Some(Grab::End(end))) => Some(Drag::End(end)),
            (Some(_), Some(Grab::Line)) => Some(Drag::Line(at)),
            (Some(_), None) => None,
        };
    }

    pub fn drag_to(&mut self, at: V3) {
        match (self.drag, self.line) {
            (Some(Drag::New(start)), _) => _ = self.set_line([start, at]),
            (Some(Drag::End(end)), Some(mut line)) => {
                line[end] = at;
                self.set_line(line);
            }
            (Some(Drag::Line(last)), Some(line)) => {
                let turn = Mat3::between(last, at);
                self.line = Some(line.map(|end| turn.mul_vec(end)));
                self.drag = Some(Drag::Line(at));
            }
            _ => {}
        }
    }

    pub fn drag_end(&mut self) {
        self.drag = None;
        self.before = None;
    }

    /// Puts back the line from before the drag.
    pub fn drag_cancel(&mut self) {
        if self.drag.take().is_some() {
            self.line = self.before.take();
        }
    }

    /// The ground and the layers below the line, at `most` places at most.
    /// `None`: there is no line, or the heightmap has no rock.
    pub fn profile(&mut self, map: &Heightmap, most: usize) -> Option<Profile> {
        let ([a, b], rock) = (self.line?, map.rock()?);
        let cell = std::f64::consts::FRAC_PI_2 * rock.cell_size() as f64 / map.face_size() as f64;
        let steps = (angle(a, b) / cell)
            .ceil()
            .clamp(1.0, most.max(2) as f64 - 1.0) as usize;
        let place = |i: usize| slerp(a, b, i as f64 / steps as f64);
        let dirs: Vec<V3> = (0..=steps).map(place).collect();
        let columns = self.reader.pieces(rock, &dirs);
        let column = |(&dir, pieces): (&V3, Vec<(u8, u16)>)| {
            let mut top: f64 = pieces.iter().map(|piece| f64::from(piece.1)).sum();
            let layers = pieces.into_iter().map(|(kind, thickness)| {
                let from = top;
                top -= f64::from(thickness);
                Layer {
                    kind,
                    top: from,
                    bottom: top,
                }
            });
            Column {
                ground: map.meters_between(dir),
                layers: layers.collect(),
            }
        };
        Some(Profile {
            angle: angle(a, b),
            columns: dirs.iter().zip(columns).map(column).collect(),
        })
    }
}

/// The angle between two directions, in radians.
fn angle(a: V3, b: V3) -> f64 {
    let cross = vale_terrain::math::cross(a, b);
    dot(cross, cross).sqrt().atan2(dot(a, b))
}

/// The ground and the layers below a line, at places with equal distances.
#[derive(Clone, Debug, PartialEq)]
pub struct Profile {
    /// The length of the line, in radians.
    pub angle: f64,
    pub columns: Vec<Column>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Column {
    /// The height of the ground, in meters.
    pub ground: f64,
    /// The layers from the top down. The rock below them is plain.
    pub layers: Vec<Layer>,
}

/// A layer from `top` to `bottom`, in meters above sea level.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// The type of the rock. 0 is plain rock.
    pub kind: u8,
    pub top: f64,
    pub bottom: f64,
}

/// The part of a line on the screen that a pointer at `pos` takes. `ends` are
/// the places of the ends that show, and `parts` are the parts of the line. On
/// a short line, the reach of the ends is smaller, so the pointer can take
/// the line between them.
pub fn grab(ends: [Option<Pos2>; 2], parts: &[Vec<Pos2>], pos: Pos2) -> Option<Grab> {
    let reach = match ends {
        [Some(a), Some(b)] => END_REACH.min(a.distance(b) / 3.0),
        _ => END_REACH,
    };
    let near = |i: usize| ends[i].map(|end| (end.distance(pos), i));
    let end = [near(0), near(1)]
        .into_iter()
        .flatten()
        .min_by(|a, b| a.0.total_cmp(&b.0));
    if let Some((_, i)) = end.filter(|end| end.0 <= reach) {
        return Some(Grab::End(i));
    }
    let mut pieces = parts.iter().flat_map(|part| part.windows(2));
    let on = pieces.any(|w| distance(pos, w[0], w[1]) <= LINE_REACH);
    // Past an end of a short line, the pointer takes the end.
    let past = end.filter(|end| end.0 <= END_REACH);
    match (on, past) {
        (true, _) => Some(Grab::Line),
        (false, Some((_, i))) => Some(Grab::End(i)),
        (false, None) => None,
    }
}

/// The distance from `p` to the segment from `a` to `b`.
fn distance(p: Pos2, a: Pos2, b: Pos2) -> f32 {
    let (along, to) = (b - a, p - a);
    let t = (to.dot(along) / along.length_sq().max(1e-6)).clamp(0.0, 1.0);
    (a + along * t).distance(p)
}

#[cfg(test)]
mod tests {
    use eframe::egui::pos2;
    use vale_terrain::RockRule;

    use super::*;
    use crate::globe::math::lonlat_to_dir;

    fn at(lon: f64) -> V3 {
        lonlat_to_dir(lon, 0.0)
    }

    fn near(a: V3, b: V3) -> bool {
        angle(a, b) < 1e-9
    }

    #[test]
    fn a_drag_draws_the_line_and_then_moves_an_end_or_the_line() {
        let mut section = Section::default();
        section.drag_start(None, at(0.0));
        section.drag_to(at(5.0));
        section.drag_to(at(10.0));
        section.drag_end();
        assert_eq!(section.line(), Some([at(0.0), at(10.0)]));
        section.drag_start(Some(Grab::End(1)), at(10.0));
        section.drag_to(at(20.0));
        section.drag_end();
        assert_eq!(section.line(), Some([at(0.0), at(20.0)]));
        section.drag_start(Some(Grab::Line), at(10.0));
        section.drag_to(at(12.0));
        section.drag_to(at(15.0));
        section.drag_end();
        let [a, b] = section.line().unwrap();
        assert!(near(a, at(5.0)) && near(b, at(25.0)));
        // A drag beside the line does not change it, and a cancel puts back
        // the line from before the drag.
        section.drag_start(None, at(50.0));
        section.drag_to(at(60.0));
        section.drag_end();
        section.drag_start(Some(Grab::End(0)), at(5.0));
        section.drag_to(at(-40.0));
        section.drag_cancel();
        assert_eq!(section.line(), Some([a, b]));
    }

    #[test]
    fn two_taps_draw_the_line() {
        let mut section = Section::default();
        section.tap(at(0.0));
        assert!(section.line().is_none() && section.start().is_some());
        section.tap(at(8.0));
        assert_eq!(section.line(), Some([at(0.0), at(8.0)]));
        section.tap(at(30.0));
        assert_eq!(section.line(), Some([at(0.0), at(8.0)]));
        section.clear();
        assert!(section.is_empty());
        assert!(!section.set_line([at(0.0), at(180.0)]));
    }

    #[test]
    fn a_pointer_takes_the_nearest_end_or_the_line_between_the_ends() {
        let (a, b) = (pos2(0.0, 0.0), pos2(200.0, 0.0));
        let take = |a, b, pos| grab([Some(a), Some(b)], &[vec![a, b]], pos);
        assert_eq!(take(a, b, pos2(5.0, 9.0)), Some(Grab::End(0)));
        assert_eq!(take(a, b, pos2(215.0, 3.0)), Some(Grab::End(1)));
        assert_eq!(take(a, b, pos2(100.0, 12.0)), Some(Grab::Line));
        assert_eq!(take(a, b, pos2(100.0, 40.0)), None);
        // A line that is shorter than the reach of its ends.
        let b = pos2(24.0, 0.0);
        assert_eq!(take(a, b, pos2(12.0, 0.0)), Some(Grab::Line));
        assert_eq!(take(a, b, pos2(2.0, 0.0)), Some(Grab::End(0)));
        assert_eq!(take(a, b, pos2(43.0, 0.0)), Some(Grab::End(1)));
    }

    #[test]
    fn the_profile_has_the_ground_and_the_layers_below_the_line() {
        let elevation = vale_terrain::Elevation::default();
        let mut map = Heightmap::new(256, elevation.level(-100.0));
        assert!(map.set_rock_detail(Some(1)));
        map.begin_stroke_with(RockRule::New, 1, 0.003);
        for y in 0..256 {
            for x in 0..128 {
                map.set(0, x, y, elevation.level(1500.0));
            }
        }
        assert!(map.end_stroke());
        let mut section = Section::default();
        assert!(section.profile(&map, 100).is_none());
        assert!(section.set_line([at(-30.0), at(30.0)]));
        let profile = section.profile(&map, 41).unwrap();
        assert_eq!(profile.columns.len(), 41);
        let (land, sea) = (&profile.columns[3], &profile.columns[37]);
        assert!((land.ground - 1500.0).abs() < 1.0 && (sea.ground + 100.0).abs() < 1.0);
        assert!(sea.layers.is_empty());
        let dir = slerp(at(-30.0), at(30.0), 3.0 / 40.0);
        let pieces = map.rock().unwrap().pieces_at(dir);
        assert!(!pieces.is_empty());
        let shown = land.layers.iter();
        let shown: Vec<_> = shown.map(|l| (l.kind, (l.top - l.bottom) as u16)).collect();
        assert_eq!(shown, pieces);
        assert_eq!(land.layers.last().unwrap().bottom, 0.0);
        // A hidden section keeps no rock in the memory.
        assert!(section.reader.open_tiles() > 0);
        section.hide();
        assert_eq!(section.reader.open_tiles(), 0);
        // An undo shows in the next profile.
        assert!(map.undo());
        let profile = section.profile(&map, 41).unwrap();
        assert!(profile.columns.iter().all(|c| c.layers.is_empty()));
    }
}
