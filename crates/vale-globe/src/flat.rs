//! The flat view: the whole world in one projection. You pan and zoom it.

use std::f64::consts::TAU;
use std::sync::Arc;

use eframe::egui::{Pos2, Rect};
use vale_sphere::{Point, Projection, ProjectionKind, ProjectionSpec, wrap180};

use crate::gpu::Uniforms;
use crate::math::{V3, add, angle, cross, dir_to_lonlat, lonlat_to_dir, normalize, scale};
use crate::view::Camera;

/// The limits of the zoom. At a zoom of 1, the whole map fits the canvas.
/// Past the maximum, the raster layers on the mesh move more than a pixel
/// away from the vector layers.
pub const ZOOM_MIN: f64 = 0.25;
pub const ZOOM_MAX: f64 = 128.0;

/// The number of points of a brush outline.
const OUTLINE_POINTS: usize = 128;

/// The size of a cell of the mesh, in degrees.
const MESH_STEP: f64 = 1.0;

/// The projection of a new flat view.
pub const DEFAULT_SPEC: ProjectionSpec = ProjectionSpec {
    kind: ProjectionKind::Equirectangular,
    lon0: 0.0,
    lat0: 0.0,
    lat1: 0.0,
    lat2: 0.0,
    azimuth: None,
};

/// One corner of the mesh: a point of the map on a sphere of radius 1, and
/// the world direction of the place there.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub point: [f32; 2],
    pub dir: [f32; 3],
}

/// The triangles that cover the map of one projection. PROJ gives the
/// corners, and the GPU interpolates between them.
pub struct FlatMesh {
    pub spec: ProjectionSpec,
    pub vertices: Vec<Vertex>,
    /// 6 indices for each cell, for its two triangles.
    pub indices: Vec<u32>,
    pub(crate) cells: Vec<Cell>,
    /// The bounds of each `GROUP` cells.
    pub(crate) groups: Vec<Group>,
}

/// The number of cells in a group. They are side by side in a row.
pub(crate) const GROUP: usize = 16;

/// The size of a cell of the mesh.
pub(crate) struct Cell {
    /// The largest angle on the ground from the first corner to another
    /// corner, in radians.
    pub size: f32,
    /// The largest angle on the ground that one unit of the map covers.
    pub stretch: f32,
}

/// The change of the direction for one unit of the plane along each of its
/// axes, in a triangle with the corners `at` and the directions `dirs`.
/// `None` for a triangle whose double area is less than `least`.
pub(crate) fn slopes(at: [[f64; 2]; 3], dirs: [V3; 3], least: f64) -> Option<[V3; 2]> {
    let side = |i: usize| {
        let p = [at[i][0] - at[0][0], at[i][1] - at[0][1]];
        let d: V3 = std::array::from_fn(|k| dirs[i][k] - dirs[0][k]);
        (p, d)
    };
    let ((p, d), (q, e)) = (side(1), side(2));
    let area = p[0] * q[1] - p[1] * q[0];
    if area.abs() < least {
        return None;
    }
    Some([
        std::array::from_fn(|k| (d[k] * q[1] - e[k] * p[1]) / area),
        std::array::from_fn(|k| (e[k] * p[0] - d[k] * q[0]) / area),
    ])
}

/// The place of the map on the target of a pass, as in `vs_flat` of
/// `globe.wgsl`.
#[derive(Clone, Copy)]
pub(crate) struct Placed {
    /// The place of the middle of the view on the target, in pixels.
    pub origin: [f64; 2],
    /// The point of the map there.
    pub center: [f64; 2],
    /// The number of pixels for one unit of the map.
    pub scale: f64,
    /// The cosine and the sine of the turn of the map.
    pub turn: [f64; 2],
}

impl Placed {
    pub fn new(u: &Uniforms) -> Placed {
        Placed {
            origin: [u.globe[0], u.globe[1]].map(f64::from),
            center: [u.flat[2], u.flat[3]].map(f64::from),
            scale: f64::from(u.globe[2]),
            turn: [u.turn[0], u.turn[1]].map(f64::from),
        }
    }

