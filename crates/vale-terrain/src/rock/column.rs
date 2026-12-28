//! The rock of one cell.

use super::PLAIN;
use super::source::Source;

/// The most pieces of a cell after a change.
pub(super) const MAX_PIECES: usize = 12;

/// The least thickness of a piece after a stroke, in meters. A cell with one
/// piece can have less.
pub(super) const LEAST_M: u16 = 80;

/// The pieces of one cell. During a change, the thicknesses add up to the
/// ground of the cell.
#[derive(Default)]
pub(super) struct Column {
    /// The type and the thickness in meters, from the top down.
    pub pieces: Vec<(u8, u16)>,
}

impl Column {
    /// The sum in a damaged file can be larger than each possible ground.
    fn thickness(&self) -> u32 {
        self.pieces.iter().map(|p| u32::from(p.1)).sum()
    }

    pub fn add_bottom(&mut self, kind: u8, thickness: u16) {
        match self.pieces.last_mut() {
            Some(last) if last.0 == kind => last.1 += thickness,
            _ if thickness > 0 => self.pieces.push((kind, thickness)),
            _ => {}
        }
    }

    pub fn add_top(&mut self, kind: u8, thickness: u16) {
        match self.pieces.first_mut() {
            Some(first) if first.0 == kind => first.1 += thickness,
            _ if thickness > 0 => self.pieces.insert(0, (kind, thickness)),
            _ => {}
        }
    }

    pub fn take_top(&mut self, mut depth: u32) {
        let mut empty = 0;
        for piece in &mut self.pieces {
            let part = depth.min(piece.1.into());
            piece.1 -= part as u16;
            depth -= part;
            if piece.1 > 0 {
                break;
            }
            empty += 1;
        }
        self.pieces.drain(..empty);
    }

    pub fn take_bottom(&mut self, mut depth: u32) {
        while let Some(last) = self.pieces.last_mut() {
            let part = depth.min(last.1.into());
            last.1 -= part as u16;
            depth -= part;
            if last.1 > 0 {
                break;
            }
            self.pieces.pop();
        }
    }

    /// Makes the rock as thick as the ground. The change is at the top, so
    /// the layers keep their elevations.
    pub fn fit(&mut self, ground: u16) {
        let now = self.thickness();
        match self.pieces.first_mut() {
            _ if now > ground.into() => self.take_top(now - u32::from(ground)),
            Some(top) => top.1 += ground - now as u16,
            None => self.add_top(PLAIN, ground),
        }
    }

    /// Scales the elevation of each layer from one ground to another.
    pub fn scale(&mut self, old: u16, new: u16) {
        self.fit(old);
        let factor = f64::from(new) / f64::from(old.max(1));
        // The bottoms of the piece above, before and after the change.
        let (mut depth, mut above) = (0.0, 0);
        for piece in &mut self.pieces {
            depth += f64::from(piece.1);
            let bottom = (depth * factor).round() as u16;
            piece.1 = bottom - above;
            above = bottom;
        }
        self.pieces.retain(|p| p.1 > 0);
    }

    /// Adds the layers of a stroke at the bottom. `x` and `y` give the place
    /// in the tile, in texels.
    pub fn lift(&mut self, up: u16, source: &mut Source, x: f64, y: f64) {
        let (mut depth, end) = (0, u32::from(up));
        let mut bottom = 0.0;
        let mut k = 0;
        while depth < end {
            let (kind, thickness) = source.layer(k, x, y);
            bottom += thickness;
            let to = bottom.round().min(end.into()) as u32;
            if to > depth {
                self.add_bottom(kind, (to - depth) as u16);
                depth = to;
            }
            k += 1;
        }
    }

    /// Merges the thinnest pieces into their neighbors, down to `MAX_PIECES`,
    /// and until no piece is thinner than `least` meters. A piece between two
    /// others gives a half to each. A cell with only plain rock then has no
    /// pieces.
    pub fn settle(&mut self, least: u16) {
        self.join_equal();
        while self.pieces.len() > 1 {
            let thinnest = (0..self.pieces.len()).min_by_key(|&k| self.pieces[k].1);
            let k = thinnest.expect("the cell has pieces");
            if self.pieces.len() <= MAX_PIECES && self.pieces[k].1 >= least {
                break;
            }
            let (_, thickness) = self.pieces.remove(k);
            let last = self.pieces.len() - 1;
            let up = match k {
                0 => 0,
                _ if k > last => thickness,
                _ => thickness / 2,
            };
            self.pieces[k.saturating_sub(1)].1 += up;
            self.pieces[k.min(last)].1 += thickness - up;
            self.join_equal();
        }
        if self.pieces.iter().all(|p| p.0 == PLAIN) {
            self.pieces.clear();
        }
    }

    /// Makes one piece of the pieces of one type that touch.
    fn join_equal(&mut self) {
        self.pieces.dedup_by(|below, above| {
            let same = below.0 == above.0;
            if same {
                above.1 += below.1;
            }
            same
        });
    }
}
