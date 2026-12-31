//! The faults and the main divide of the Mountains brush.
//!
//! A fault is a line of crushed rock. The rivers follow the faults, so the
//! faults give the massifs their shapes. The main divide is a line along the
//! range that no large river crosses.

use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::f64::consts::PI;

use super::{box_blur, smooth2};
use crate::area::{bilinear, max_filter};
use crate::heightmap::hash;
use crate::line::{smoothstep, unit};
use crate::par;

const SALT: u32 = 0x66_6c74;
const SALT_DIVIDE: u32 = 0x64_6976;

/// The faults come in this number of sizes, each `SMALLER` times the size
/// before it. The spacing and the length of the largest faults are in the
/// size of the network.
const SIZES: u32 = 3;
const SMALLER: f64 = 0.45;
const SPACING: f64 = 0.8;
const LENGTH: (f64, f64) = (0.25, 0.9);
/// The share of the places that have a fault, for the largest size and for
/// the others.
const SHARE: (f64, f64) = (0.75, 0.6);
/// The strength of the weakest faults, and the strength of each size as a
/// part of the size before it.
const WEAKEST: f64 = 0.6;
const WEAKER: f64 = 0.8;
/// The share of the faults that lie about along the range.
const ALONG: f64 = 0.6;
/// The share of the faults that have a branch.
const BRANCHES: f64 = 0.5;
/// The length of a step of a growing fault, as a part of its size, and the
/// distance at which it joins another fault.
const STEP: f64 = 0.05;
const JOIN: f64 = 0.045;
/// The chance of a bend at a step.
const BEND: f64 = 0.2;
/// The half-width of a fault, and the reach of the ground that it raises.
const HALF: f64 = 0.0525;
const REACH: f64 = 0.5;

/// A lattice: its first point, its spacing, and its size.
#[derive(Clone, Copy)]
pub(super) struct Frame {
    pub origin: (f64, f64),
    pub cell: f64,
    pub size: (usize, usize),
    /// The size of the network, in radians.
    pub s: f64,
}

impl Frame {
    fn at(&self, k: usize) -> (f64, f64) {
        let (i, j) = (k % self.size.0, k / self.size.0);
        (
            self.origin.0 + i as f64 * self.cell,
            self.origin.1 + j as f64 * self.cell,
        )
    }

    pub fn sample(&self, values: &[f64], x: f64, y: f64) -> f64 {
        bilinear(values, self.origin, self.cell, self.size, x, y)
    }

    fn blur(&self, values: Vec<f64>, reach: f64) -> Vec<f64> {
        let reach = ((reach * self.s / self.cell).round() as usize).max(1);
        box_blur(&values, self.size.0, self.size.1, reach)
    }

    /// The direction in which the values rise at a point.
    fn way_up(&self, v: &[f64], k: usize) -> (f64, f64) {
        let (nx, ny) = self.size;
        let (i, j) = (k % nx, k / nx);
        let at = |i: usize, j: usize| v[j * nx + i];
        let gx = at((i + 1).min(nx - 1), j) - at(i.saturating_sub(1), j);
        let gy = at(i, (j + 1).min(ny - 1)) - at(i, j.saturating_sub(1));
        let g = gx.hypot(gy).max(1e-12);
        (gx / g, gy / g)
    }
}

/// A fault: a path on the plane, with its strength at each point.
#[derive(Clone, Debug)]
struct Fault {
    path: Vec<(f64, f64)>,
    power: Vec<f64>,
    /// The half-width as a factor on `HALF`.
    half: f64,
    /// The side with the raised ground: 1 or -1.
    side: f64,
    /// The least and the largest coordinates of the path.
    bounds: ((f64, f64), (f64, f64)),
}

/// The faults of an area on its lattice.
pub(super) struct Faults {
    /// The strength of the crushed rock, from 0 to 1.
    pub strong: Vec<f64>,
    /// How much a fault raises the ground on one side and lowers it on the
    /// other side, from -1 to 1.
    pub rise: Vec<f64>,
}

