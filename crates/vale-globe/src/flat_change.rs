//! The pixels of the flat view that a change of texels can change.

use std::f64::consts::FRAC_PI_2;

use vale_terrain::{TexelRect, warp};

use crate::flat::FlatMesh;
use crate::math::{V3, angle, normalize};

/// The largest side of a part of a cell that has its own test, in pixels.
const PART: f64 = 24.0;
/// The most parts along a side of a cell.
const PARTS: usize = 64;

/// Where a pass draws the mesh, and what it reads.
pub(crate) struct Look {
    /// The place of the middle of the view on the target, in pixels.
    pub origin: [f64; 2],
    /// The point of the map there.
    pub center: [f64; 2],
    /// The number of pixels for one unit of the map.
    pub scale: f64,
    /// The cosine and the sine of the turn of the map.
    pub turn: [f64; 2],
    /// The pixels that the pass draws: the left, the top, the right, and the
    /// bottom.
    pub clip: [f64; 4],
    /// The texels along one side of a face.
    pub face_size: f64,
    /// The coarsest level of the smoothing.
    pub level: f64,
}

impl Look {
    /// The pixel of a point of the map, as in `vs_flat` of `globe.wgsl`.
    fn pixel(&self, point: [f32; 2]) -> [f64; 2] {
        let [x, y] = [0, 1].map(|i| f64::from(point[i]) - self.center[i]);
        let [c, s] = self.turn;
        [
            self.origin[0] + (x * c + y * s) * self.scale,
            self.origin[1] + (x * s - y * c) * self.scale,
        ]
    }

    /// The texels of level 0 around its place that a pixel reads, where one
    /// unit of the map is at most `stretch` radians. See `damage_rect`.
    fn margin(&self, stretch: f64) -> f64 {
        let fine = (stretch / self.scale * self.face_size / FRAC_PI_2).log2();
        5.0 * (fine.max(self.level).ceil().clamp(0.0, 30.0) + 1.0).exp2()
    }
}

/// The box around the pixels that a change of `texels` of level 0 of `face`
/// can change, with no margin in pixels. The left is past the right if no
/// pixel changes.
pub(crate) fn pixels(mesh: &FlatMesh, look: &Look, face: usize, texels: TexelRect) -> [f64; 4] {
    let n = look.face_size;
    let (x0, y0) = (texels.x0 as f64, texels.y0 as f64);
    let (x1, y1) = (texels.x1 as f64, texels.y1 as f64);
    let dir = |x: f64, y: f64| {
        let flat = |t: f64| vale_terrain::unwarp(2.0 * t / n - 1.0);
        vale_terrain::face_dir(face, flat(x), flat(y))
    };
    let middle = dir((x0 + x1) / 2.0, (y0 + y1) / 2.0);
    let corners = [dir(x0, y0), dir(x1, y0), dir(x0, y1), dir(x1, y1)];
    let reach = corners
        .map(|c| angle(middle, c))
        .into_iter()
        .fold(0.0, f64::max);
    let texel = FRAC_PI_2 / n;

    let mut out = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for (cell, corners) in mesh.cells.iter().zip(mesh.indices.chunks_exact(6)) {
        let vertex = |i: usize| &mesh.vertices[corners[i] as usize];
        let near = vertex(0).dir.map(f64::from);
        let cos: f64 = (0..3).map(|i| near[i] * middle[i]).sum();
        let margin = look.margin(f64::from(cell.stretch));
        // The diagonal of a texel is less than 1.5 texels.
        let far = reach + f64::from(cell.size) + 1.5 * margin * texel;
        if far < std::f64::consts::PI && cos < far.cos() {
            continue;
        }
        for triangle in [[0, 1, 2], [3, 4, 5]] {
            let at = triangle.map(|i| look.pixel(vertex(i).point));
            let on = [0, 1].iter().all(|&i| {
                let side = at.map(|p| p[i]);
                let (low, high) = (
                    side[0].min(side[1]).min(side[2]),
                    side[0].max(side[1]).max(side[2]),
                );
                low <= look.clip[i + 2] && high >= look.clip[i]
            });
            if !on {
                continue;
            }
            let dirs = triangle.map(|i| vertex(i).dir.map(f64::from));
            let size = |a: usize, b: usize| (at[a][0] - at[b][0]).hypot(at[a][1] - at[b][1]);
            let parts = ((size(0, 1).max(size(0, 2)) / PART).ceil() as usize).clamp(1, PARTS);
            let along = |i: usize| i as f64 / parts as f64;
            for i in 0..parts {
                for j in 0..parts - i {
                    let corners = [(i, j), (i + 1, j), (i, j + 1), (i + 1, j + 1)];
                    let corners = corners.map(|(i, j)| (along(i), along(j)));
                    let d = corners.map(|(u, v)| mix(dirs, u, v));
                    if !reads(
                        d,
                        face,
                        n,
                        [x0 - margin, y0 - margin, x1 + margin, y1 + margin],
                    ) {
                        continue;
                    }
                    for (u, v) in corners {
                        let p = mix(at, u, v);
                        out = [
                            out[0].min(p[0]),
                            out[1].min(p[1]),
                            out[2].max(p[0]),
                            out[3].max(p[1]),
                        ];
                    }
                }
            }
        }
    }
    out
}

/// The point at `u` and `v` along the two sides of a triangle from its first
/// corner.
fn mix<const N: usize>(corners: [[f64; N]; 3], u: f64, v: f64) -> [f64; N] {
    let [a, b, c] = corners;
    std::array::from_fn(|i| a[i] + u * (b[i] - a[i]) + v * (c[i] - a[i]))
}

/// True if the places between four directions can be in a rectangle of the
/// texels of a face. The rectangle can go past the face.
fn reads(dirs: [V3; 4], face: usize, n: f64, rect: [f64; 4]) -> bool {
    let axis = face / 2;
    let sign = if face.is_multiple_of(2) { 1.0 } else { -1.0 };
    let (mut low, mut high) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for d in dirs.map(normalize) {
        let depth = d[axis] * sign;
        // So far from the face, the place on its plane is not exact.
        if depth < 0.1 {
            return true;
        }
        for i in 0..2 {
            let t = (warp(d[(axis + 1 + i) % 3] / depth) + 1.0) / 2.0 * n;
            low[i] = low[i].min(t);
            high[i] = high[i].max(t);
        }
    }
    (0..2).all(|i| low[i] <= rect[i + 2] && high[i] >= rect[i])
}
