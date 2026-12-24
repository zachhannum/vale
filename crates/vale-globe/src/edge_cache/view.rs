//! The tiles of cells that a pass reads.

use std::f64::consts::FRAC_PI_2;

use vale_terrain::warp;

use super::{Look, TILE, Tile, cells, strength};
use crate::flat::{FlatMesh, GROUP};
use crate::gpu::Uniforms;
use crate::math::{V3, normalize};

/// The side of a part of the picture that has one test, in pixels.
const PART: f64 = 32.0;
/// The side of a part where each pixel reads the levels of the smoothing.
const EVEN_PART: f64 = 64.0;
/// The side of a part near the limb of the globe.
const LIMB_PART: f64 = 8.0;
/// The change of the depth across a part near the limb, above which the part
/// has smaller parts, and the side of the smallest part in pixels.
const STEEP: f64 = 0.08;
const LEAST_PART: f64 = 2.0;
/// The depth of a place on the globe, below which it is near the limb.
const LIMB: f64 = 0.35;
/// The smallest depth in the size of a pixel, as in `disk` of `globe.wgsl`.
const LEAST_DEPTH: f64 = 0.05;
/// The part of the size of a box that it grows by, because its sides bend.
const BEND: f64 = 0.08;
/// The cells that a box grows by.
const PAD: f64 = 1.0;

/// What the levels of a pixel come from, as in `shown` of `globe.wgsl`.
struct Levels {
    face_size: f64,
    land: f64,
    /// `None`: the sea has the level of the land.
    sea: Option<f64>,
    most: f64,
    /// The levels that have band edges, one bit for each.
    edges: u32,
}

impl Levels {
    fn new(u: &Uniforms, face_size: u32) -> Levels {
        let most = u.detail[1].max(0.0);
        let edges = (0..=most as u32)
            .filter(|level| strength(u.edge_info[1], *level) > 0.0)
            .fold(0, |bits, level| bits | 1 << level);
        Levels {
            face_size: f64::from(face_size),
            land: f64::from(u.detail[0]),
            sea: (u.detail[3] >= 0.0).then_some(f64::from(u.detail[2])),
            most: f64::from(most),
            edges,
        }
    }

    /// The level where a texel is half a pixel to one pixel, for a pixel of
    /// `angle` radians.
    fn fine(&self, angle: f64) -> f64 {
        (angle * self.face_size / FRAC_PI_2).log2()
    }

    /// The levels with band edges that the pixels between two sizes in
    /// radians read, one bit for each.
    fn between(&self, small: f64, large: f64) -> u32 {
        let low = (self.fine(small) - 1e-3).floor();
        let high = (self.fine(large) + 1e-3).floor();
        let mut bits = 0;
        for smooth in [Some(self.land), self.sea].into_iter().flatten() {
            let mut fine = low.max(-1.0);
            while fine <= high.max(-1.0) {
                let level = smooth.max(fine).clamp(0.0, self.most);
                bits |= 1 << level.floor() as u32;
                bits |= 1 << level.ceil() as u32;
                fine += 1.0;
            }
        }
        bits & self.edges
    }

    /// The levels of `between` if each pixel up to `large` radians reads the
    /// levels of the smoothing.
    fn constant(&self, large: f64) -> Option<u32> {
        let least = self.sea.map_or(self.land, |sea| sea.min(self.land));
        let high = (self.fine(large) + 1e-3).floor();
        (high <= least).then(|| self.between(1e-12, 1e-12))
    }
}

/// The tiles, each with the distance from the middle of the view.
struct Found {
    tiles: Vec<(Tile, f32)>,
    /// The last tile of each level.
    last: [Option<(Tile, f32)>; 32],
    face_size: u32,
}

