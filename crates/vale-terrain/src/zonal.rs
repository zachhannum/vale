//! Values of a heightmap under a feature: the value between texels, and the
//! mean, the lowest, and the highest value under a polygon or a line.
//!
//! The values are levels. Points are longitude and latitude in degrees, and
//! the edges between points are great-circle arcs.

use std::f64::consts::FRAC_PI_2;

use crate::cube::{FACES, face_dir, face_of, unwarp, warp};
use crate::equirect::{LonLatBounds, lon_margin, wrap_lon};
use crate::heightmap::{Heightmap, TILE_SIZE, TexelRect};
use crate::math::{V3, add, angle, dir_to_lonlat, dot, lonlat_to_dir, normalize, scale};

/// The values of a heightmap under a feature.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Zonal {
    /// The mean level, weighted by area for a polygon and by length for a
    /// line.
    pub mean: f64,
    pub min: f64,
    pub max: f64,
    /// The area in steradians for a polygon, or the length in radians for a
    /// line.
    pub weight: f64,
    /// The texels that the values come from, on each face.
    pub rects: [Option<TexelRect>; FACES],
}

impl Heightmap {
    /// The level at a direction, from the four nearest texel centers.
    pub fn sample_bilinear(&self, d: V3) -> f64 {
        let (face, a, b) = face_of(d);
        let (fx, fy) = (self.texel_coord(a), self.texel_coord(b));
        bilinear(self, face, fx, fy, None)
    }

    /// The texel coordinate of a flat face coordinate, with texel centers at
    /// whole numbers.
    fn texel_coord(&self, a: f64) -> f64 {
        (warp(a) + 1.0) * 0.5 * self.face_size() as f64 - 0.5
    }

    /// The tiles that are not the same as in `old`, as the face and the
    /// texels of each tile. A write after `snapshot` copies the tile, so a
    /// tile that a snapshot shares has the same memory until a change.
    /// `None`: the size or the base level is different, so all texels can
    /// be different.
    pub fn changed_tiles(&self, old: &Heightmap) -> Option<Vec<(usize, TexelRect)>> {
        let (n, tile) = (self.face_size(), self.tile_size());
        if n != old.face_size() || tile != old.tile_size() || self.base() != old.base() {
            return None;
        }
        let per_side = n.div_ceil(tile);
        let mut changed = Vec::new();
        for index in 0..FACES * per_side * per_side {
            let same = match (self.tile(index), old.tile(index)) {
                (None, None) => true,
                (Some(a), Some(b)) => std::ptr::eq(a.as_ptr(), b.as_ptr()),
                _ => false,
            };
            if !same {
                let (face, column, row) = self.tile_key(index);
                changed.push((
                    face,
                    TexelRect {
                        x0: column * tile,
                        y0: row * tile,
                        x1: ((column + 1) * tile).min(n),
                        y1: ((row + 1) * tile).min(n),
                    },
                ));
            }
        }
        Some(changed)
    }
}

/// True if a rectangle of `rects` overlaps a rectangle of `changed` on the
/// same face.
pub fn rects_meet(rects: &[Option<TexelRect>; FACES], changed: &[(usize, TexelRect)]) -> bool {
    changed.iter().any(|&(face, c)| {
        rects[face].is_some_and(|r| r.x0 < c.x1 && c.x0 < r.x1 && r.y0 < c.y1 && c.y0 < r.y1)
    })
}

/// Adds a rectangle to the rectangle of a face.
fn grow(rects: &mut [Option<TexelRect>; FACES], face: usize, rect: TexelRect) {
    rects[face] = Some(match rects[face] {
        Some(r) => r.union(rect),
        None => rect,
    });
}

