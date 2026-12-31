//! A painted area on a grid of a tangent plane: the even-odd fill of its
//! rings, the distance to its edge, and the lay of a brush over texel
//! rectangles.

use crate::cube::FACES;
use crate::heightmap::{Heightmap, TexelRect};
use crate::math::{V3, add, cross, dot, normalize, scale};
use crate::par;

/// A plane tangent to the sphere at the middle of the area. A place has
/// the angles from the middle to the east and to the north.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Plane {
    pub center: V3,
    pub east: V3,
    pub north: V3,
    /// The plane is an azimuthal equidistant projection. It holds each
    /// place but the one opposite to the center, so a large area fits.
    pub whole: bool,
}

impl Plane {
    pub fn new(center: V3) -> Plane {
        let up = if center[2].abs() > 0.9 {
            [1.0, 0.0, 0.0]
        } else {
            [0.0, 0.0, 1.0]
        };
        let east = normalize(cross(up, center));
        Plane {
            center,
            east,
            north: cross(center, east),
            whole: false,
        }
    }

    /// The plane around `center` as an azimuthal equidistant projection.
    pub fn whole(center: V3) -> Plane {
        Plane {
            whole: true,
            ..Plane::new(center)
        }
    }

    pub fn dir_at(self, x: f64, y: f64) -> V3 {
        if self.whole {
            let r = x.hypot(y);
            let k = if r > 1e-12 { r.sin() / r } else { 1.0 };
            let side = add(scale(self.east, k * x), scale(self.north, k * y));
            return normalize(add(scale(self.center, r.cos()), side));
        }
        normalize(add(
            self.center,
            add(scale(self.east, x.tan()), scale(self.north, y.tan())),
        ))
    }

    pub fn to_plane(self, p: V3) -> (f64, f64) {
        let c = dot(p, self.center);
        if self.whole {
            let (x, y) = (dot(p, self.east), dot(p, self.north));
            let side = x.hypot(y);
            let k = if side > 1e-12 {
                side.atan2(c) / side
            } else {
                1.0
            };
            return (k * x, k * y);
        }
        (dot(p, self.east).atan2(c), dot(p, self.north).atan2(c))
    }
}

/// A painted area on a grid of its plane. Row `j` and column `i` hold the
/// place `(origin.0 + i * cell, origin.1 + j * cell)`, which is the place
/// `first` of a grid of spacing `cell` fixed to the center of the plane.
#[derive(Clone, Debug)]
pub(crate) struct AreaGrid {
    pub plane: Plane,
    pub origin: (f64, f64),
    pub first: (i64, i64),
    pub cell: f64,
    pub size: (usize, usize),
    /// The far corner of the area and its pad, on the plane.
    pub end: (f64, f64),
    /// The signed distance of each place to the painted edge, in radians.
    /// It is positive inside the area.
    pub signed: Vec<f64>,
}

impl AreaGrid {
    /// The grid of the area of `rings`, with room for `pad` radians
    /// around it. `cell_of` takes the bounds of the rings on the plane,
    /// `[x0, y0, x1, y1]`, and gives the spacing of the grid.
    pub fn new(
        plane: Plane,
        rings: &[Vec<V3>],
        pad: f64,
        cell_of: impl FnOnce([f64; 4]) -> f64,
    ) -> AreaGrid {
        let rings: Vec<Vec<(f64, f64)>> = (rings.iter())
            .map(|ring| ring.iter().map(|&p| plane.to_plane(p)).collect())
            .collect();
        let (mut x0, mut y0, mut x1, mut y1) = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
        for &(x, y) in rings.iter().flatten() {
            x0 = x0.min(x);
            y0 = y0.min(y);
            x1 = x1.max(x);
            y1 = y1.max(y);
        }
        let cell = cell_of([x0, y0, x1, y1]);
        let first = (
            ((x0 - pad) / cell).floor() as i64,
            ((y0 - pad) / cell).floor() as i64,
        );
        let (x0, y0) = (first.0 as f64 * cell, first.1 as f64 * cell);
        let (x1, y1) = (x1 + pad, y1 + pad);
        let nx = ((x1 - x0) / cell).ceil() as usize + 1;
        let ny = ((y1 - y0) / cell).ceil() as usize + 1;
        let inside = fill(&rings, (x0, y0), cell, nx, ny);
        let d = chamfer(&inside, nx, ny);
        let signed = (0..nx * ny)
            .map(|k| if inside[k] { d[k] } else { -d[k] } * cell)
            .collect();
        AreaGrid {
            plane,
            origin: (x0, y0),
            first,
            cell,
            size: (nx, ny),
            end: (x1, y1),
            signed,
        }
    }