impl Found {
    /// Adds the tiles of `levels` around the directions `dirs`, which are the
    /// corners of a small part of the picture.
    fn add(&mut self, dirs: &[V3], levels: u32, distance: f32) {
        for face in 0..6 {
            let axis = face / 2;
            let sign = if face % 2 == 0 { 1.0 } else { -1.0 };
            let depth = |d: &V3| d[axis] * sign;
            // A place on a face has a depth of 0.577 or more.
            if dirs.iter().all(|d| depth(d) < 0.5) {
                continue;
            }
            let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
            for d in dirs {
                let depth = depth(d).max(0.1);
                for i in 0..2 {
                    let at = (warp(d[(axis + 1 + i) % 3] / depth) + 1.0) / 2.0;
                    low[i] = low[i].min(at);
                    high[i] = high[i].max(at);
                }
            }
            let bend = (high[0] - low[0]).max(high[1] - low[1]) * BEND;
            let mut rest = levels;
            while rest != 0 {
                let level = rest.trailing_zeros();
                rest &= rest - 1;
                let last = i64::from(cells(self.face_size, level)) - 1;
                let tile = |at: f64, pad: f64| {
                    let cell = (at * last as f64 + 0.5 + pad).floor() as i64;
                    cell.clamp(0, last) as u32 / TILE
                };
                let grow = bend * last as f64 + PAD;
                let past = grow / last as f64;
                if (0..2).any(|i| low[i] - past > 1.0 || high[i] + past < 0.0) {
                    continue;
                }
                let from = low.map(|at| tile(at, -grow));
                let to = high.map(|at| tile(at, grow));
                for y in from[1]..=to[1] {
                    for x in from[0]..=to[0] {
                        self.push(Tile::new(level, face as u32, x, y), distance);
                    }
                }
            }
        }
    }

    fn push(&mut self, tile: Tile, distance: f32) {
        let last = &mut self.last[tile.level() as usize];
        if last.is_some_and(|(t, d)| t == tile && d <= distance) {
            return;
        }
        *last = Some((tile, distance));
        self.tiles.push((tile, distance));
    }
}

/// The tiles that a pass reads, each one time, with the square of the
/// distance in pixels from the middle of the view.
pub(super) fn wanted(look: &Look<'_>, mesh: Option<&FlatMesh>) -> Vec<(Tile, f32)> {
    let u = look.uniforms;
    let levels = Levels::new(u, look.face_size);
    let mut found = Found {
        tiles: Vec::new(),
        last: [None; 32],
        face_size: look.face_size,
    };
    if levels.edges == 0 || u.edge_info[0] < 1.0 {
        return Vec::new();
    }
    let clip = look.clip.map(f64::from);
    if clip[0] >= clip[2] || clip[1] >= clip[3] {
        return Vec::new();
    }
    match mesh {
        None => globe(u, clip, &levels, &mut found),
        Some(mesh) => flat(u, mesh, clip, &levels, &mut found),
    }
    let mut tiles = found.tiles;
    tiles.sort_unstable_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
    tiles.dedup_by_key(|(tile, _)| *tile);
    tiles
}

/// The square of the distance of the box `b` from the middle of `clip`.
fn distance(b: [f64; 4], clip: [f64; 4]) -> f32 {
    let x = (clip[0] + clip[2]) / 2.0;
    let y = (clip[1] + clip[3]) / 2.0;
    let far = |low: f64, high: f64, at: f64| (low - at).max(at - high).max(0.0);
    (far(b[0], b[2], x).powi(2) + far(b[1], b[3], y).powi(2)) as f32
}

fn globe(u: &Uniforms, clip: [f64; 4], levels: &Levels, found: &mut Found) {
    let [cx, cy, r, _] = u.globe.map(f64::from);
    let reach = r + 1.0;
    let clip = [
        clip[0].max(cx - reach),
        clip[1].max(cy - reach),
        clip[2].min(cx + reach),
        clip[3].min(cy + reach),
    ];
    let disk = Disk {
        center: [cx, cy],
        r,
        rot: u.rot.map(|row| [row[0], row[1], row[2]].map(f64::from)),
        clip,
    };
    // Far from the limb of a large globe, the size of the pixels does not
    // change much.
    let far = [clip[0] - cx, clip[1] - cy, clip[2] - cx, clip[3] - cy];
    let far = far.map(f64::abs).into_iter().fold(0.0, f64::max);
    let even = far * 1.5 < r * 0.5 && levels.constant(1.2 / r).is_some();
    let side = if even { EVEN_PART } else { PART };
    let side = side.min(r / 6.0).max(4.0);
    let mut y = clip[1];
    while y < clip[3] {
        let mut x = clip[0];
        while x < clip[2] {
            let part = [x, y, (x + side).min(clip[2]), (y + side).min(clip[3])];
            disk.add(part, levels, found);
            x += side;
        }
        y += side;
    }
}