/// The bilinear level at texel coordinates on a face. A texel past the face
/// edge comes from the face that is there.
fn bilinear(
    map: &Heightmap,
    face: usize,
    fx: f64,
    fy: f64,
    mut rects: Option<&mut [Option<TexelRect>; FACES]>,
) -> f64 {
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let (x0, y0) = (x0 as i64, y0 as i64);
    let n = map.face_size() as i64;
    let mut read = |x: i64, y: i64| {
        if let Some(rects) = rects.as_deref_mut() {
            let (f, x, y) = if (0..n).contains(&x) && (0..n).contains(&y) {
                (face, x as usize, y as usize)
            } else {
                let flat =
                    |i: i64| unwarp(((i as f64 + 0.5) / n as f64 * 2.0 - 1.0).clamp(-1.99, 1.99));
                map.texel_of(face_dir(face, flat(x), flat(y)))
            };
            grow(
                rects,
                f,
                TexelRect {
                    x0: x,
                    y0: y,
                    x1: x + 1,
                    y1: y + 1,
                },
            );
        }
        f64::from(map.get(face, x, y))
    };
    let top = read(x0, y0) * (1.0 - tx) + read(x0 + 1, y0) * tx;
    let bottom = read(x0, y0 + 1) * (1.0 - tx) + read(x0 + 1, y0 + 1) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// The sums of a zonal statistic.
struct Sums {
    sum: f64,
    weight: f64,
    min: f64,
    max: f64,
    count: usize,
    rects: [Option<TexelRect>; FACES],
}

impl Sums {
    fn new() -> Sums {
        Sums {
            sum: 0.0,
            weight: 0.0,
            min: f64::INFINITY,
            max: f64::NEG_INFINITY,
            count: 0,
            rects: [None; FACES],
        }
    }

    fn add(&mut self, value: f64, weight: f64) {
        self.sum += value * weight;
        self.weight += weight;
        self.min = self.min.min(value);
        self.max = self.max.max(value);
        self.count += 1;
    }

    fn finish(self) -> Option<Zonal> {
        if self.count == 0 {
            return None;
        }
        let mean = if self.weight > 0.0 {
            self.sum / self.weight
        } else {
            (self.min + self.max) * 0.5
        };
        Some(Zonal {
            mean,
            min: self.min,
            max: self.max,
            weight: self.weight,
            rects: self.rects,
        })
    }
}

/// The directions of a ring, with no repeated points and no closing point.
fn ring_dirs(ring: &[[f64; 2]]) -> Vec<V3> {
    let mut dirs: Vec<V3> = Vec::with_capacity(ring.len());
    for p in ring {
        let d = lonlat_to_dir(p[0], p[1]);
        if dirs.last().is_none_or(|&last| angle(last, d) > 1e-12) {
            dirs.push(d);
        }
    }
    while dirs.len() > 1 && angle(dirs[0], dirs[dirs.len() - 1]) <= 1e-12 {
        dirs.pop();
    }
    dirs
}

/// The part of a ring on the positive side of a plane through the center of
/// the sphere. A chord between two points projects to the great-circle arc
/// between them, so the cut of a chord is the cut of the arc. The points
/// are not unit vectors.
fn clip_ring(ring: &[V3], normal: V3) -> Vec<V3> {
    let mut out = Vec::with_capacity(ring.len() + 2);
    for i in 0..ring.len() {
        let (prev, cur) = (ring[(i + ring.len() - 1) % ring.len()], ring[i]);
        let (dp, dc) = (dot(normal, prev), dot(normal, cur));
        if (dp >= 0.0) != (dc >= 0.0) {
            let t = dp / (dp - dc);
            out.push(add(prev, scale(add(cur, scale(prev, -1.0)), t)));
        }
        if dc >= 0.0 {
            out.push(cur);
        }
    }
    out
}

/// The mean, the lowest, and the highest level of the texels whose centers
/// are inside a polygon. The rings are longitude and latitude in degrees,
/// and a point is inside if it is inside an odd number of rings, so holes
/// work. `None`: no texel center is inside.
pub fn polygon_zonal(map: &Heightmap, rings: &[Vec<[f64; 2]>]) -> Option<Zonal> {
    let rings: Vec<Vec<V3>> = rings
        .iter()
        .map(|ring| ring_dirs(ring))
        .filter(|ring| ring.len() >= 3)
        .collect();
    if rings.is_empty() {
        return None;
    }
    let n = map.face_size();
    let centers: Vec<f64> = (0..n)
        .map(|i| unwarp((i as f64 + 0.5) / n as f64 * 2.0 - 1.0))
        .collect();
    let mut sums = Sums::new();
    let mut edges = Vec::new();
    let mut levels = Vec::new();
    for face in 0..FACES {
        let axis = face / 2;
        let sign = if face % 2 == 0 { 1.0 } else { -1.0 };
        let (ua, va) = ((axis + 1) % 3, (axis + 2) % 3);
        let mut planes = [[0.0; 3]; 4];
        for (k, plane) in planes.iter_mut().enumerate() {
            plane[axis] = sign;
            plane[if k < 2 { ua } else { va }] = if k % 2 == 0 { 1.0 } else { -1.0 };
        }
        edges.clear();
        for ring in &rings {
            let mut part = ring.clone();
            for &plane in &planes {
                if part.is_empty() {
                    break;
                }
                part = clip_ring(&part, plane);
            }
            let flat: Vec<[f64; 2]> = part
                .iter()
                .map(|p| {
                    let k = sign / p[axis];
                    [p[ua] * k, p[va] * k]
                })
                .collect();
            for i in 0..flat.len() {
                let (a, b) = (flat[i], flat[(i + 1) % flat.len()]);
                if a[1] != b[1] {
                    edges.push((a, b));
                }
            }
        }
        if edges.is_empty() {
            continue;
        }
        fill_face(map, face, &centers, &mut edges, &mut levels, &mut sums);
    }
    sums.finish()
}

/// The area of the ground at each level: `bins` values that divide the
/// levels from 0 to `u16::MAX` evenly. Each value is a solid angle in
/// steradians, and the values sum to 4π. The map is read with
/// `read_reduced` at the smallest factor that gives a face of `most_face`
/// texels or less.
pub fn level_areas(map: &Heightmap, bins: usize, most_face: usize) -> Vec<f64> {
    assert!(bins > 0 && most_face > 0, "the sizes must not be zero");
    let n = map.face_size();
    let mut factor = 1;
    while n.div_ceil(factor) > most_face {
        factor *= 2;
    }
    let m = n.div_ceil(factor);
    // The flat coordinate of each edge between reduced texels.
    let edges: Vec<f64> = (0..=m)
        .map(|e| unwarp((e * factor).min(n) as f64 / n as f64 * 2.0 - 1.0))
        .collect();
    let bin = |level: u16| (usize::from(level) * bins) >> 16;
    let mut areas = vec![0.0; bins];
    // A block of reduced texels covers about one tile.
    let block = (TILE_SIZE / factor).max(1);
    let mut levels = Vec::new();
    for face in 0..FACES {
        for y0 in (0..m).step_by(block) {
            for x0 in (0..m).step_by(block) {
                let (x1, y1) = ((x0 + block).min(m), (y0 + block).min(m));
                let rect = TexelRect { x0, y0, x1, y1 };
                if map.reduced_is_base(face, rect, factor) {
                    areas[bin(map.base())] +=
                        rect_solid_angle(edges[x0], edges[x1], edges[y0], edges[y1]);
                    continue;
                }
                levels.clear();
                map.read_reduced(face, rect, factor, &mut levels);
                for y in y0..y1 {
                    for x in x0..x1 {
                        let level = levels[(y - y0) * (x1 - x0) + x - x0];
                        areas[bin(level)] +=
                            rect_solid_angle(edges[x], edges[x + 1], edges[y], edges[y + 1]);
                    }
                }
            }
        }
    }
    areas
}

impl Heightmap {
    /// The lowest and the highest level of an equirectangular export of the
    /// bounds. The range holds each texel that a bilinear sample of a pixel
    /// in the bounds can read, so it can be a little wider than the export.
    pub fn level_range_in(&self, bounds: &LonLatBounds) -> (u16, u16) {
        let n = self.face_size();
        let tile = self.tile_size();
        let per_side = n.div_ceil(tile);
        let world = bounds.is_world();
        // The largest angle between two texel centers side by side, in
        // degrees. The 4 texels of a bilinear sample are at most one texel
        // diagonal from it.
        let texel = 90.0 / n as f64;
        let margin = 1.5 * texel;
        // The step between the border texels that make the box of a tile.
        let stride = (tile / 16).max(1);
        let (mut lo, mut hi) = (u16::MAX, u16::MIN);
        let mut has_base = false;
        for index in 0..FACES * per_side * per_side {
            let data = self.tile(index);
            if data.is_none() && has_base {
                continue;
            }
            let (face, column, row) = self.tile_key(index);
            let rect = TexelRect {
                x0: column * tile,
                y0: row * tile,
                x1: ((column + 1) * tile).min(n),
                y1: ((row + 1) * tile).min(n),
            };
            let overlap = if world {
                Overlap::All
            } else {
                self.tile_box(face, rect, stride)
                    .widened(margin + stride as f64 * texel)
                    .overlap(bounds)
            };
            let Some(levels) = data else {
                has_base |= overlap != Overlap::Out;
                continue;
            };
            if overlap == Overlap::Out {
                continue;
            }
            for y in rect.y0..rect.y1 {
                for x in rect.x0..rect.x1 {
                    if overlap == Overlap::Part {
                        let (lon, lat) = dir_to_lonlat(self.texel_dir(face, x, y));
                        if !bounds.contains(lon, lat, margin) {
                            continue;
                        }
                    }
                    let level = levels[(y - rect.y0) * tile + x - rect.x0];
                    lo = lo.min(level);
                    hi = hi.max(level);
                }
            }
        }
        if has_base || lo > hi {
            lo = lo.min(self.base());
            hi = hi.max(self.base());
        }
        (lo, hi)
    }

    /// The longitudes and the latitudes of the border texels of a tile.
    fn tile_box(&self, face: usize, rect: TexelRect, stride: usize) -> LonLatBox {
        // The indices from `a` to `b` by `stride`, with `b` last.
        let steps = |a: usize, b: usize| (a..b).step_by(stride).chain([b]).collect::<Vec<_>>();
        let (xs, ys) = (steps(rect.x0, rect.x1 - 1), steps(rect.y0, rect.y1 - 1));
        // The border as one loop.
        let mut border: Vec<(usize, usize)> = Vec::new();
        border.extend(xs.iter().map(|&x| (x, rect.y0)));
        border.extend(ys.iter().map(|&y| (rect.x1 - 1, y)));
        border.extend(xs.iter().rev().map(|&x| (x, rect.y1 - 1)));
        border.extend(ys.iter().rev().map(|&y| (rect.x0, y)));
        let points: Vec<(f64, f64)> = border
            .into_iter()
            .map(|(x, y)| dir_to_lonlat(self.texel_dir(face, x, y)))
            .collect();
        let start = points[0].0;
        let (mut lat0, mut lat1) = (f64::MAX, f64::MIN);
        let (mut lon0, mut lon1, mut last) = (0.0f64, 0.0f64, 0.0);
        for (lon, lat) in points {
            lat0 = lat0.min(lat);
            lat1 = lat1.max(lat);
            // The longitude from the first point, unwrapped along the loop.
            last += wrap_lon(lon - start - last);
            lon0 = lon0.min(last);
            lon1 = lon1.max(last);
        }
        // A tile that holds a pole has each longitude.
        let half = self.face_size() as f64 / 2.0;
        let holds = |a: usize, b: usize| (a as f64..=b as f64).contains(&half);
        let pole = face >= 4 && holds(rect.x0, rect.x1) && holds(rect.y0, rect.y1);
        if pole {
            if face == 4 {
                lat1 = 90.0;
            } else {
                lat0 = -90.0;
            }
        }
        LonLatBox {
            lat0,
            lat1,
            lon: (!pole).then_some((start + lon0, start + lon1)),
        }
    }
}

/// How a box meets a `LonLatBounds`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Overlap {
    Out,
    Part,
    All,
}