    /// The rectangle of each face that holds the texels of the grid.
    pub fn rects(&self, map: &Heightmap) -> [Option<TexelRect>; FACES] {
        let (x0, y0) = self.origin;
        let (x1, y1) = (
            x0 + self.size.0 as f64 * self.cell,
            y0 + self.size.1 as f64 * self.cell,
        );
        let texel = std::f64::consts::FRAC_PI_2 / map.face_size() as f64;
        let steps = (((x1 - x0).max(y1 - y0) / (64.0 * texel)).ceil() as usize).clamp(12, 256);
        plane_rects(map, [x0, y0, x1, y1], steps, |a, b| self.plane.dir_at(a, b))
    }

    /// The signed distance to the painted edge at unit direction `p`, in
    /// radians, by bilinear interpolation of the grid.
    #[cfg(test)]
    pub fn signed_at(&self, p: V3) -> f64 {
        self.sample_at(&self.signed, p)
    }

    /// The value of a grid of the size of this grid at unit direction `p`,
    /// by bilinear interpolation.
    pub fn sample_at(&self, values: &[f64], p: V3) -> f64 {
        let (x, y) = self.plane.to_plane(p);
        bilinear(values, self.origin, self.cell, self.size, x, y)
    }
}

/// The rectangle of each face that holds the texels of a rectangle of a
/// plane, `[x0, y0, x1, y1]` in radians. `dir_at` gives the unit direction
/// of a place of the plane. The rectangle is sampled with `steps` steps on
/// each side.
pub(crate) fn plane_rects(
    map: &Heightmap,
    [x0, y0, x1, y1]: [f64; 4],
    steps: usize,
    dir_at: impl Fn(f64, f64) -> V3,
) -> [Option<TexelRect>; FACES] {
    let face_size = map.face_size();
    let texel = std::f64::consts::FRAC_PI_2 / face_size as f64;
    // A texel near a face edge can be up to two steps from the nearest
    // sample on its face, as the cube stretches the texels.
    let step = (x1 - x0).max(y1 - y0) / steps as f64;
    let reach = (2.0 * step / texel).ceil() as usize + 2;
    let mut rects: [Option<TexelRect>; FACES] = [None; FACES];
    for i in 0..=steps {
        for j in 0..=steps {
            let a = x0 + (x1 - x0) * i as f64 / steps as f64;
            let b = y0 + (y1 - y0) * j as f64 / steps as f64;
            let (face, x, y) = map.texel_of(dir_at(a, b));
            let t = TexelRect {
                x0: x.saturating_sub(reach),
                y0: y.saturating_sub(reach),
                x1: (x + reach + 1).min(face_size),
                y1: (y + reach + 1).min(face_size),
            };
            rects[face] = Some(match rects[face] {
                Some(old) => TexelRect::union(old, t),
                None => t,
            });
        }
    }
    rects
}