impl Faults {
    /// The faults of an area. `foot` is the distance inside its foot.
    pub fn new(foot: &[f64], frame: Frame, seed: u32) -> Faults {
        let along = along_of(foot, frame);
        let faults = grow(frame, seed, |x, y| {
            let (c, d) = (frame.sample(&along.0, x, y), frame.sample(&along.1, x, y));
            (c.hypot(d) > 0.1).then(|| 0.5 * d.atan2(c))
        });
        let ((nx, ny), s) = (frame.size, frame.s);
        let mut fields = vec![(0.0f64, 0.0f64); nx * ny];
        par::rows(&mut fields, nx, |j, row| {
            let mut near = Vec::new();
            for fault in &faults {
                let first = fault.near(frame, j, &mut near);
                let half = HALF * fault.half * s;
                for (&(d, side, power), out) in near.iter().zip(&mut row[first..]) {
                    if d == f64::INFINITY {
                        continue;
                    }
                    out.0 = out.0.max(power * (-(d / half).powi(2)).exp());
                    let fade = (-d / (0.3 * s)).exp() * (1.0 - smoothstep(0.3 * s, REACH * s, d));
                    out.1 += power * fade * side * fault.side * (d / (0.05 * s)).tanh();
                }
            }
        });
        let strong = fields.iter().map(|f| f.0).collect();
        let rise = fields.iter().map(|f| f.1.clamp(-1.0, 1.0)).collect();
        Faults { strong, rise }
    }
}

/// The direction along the range at each point, as a vector at two times its
/// angle, smoothed.
fn along_of(foot: &[f64], frame: Frame) -> (Vec<f64>, Vec<f64>) {
    let across: Vec<_> = (0..foot.len())
        .map(|k| {
            if foot[k] > 0.0 {
                frame.way_up(foot, k)
            } else {
                (0.0, 0.0)
            }
        })
        .collect();
    (
        frame.blur(across.iter().map(|g| g.1 * g.1 - g.0 * g.0).collect(), 0.4),
        frame.blur(across.iter().map(|g| -2.0 * g.0 * g.1).collect(), 0.4),
    )
}