/// A box of longitude and latitude in degrees.
struct LonLatBox {
    lat0: f64,
    lat1: f64,
    /// The west and the east longitude, with the east past the west. `None`:
    /// each longitude.
    lon: Option<(f64, f64)>,
}

impl LonLatBox {
    /// The box with each side moved out by `margin` degrees on the sphere.
    fn widened(self, margin: f64) -> LonLatBox {
        let edge = self.lat0.abs().max(self.lat1.abs());
        let lon = self.lon.and_then(|(west, east)| {
            let more = lon_margin(edge, margin)?;
            (east - west + 2.0 * more < 360.0).then_some((west - more, east + more))
        });
        LonLatBox {
            lat0: self.lat0 - margin,
            lat1: self.lat1 + margin,
            lon,
        }
    }

    fn overlap(&self, b: &LonLatBounds) -> Overlap {
        if self.lat1 < b.south || self.lat0 > b.north {
            return Overlap::Out;
        }
        let lat_inside = self.lat0 >= b.south && self.lat1 <= b.north;
        let Some((west, east)) = self.lon else {
            let all = lat_inside && b.lon_span() >= 360.0;
            return if all { Overlap::All } else { Overlap::Part };
        };
        let shift = wrap_lon(west) - west;
        let (west, east) = (west + shift, east + shift);
        let turns = [-360.0, 0.0, 360.0];
        if !turns
            .iter()
            .any(|t| west + t <= b.east && east + t >= b.west)
        {
            return Overlap::Out;
        }
        let lon_inside = b.lon_span() >= 360.0
            || turns
                .iter()
                .any(|t| west + t >= b.west && east + t <= b.east);
        if lat_inside && lon_inside {
            Overlap::All
        } else {
            Overlap::Part
        }
    }
}