struct Disk {
    center: [f64; 2],
    r: f64,
    rot: [V3; 3],
    clip: [f64; 4],
}

impl Disk {
    fn dir(&self, x: f64, y: f64) -> V3 {
        let (x, y) = ((x - self.center[0]) / self.r, (self.center[1] - y) / self.r);
        let over = x.hypot(y).max(1.0);
        let (x, y) = (x / over, y / over);
        let z = (1.0 - x * x - y * y).max(0.0).sqrt();
        std::array::from_fn(|i| x * self.rot[0][i] + y * self.rot[1][i] + z * self.rot[2][i])
    }

    fn add(&self, b: [f64; 4], levels: &Levels, found: &mut Found) {
        let near = |low: f64, high: f64, at: f64| (low - at).max(at - high).max(0.0);
        let far = |low: f64, high: f64, at: f64| (at - low).max(high - at);
        let [cx, cy] = self.center;
        let nearest = near(b[0], b[2], cx).hypot(near(b[1], b[3], cy)) / self.r;
        let farthest = far(b[0], b[2], cx).hypot(far(b[1], b[3], cy)) / self.r;
        if nearest > 1.0 + 1.0 / self.r {
            return;
        }
        let depth = |at: f64| (1.0 - at * at).max(0.0).sqrt();
        let (low, high) = (depth(farthest), depth(nearest));
        let size = (b[2] - b[0]).max(b[3] - b[1]);
        let steep = high - low > STEEP && size > LEAST_PART;
        if low < LIMB && (size > LIMB_PART || steep) {
            let [x, y] = [(b[0] + b[2]) / 2.0, (b[1] + b[3]) / 2.0];
            for part in [
                [b[0], b[1], x, y],
                [x, b[1], b[2], y],
                [b[0], y, x, b[3]],
                [x, y, b[2], b[3]],
            ] {
                self.add(part, levels, found);
            }
            return;
        }
        let angle = |depth: f64| 1.0 / (self.r * depth.max(LEAST_DEPTH));
        let bits = levels.between(angle(high), angle(low));
        if bits != 0 {
            let dirs = [(b[0], b[1]), (b[2], b[1]), (b[0], b[3]), (b[2], b[3])]
                .map(|(x, y)| self.dir(x, y));
            found.add(&dirs, bits, distance(b, self.clip));
        }
    }
}

fn flat(u: &Uniforms, mesh: &FlatMesh, clip: [f64; 4], levels: &Levels, found: &mut Found) {
    let map = Map::new(u, clip);
    let shown = map.shown();
    // The pixels of a cell cover at most this angle.
    let largest = |stretch: f32| f64::from(stretch) / map.scale * 1.05;
    let groups = mesh.cells.chunks(GROUP).zip(mesh.indices.chunks(6 * GROUP));
    for (group, (cells, indices)) in mesh.groups.iter().zip(groups) {
        let off = (0..2)
            .any(|i| f64::from(group.high[i]) < shown[i] || f64::from(group.low[i]) > shown[i + 2]);
        if off || levels.between(1e-12, largest(group.cell.stretch)) == 0 {
            continue;
        }
        for (cell, corners) in cells.iter().zip(indices.as_chunks::<6>().0) {
            let constant = levels.constant(largest(cell.stretch));
            if constant == Some(0) {
                continue;
            }
            for triangle in corners.as_chunks::<3>().0 {
                let vertices = triangle.map(|i| &mesh.vertices[i as usize]);
                let part = Part {
                    at: vertices.map(|v| map.pixel(v.point)),
                    dirs: vertices.map(|v| v.dir.map(f64::from)),
                };
                if !part.touches(clip) {
                    continue;
                }
                let bits = constant.or_else(|| {
                    let [small, large] = part.angles()?;
                    Some(levels.between(small, large))
                });
                if let Some(bits) = bits.filter(|bits| *bits != 0) {
                    let side = if constant.is_some() { EVEN_PART } else { PART };
                    part.add(side, bits, clip, found);
                }
            }
        }
    }
}