/// The faults near a lattice. A fault grows from its middle in pieces with
/// bends between them. It ends where it meets a fault that grew before it,
/// and some faults have a branch. `along` is the direction of the range.
fn grow(frame: Frame, seed: u32, along: impl Fn(f64, f64) -> Option<f64>) -> Vec<Fault> {
    let s = frame.s;
    let (x0, y0) = frame.origin;
    let (x1, y1) = (
        x0 + (frame.size.0 - 1) as f64 * frame.cell,
        y0 + (frame.size.1 - 1) as f64 * frame.cell,
    );
    let main = PI * unit(hash(seed, 1, 0, SALT));
    // The large and strong faults grow first, and the others end at them.
    let rank = |h: u32| unit(hash(h, 8, 0, SALT));
    let mut seeds = Vec::new();
    for scale in 0..SIZES {
        let size = SMALLER.powi(scale as i32);
        let space = SPACING * s * size;
        let share = if scale == 0 { SHARE.0 } else { SHARE.1 };
        let mut of_scale = Vec::new();
        for j in (y0 / space).floor() as i64 - 1..=(y1 / space).ceil() as i64 {
            for i in (x0 / space).floor() as i64 - 1..=(x1 / space).ceil() as i64 {
                let h = hash(i as u32, j as u32, seed.wrapping_add(scale), SALT);
                if unit(hash(h, 0, 0, SALT)) < share {
                    let r = |k: u32| unit(hash(h, k, 0, SALT));
                    let at = ((i as f64 + r(1)) * space, (j as f64 + r(2)) * space);
                    of_scale.push((at, h, scale, size));
                }
            }
        }
        of_scale.sort_by(|a, b| rank(b.1).total_cmp(&rank(a.1)).then(a.1.cmp(&b.1)));
        seeds.extend(of_scale);
    }
    let mut grown = Grown {
        faults: Vec::new(),
        join: JOIN * s,
        cells: HashMap::new(),
    };
    for (at, h, scale, size) in seeds {
        let r = |k: u32| unit(hash(h, k, 0, SALT));
        let turn = match along(at.0, at.1) {
            Some(range) if r(18) < ALONG => {
                range + 0.9 * (r(4) - 0.5) + if r(19) < 0.5 { 0.25 } else { -0.25 }
            }
            // The other faults have about one direction, or they cross it.
            _ => {
                let cross = if (r(3) < 0.35) != (scale == 1) {
                    1.2
                } else {
                    0.0
                };
                main + cross
                    + (0.9 + 0.7 * f64::from(scale)) * (r(4) - 0.5)
                    + 0.5 * smooth2(at.0, at.1, 3.0 * s, seed ^ SALT)
            }
        };
        // Some parts of a range have weak faults.
        let place = smoothstep(-0.3, 0.25, smooth2(at.0, at.1, 1.6 * s, seed ^ SALT ^ 5));
        let part = |v: f64| WEAKEST + (1.0 - WEAKEST) * v;
        let power = part(rank(h).powf(0.7)) * part(place) * WEAKER.powi(scale as i32);
        let half = (LENGTH.0 + LENGTH.1 * r(5) * rank(h)) * s * size;
        let growth = Growth {
            s,
            size,
            bent: (2.0 * r(6) - 1.0) * r(9),
        };
        let ahead = growth.arm(at, turn, 1.0, half, hash(h, 20, 0, SALT), &grown, None);
        let mut line = growth.arm(at, turn, -1.0, half, hash(h, 21, 0, SALT), &grown, None);
        line.reverse();
        line.pop();
        line.extend(ahead);
        if line.len() < 4 {
            continue;
        }
        for ((x, y), taper) in &mut line {
            let n = smooth2(*x, *y, 0.5 * s, hash(h, 13, 0, SALT));
            *taper = power * (*taper * (0.7 + 0.6 * n).clamp(0.15, 1.0));
        }
        let wide = (0.7 + 0.8 * r(12)) * size.sqrt();
        let side = if r(7) < 0.5 { -1.0 } else { 1.0 };
        let start = line.len() / 4 + (r(14) * line.len() as f64 / 2.0) as usize;
        let next = line[(start + 1).min(line.len() - 1)].0;
        let from = line[start].0;
        grown.push(&line, wide, side);
        if scale + 1 == SIZES || r(11) >= BRANCHES {
            continue;
        }
        // A branch turns back toward the direction of its fault.
        let heading = (next.1 - from.1).atan2(next.0 - from.0);
        let off = (0.45 + 0.45 * r(15)) * if r(16) < 0.5 { -1.0 } else { 1.0 };
        let growth = Growth {
            bent: -off.signum() * 0.5,
            ..growth
        };
        let long = (0.4 + 0.4 * r(17)) * half.max(0.4 * s * size);
        let own = Some(grown.faults.len() - 1);
        let h = hash(h, 22, 0, SALT);
        let mut arm = growth.arm(from, heading + off, 1.0, long, h, &grown, own);
        if arm.len() >= 4 {
            arm.iter_mut().for_each(|p| p.1 *= 0.75 * power);
            grown.push(&arm, 0.8 * wide, side);
        }
    }
    grown.faults
}

/// How a fault grows: the size of the network, the size of the fault as a
/// part of the largest one, and its curve.
#[derive(Clone, Copy)]
struct Growth {
    s: f64,
    size: f64,
    bent: f64,
}

