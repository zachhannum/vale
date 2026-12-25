//! The axis of a belt: the smooth line behind the pen.

use crate::math::{V3, add, angle, cross, dot, length, normalize, scale};

use super::shape::R;

/// The distance between two points of the axis, as a part of the radius.
const PEN: f64 = 0.05;
/// The number of points to each side in the mean of a point of the axis.
const SMOOTH: usize = 10;

/// The place of a direction on the axis, in units.
#[derive(Clone, Copy, Debug)]
pub(super) struct Place {
    /// The distance along the axis.
    pub u: f64,
    /// The distance across the axis. It is positive on the left.
    pub d: f64,
}

#[derive(Clone)]
pub(super) struct Axis {
    /// The size of a unit, in radians.
    unit: f64,
    /// The last point that came from the pen.
    last: Option<V3>,
    pen: Vec<V3>,
    points: Vec<V3>,
    /// The distance of each point along the axis, in units.
    along: Vec<f64>,
    /// The number of points that do not depend on the end of the stroke.
    settled: usize,
    ended: bool,
}

impl Axis {
    pub fn new(unit: f64) -> Axis {
        Axis {
            unit,
            last: None,
            pen: Vec::new(),
            points: Vec::new(),
            along: Vec::new(),
            settled: 0,
            ended: false,
        }
    }

    pub fn push(&mut self, dir: V3) {
        if self.ended || !dir.iter().all(|v| v.is_finite()) || length(dir) == 0.0 {
            return;
        }
        let dir = normalize(dir);
        self.last = Some(dir);
        let Some(&(mut from)) = self.pen.last() else {
            self.pen.push(dir);
            return;
        };
        let step = PEN * R * self.unit;
        loop {
            let far = angle(from, dir);
            let side = add(dir, scale(from, -dot(from, dir)));
            // The other side of the sphere has no direction.
            if far < step || length(side) < 1e-9 {
                break;
            }
            let side = normalize(side);
            from = normalize(add(scale(from, step.cos()), scale(side, step.sin())));
            self.pen.push(from);
        }
        while self.points.len() + SMOOTH < self.pen.len() {
            self.add_point();
        }
        self.settled = self.points.len();
    }

    pub fn end(&mut self) {
        if self.ended {
            return;
        }
        self.ended = true;
        if let (Some(last), Some(&pen)) = (self.last, self.pen.last())
            && angle(last, pen) > 0.2 * PEN * R * self.unit
        {
            self.pen.push(last);
        }
        while self.points.len() < self.pen.len() {
            self.add_point();
        }
    }

    /// Adds the next point: the mean of the pen around it.
    fn add_point(&mut self) {
        let i = self.points.len();
        let k = SMOOTH.min(i).min(self.pen.len() - 1 - i);
        let sum = (i - k..=i + k).fold([0.0; 3], |sum, j| {
            let t = (j as f64 - i as f64) / (0.5 * SMOOTH as f64);
            add(sum, scale(self.pen[j], (-0.5 * t * t).exp()))
        });
        let point = normalize(sum);
        let along = match (self.points.last(), self.along.last()) {
            (Some(&last), Some(along)) => along + angle(last, point) / self.unit,
            _ => 0.0,
        };
        self.points.push(point);
        self.along.push(along);
    }

    pub fn ended(&self) -> bool {
        self.ended
    }

    /// The length in units.
    pub fn length(&self) -> f64 {
        self.along.last().copied().unwrap_or(0.0)
    }

    /// The number of settled points up to the first one at `u` or past it.
    /// `None`: the settled points do not go so far.
    pub fn settled_to(&self, u: f64) -> Option<usize> {
        let k = self.along[..self.settled].partition_point(|&along| along < u);
        (k < self.settled).then_some(k + 1)
    }

    pub fn len(&self) -> usize {
        self.points.len()
    }

    /// Every `step`th of the first `count` points with a distance along the
    /// axis from `from` to `to`.
    pub fn points_in(&self, count: usize, step: usize, from: f64, to: f64) -> Vec<V3> {
        (0..count)
            .step_by(step)
            .filter(|&k| self.along[k] >= from && self.along[k] <= to)
            .map(|k| self.points[k])
            .collect()
    }

    /// The distance of a direction in front of the start of the axis, in
    /// units. It is negative behind the start.
    pub fn past_start(&self, p: V3) -> f64 {
        // The first settled part of the axis has this point.
        let k = self.along.partition_point(|&along| along < 0.5 * R);
        self.toward(0, k.min(self.points.len() - 1), p)
    }

    /// The distance from a direction to the end of the axis, in units. It is
    /// negative past the end.
    pub fn before_end(&self, p: V3) -> f64 {
        let from = self.length() - 0.5 * R;
        let k = self.along.partition_point(|&along| along < from);
        let last = self.points.len() - 1;
        self.toward(last, k.min(last - 1), p)
    }

    /// The distance of `p` from point `from` on the way to point `to`.
    fn toward(&self, from: usize, to: usize, p: V3) -> f64 {
        let (from, to) = (self.points[from], self.points[to]);
        let way = add(to, scale(from, -dot(from, to)));
        dot(p, normalize(way)) / self.unit
    }

    /// The distance from a direction to piece `k` in units, and the part of
    /// the piece before the nearest place.
    fn nearest(&self, k: usize, p: V3) -> (f64, f64) {
        let a = self.points[k];
        let ab = add(self.points[k + 1], scale(a, -1.0));
        let ap = add(p, scale(a, -1.0));
        let c = (dot(ap, ab) / dot(ab, ab).max(f64::MIN_POSITIVE)).clamp(0.0, 1.0);
        let far = length(add(ap, scale(ab, -c)));
        (2.0 * (0.5 * far).min(1.0).asin() / self.unit, c)
    }

    /// The pieces of the first `count` points that can be the nearest one for
    /// a direction at `reach` units from `p` or less.
    pub fn pieces_near(&self, count: usize, p: V3, reach: f64) -> Vec<usize> {
        let far: Vec<f64> = (0..count - 1).map(|k| self.nearest(k, p).0).collect();
        let least = far.iter().copied().fold(f64::MAX, f64::min);
        (0..count - 1)
            .filter(|&k| far[k] <= least + 2.0 * reach)
            .collect()
    }

    /// The place of a direction on the nearest of `pieces`.
    pub fn place(&self, pieces: &[usize], p: V3) -> Place {
        let mut best = (f64::MAX, 0, 0.0);
        for &k in pieces {
            let (far, c) = self.nearest(k, p);
            if far < best.0 {
                best = (far, k, c);
            }
        }
        let (far, k, c) = best;
        let (a, b) = (self.points[k], self.points[k + 1]);
        Place {
            u: self.along[k] + c * (self.along[k + 1] - self.along[k]),
            d: far.copysign(dot(p, cross(a, b))),
        }
    }
}