/// The place of the map on the target, as in `vs_flat` of `globe.wgsl`.
struct Map {
    origin: [f64; 2],
    center: [f64; 2],
    scale: f64,
    turn: [f64; 2],
    clip: [f64; 4],
}

impl Map {
    fn new(u: &Uniforms, clip: [f64; 4]) -> Map {
        Map {
            origin: [u.globe[0], u.globe[1]].map(f64::from),
            center: [u.flat[2], u.flat[3]].map(f64::from),
            scale: f64::from(u.globe[2]),
            turn: [u.turn[0], u.turn[1]].map(f64::from),
            clip,
        }
    }

    fn pixel(&self, point: [f32; 2]) -> [f64; 2] {
        let [x, y] = [0, 1].map(|i| f64::from(point[i]) - self.center[i]);
        let [c, s] = self.turn;
        [
            self.origin[0] + (x * c + y * s) * self.scale,
            self.origin[1] + (x * s - y * c) * self.scale,
        ]
    }

    /// The box on the map around the clip.
    fn shown(&self) -> [f64; 4] {
        let [x0, y0, x1, y1] = self.clip;
        let [c, s] = self.turn;
        let mut out = [
            f64::INFINITY,
            f64::INFINITY,
            f64::NEG_INFINITY,
            f64::NEG_INFINITY,
        ];
        for (x, y) in [(x0, y0), (x1, y0), (x0, y1), (x1, y1)] {
            let (x, y) = (x - self.origin[0], y - self.origin[1]);
            let at = [
                self.center[0] + (x * c + y * s) / self.scale,
                self.center[1] + (x * s - y * c) / self.scale,
            ];
            for i in 0..2 {
                out[i] = out[i].min(at[i]);
                out[i + 2] = out[i + 2].max(at[i]);
            }
        }
        out
    }
}

/// A part of a triangle of the mesh. The direction is linear between the
/// corners.
struct Part {
    at: [[f64; 2]; 3],
    dirs: [V3; 3],
}

impl Part {
    fn around(&self) -> [f64; 4] {
        let [a, b, c] = self.at;
        let low = |i: usize| a[i].min(b[i]).min(c[i]);
        let high = |i: usize| a[i].max(b[i]).max(c[i]);
        [low(0), low(1), high(0), high(1)]
    }

    fn touches(&self, clip: [f64; 4]) -> bool {
        let b = self.around();
        (0..2).all(|i| b[i] <= clip[i + 2] && b[i + 2] >= clip[i])
    }

    /// The smallest and the largest angle that a pixel covers, as in
    /// `fs_flat` of `globe.wgsl`. `None` for a triangle with no area.
    fn angles(&self) -> Option<[f64; 2]> {
        let side = |i: usize| {
            let p = [0, 1].map(|k| self.at[i][k] - self.at[0][k]);
            let d: V3 = std::array::from_fn(|k| self.dirs[i][k] - self.dirs[0][k]);
            (p, d)
        };
        let ((p, d), (q, e)) = (side(1), side(2));
        let area = p[0] * q[1] - p[1] * q[0];
        if area.abs() < 1e-9 {
            return None;
        }
        let length = |v: V3| v.iter().map(|v| v * v).sum::<f64>().sqrt();
        let x = length(std::array::from_fn(|k| (d[k] * q[1] - e[k] * p[1]) / area));
        let y = length(std::array::from_fn(|k| (e[k] * p[0] - d[k] * q[0]) / area));
        // The direction between the corners is shorter than 1.
        let middle: V3 = std::array::from_fn(|k| self.dirs.iter().map(|d| d[k]).sum::<f64>() / 3.0);
        let least = (2.0 * length(middle) - 1.0).max(0.2);
        Some([x.max(y) * 0.98, x.max(y) * 1.01 / least])
    }