impl Growth {
    /// One arm of a fault: its points, with the part of the strength there.
    /// `own` is the fault that a branch starts on.
    #[allow(clippy::too_many_arguments)]
    fn arm(
        &self,
        at: (f64, f64),
        turn: f64,
        way: f64,
        long: f64,
        h: u32,
        grown: &Grown,
        own: Option<usize>,
    ) -> Vec<((f64, f64), f64)> {
        let step = STEP * self.s * self.size;
        let count = (long / step).ceil().max(1.0) as usize;
        let r = |k: usize, part: u32| unit(hash(h, k as u32, part, 7));
        let mut heading = if way > 0.0 { turn } else { turn + PI };
        let mut p = at;
        let mut path = vec![p];
        let mut met = false;
        let (mut kink, mut since) = (if r(0, 9) < 0.5 { -1.0 } else { 1.0 }, 0);
        for k in 1..=count {
            // A bend after a straight piece. The next one turns back.
            since += 1;
            if since >= 3 && r(k, 1) < BEND {
                heading += kink * (0.25 + 0.6 * r(k, 2));
                kink = -kink;
                since = 0;
            }
            heading += way * self.bent * STEP * 1.6 + 0.12 * (r(k, 3) - 0.5);
            p = (p.0 + step * heading.cos(), p.1 + step * heading.sin());
            path.push(p);
            if let Some(q) = grown.joint(p, own.filter(|_| k < 5)) {
                path.push(q);
                met = true;
                break;
            }
        }
        // A free end fades out, and an end at another fault does not.
        let last = path.len() as f64;
        (path.into_iter().enumerate())
            .map(|(k, p)| {
                let left = (last - k as f64) / (0.45 * last);
                (p, if met { 1.0 } else { left.min(1.0).powf(0.8) })
            })
            .collect()
    }
}

impl Fault {
    /// Sets `near` to the points of row `j` of the lattice near the fault,
    /// each with its distance, its side, and the strength of the fault there.
    /// Gives the column of the first point.
    fn near(&self, frame: Frame, j: usize, near: &mut Vec<(f64, f64, f64)>) -> usize {
        near.clear();
        let Frame { origin, cell, .. } = frame;
        let reach = REACH * frame.s;
        let span = |lo: f64, hi: f64, o: f64, n: usize| {
            let from = ((lo - reach - o) / cell).floor().max(0.0) as usize;
            let to = ((hi + reach - o) / cell).ceil().max(0.0) as usize;
            from.min(n)..to.min(n)
        };
        let ((x0, x1), (y0, y1)) = self.bounds;
        let (nx, ny) = frame.size;
        let columns = span(x0, x1, origin.0, nx);
        if !span(y0, y1, origin.1, ny).contains(&j) {
            return 0;
        }
        near.resize(columns.len(), (f64::INFINITY, 0.0, 0.0));
        for (k, ends) in self.path.windows(2).enumerate() {
            let (a, b) = (ends[0], ends[1]);
            if !span(a.1.min(b.1), a.1.max(b.1), origin.1, ny).contains(&j) {
                continue;
            }
            let (dx, dy) = (b.0 - a.0, b.1 - a.1);
            let len2 = (dx * dx + dy * dy).max(1e-30);
            let y = origin.1 + j as f64 * cell - a.1;
            for i in span(a.0.min(b.0), a.0.max(b.0), origin.0, nx) {
                let x = origin.0 + i as f64 * cell - a.0;
                let t = ((x * dx + y * dy) / len2).clamp(0.0, 1.0);
                let d = (x - t * dx).hypot(y - t * dy);
                let old = &mut near[i - columns.start];
                if d < old.0 {
                    let side = (dx * y - dy * x).signum();
                    let power = self.power[k] + (self.power[k + 1] - self.power[k]) * t;
                    *old = (d, side, power);
                }
            }
        }
        columns.start
    }
}

/// The faults that grew before, with a grid of their points.
struct Grown {
    faults: Vec<Fault>,
    /// The side of a cell, which is the distance of a joint.
    join: f64,
    /// The points in each cell: the fault and the number of the point.
    cells: HashMap<(i64, i64), Vec<(usize, usize)>>,
}