/// The value of a grid at a place of the plane, by bilinear interpolation.
/// A place outside the grid takes the value of the nearest edge.
pub(crate) fn bilinear(
    values: &[f64],
    origin: (f64, f64),
    cell: f64,
    (nx, ny): (usize, usize),
    x: f64,
    y: f64,
) -> f64 {
    let fx = ((x - origin.0) / cell).clamp(0.0, (nx - 1) as f64);
    let fy = ((y - origin.1) / cell).clamp(0.0, (ny - 1) as f64);
    let (i, j) = ((fx as usize).min(nx - 2), (fy as usize).min(ny - 2));
    let (tx, ty) = (fx - i as f64, fy - j as f64);
    let at = |i: usize, j: usize| values[j * nx + i];
    let a = at(i, j) + (at(i + 1, j) - at(i, j)) * tx;
    let b = at(i, j + 1) + (at(i + 1, j + 1) - at(i, j + 1)) * tx;
    a + (b - a) * ty
}

/// Which places of a grid are inside `rings`: the even-odd rule along each
/// row.
pub(crate) fn fill(
    rings: &[Vec<(f64, f64)>],
    (x0, y0): (f64, f64),
    cell: f64,
    nx: usize,
    ny: usize,
) -> Vec<bool> {
    let mut inside = vec![false; nx * ny];
    for j in 0..ny {
        let y = y0 + j as f64 * cell;
        let mut xs: Vec<f64> = Vec::new();
        for ring in rings {
            for k in 0..ring.len() {
                let (a, b) = (ring[k], ring[(k + 1) % ring.len()]);
                if (a.1 > y) != (b.1 > y) {
                    xs.push(a.0 + (y - a.1) / (b.1 - a.1) * (b.0 - a.0));
                }
            }
        }
        xs.sort_by(f64::total_cmp);
        for pair in xs.chunks(2) {
            if pair.len() < 2 {
                continue;
            }
            let i0 = ((pair[0] - x0) / cell).ceil().max(0.0) as usize;
            let i1 = (((pair[1] - x0) / cell).floor() as i64).min(nx as i64 - 1);
            for i in i0..=(i1.max(-1) as usize).min(nx - 1) {
                if i1 >= 0 {
                    inside[j * nx + i] = true;
                }
            }
        }
    }
    inside
}

/// The largest value within `reach` cells along each axis of a grid.
pub(crate) fn max_filter(v: &[f64], nx: usize, ny: usize, reach: usize) -> Vec<f64> {
    let largest = |v: &[f64], width: usize| {
        let mut out = vec![f64::MIN; v.len()];
        par::rows(&mut out, width, |j, row| {
            max_1d(&v[j * width..][..width], reach, row);
        });
        out
    };
    transposed(&largest(&transposed(&largest(v, nx), nx), ny), ny)
}

/// A grid with rows of `nx` cells, with its columns as rows.
pub(crate) fn transposed<T: Copy + Default + Send + Sync>(v: &[T], nx: usize) -> Vec<T> {
    /// The side of a square of cells that fits in the cache.
    const BLOCK: usize = 16;
    let ny = v.len() / nx;
    let mut out = vec![T::default(); v.len()];
    if out.is_empty() {
        return out;
    }
    par::chunks(&mut out, BLOCK * ny, BLOCK * ny, |from, rows| {
        let first = from / ny;
        for y0 in (0..ny).step_by(BLOCK) {
            for (k, row) in rows.chunks_mut(ny).enumerate() {
                for (y, value) in (y0..).zip(&mut row[y0..(y0 + BLOCK).min(ny)]) {
                    *value = v[y * nx + first + k];
                }
            }
        }
    });
    out
}

/// The largest value of `v` within `reach` cells of each cell.
fn max_1d(v: &[f64], reach: usize, out: &mut [f64]) {
    let mut queue: std::collections::VecDeque<usize> = std::collections::VecDeque::new();
    let mut next = 0;
    for (i, out) in out.iter_mut().enumerate() {
        while next < v.len() && next <= i + reach {
            while queue.back().is_some_and(|&q| v[q] <= v[next]) {
                queue.pop_back();
            }
            queue.push_back(next);
            next += 1;
        }
        while queue.front().is_some_and(|&q| q + reach < i) {
            queue.pop_front();
        }
        *out = queue.front().map_or(f64::MIN, |&q| v[q]);
    }
}

