//! The pixels of the flat view that a change of texels can change.

use std::f64::consts::FRAC_PI_2;

use vale_terrain::{TexelRect, warp};

use crate::flat::FlatMesh;
use crate::math::{V3, angle, normalize};

/// The largest side of a part of a cell that has its own test, in pixels.
const PART: f64 = 8.0;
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
    /// The pixels that count: the left, the top, the right, and the bottom.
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
    /// unit of the map is at most `stretch` radians.
    fn reach(&self, stretch: f64) -> f64 {
        let fine = (stretch / self.scale * self.face_size / FRAC_PI_2).log2() + 0.01;
        // A pixel reads up to 8 by 8 texels of its coarsest level.
        5.0 * fine.max(self.level).ceil().clamp(0.0, 30.0).exp2()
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
    let radius = corners
        .map(|c| angle(middle, c))
        .into_iter()
        .fold(0.0, f64::max);
    let texel = FRAC_PI_2 / n;
    let inside = x0.min(y0).min(n - x1).min(n - y1);

    let mut out = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    for (cell, corners) in mesh.cells.iter().zip(mesh.indices.as_chunks::<6>().0) {
        let vertex = |i: usize| &mesh.vertices[corners[i] as usize];
        let near = vertex(0).dir.map(f64::from);
        let cos: f64 = (0..3).map(|i| near[i] * middle[i]).sum();
        let reach = look.reach(f64::from(cell.stretch));
        // The texels of the next face are not on the grid of this face, so a
        // pixel there can read more texels of this grid.
        let past = if inside > reach { reach } else { 2.0 * reach };
        // The diagonal of a texel is less than 1.5 texels.
        let far = radius + f64::from(cell.size) + 1.5 * past * texel;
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
                    if !reads(d, face, n, [x0, y0, x1, y1], [reach, past]) {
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

/// True if the places between four directions can be near a rectangle of the
/// texels of a face. `margins` are the distances in texels for the places on
/// the face and for the places past its edges.
fn reads(dirs: [V3; 4], face: usize, n: f64, rect: [f64; 4], margins: [f64; 2]) -> bool {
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
    let past = (0..2).any(|i| low[i] < 0.0 || high[i] > n);
    let margin = margins[usize::from(past)];
    (0..2).all(|i| low[i] <= rect[i + 2] + margin && high[i] >= rect[i] - margin)
}

#[cfg(test)]
mod tests {
    use vale_sphere::{Projection, ProjectionKind, ProjectionSpec};

    use super::*;
    use crate::math::lonlat_to_dir;

    fn mesh(kind: ProjectionKind) -> FlatMesh {
        FlatMesh::new(&Projection::new(ProjectionSpec::new(kind, 0.0, 0.0), 1.0).unwrap())
    }

    /// A target of 800 by 600 pixels with the point `center` of the map at
    /// its middle, and faces of 1024 texels.
    fn look(center: [f64; 2], scale: f64) -> Look {
        Look {
            origin: [400.0, 300.0],
            center,
            scale,
            turn: [1.0, 0.0],
            clip: [0.0, 0.0, 800.0, 600.0],
            face_size: 1024.0,
            level: 0.0,
        }
    }

    /// The 16 by 16 texels around a place, on its face.
    fn around(lon: f64, lat: f64) -> (usize, TexelRect) {
        let d = lonlat_to_dir(lon, lat);
        let axis = (0..3).max_by(|a, b| d[*a].abs().total_cmp(&d[*b].abs()));
        let axis = axis.unwrap();
        let at = |i: usize| {
            let t = warp(d[(axis + i) % 3] / d[axis].abs());
            (((t + 1.0) * 512.0) as usize).clamp(8, 1016)
        };
        let (x, y) = (at(1), at(2));
        let rect = TexelRect {
            x0: x - 8,
            y0: y - 8,
            x1: x + 8,
            y1: y + 8,
        };
        (2 * axis + usize::from(d[axis] < 0.0), rect)
    }

    fn empty(b: [f64; 4]) -> bool {
        b[0] > b[2]
    }

    #[test]
    fn the_box_of_a_change_covers_its_pixels_with_a_margin() {
        let mesh = mesh(ProjectionKind::Equirectangular);
        let (face, texels) = around(0.0, 0.0);
        // A texel is about 1.5 pixels wide.
        let near = look([0.0, 0.0], 1000.0);
        let b = pixels(&mesh, &near, face, texels);
        let half = 13.0 * FRAC_PI_2 / 1024.0 * 1000.0;
        for (i, middle) in [400.0, 300.0].into_iter().enumerate() {
            assert!(b[i] <= middle - half && b[i + 2] >= middle + half, "{b:?}");
            assert!(b[i + 2] - b[i] < 100.0, "{b:?}");
        }
        // A coarser level reads more texels around each pixel, from the
        // smoothing or from a smaller scale.
        let smooth = Look { level: 3.0, ..near };
        let wide = pixels(&mesh, &smooth, face, texels);
        assert!(wide[2] - wide[0] > 2.0 * (8.0 + 36.0) * 1.5, "{wide:?}");
        let small = pixels(&mesh, &look([0.0, 0.0], 100.0), face, texels);
        assert!(small[2] - small[0] > 2.0 * (8.0 + 4.5 * 8.0) * 0.15);
        // The view is far from the change.
        let away = look([2.0, 0.0], 1000.0);
        assert!(empty(pixels(&mesh, &away, face, texels)));
    }

    #[test]
    fn a_change_at_an_edge_of_a_face_changes_the_pixels_of_the_next_face() {
        let mesh = mesh(ProjectionKind::Equirectangular);
        // The seam of the faces 0 and 2 is at 45 degrees east.
        let (face, texels) = around(44.5, 0.0);
        assert_eq!(face, 0);
        let look = look([45_f64.to_radians(), 0.0], 1000.0);
        let b = pixels(&mesh, &look, face, texels);
        assert!(b[2] > 400.0 + 4.5 * 1.5, "{b:?}");
        assert!(b[2] < 440.0 && b[0] > 340.0, "{b:?}");
    }

    #[test]
    fn a_change_at_the_end_of_the_map_changes_both_ends() {
        let mesh = mesh(ProjectionKind::Equirectangular);
        // The map is 628 pixels wide and 314 pixels high.
        let look = look([0.0, 0.0], 100.0);
        let (face, texels) = around(180.0, 0.0);
        let b = pixels(&mesh, &look, face, texels);
        assert!(b[0] < 87.0 && b[2] > 713.0, "{b:?}");
        assert!(b[3] - b[1] < 60.0, "{b:?}");
        // The pole is the full width of the map.
        let (face, texels) = around(0.0, 90.0);
        let b = pixels(&mesh, &look, face, texels);
        assert!(b[0] < 87.0 && b[2] > 713.0 && b[1] < 144.0, "{b:?}");
        assert!(b[3] < 200.0, "{b:?}");
    }

    #[test]
    fn a_change_that_the_map_does_not_show_has_no_pixels() {
        let mesh = mesh(ProjectionKind::Orthographic);
        let look = look([0.0, 0.0], 4000.0);
        let (face, texels) = around(180.0, 0.0);
        assert!(empty(pixels(&mesh, &look, face, texels)));
        let (face, texels) = around(1.0, 0.0);
        assert!(!empty(pixels(&mesh, &look, face, texels)));
    }
}