    /// The pixel of a point of the map.
    pub fn pixel(&self, point: [f32; 2]) -> [f64; 2] {
        let [x, y] = [0, 1].map(|i| f64::from(point[i]) - self.center[i]);
        let [c, s] = self.turn;
        [
            self.origin[0] + (x * c + y * s) * self.scale,
            self.origin[1] + (x * s - y * c) * self.scale,
        ]
    }

    /// The box on the map around the pixels of `clip`.
    pub fn shown(&self, [x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
        let [c, s] = self.turn;
        around([(x0, y0), (x1, y0), (x0, y1), (x1, y1)].map(|(x, y)| {
            let (x, y) = (x - self.origin[0], y - self.origin[1]);
            [
                self.center[0] + (x * c + y * s) / self.scale,
                self.center[1] + (x * s - y * c) / self.scale,
            ]
        }))
    }
}

/// A box around no points: the left, the top, the right, and the bottom.
pub(crate) const NOTHING: [f64; 4] = [
    f64::INFINITY,
    f64::INFINITY,
    f64::NEG_INFINITY,
    f64::NEG_INFINITY,
];

/// The box around two boxes.
pub(crate) fn join(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[0].min(b[0]),
        a[1].min(b[1]),
        a[2].max(b[2]),
        a[3].max(b[3]),
    ]
}

/// The box around some points.
pub(crate) fn around<const N: usize>(points: [[f64; 2]; N]) -> [f64; 4] {
    points
        .map(|[x, y]| [x, y, x, y])
        .into_iter()
        .fold(NOTHING, join)
}

impl Cell {
    fn of(corners: [&Vertex; 4]) -> Cell {
        let dirs = corners.map(|v| v.dir.map(f64::from));
        let points = corners.map(|v| v.point.map(f64::from));
        let far = dirs.map(|d| angle(dirs[0], d));
        let stretch = [[0, 1, 2], [1, 3, 2]].map(|corners| {
            // A triangle with no area has no pixels.
            slopes(corners.map(|i| points[i]), corners.map(|i| dirs[i]), 1e-12).map_or(0.0, |s| {
                s.as_flattened().iter().map(|v| v * v).sum::<f64>().sqrt()
            })
        });
        Cell {
            size: far.into_iter().fold(0.0, f64::max) as f32,
            stretch: stretch[0].max(stretch[1]) as f32,
        }
    }
}

/// Bounds of a group of cells, to reject all its cells at one time.
pub(crate) struct Group {
    /// The box around the cells on the map.
    pub low: [f32; 2],
    pub high: [f32; 2],
    /// The direction of the first corner of the first cell.
    pub dir: [f32; 3],
    /// The values of a cell that holds all the cells and starts at `dir`.
    pub cell: Cell,
}

impl Group {
    /// `indices` are the corners of `cells`.
    fn of(cells: &[Cell], indices: &[u32], vertices: &[Vertex]) -> Group {
        let dir = vertices[indices[0] as usize].dir;
        let mut group = Group {
            low: [f32::INFINITY; 2],
            high: [f32::NEG_INFINITY; 2],
            dir,
            cell: Cell {
                size: 0.0,
                stretch: 0.0,
            },
        };
        // The square of the longest line from `dir` to a corner.
        let mut far: f32 = 0.0;
        for i in indices {
            let Vertex { point, dir: d } = vertices[*i as usize];
            for (k, p) in point.into_iter().enumerate() {
                group.low[k] = group.low[k].min(p);
                group.high[k] = group.high[k].max(p);
            }
            far = far.max((0..3).map(|k| (d[k] - dir[k]).powi(2)).sum());
        }
        for cell in cells {
            group.cell.size = group.cell.size.max(cell.size);
            group.cell.stretch = group.cell.stretch.max(cell.stretch);
        }
        group.cell.size += 2.0 * (far.sqrt() / 2.0).min(1.0).asin();
        group
    }
}