/// The distance of each cell of a grid to the nearest cell of the other
/// kind, in cells, as `chamfer` gives it but exact: the Euclidean distance
/// between the centers, less half a cell (Felzenszwalb and Huttenlocher
/// 2012). Its slope has no kinks along the diagonals.
pub(crate) fn euclid(inside: &[bool], nx: usize, ny: usize) -> Vec<f64> {
    let (to_in, to_out) = (
        squared_to(inside, true, nx, ny),
        squared_to(inside, false, nx, ny),
    );
    par::cells(nx * ny, |k| {
        let d2 = if inside[k] { to_out[k] } else { to_in[k] };
        (d2.sqrt() - 0.5).clamp(0.5, 1e9)
    })
}

/// The squared distance of each cell of a grid to the nearest cell that is
/// `kind`, in cells. It is infinite if there is none.
pub(crate) fn squared_to(cells: &[bool], kind: bool, nx: usize, ny: usize) -> Vec<f64> {
    let squared = |mut d: Vec<f64>, width: usize| {
        par::rows(&mut d, width, |_, row| {
            let squared = squared_1d(row);
            row.copy_from_slice(&squared);
        });
        d
    };
    let far = |k: usize| {
        if cells[k] == kind { 0.0 } else { f64::INFINITY }
    };
    let rows = squared(par::cells(nx * ny, far), nx);
    transposed(&squared(transposed(&rows, nx), ny), ny)
}

/// The squared distance of each cell of a row to the nearest cell of `f`,
/// where `f` holds the squared distances so far: the lower envelope of
/// parabolas (Felzenszwalb and Huttenlocher 2012).
fn squared_1d(f: &[f64]) -> Vec<f64> {
    let n = f.len();
    let mut out = vec![f64::INFINITY; n];
    let mut v: Vec<usize> = Vec::with_capacity(n);
    let mut z: Vec<f64> = Vec::with_capacity(n + 1);
    for q in 0..n {
        if !f[q].is_finite() {
            continue;
        }
        let qf = q as f64;
        loop {
            let Some(&p) = v.last() else {
                v.push(q);
                z.clear();
                z.push(f64::NEG_INFINITY);
                break;
            };
            let pf = p as f64;
            let s = ((f[q] + qf * qf) - (f[p] + pf * pf)) / (2.0 * (qf - pf));
            if s <= *z.last().unwrap() {
                v.pop();
                z.pop();
                if v.is_empty() {
                    continue;
                }
            } else {
                v.push(q);
                z.push(s);
                break;
            }
        }
    }
    if v.is_empty() {
        return out;
    }
    z.push(f64::INFINITY);
    let mut k = 0;
    for (q, o) in out.iter_mut().enumerate() {
        let qf = q as f64;
        while z[k + 1] < qf {
            k += 1;
        }
        let p = v[k] as f64;
        *o = (qf - p) * (qf - p) + f[v[k]];
    }
    out
}

/// The distance of each cell of a grid to the nearest cell of the other
/// kind, in cells, by two passes of a chamfer of 3 by 3 cells.
pub(crate) fn chamfer(inside: &[bool], nx: usize, ny: usize) -> Vec<f64> {
    let big = 1e9;
    let mut d: Vec<f64> = par::cells(nx * ny, |k| {
        let (i, j, here) = (k % nx, k / nx, inside[k]);
        let edge = (i > 0 && inside[k - 1] != here)
            || (i + 1 < nx && inside[k + 1] != here)
            || (j > 0 && inside[k - nx] != here)
            || (j + 1 < ny && inside[k + nx] != here);
        if edge { 0.5 } else { big }
    });
    for j in 1..ny {
        let (before, row) = d.split_at_mut(j * nx);
        from_row(&mut row[..nx], &before[(j - 1) * nx..]);
        from_left(&mut row[..nx]);
    }
    for j in (0..ny).rev() {
        let (row, after) = d[j * nx..].split_at_mut(nx);
        if j + 1 < ny {
            from_row(row, &after[..nx]);
        }
        from_right(row);
    }
    d
}