impl Grown {
    fn cell(&self, p: (f64, f64)) -> (i64, i64) {
        let on = |v: f64| (v / self.join).floor() as i64;
        (on(p.0), on(p.1))
    }

    fn push(&mut self, line: &[((f64, f64), f64)], half: f64, side: f64) {
        let path: Vec<_> = line.iter().map(|p| p.0).collect();
        let f = self.faults.len();
        for (k, &p) in path.iter().enumerate() {
            let cell = self.cell(p);
            self.cells.entry(cell).or_default().push((f, k));
        }
        let none = (f64::INFINITY, f64::NEG_INFINITY);
        let bounds = path.iter().fold((none, none), |(x, y), p| {
            ((x.0.min(p.0), x.1.max(p.0)), (y.0.min(p.1), y.1.max(p.1)))
        });
        self.faults.push(Fault {
            path,
            power: line.iter().map(|p| p.1).collect(),
            half,
            side,
            bounds,
        });
    }

    /// The point of the first fault, other than `own`, at which a fault that
    /// grows through `p` ends.
    fn joint(&self, p: (f64, f64), own: Option<usize>) -> Option<(f64, f64)> {
        let (i, j) = self.cell(p);
        (-1..=1)
            .flat_map(|dj| (-1..=1).map(move |di| (i + di, j + dj)))
            .filter_map(|cell| self.cells.get(&cell))
            .flatten()
            .filter(|(f, _)| Some(*f) != own)
            .filter(|&&(f, k)| {
                let q = self.faults[f].path[k];
                (q.0 - p.0).hypot(q.1 - p.1) < self.join
            })
            .min()
            .map(|&(f, k)| self.faults[f].path[k])
    }
}

/// The main divide: the line that the ways in from the two edges of the range
/// reach at the same time. A way in is fast along a fault, so the rivers push
/// the line back by different amounts, and it winds.
pub(super) struct Divide {
    /// Whether a point is on the line: 0 or 1.
    pub line: Vec<f64>,
    /// How near a point is to the line, from 0 to 1.
    pub core: Vec<f64>,
}