impl FlatMesh {
    pub fn new(projection: &Projection) -> FlatMesh {
        let mesh = projection.mesh(MESH_STEP);
        let vertices = mesh.vertices.iter().map(|vertex| {
            let (point, place) = (*vertex).unwrap_or_default();
            Vertex {
                point: [point.x as f32, point.y as f32],
                dir: lonlat_to_dir(place[0], place[1]).map(|v| v as f32),
            }
        });
        let mut indices = Vec::with_capacity((mesh.cols - 1) * (mesh.rows - 1) * 6);
        for row in 0..mesh.rows - 1 {
            for col in 0..mesh.cols - 1 {
                let a = row * mesh.cols + col;
                let corners = [a, a + 1, a + mesh.cols, a + mesh.cols + 1];
                if corners.iter().all(|i| mesh.vertices[*i].is_some()) {
                    let [a, b, c, d] = corners.map(|i| i as u32);
                    indices.extend([a, b, c, b, d, c]);
                }
            }
        }
        let vertices: Vec<Vertex> = vertices.collect();
        let cells: Vec<Cell> = (indices.as_chunks::<6>().0.iter())
            .map(|i| Cell::of([i[0], i[1], i[2], i[4]].map(|i| &vertices[i as usize])))
            .collect();
        let groups = (cells.chunks(GROUP).zip(indices.chunks(6 * GROUP)))
            .map(|(cells, indices)| Group::of(cells, indices, &vertices))
            .collect();
        FlatMesh {
            spec: projection.spec(),
            vertices,
            indices,
            cells,
            groups,
        }
    }
}

pub struct FlatView {
    /// The projection on a sphere of radius 1.
    projection: Projection,
    /// The box around the map, in the units of the projection.
    bounds: vale_sphere::Rect,
    /// The point of the map at the middle of the canvas.
    pub center: Point,
    pub zoom: f64,
    mesh: Arc<FlatMesh>,
}

impl Default for FlatView {
    fn default() -> FlatView {
        FlatView::new(DEFAULT_SPEC)
    }
}

impl FlatView {
    pub fn new(spec: ProjectionSpec) -> FlatView {
        let projection = Projection::new(spec, 1.0).expect("each preset is a projection of PROJ");
        let bounds = projection.bounds();
        let mesh = Arc::new(FlatMesh::new(&projection));
        FlatView {
            projection,
            bounds,
            center: bounds.center(),
            zoom: 1.0,
            mesh,
        }
    }

    pub fn spec(&self) -> ProjectionSpec {
        self.projection.spec()
    }

    /// Changes the projection, and shows the whole map again.
    pub fn set_spec(&mut self, spec: ProjectionSpec) {
        if spec.normalized() != self.spec() {
            *self = FlatView::new(spec);
        }
    }

    /// The projection with its center at the place at the middle of the
    /// canvas. `None`: the place is off the map, or it is the center now.
    fn spec_here(&self) -> Option<ProjectionSpec> {
        let [lon0, lat0] = self.projection.inverse(self.center)?;
        let now = self.spec();
        let here = ProjectionSpec { lon0, lat0, ..now }.normalized();
        let moved = (here.lon0 - now.lon0).abs() > 1e-6 || (here.lat0 - now.lat0).abs() > 1e-6;
        moved.then_some(here)
    }

    /// True if `center_here` changes the projection.
    pub fn can_center_here(&self) -> bool {
        self.spec_here().is_some()
    }

    /// Makes the place at the middle of the canvas the center of the
    /// projection.
    pub fn center_here(&mut self) {
        if let Some(spec) = self.spec_here() {
            self.set_spec(spec);
        }
    }

    /// True if `reset` changes the projection or the view.
    pub fn can_reset(&self) -> bool {
        let spec = self.spec();
        let moved = self.zoom != 1.0 || self.center != self.bounds.center();
        spec.lon0 != 0.0 || spec.lat0 != 0.0 || moved
    }