/// The solid angle of the rectangle from `u0` to `u1` and from `v0` to `v1`
/// in flat coordinates on a cube face.
fn rect_solid_angle(u0: f64, u1: f64, v0: f64, v1: f64) -> f64 {
    let f = |u: f64, v: f64| (u * v / (1.0 + u * u + v * v).sqrt()).atan();
    f(u1, v1) - f(u0, v1) - f(u1, v0) + f(u0, v0)
}

/// Adds the texels of one face whose centers are inside the edges, by rows.
fn fill_face(
    map: &Heightmap,
    face: usize,
    centers: &[f64],
    edges: &mut [([f64; 2], [f64; 2])],
    levels: &mut Vec<u16>,
    sums: &mut Sums,
) {
    let n = centers.len();
    // The first row and the row after the last that an edge can cross.
    let row = |v: f64| (warp(v) + 1.0) * 0.5 * n as f64 - 0.5;
    let span = |e: &([f64; 2], [f64; 2])| {
        let (lo, hi) = (e.0[1].min(e.1[1]), e.0[1].max(e.1[1]));
        let start = row(lo).floor().max(0.0) as usize;
        let end = ((row(hi).ceil() + 1.0).max(0.0) as usize).min(n);
        (start, end)
    };
    edges.sort_by_key(|e| span(e).0);
    let mut next = 0;
    let mut active: Vec<(usize, usize)> = Vec::new();
    let mut crossings: Vec<f64> = Vec::new();
    let first = span(&edges[0]).0;
    for y in first..n {
        while next < edges.len() && span(&edges[next]).0 <= y {
            active.push((next, span(&edges[next]).1));
            next += 1;
        }
        active.retain(|&(_, end)| end > y);
        if active.is_empty() {
            if next == edges.len() {
                break;
            }
            continue;
        }
        let vc = centers[y];
        crossings.clear();
        for &(i, _) in &active {
            let (a, b) = edges[i];
            if (a[1] <= vc) != (b[1] <= vc) {
                crossings.push(a[0] + (vc - a[1]) * (b[0] - a[0]) / (b[1] - a[1]));
            }
        }
        crossings.sort_by(f64::total_cmp);
        for pair in crossings.as_chunks::<2>().0 {
            let (x0, x1) = (first_after(centers, pair[0]), first_after(centers, pair[1]));
            if x0 >= x1 {
                continue;
            }
            let rect = TexelRect {
                x0,
                y0: y,
                x1,
                y1: y + 1,
            };
            levels.clear();
            map.read_rect(face, rect, levels);
            for (x, &level) in (x0..x1).zip(levels.iter()) {
                sums.add(f64::from(level), map.texel_solid_angle(x, y));
            }
            grow(&mut sums.rects, face, rect);
        }
    }
}