impl Divide {
    pub fn new(foot: &[f64], strong: &[f64], frame: Frame, seed: u32) -> Divide {
        let ((nx, ny), s, cell) = (frame.size, frame.s, frame.cell);
        let n = nx * ny;
        let slow: Vec<f64> = par::cells(n, |k| {
            let (x, y) = frame.at(k);
            (0.9 * smooth2(x, y, 1.3 * s, seed ^ SALT_DIVIDE)
                + 0.5 * smooth2(x, y, 0.5 * s, seed ^ SALT_DIVIDE ^ 1)
                - 2.0 * strong[k])
                .exp()
        });
        // The time of the fastest way in to each point, and the point of the
        // edge that it comes from.
        let mut time = vec![f64::INFINITY; n];
        let mut from: Vec<usize> = (0..n).collect();
        let mut heap = BinaryHeap::new();
        let whole = |t: f64| (t * 1e6) as i64;
        for k in 0..n {
            if foot[k] <= 0.0 {
                time[k] = 0.0;
                heap.push((Reverse(0), k));
            }
        }
        while let Some((Reverse(was), k)) = heap.pop() {
            if was > whole(time[k]) {
                continue;
            }
            let (i, j) = ((k % nx) as i64, (k / nx) as i64);
            for dj in -1..=1i64 {
                for di in -1..=1i64 {
                    let (x, y) = (i + di, j + dj);
                    if (di, dj) == (0, 0) || x < 0 || y < 0 || x >= nx as i64 || y >= ny as i64 {
                        continue;
                    }
                    let q = y as usize * nx + x as usize;
                    let len = ((di * di + dj * dj) as f64).sqrt();
                    let t = time[k] + len * 0.5 * (slow[k] + slow[q]);
                    if t < time[q] {
                        time[q] = t;
                        from[q] = from[k];
                        heap.push((Reverse(whole(t)), q));
                    }
                }
            }
        }
        // The line is the border between the ways in from places of the edge
        // that are far apart, on opposite sides.
        let far = |a: usize, b: usize| {
            ((a % nx) as f64 - (b % nx) as f64).hypot((a / nx) as f64 - (b / nx) as f64)
        };
        let border: Vec<f64> = par::cells(n, |k| {
            if foot[k] <= 0.0 || k % nx + 1 >= nx || k / nx + 1 >= ny {
                return 0.0;
            }
            let meets = [k + 1, k + nx, k + nx + 1].iter().any(|&q| {
                let apart = far(from[k], from[q]);
                foot[q] > 0.0
                    && apart * cell > 0.3 * s
                    && apart > 0.75 * (far(from[k], k) + far(from[q], q))
            });
            f64::from(u8::from(meets))
        });
        let line = max_filter(&border, nx, ny, 1);
        // Near the line, the ways in from the two sides cancel.
        let ways: Vec<_> = (0..n)
            .map(|k| {
                if time[k] > 0.0 {
                    frame.way_up(&time, k)
                } else {
                    (0.0, 0.0)
                }
            })
            .collect();
        let gx = frame.blur(ways.iter().map(|w| w.0).collect(), 0.25);
        let gy = frame.blur(ways.iter().map(|w| w.1).collect(), 0.25);
        let top = max_filter(&time, nx, ny, (0.35 * s / cell).round() as usize);
        let core = (0..n)
            .map(|k| {
                let inside = smoothstep(0.35, 0.55, time[k] / top[k].max(1e-9));
                smoothstep(0.1, 0.7, inside * (1.0 - gx[k].hypot(gy[k])))
            })
            .collect();
        Divide { line, core }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The distance inside the foot of a straight band, and its lattice.
    fn band() -> (Vec<f64>, Frame) {
        let (nx, ny) = (400, 120);
        let cell = 0.0125;
        let foot = (0..nx * ny)
            .map(|k| {
                let (i, j) = (k % nx, k / nx);
                let inside = i.min(nx - 1 - i).min(j).min(ny - 1 - j);
                (inside as f64 - 8.0) * cell
            })
            .collect();
        let frame = Frame {
            origin: (0.0, 0.0),
            cell,
            size: (nx, ny),
            s: 1.0,
        };
        (foot, frame)
    }

    #[test]
    fn the_divide_parts_the_two_sides_of_a_band() {
        let (foot, frame) = band();
        let (nx, ny) = frame.size;
        for seed in 1..=4 {
            let faults = Faults::new(&foot, frame, seed);
            let divide = Divide::new(&foot, &faults.strong, frame, seed);
            // A way from the lower side over the points off the line, away
            // from the ends of the band.
            let middle = ny..nx - ny;
            let mut seen = vec![false; nx * ny];
            let mut stack: Vec<_> = middle.clone().map(|i| (i, 8)).collect();
            while let Some((i, j)) = stack.pop() {
                let k = j * nx + i;
                if seen[k] || divide.line[k] > 0.0 {
                    continue;
                }
                seen[k] = true;
                assert!(j < ny - 8, "seed {seed}");
                for (x, y) in (j - 1..=j + 1).flat_map(|y| (i - 1..=i + 1).map(move |x| (x, y))) {
                    if middle.contains(&x) && y >= 8 {
                        stack.push((x, y));
                    }
                }
            }
        }
    }

    #[test]
    fn equal_areas_have_equal_faults() {
        let (foot, frame) = band();
        let (a, b) = (Faults::new(&foot, frame, 5), Faults::new(&foot, frame, 5));
        assert!(a.strong == b.strong && a.rise == b.rise);
        assert!(a.strong != Faults::new(&foot, frame, 6).strong);
        assert!(a.strong.iter().all(|v| (0.0..=1.0).contains(v)));
    }
}