    /// Puts the center of the projection back at 0 degrees east and 0 degrees
    /// north, and shows the whole map.
    pub fn reset(&mut self) {
        let kind = self.spec().kind;
        *self = FlatView::new(ProjectionSpec::new(kind, 0.0, 0.0));
    }

    /// Puts a place at the middle of the canvas. The place is in degrees.
    pub fn look_at(&mut self, lon: f64, lat: f64) {
        if let Some(point) = self.projection.forward([lon, lat]) {
            self.center = point;
        }
    }

    pub fn mesh(&self) -> Arc<FlatMesh> {
        self.mesh.clone()
    }

    /// The size of one unit of the projection on screen, in points. A unit
    /// is one radian on the ground where the projection has its true scale.
    pub fn scale(&self, rect: Rect) -> f64 {
        let (w, h) = (f64::from(rect.width()), f64::from(rect.height()));
        (w / self.bounds.width()).min(h / self.bounds.height()) * self.zoom
    }

    /// The width of the whole map on screen, in points.
    pub fn map_width(&self, rect: Rect) -> f32 {
        (self.bounds.width() * self.scale(rect)) as f32
    }

    /// The point of the projection at a screen position.
    pub fn point_at(&self, rect: Rect, pos: Pos2) -> Point {
        let (s, d) = (self.scale(rect), pos - rect.center());
        Point::new(
            self.center.x + f64::from(d.x) / s,
            self.center.y - f64::from(d.y) / s,
        )
    }

    /// The projection on a sphere of radius 1.
    pub fn projection(&self) -> &Projection {
        &self.projection
    }

    /// The screen position of a point of the projection.
    pub fn screen(&self, rect: Rect, point: Point) -> Pos2 {
        let (s, c) = (self.scale(rect), rect.center());
        Pos2::new(
            c.x + ((point.x - self.center.x) * s) as f32,
            c.y - ((point.y - self.center.y) * s) as f32,
        )
    }

    /// The screen position of a direction, or `None` for a place that the
    /// projection does not show.
    pub fn project(&self, rect: Rect, d: V3) -> Option<Pos2> {
        let (lon, lat) = dir_to_lonlat(d);
        let point = self.projection.forward([lon, lat])?;
        Some(self.screen(rect, point))
    }

    /// The world direction under a screen position, or `None` off the map.
    pub fn unproject(&self, rect: Rect, pos: Pos2) -> Option<V3> {
        let [lon, lat] = self.projection.inverse(self.point_at(rect, pos))?;
        Some(lonlat_to_dir(lon, lat))
    }

    /// Keeps the middle of the canvas inside the box around the map. Each
    /// place of the map can thus come to the middle at each zoom.
    pub fn clamp(&mut self) {
        self.zoom = self.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
        let b = &self.bounds;
        self.center = Point::new(
            self.center.x.clamp(b.x0, b.x1),
            self.center.y.clamp(b.y0, b.y1),
        );
    }

    /// The outline of a brush: the circle on the sphere with this center and
    /// this radius in radians, as lines on screen. The projection cuts the
    /// circle at its edge, so a circle across the edge shows on each side.
    pub fn outline(&self, rect: Rect, center: V3, radius: f64) -> Vec<Vec<Pos2>> {
        let pole = if center[2].abs() < 0.9 {
            [0.0, 0.0, 1.0]
        } else {
            [1.0, 0.0, 0.0]
        };
        let u = normalize(cross(pole, center));
        let v = cross(center, u);
        let (sin, cos) = radius.sin_cos();
        // The longitude follows the ring with no jump of 360 degrees, so
        // each step of the ring goes the short way.
        let mut east = 0.0;
        let ring: Vec<[f64; 2]> = (0..=OUTLINE_POINTS)
            .map(|i| {
                let (st, ct) = (i as f64 / OUTLINE_POINTS as f64 * TAU).sin_cos();
                let around = add(scale(u, ct * sin), scale(v, st * sin));
                let (lon, lat) = dir_to_lonlat(add(scale(center, cos), around));
                east += wrap180(lon - east);
                [east, lat]
            })
            .collect();
        let lines = self.projection.project_line(&ring);
        let on_screen = |line: Vec<Point>| line.into_iter().map(|p| self.screen(rect, p)).collect();
        lines.into_iter().map(on_screen).collect()
    }
}