/// The step of a chamfer to a cell of a row from the three cells of the
/// next row that touch it.
fn from_row(row: &mut [f64], next: &[f64]) {
    let s = std::f64::consts::SQRT_2;
    let n = row.len();
    let least = |a: f64, b: f64| if b < a { b } else { a };
    for (d, &q) in row.iter_mut().zip(next) {
        *d = least(*d, q + 1.0);
    }
    for (d, &q) in row[1..].iter_mut().zip(&next[..n - 1]) {
        *d = least(*d, q + s);
    }
    for (d, &q) in row[..n - 1].iter_mut().zip(&next[1..]) {
        *d = least(*d, q + s);
    }
}

/// The step of a chamfer along a row, from its first cell to its last.
fn from_left(row: &mut [f64]) {
    let mut last = f64::INFINITY;
    for d in row {
        if last + 1.0 < *d {
            *d = last + 1.0;
        }
        last = *d;
    }
}

/// The step of a chamfer along a row, from its last cell to its first.
fn from_right(row: &mut [f64]) {
    let mut last = f64::INFINITY;
    for d in row.iter_mut().rev() {
        if last + 1.0 < *d {
            *d = last + 1.0;
        }
        last = *d;
    }
}

/// Visits the cells of a grid that a flood from `start` reaches, over sides
/// of cells. `take` marks a cell and returns true if the flood goes on from
/// it: it is free, and the flood was not there before. The cells of `start`
/// have their marks.
pub(crate) fn flood(
    start: Vec<usize>,
    (nx, ny): (usize, usize),
    mut take: impl FnMut(usize) -> bool,
) {
    let mut todo = start;
    while let Some(k) = todo.pop() {
        let row = k / nx * nx;
        // The free cells of the row on both sides of the cell.
        let (mut from, mut to) = (k, k + 1);
        while from > row && take(from - 1) {
            from -= 1;
        }
        while to < row + nx && take(to) {
            to += 1;
        }
        for q in from..to {
            if q >= nx && take(q - nx) {
                todo.push(q - nx);
            }
            if q + nx < nx * ny && take(q + nx) {
                todo.push(q + nx);
            }
        }
    }
}

/// The rows of texels that a thread lays at a time.
const LAY_ROWS: usize = 8;

/// The rows of texels that a thread laid.
#[derive(Default)]
struct LaidRows {
    /// The levels of the texels of the rows, with the new levels.
    levels: Vec<u16>,
    /// The parts of the rows from the first to the last changed texel, and
    /// the first level of each part.
    parts: Vec<(TexelRect, usize)>,
    /// The number of changed texels.
    changed: usize,
}

/// True when the caller does not need the result of the work any more. It
/// stays true.
pub(crate) type Stop<'a> = &'a (dyn Fn() -> bool + Sync);