    fn add(&self, side: f64, levels: u32, clip: [f64; 4], found: &mut Found) {
        if !self.touches(clip) {
            return;
        }
        let b = self.around();
        if (b[2] - b[0]).max(b[3] - b[1]) <= side {
            found.add(&self.dirs.map(normalize), levels, distance(b, clip));
            return;
        }
        let [a, b, c] = self.at;
        let [d, e, f] = self.dirs;
        let half = |a: [f64; 2], b: [f64; 2]| [0, 1].map(|i| f64::midpoint(a[i], b[i]));
        let dir = |a: V3, b: V3| [0, 1, 2].map(|i| f64::midpoint(a[i], b[i]));
        let (ab, bc, ca) = (half(a, b), half(b, c), half(c, a));
        let (de, ef, fd) = (dir(d, e), dir(e, f), dir(f, d));
        for (at, dirs) in [
            ([a, ab, ca], [d, de, fd]),
            ([ab, b, bc], [de, e, ef]),
            ([ca, bc, c], [fd, ef, f]),
            ([ab, bc, ca], [de, ef, fd]),
        ] {
            Part { at, dirs }.add(side, levels, clip, found);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use vale_sphere::{Projection, ProjectionKind, ProjectionSpec};
    use vale_terrain::face_of;

    use super::*;

    const N: u32 = 4096;
    const CLIP: [f32; 4] = [0.0, 0.0, 800.0, 600.0];

    /// A view with its middle at `lon` and `lat` in radians, a radius or a
    /// scale of `scale` pixels, and the land and the sea at two levels.
    fn uniforms(lon: f64, lat: f64, scale: f64, land: f32, sea: Option<f32>) -> Uniforms {
        let mut u: Uniforms = bytemuck::Zeroable::zeroed();
        let up = [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()];
        let east = [-lon.sin(), lon.cos(), 0.0];
        let north = crate::math::cross(up, east);
        u.rot = [east, north, up].map(|row| [row[0] as f32, row[1] as f32, row[2] as f32, 0.0]);
        u.globe = [400.0, 300.0, scale as f32, 1.0];
        u.detail = [
            land,
            10.0,
            sea.unwrap_or(0.0),
            if sea.is_some() { 0.0 } else { -1.0 },
        ];
        let points = scale * FRAC_PI_2 / f64::from(N);
        u.edge_info = [1.0, points as f32, 0.0, 0.0];
        u.turn = [1.0, 0.0, 0.0, 0.0];
        u
    }

    /// The tiles that a pixel reads, with no margin.
    fn read(u: &Uniforms, d: V3, angle: f64, out: &mut HashSet<Tile>) {
        let levels = Levels::new(u, N);
        let fine = levels.fine(angle).floor();
        let (face, a, b) = face_of(d);
        for smooth in [Some(levels.land), levels.sea].into_iter().flatten() {
            let lod = smooth.max(fine).clamp(0.0, levels.most);
            for level in [lod.floor() as u32, lod.ceil() as u32] {
                if levels.edges >> level & 1 == 0 {
                    continue;
                }
                let m = f64::from(cells(N, level) - 1);
                let cell = |s: f64| ((warp(s) + 1.0) / 2.0 * m + 0.5).floor() as u32;
                out.insert(Tile::new(
                    level,
                    face as u32,
                    cell(a) / TILE,
                    cell(b) / TILE,
                ));
            }
        }
    }

    fn assert_all(u: &Uniforms, mesh: Option<&FlatMesh>, read: &HashSet<Tile>, name: &str) {
        let look = Look {
            uniforms: u,
            face_size: N,
            clip: CLIP,
        };
        let found = wanted(&look, mesh);
        let tiles: HashSet<Tile> = found.iter().map(|(tile, _)| *tile).collect();
        assert_eq!(tiles.len(), found.len(), "each tile is there one time");
        let lost: Vec<_> = read.difference(&tiles).collect();
        assert!(
            lost.is_empty(),
            "{name}: {} tiles of {}: {lost:?}",
            lost.len(),
            read.len()
        );
        let most = read.len() * 2 + 24;
        assert!(
            tiles.len() <= most,
            "{name}: {} tiles for {}",
            tiles.len(),
            read.len()
        );
    }

    #[test]
    fn the_tiles_of_a_globe_view_are_those_of_its_pixels() {
        for (lon, lat, scale) in [
            (0.0, 0.0, 250.0),
            (0.7, 0.6, 290.0),
            (0.785, 0.615, 1200.0),
            (0.785, 0.0, 6000.0),
            (2.0, -1.2, 25_000.0),
            (-2.356, -0.6155, 90_000.0),
        ] {
            for (land, sea) in [(0.0, None), (0.4, Some(2.3)), (4.0, None), (3.5, Some(5.0))] {
                let u = uniforms(lon, lat, scale, land, sea);
                let mut tiles = HashSet::new();
                for i in 0..800 * 600 / 7 {
                    let (px, py) = ((i * 7 % 800) as f64 + 0.5, (i * 7 / 800) as f64 + 0.5);
                    let (x, y) = ((px - 400.0) / scale, (300.0 - py) / scale);
                    let r = x.hypot(y);
                    if (1.0 - r) * scale + 0.5 <= 0.0 {
                        continue;
                    }
                    let over = r.max(1.0);
                    let (x, y) = (x / over, y / over);
                    let z = (1.0 - x * x - y * y).max(0.0).sqrt();
                    let d = std::array::from_fn(|i| {
                        [x, y, z]
                            .iter()
                            .zip(u.rot)
                            .map(|(v, row)| v * f64::from(row[i]))
                            .sum()
                    });
                    read(&u, d, 1.0 / (scale * z.max(LEAST_DEPTH)), &mut tiles);
                }
                let name = format!("{lon} {lat} {scale} {land} {sea:?}");
                assert_all(&u, None, &tiles, &name);
            }
        }
    }

    #[test]
    fn the_tiles_of_a_flat_view_are_those_of_its_pixels() {
        let kinds = [
            ProjectionKind::Equirectangular,
            ProjectionKind::Mercator,
            ProjectionKind::EqualEarth,
        ];
        for kind in kinds {
            let projection = Projection::new(ProjectionSpec::new(kind, 0.0, 0.0), 1.0).unwrap();
            let mesh = FlatMesh::new(&projection);
            for (center, scale, land) in [
                ([0.0, 0.0], 120.0, 4.0),
                ([0.7, 0.7], 400.0, 0.0),
                ([-1.5, 0.9], 3000.0, 1.5),
                ([0.785, 0.2], 40_000.0, 0.3),
            ] {
                let mut u = uniforms(0.0, 0.0, scale, land, Some(land + 1.2));
                let angle = 0.4_f32;
                u.turn = [angle.cos(), angle.sin(), 0.0, 0.0];
                u.flat = [0.5, 0.0, center[0], center[1]];
                let map = Map::new(&u, CLIP.map(f64::from));
                let mut tiles = HashSet::new();
                for triangle in mesh.indices.as_chunks::<3>().0 {
                    let vertices = triangle.map(|i| &mesh.vertices[i as usize]);
                    let part = Part {
                        at: vertices.map(|v| map.pixel(v.point)),
                        dirs: vertices.map(|v| v.dir.map(f64::from)),
                    };
                    let Some(large) = part.angles().filter(|_| part.touches(map.clip)) else {
                        continue;
                    };
                    pixels(&part, map.clip, |d| {
                        read(&u, d, large[0] / 0.98, &mut tiles)
                    });
                }
                let name = format!("{kind:?} {center:?} {scale} {land}");
                assert_all(&u, Some(&mesh), &tiles, &name);
            }
        }
    }

    /// The directions of some pixels of a triangle in the clip.
    fn pixels(part: &Part, clip: [f64; 4], mut add: impl FnMut(V3)) {
        let b = part.around();
        let [a, p, q] = part.at;
        let (p, q) = ([p[0] - a[0], p[1] - a[1]], [q[0] - a[0], q[1] - a[1]]);
        let area = p[0] * q[1] - p[1] * q[0];
        let mut y = b[1].max(clip[1]).floor() + 0.5;
        while y < b[3].min(clip[3]) {
            let mut x = b[0].max(clip[0]).floor() + 0.5;
            while x < b[2].min(clip[2]) {
                let (dx, dy) = (x - a[0], y - a[1]);
                let u = (dx * q[1] - dy * q[0]) / area;
                let v = (dy * p[0] - dx * p[1]) / area;
                if u >= 0.0 && v >= 0.0 && u + v <= 1.0 {
                    let [d, e, f] = part.dirs;
                    add(normalize(std::array::from_fn(|i| {
                        d[i] + u * (e[i] - d[i]) + v * (f[i] - d[i])
                    })));
                }
                x += 3.0;
            }
            y += 2.0;
        }
    }
}