impl Camera for FlatView {
    /// One step of a drag and a pinch together. The place under `from` moves
    /// to `to`. The map does not turn.
    fn gesture(&mut self, rect: Rect, from: Pos2, to: Pos2, scale: f64, _twist: f64) {
        let grabbed = self.point_at(rect, from);
        self.zoom = (self.zoom * scale).clamp(ZOOM_MIN, ZOOM_MAX);
        let (s, d) = (self.scale(rect), to - rect.center());
        self.center = Point::new(
            grabbed.x - f64::from(d.x) / s,
            grabbed.y + f64::from(d.y) / s,
        );
        self.clamp();
    }
}

#[cfg(test)]
mod tests {
    use eframe::egui::Vec2;

    use super::*;

    fn rect() -> Rect {
        Rect::from_min_size(Pos2::new(10.0, 20.0), Vec2::new(800.0, 600.0))
    }

    fn view(kind: ProjectionKind, lon0: f64, lat0: f64) -> FlatView {
        FlatView::new(ProjectionSpec::new(kind, lon0, lat0))
    }

    #[test]
    fn the_whole_world_fits_the_canvas() {
        let view = FlatView::default();
        assert_eq!(view.spec().kind, ProjectionKind::Equirectangular);
        let west = view.project(rect(), lonlat_to_dir(-179.9, 0.0)).unwrap();
        let north = view.project(rect(), lonlat_to_dir(0.0, 90.0)).unwrap();
        assert!((west.x - 10.0).abs() < 0.5, "{west:?}");
        assert!((north.y - (320.0 - 200.0)).abs() < 0.1, "{north:?}");
        assert!(view.unproject(rect(), Pos2::new(400.0, 100.0)).is_none());
    }

    #[test]
    fn each_projection_fits_the_canvas_and_inverts() {
        for kind in ProjectionKind::ALL {
            let view = view(kind, 30.0, 40.0);
            let d = lonlat_to_dir(50.0, 20.0);
            let p = view.project(rect(), d).unwrap();
            assert!(rect().contains(p), "{kind:?}: {p:?}");
            assert!(angle(view.unproject(rect(), p).unwrap(), d) < 1e-5);
            // The map touches the canvas on two sides, and no part is off it.
            let mesh = view.mesh();
            let points = mesh.vertices.iter().map(|v| {
                let point = Point::new(f64::from(v.point[0]), f64::from(v.point[1]));
                view.screen(rect(), point)
            });
            let map = Rect::from_points(&points.collect::<Vec<_>>());
            assert!(rect().expand(0.5).contains_rect(map), "{kind:?}: {map:?}");
            let full = (map.width() - 800.0).abs() < 1.0 || (map.height() - 600.0).abs() < 1.0;
            assert!(full, "{kind:?}: {map:?}");
        }
    }

    #[test]
    fn each_vertex_of_the_mesh_has_the_direction_of_its_place() {
        for kind in ProjectionKind::ALL {
            let view = view(kind, -70.0, 55.0);
            let mesh = view.mesh();
            assert!(!mesh.indices.is_empty());
            // The inverse of PROJ is not exact at the edge, so the test
            // reads the vertices inside it.
            let mut read = 0;
            for v in mesh.vertices.iter().step_by(37) {
                let point = Point::new(f64::from(v.point[0]), f64::from(v.point[1]));
                let Some([lon, lat]) = view.projection.inverse(point) else {
                    continue;
                };
                // An equal-area cone turns a pole into an arc, and the inverse
                // is ill-conditioned there, also at the precision of the vertex.
                if lat.abs() > 89.9 {
                    continue;
                }
                let d = v.dir.map(f64::from);
                assert!(angle(lonlat_to_dir(lon, lat), d) < 1e-4, "{kind:?}");
                read += 1;
            }
            assert!(read > 100, "{kind:?}: {read}");
        }
    }