impl Heightmap {
    /// Lays a brush over the texels of `rects`, in threads. `level_of`
    /// takes the level of a texel from before the stroke, or from `ground`
    /// if it is given, and the unit direction of the texel, and gives its
    /// new level. A texel in more than one rectangle is laid one time.
    /// Returns the number of texels that changed and the rectangle of each
    /// face that holds them. When `stop` returns true, the lay stops and
    /// gives `None`, and it can leave a part of its texels laid.
    pub(crate) fn lay_over_until(
        &mut self,
        rects: &[[Option<TexelRect>; FACES]],
        ground: Option<&Heightmap>,
        level_of: impl Fn(u16, V3) -> u16 + Sync,
        stop: Stop,
    ) -> Option<(usize, [Option<TexelRect>; FACES])> {
        let mut changed = 0;
        let mut touched: [Option<TexelRect>; FACES] = [None; FACES];
        for face in 0..FACES {
            let face_rects: Vec<TexelRect> = rects.iter().filter_map(|r| r[face]).collect();
            let Some(bounds) = face_rects.iter().copied().reduce(TexelRect::union) else {
                continue;
            };
            // The spans of each row: the merged ranges of the rectangles.
            let rows: Vec<(usize, Vec<(usize, usize)>)> = (bounds.y0..bounds.y1)
                .filter_map(|y| {
                    let mut spans: Vec<(usize, usize)> = (face_rects.iter())
                        .filter(|r| r.y0 <= y && y < r.y1 && r.x0 < r.x1)
                        .map(|r| (r.x0, r.x1))
                        .collect();
                    spans.sort_unstable();
                    let mut merged: Vec<(usize, usize)> = Vec::new();
                    for (x0, x1) in spans {
                        match merged.last_mut() {
                            Some(last) if x0 <= last.1 => last.1 = last.1.max(x1),
                            _ => merged.push((x0, x1)),
                        }
                    }
                    (!merged.is_empty()).then_some((y, merged))
                })
                .collect();
            let map = &*self;
            let sets = par::tasks(rows.len().div_ceil(LAY_ROWS), |k| {
                let mut out = LaidRows::default();
                if stop() {
                    return out;
                }
                for (y, spans) in rows.iter().skip(k * LAY_ROWS).take(LAY_ROWS) {
                    let y = *y;
                    for &(x0, x1) in spans {
                        let from = out.levels.len();
                        let row = TexelRect {
                            x0,
                            y0: y,
                            x1,
                            y1: y + 1,
                        };
                        map.read_rect(face, row, &mut out.levels);
                        // The first changed texel of the span and the end of
                        // the last one.
                        let mut part: Option<(usize, usize)> = None;
                        for (x, level) in (x0..).zip(&mut out.levels[from..]) {
                            let p = map.texel_dir(face, x, y);
                            let start = match ground {
                                Some(g) => g.get(face, x as i64, y as i64),
                                None => map.level_before(face, x, y),
                            };
                            let new = level_of(start, p);
                            if new != *level {
                                *level = new;
                                out.changed += 1;
                                part = Some((part.map_or(x, |p| p.0), x + 1));
                            }
                        }
                        if let Some((a, b)) = part {
                            let rect = TexelRect {
                                x0: a,
                                x1: b,
                                ..row
                            };
                            out.parts.push((rect, from + a - x0));
                        }
                    }
                }
                out
            });
            if stop() {
                return None;
            }
            for set in sets {
                changed += set.changed;
                for (rect, from) in set.parts {
                    let levels = &set.levels[from..from + rect.x1 - rect.x0];
                    self.store_rect(face, rect, levels);
                    self.mark_dirty(face, rect);
                    touched[face] = Some(match touched[face] {
                        Some(old) => TexelRect::union(old, rect),
                        None => rect,
                    });
                }
            }
        }
        Some((changed, touched))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_whole_plane_holds_places_past_a_quarter_of_the_sphere() {
        let plane = Plane::whole(normalize([0.3, -0.5, 0.8]));
        for (x, y) in [(0.0, 0.0), (0.4, -0.2), (-1.9, 0.6), (0.1, 2.5)] {
            let (a, b) = plane.to_plane(plane.dir_at(x, y));
            assert!((a - x).abs() < 1e-9 && (b - y).abs() < 1e-9, "{x} {y}");
        }
    }

    #[test]
    fn signed_distance_is_positive_inside() {
        let plane = Plane::new([0.0, 0.0, 1.0]);
        let r = 0.1;
        let ring: Vec<V3> = (0..64)
            .map(|k| {
                let a = std::f64::consts::TAU * k as f64 / 64.0;
                plane.dir_at(r * a.cos(), r * a.sin())
            })
            .collect();
        let grid = AreaGrid::new(plane, &[ring], 0.05, |_| 0.002);
        let middle = grid.signed_at(plane.center);
        assert!((middle - r).abs() < 0.01, "{middle}");
        assert!(grid.signed_at(plane.dir_at(0.13, 0.0)) < 0.0);
        assert!(grid.signed_at(plane.dir_at(0.0, 0.07)) > 0.0);
    }
}