/// The first texel whose center is past the flat coordinate `u`.
fn first_after(centers: &[f64], u: f64) -> usize {
    let n = centers.len();
    let guess = ((warp(u.clamp(-1.0, 1.0)) + 1.0) * 0.5 * n as f64 - 0.5).floor() + 1.0;
    let mut x = (guess.max(0.0) as usize).min(n);
    while x > 0 && centers[x - 1] > u {
        x -= 1;
    }
    while x < n && centers[x] <= u {
        x += 1;
    }
    x
}

/// The mean, the lowest, and the highest level along a line, from bilinear
/// samples about one texel apart. The mean is weighted by length. The points
/// are longitude and latitude in degrees. `None`: the line has no points.
pub fn line_zonal(map: &Heightmap, line: &[[f64; 2]]) -> Option<Zonal> {
    let dirs: Vec<V3> = line.iter().map(|p| lonlat_to_dir(p[0], p[1])).collect();
    let first = *dirs.first()?;
    let step = FRAC_PI_2 / map.face_size() as f64;
    let mut sums = Sums::new();
    let sample = |sums: &mut Sums, d: V3, weight: f64| {
        let (face, a, b) = face_of(d);
        let (fx, fy) = (map.texel_coord(a), map.texel_coord(b));
        let value = bilinear(map, face, fx, fy, Some(&mut sums.rects));
        sums.add(value, weight);
    };
    if dirs.len() == 1 || dirs.windows(2).all(|w| angle(w[0], w[1]) == 0.0) {
        sample(&mut sums, first, 0.0);
        return sums.finish();
    }
    for w in dirs.windows(2) {
        let (p, q) = (w[0], w[1]);
        let theta = angle(p, q);
        if theta == 0.0 {
            continue;
        }
        let k = (theta / step).ceil().max(1.0) as usize;
        let piece = theta / k as f64;
        // Trapezoids: each end sample of an arc has half the weight.
        for i in 0..=k {
            let t = i as f64 / k as f64;
            let d = normalize(add(
                scale(p, ((1.0 - t) * theta).sin()),
                scale(q, (t * theta).sin()),
            ));
            let weight = if i == 0 || i == k { piece * 0.5 } else { piece };
            sample(&mut sums, d, weight);
        }
    }
    sums.finish()
}