    #[test]
    fn a_group_of_the_mesh_holds_its_cells() {
        for kind in ProjectionKind::ALL {
            let mesh = view(kind, -70.0, 55.0).mesh();
            assert_eq!(mesh.groups.len(), mesh.cells.len().div_ceil(GROUP));
            for (i, corners) in mesh.indices.as_chunks::<6>().0.iter().enumerate() {
                let (cell, group) = (&mesh.cells[i], &mesh.groups[i / GROUP]);
                let vertices = corners.map(|i| mesh.vertices[i as usize]);
                for v in vertices {
                    let held = |k| (group.low[k]..=group.high[k]).contains(&v.point[k]);
                    assert!(held(0) && held(1), "{kind:?} {i}");
                }
                let [near, first] = [group.dir, vertices[0].dir].map(|d| d.map(f64::from));
                let far = angle(near, first) + f64::from(cell.size);
                assert!(far <= f64::from(group.cell.size) + 1e-5, "{kind:?} {i}");
                assert!(cell.stretch <= group.cell.stretch);
            }
        }
    }

    #[test]
    fn a_gesture_keeps_the_grabbed_place_under_the_finger() {
        for kind in ProjectionKind::ALL {
            let mut view = view(kind, 0.0, 0.0);
            let (from, to) = (Pos2::new(380.0, 300.0), Pos2::new(430.0, 330.0));
            let grabbed = view.unproject(rect(), from).unwrap();
            view.gesture(rect(), from, to, 2.5, 0.4);
            assert_eq!(view.zoom, 2.5);
            let after = view.project(rect(), grabbed).unwrap();
            assert!((after - to).length() < 0.01, "{kind:?}: {after:?}");
        }
    }

    #[test]
    fn each_place_of_the_map_comes_to_the_middle_at_each_zoom() {
        let middle = rect().center();
        for zoom in [ZOOM_MIN, 1.0, 4.0] {
            let mut view = FlatView::new(DEFAULT_SPEC);
            view.zoom = zoom;
            let place = lonlat_to_dir(150.0, -70.0);
            let from = view.project(rect(), place).unwrap();
            view.gesture(rect(), from, middle, 1.0, 0.0);
            let after = view.project(rect(), place).unwrap();
            assert!((after - middle).length() < 0.01, "{zoom}: {after:?}");
            assert!(view.can_center_here());
        }
        // The middle of the canvas does not leave the map.
        let mut view = FlatView::default();
        view.gesture(rect(), middle, Pos2::new(9000.0, 9000.0), 1.0, 0.0);
        let corner = view.project(rect(), lonlat_to_dir(-179.99, 89.99)).unwrap();
        assert!((corner - middle).length() < 1.0, "{corner:?}");
        view.zoom_at(rect(), middle, 0.01);
        assert_eq!(view.zoom, ZOOM_MIN);
    }

    #[test]
    fn a_new_projection_shows_the_whole_map_and_center_here_moves_its_center() {
        let mut view = FlatView::new(DEFAULT_SPEC);
        view.zoom = 5.0;
        view.look_at(40.0, 30.0);
        view.center_here();
        let spec = view.spec();
        assert!(
            (spec.lon0 - 40.0).abs() < 1e-6 && spec.lat0 == 0.0,
            "{spec:?}"
        );
        assert_eq!(view.zoom, 1.0);

        view.set_spec(ProjectionSpec {
            kind: ProjectionKind::Orthographic,
            ..spec
        });
        view.look_at(60.0, 50.0);
        view.center_here();
        let spec = view.spec();
        assert!((spec.lon0 - 60.0).abs() < 1e-6 && (spec.lat0 - 50.0).abs() < 1e-6);
        let middle = view.project(rect(), lonlat_to_dir(60.0, 50.0)).unwrap();
        assert!((middle - rect().center()).length() < 0.01);

        // A reset keeps the projection and puts its center and the view back.
        view.zoom = 3.0;
        assert!(view.can_reset());
        view.reset();
        let spec = view.spec();
        assert_eq!(spec.kind, ProjectionKind::Orthographic);
        assert_eq!((spec.lon0, spec.lat0, view.zoom), (0.0, 0.0, 1.0));
        assert!(!view.can_reset());
    }

    #[test]
    fn the_outline_is_the_edge_of_the_stamp_in_each_projection() {
        let radius = 0.1;
        for kind in ProjectionKind::ALL {
            let view = view(kind, 10.0, 30.0);
            for (lon, lat) in [(20.0, 0.0), (20.0, 75.0), (-60.0, 40.0), (175.0, 30.0)] {
                let center = lonlat_to_dir(lon, lat);
                let lines = view.outline(rect(), center, radius);
                // The orthographic projection shows one half of the world.
                let shown = view.project(rect(), center).is_some();
                assert_eq!(!lines.is_empty(), shown, "{kind:?} {lon} {lat}");
                for p in lines.iter().flatten() {
                    // A point on the edge of the map can have no inverse.
                    if let Some(d) = view.unproject(rect(), *p) {
                        let error = (angle(d, center) - radius).abs();
                        assert!(error < 1e-3, "{kind:?} {lon} {lat}: {error}");
                    }
                }
            }
        }
    }

    /// The width and the height of an outline, in points.
    fn outline_size(view: &FlatView, lat: f64, radius: f64) -> (f32, f32) {
        let lines = view.outline(rect(), lonlat_to_dir(20.0, lat), radius);
        assert_eq!(lines.len(), 1);
        let bounds = Rect::from_points(&lines[0]);
        (bounds.width(), bounds.height())
    }

    #[test]
    fn the_outline_is_round_at_the_equator_and_wide_near_a_pole() {
        let view = FlatView::default();
        let radius = 0.1;
        let points = (2.0 * radius * view.scale(rect())) as f32;
        let (w, h) = outline_size(&view, 0.0, radius);
        assert!((w - points).abs() < 0.1 && (h - points).abs() < 0.1);
        // At 75 degrees, the circle covers asin(sin r / cos lat) of longitude
        // to each side.
        let (w, h) = outline_size(&view, 75.0, radius);
        let half = (radius.sin() / 75_f64.to_radians().cos()).asin();
        let wide = (2.0 * half * view.scale(rect())) as f32;
        assert!((w - wide).abs() < 0.2, "{w} and {wide}");
        assert!((h - points).abs() < 0.2, "{h}");
        assert!(w > 3.5 * h);
    }

    #[test]
    fn an_outline_across_the_meridian_shows_at_the_two_edges() {
        let view = FlatView::default();
        let lines = view.outline(rect(), lonlat_to_dir(179.0, 0.0), 0.1);
        let (left, right) = (rect().left(), rect().right());
        let points = || lines.iter().flatten();
        assert!(points().any(|p| p.x >= left && p.x < left + 30.0));
        assert!(points().any(|p| p.x <= right && p.x > right - 30.0));
        assert!(points().all(|p| p.x < left + 30.0 || p.x > right - 30.0));
    }

    #[test]
    fn an_outline_around_a_pole_goes_across_the_whole_map() {
        let view = FlatView::default();
        let lines = view.outline(rect(), lonlat_to_dir(40.0, 88.0), 0.1);
        let bounds = Rect::from_points(&lines.concat());
        assert!(bounds.left() < rect().left() + 1.0 && bounds.right() > rect().right() - 1.0);
    }
}