#[cfg(test)]
mod tests {
    use std::f64::consts::PI;

    use super::*;
    use crate::equirect::EquirectGrid;

    /// The sum of the areas of the bins from `bin` on.
    fn from(areas: &[f64], bin: usize) -> f64 {
        areas[bin..].iter().sum()
    }

    #[test]
    fn level_areas_weight_texels_by_solid_angle() {
        // An empty map has all its area at the base level.
        let map = Heightmap::with_tile_size(64, 16, 1234);
        let areas = level_areas(&map, 4096, 64);
        assert!((areas.iter().sum::<f64>() / (4.0 * PI) - 1.0).abs() < 1e-9);
        assert!((areas[1234 >> 4] / (4.0 * PI) - 1.0).abs() < 1e-9);

        // One face at a high level.
        let mut map = Heightmap::with_tile_size(32, 8, 0);
        for y in 0..32 {
            for x in 0..32 {
                map.set(0, x, y, 60000);
            }
        }
        let areas = level_areas(&map, 2, 32);
        assert!((areas.iter().sum::<f64>() / (4.0 * PI) - 1.0).abs() < 1e-9);
        assert!((areas[1] / (4.0 * PI / 6.0) - 1.0).abs() < 1e-9);

        // The hemisphere z > 0 at a high level.
        let mut map = Heightmap::with_tile_size(64, 16, 0);
        for face in 0..FACES {
            for y in 0..64 {
                for x in 0..64 {
                    if map.texel_dir(face, x, y)[2] > 0.0 {
                        map.set(face, x, y, 60000);
                    }
                }
            }
        }
        let areas = level_areas(&map, 4096, 64);
        assert!((areas.iter().sum::<f64>() / (4.0 * PI) - 1.0).abs() < 1e-9);
        assert!((from(&areas, 2048) / (2.0 * PI) - 1.0).abs() < 0.005);

        // The cap z > 0.5 has an area of π. A reduced read agrees with the
        // texels.
        let mut map = Heightmap::with_tile_size(128, 16, 0);
        for face in 0..FACES {
            for y in 0..128 {
                for x in 0..128 {
                    if map.texel_dir(face, x, y)[2] > 0.5 {
                        map.set(face, x, y, 60000);
                    }
                }
            }
        }
        let full = level_areas(&map, 4096, 128);
        let reduced = level_areas(&map, 4096, 32);
        assert!((reduced.iter().sum::<f64>() / (4.0 * PI) - 1.0).abs() < 1e-9);
        assert!((from(&full, 2048) / PI - 1.0).abs() < 0.01);
        assert!((from(&reduced, 2048) / from(&full, 2048) - 1.0).abs() < 0.03);
    }

    /// Sets the texel at a point.
    fn set_at(map: &mut Heightmap, lon: f64, lat: f64, level: u16) {
        let n = map.face_size() as f64;
        let (face, a, b) = face_of(lonlat_to_dir(lon, lat));
        let index = |a: f64| (((warp(a) + 1.0) * 0.5 * n) as usize).min(n as usize - 1);
        map.set(face, index(a), index(b), level);
    }

    fn region(west: f64, east: f64, south: f64, north: f64) -> LonLatBounds {
        LonLatBounds {
            west,
            east,
            south,
            north,
        }
    }

    #[test]
    fn the_level_range_of_the_world_has_the_base_of_empty_tiles() {
        let mut map = Heightmap::with_tile_size(64, 16, 1000);
        set_at(&mut map, 30.0, 20.0, 5000);
        set_at(&mut map, -120.0, -60.0, 3000);
        assert_eq!(map.level_range_in(&LonLatBounds::WORLD), (1000, 5000));

        // With memory in each tile, the base is not in the range.
        for face in 0..FACES {
            map.store_face(face, &vec![3000; 64 * 64]);
        }
        set_at(&mut map, 30.0, 20.0, 5000);
        assert_eq!(map.level_range_in(&LonLatBounds::WORLD), (3000, 5000));

        let flat = Heightmap::with_tile_size(64, 16, 777);
        assert_eq!(flat.level_range_in(&LonLatBounds::WORLD), (777, 777));
    }

    #[test]
    fn the_level_range_of_a_region_leaves_out_a_peak_outside_it() {
        let mut map = Heightmap::with_tile_size(64, 16, 1000);
        set_at(&mut map, 0.0, 0.0, 60000);
        set_at(&mut map, 90.0, 0.0, 2000);
        let east = region(80.0, 100.0, -10.0, 10.0);
        assert_eq!(map.level_range_in(&east), (1000, 2000));
        // The texel of the peak is in the same tile as texels of the region.
        assert_eq!(
            map.level_range_in(&region(5.0, 30.0, -10.0, 10.0)),
            (1000, 1000)
        );
        assert_eq!(
            map.level_range_in(&region(-10.0, 100.0, -10.0, 10.0)),
            (1000, 60000)
        );
        // Across longitude 180.
        set_at(&mut map, 179.0, 0.0, 7000);
        let across = LonLatBounds::from_degrees(175.0, -175.0, -5.0, 5.0);
        assert_eq!(map.level_range_in(&across), (1000, 7000));

        // The range holds each level of the export.
        for face in 0..FACES {
            let levels: Vec<u16> = (0..64 * 64).map(|i| (i * 7 % 9000) as u16).collect();
            map.store_face(face, &levels);
        }
        for bounds in [east, across, region(-60.0, -20.0, 30.0, 85.0)] {
            let (lo, hi) = map.level_range_in(&bounds);
            let (width, height) = EquirectGrid::native_size(64, bounds);
            let grid = EquirectGrid::of_bounds(width, height, bounds);
            let mut out = vec![0; width];
            for row in 0..height {
                map.equirect_row(&grid, row, &mut out);
                assert!(out.iter().all(|l| (lo..=hi).contains(l)), "{bounds:?}");
            }
        }
    }

    #[test]
    fn the_level_range_of_a_polar_region_has_each_longitude() {
        let mut map = Heightmap::with_tile_size(64, 16, 1000);
        set_at(&mut map, 137.0, 85.0, 4000);
        set_at(&mut map, -40.0, 88.0, 500);
        set_at(&mut map, 0.0, 60.0, 9000);
        set_at(&mut map, 0.0, -85.0, 8000);
        let arctic = region(-180.0, 180.0, 80.0, 90.0);
        assert_eq!(map.level_range_in(&arctic), (500, 4000));
        let antarctic = region(-180.0, 180.0, -90.0, -80.0);
        assert_eq!(map.level_range_in(&antarctic), (1000, 8000));
    }
}
