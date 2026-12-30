//! The place of an exported image in a projection, and the levels of its
//! pixels.

use std::cell::RefCell;
use std::collections::{BTreeMap, HashSet};
use std::ops::Range;
use std::sync::{Arc, Mutex, PoisonError};

use kurbo::{Point, Rect};
use vale_import::geotiff::ROWS_PER_STRIP;
use vale_sphere::{Projection, ProjectionKind, ProjectionSpec};
use vale_terrain::math::{V3, lonlat_to_dir};
use vale_terrain::{EquirectGrid, LonLatBounds};

use super::export::MAX_SIDE;
use crate::region::Region;

/// The equirectangular projection at the longitude 0.
pub fn equirectangular() -> ProjectionSpec {
    ProjectionSpec::new(ProjectionKind::Equirectangular, 0.0, 0.0)
}

/// The rectangle of an image in its projection.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Plane {
    pub spec: ProjectionSpec,
    /// The edges of the image, on a sphere of radius 1.
    pub extent: Rect,
    /// Bounds that hold each place in the image.
    pub cover: LonLatBounds,
    /// The rows are parallels, and the columns are meridians. `cover` has
    /// the edges of the image.
    pub plain: bool,
}

/// The error of a region that the projection does not show.
pub const NOT_SHOWN: &str = "The projection does not show the region.";

/// The points along each side of a region.
const SIDE_POINTS: usize = 512;
/// The cells along each side of the grid of `cover_of`.
const COVER_CELLS: usize = 64;

impl Plane {
    /// The smallest image that shows `bounds` in the projection. The bounds
    /// of all longitudes start at the edge of a plain projection.
    pub fn new(spec: ProjectionSpec, bounds: LonLatBounds) -> Result<Plane, &'static str> {
        thread_local! {
            static LAST: RefCell<Option<(ProjectionSpec, LonLatBounds, Plane)>> =
                const { RefCell::new(None) };
        }
        let spec = spec.normalized();
        let last = LAST.with_borrow(|last| *last);
        if let Some((s, b, plane)) = last
            && s == spec
            && b == bounds
        {
            return Ok(plane);
        }
        let plane = Plane::compute(spec, bounds)?;
        LAST.with_borrow_mut(|last| *last = Some((spec, bounds, plane)));
        Ok(plane)
    }

    fn compute(spec: ProjectionSpec, bounds: LonLatBounds) -> Result<Plane, &'static str> {
        bounds.check()?;
        if spec.kind == ProjectionKind::Equirectangular && spec.azimuth.is_none() {
            return Ok(Plane::plain(spec, bounds));
        }
        let projection = Projection::new(spec, 1.0).map_err(|_| NOT_SHOWN)?;
        let extent = match bounds.is_world() {
            true => projection.bounds(),
            false => extent_of(&projection, &bounds).ok_or(NOT_SHOWN)?,
        };
        if !(extent.width() > 0.0 && extent.height() > 0.0) {
            return Err(NOT_SHOWN);
        }
        let cover = match bounds.is_world() {
            true => LonLatBounds::WORLD,
            false => cover_of(&projection, extent),
        };
        Ok(Plane {
            spec,
            extent,
            cover,
            plain: false,
        })
    }

    fn plain(spec: ProjectionSpec, bounds: LonLatBounds) -> Plane {
        let cover = match bounds.lon_span() >= 360.0 && spec.lon0 != 0.0 {
            true => LonLatBounds {
                south: bounds.south,
                north: bounds.north,
                ..LonLatBounds::from_degrees(spec.lon0 - 180.0, spec.lon0 + 180.0, -90.0, 90.0)
            },
            false => bounds,
        };
        let half = cover.lon_span().to_radians() / 2.0;
        let middle = (cover.west + cover.east) / 2.0;
        Plane {
            spec: ProjectionSpec::new(spec.kind, middle, 0.0).normalized(),
            extent: Rect::new(
                -half,
                cover.south.to_radians(),
                half,
                cover.north.to_radians(),
            ),
            cover,
            plain: true,
        }
    }

    /// The width over the height.
    pub fn aspect(&self) -> f64 {
        self.extent.width() / self.extent.height()
    }

    /// The side of a pixel of the native size, on a sphere of radius 1: one
    /// texel at the equator of the globe.
    pub fn native_pixel(face_size: usize) -> f64 {
        std::f64::consts::TAU / (4 * face_size.max(1)) as f64
    }

    /// The size of an image with pixels of `native_pixel`, or the largest
    /// size with the same proportions.
    pub fn native_size(&self, face_size: usize) -> (usize, usize) {
        if self.plain {
            return EquirectGrid::native_size(face_size, self.cover);
        }
        let pixel = Plane::native_pixel(face_size);
        let (w, h) = (self.extent.width() / pixel, self.extent.height() / pixel);
        let fit = (MAX_SIDE as f64 / w.max(h)).min(1.0);
        let side = |v: f64| ((v * fit).round() as usize).max(1);
        (side(w), side(h))
    }

    /// The height of an image of `width` pixels with the proportions of the
    /// plane.
    pub fn height_for(&self, width: usize) -> usize {
        ((width as f64 / self.aspect()).round() as usize).max(1)
    }

    /// True if a size has the proportions of the plane, to one pixel in the
    /// width or in the height.
    pub fn fits(&self, (width, height): (usize, usize)) -> bool {
        let across = height as f64 * self.aspect();
        self.height_for(width).abs_diff(height) <= 1 || (across - width as f64).abs() <= 1.0
    }

    /// The plane with square pixels at `size`. The width and the middle
    /// stay.
    pub fn with_square_pixels(&self, (width, height): (usize, usize)) -> Plane {
        let half = self.extent.width() / width as f64 * height as f64 / 2.0;
        let middle = self.extent.center().y;
        let mut plane = *self;
        (plane.extent.y0, plane.extent.y1) = (middle - half, middle + half);
        if self.plain {
            (plane.cover.south, plane.cover.north) =
                ((middle - half).to_degrees(), (middle + half).to_degrees());
        }
        plane
    }
}

/// The box around the part of `bounds` that the projection shows. Its sides
/// touch the edge of the bounds, or the edge of the projection inside the
/// bounds.
fn extent_of(projection: &Projection, bounds: &LonLatBounds) -> Option<Rect> {
    let region = Region::new(bounds.west, bounds.lon_span(), bounds.south, bounds.north);
    let sides = region.boundary(SIDE_POINTS);
    let sides = sides.into_iter().filter_map(|p| projection.forward(p));
    let edge = projection.outline().into_iter().filter(|p| {
        let place = projection.inverse(*p);
        place.is_some_and(|[lon, lat]| bounds.contains(lon, lat, 1e-6))
    });
    let mut points = sides.chain(edge);
    let first = points.next()?;
    let extent = points.fold(Rect::from_points(first, first), |r, p| r.union_pt(p));
    Some(extent)
}

/// Bounds that hold each place of `extent`, from a grid of places.
fn cover_of(projection: &Projection, extent: Rect) -> LonLatBounds {
    let shows = |lat: f64| {
        let at = projection.forward([projection.spec().lon0, lat]);
        at.is_some_and(|p| extent.inflate(1e-9, 1e-9).contains(p))
    };
    let pole = match (shows(90.0), shows(-90.0)) {
        (true, true) => return LonLatBounds::WORLD,
        (true, false) => Some(90.0),
        (false, true) => Some(-90.0),
        (false, false) => None,
    };
    let n = COVER_CELLS;
    let (dx, dy) = (extent.width() / n as f64, extent.height() / n as f64);
    let at = |i: usize, j: usize| Point::new(extent.x0 + i as f64 * dx, extent.y0 + j as f64 * dy);
    let places: Vec<_> = (0..=n)
        .flat_map(|j| (0..=n).map(move |i| (i, j)))
        .filter_map(|(i, j)| projection.inverse(at(i, j)))
        .collect();
    let Some(region) = Region::from_points(&places, pole, false, [0.0, 0.0]) else {
        return LonLatBounds::WORLD;
    };
    let margin = dx.max(dy).to_degrees();
    let south = (region.south - margin).max(-90.0);
    let north = (region.north + margin).min(90.0);
    let lat = south.abs().max(north.abs()).min(89.0);
    let wide = margin / lat.to_radians().cos();
    if region.width + 2.0 * wide >= 360.0 {
        return LonLatBounds {
            south,
            north,
            ..LonLatBounds::WORLD
        };
    }
    let west = region.west - wide;
    LonLatBounds::from_degrees(west, west + region.width + 2.0 * wide, south, north)
}

/// The largest side of a cell of `Warp`, in radians and in samples.
const CELL: f64 = 0.01;
const CELL_SAMPLES: usize = 32;
/// The most samples along each side of a pixel.
const MAX_SAMPLES: usize = 64;

/// Finds the place on the sphere of each pixel of an image. The places in a
/// cell of pixels come from its corners if that is exact to a tenth of a
/// sample.
pub struct Warp {
    plane: Plane,
    width: usize,
    height: usize,
    /// The samples along each side of a pixel.
    samples: usize,
    /// The side of a cell, in samples.
    cell: usize,
    /// The width and the height of a sample.
    dx: f64,
    dy: f64,
    /// Points on the edge of the projection, in samples from the top left.
    edge: Vec<(f64, f64)>,
}

impl Warp {
    /// `pixel` is the side of a pixel of the source at radius 1. An image
    /// with larger pixels gets the mean of more samples in each pixel.
    pub fn new(plane: Plane, (width, height): (usize, usize), pixel: f64) -> Warp {
        let extent = plane.extent;
        let side = (extent.width() / width as f64).max(extent.height() / height as f64);
        let samples = ((side / pixel - 0.01).ceil() as usize).clamp(1, MAX_SAMPLES);
        let dx = extent.width() / (width * samples) as f64;
        let dy = extent.height() / (height * samples) as f64;
        let cell = ((CELL / dx.max(dy)) as usize).clamp(1, CELL_SAMPLES);
        let mut warp = Warp {
            plane,
            width,
            height,
            samples,
            cell,
            dx,
            dy,
            edge: Vec::new(),
        };
        let outline = warp.projection().outline();
        let at = |p: Point| ((p.x - extent.x0) / dx, (extent.y1 - p.y) / dy);
        for (i, p) in outline.iter().enumerate() {
            let (a, b) = (at(*p), at(outline[(i + 1) % outline.len()]));
            let length = (b.0 - a.0).abs().max((b.1 - a.1).abs());
            let steps = (2.0 * length / cell as f64).ceil().max(1.0) as usize;
            warp.edge.extend((0..steps).map(|k| {
                let t = k as f64 / steps as f64;
                (a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t)
            }));
        }
        warp
    }

    fn projection(&self) -> Projection {
        Projection::new(self.plane.spec, 1.0).expect("the plane has this projection")
    }

    /// The means of `sample` in the pixels of `rows`, row by row. A pixel
    /// with less than half of its samples on the map is NaN.
    pub fn means(&self, rows: Range<usize>, sample: impl Fn(V3) -> f64) -> Vec<f64> {
        let projection = self.projection();
        let k = self.samples;
        let (first, last) = (rows.start * k, rows.end * k);
        let across = self.width * k;
        let mut sums = vec![0.0f64; self.width * rows.len()];
        let mut counts = vec![0u32; sums.len()];
        let mut add = |row: usize, col: usize, dir: V3| {
            let at = (row - first) / k * self.width + col / k;
            sums[at] += sample(dir);
            counts[at] += 1;
        };
        let extent = self.plane.extent;
        let place = |col: f64, row: f64| -> Option<V3> {
            let p = Point::new(extent.x0 + col * self.dx, extent.y1 - row * self.dy);
            let [lon, lat] = projection.inverse(p)?;
            Some(lonlat_to_dir(lon, lat))
        };
        let edge: HashSet<(usize, usize)> = (self.edge.iter())
            .filter(|(x, y)| *x >= 0.0 && *y >= first as f64 && *y < last as f64)
            .map(|&(x, y)| (x as usize / self.cell, (y as usize - first) / self.cell))
            .collect();
        let columns = across.div_ceil(self.cell);
        let corner = |i: usize| (i * self.cell).min(across);
        let line = |row: usize| -> Vec<Option<V3>> {
            (0..=columns)
                .map(|i| place(corner(i) as f64, row as f64))
                .collect()
        };
        let mut top = line(first);
        let mut row = first;
        while row < last {
            let end = (row + self.cell).min(last);
            let bottom = line(end);
            for i in 0..columns {
                let (x0, x1) = (corner(i), corner(i + 1));
                let touches = edge.contains(&(i, (row - first) / self.cell));
                let corners = [top[i], top[i + 1], bottom[i], bottom[i + 1]];
                let middle = place((x0 + x1) as f64 / 2.0, (row + end) as f64 / 2.0);
                if !touches && middle.is_none() && corners.iter().all(Option::is_none) {
                    continue;
                }
                let cell = self.smooth_cell(corners, middle).filter(|_| !touches);
                for y in row..end {
                    let v = (y - row) as f64 + 0.5;
                    let v = v / (end - row) as f64;
                    for x in x0..x1 {
                        let dir = match &cell {
                            Some([a, b, c, d]) => {
                                let u = ((x - x0) as f64 + 0.5) / (x1 - x0) as f64;
                                let mix = |i: usize| {
                                    let above = a[i] + (b[i] - a[i]) * u;
                                    let below = c[i] + (d[i] - c[i]) * u;
                                    above + (below - above) * v
                                };
                                Some([mix(0), mix(1), mix(2)])
                            }
                            None => place(x as f64 + 0.5, y as f64 + 0.5),
                        };
                        if let Some(dir) = dir {
                            add(y, x, dir);
                        }
                    }
                }
            }
            (top, row) = (bottom, end);
        }
        let most = (k * k) as u32;
        (sums.into_iter().zip(counts))
            .map(|(sum, count)| match count > 0 && count * 2 >= most {
                true => sum / f64::from(count),
                false => f64::NAN,
            })
            .collect()
    }

    /// The corners of a cell if the mean of the corners is the place of the
    /// middle.
    fn smooth_cell(&self, corners: [Option<V3>; 4], middle: Option<V3>) -> Option<[V3; 4]> {
        let [a, b, c, d] = corners;
        let (corners, middle) = ([a?, b?, c?, d?], middle?);
        let off = (0..3).map(|i| {
            let mean = corners.iter().map(|p| p[i]).sum::<f64>() / 4.0;
            (mean - middle[i]).powi(2)
        });
        let limit = 0.1 * self.dx.max(self.dy);
        (off.sum::<f64>() < limit * limit).then_some(corners)
    }
}

/// The rows of `Warp::means`, in blocks of rows.
pub struct WarpRows<F> {
    warp: Warp,
    sample: F,
    /// The blocks that a thread makes at one time.
    ahead: usize,
    /// The blocks with rows that nothing read yet.
    ready: Mutex<BTreeMap<usize, Arc<Vec<f64>>>>,
}

/// One thread reads a strip of a GeoTIFF, so a block is a strip.
const BLOCK: usize = ROWS_PER_STRIP as usize;

impl<F: Fn(V3) -> f64 + Sync> WarpRows<F> {
    /// `in_order`: one thread reads all the rows in order. Else, each block
    /// has a thread that reads it.
    pub fn new(warp: Warp, sample: F, in_order: bool) -> Self {
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        WarpRows {
            warp,
            sample,
            ahead: if in_order { threads } else { 1 },
            ready: Mutex::default(),
        }
    }

    /// Fills `out` with row `j`. Each row is for one read.
    pub fn row(&self, j: usize, out: &mut [f64]) {
        let ready = || self.ready.lock().unwrap_or_else(PoisonError::into_inner);
        let block = j / BLOCK;
        let held = ready().get(&block).cloned();
        let rows = held.unwrap_or_else(|| {
            let make = |b: usize| {
                let end = ((b + 1) * BLOCK).min(self.warp.height);
                self.warp.means(b * BLOCK..end, &self.sample)
            };
            let count = self.warp.height.div_ceil(BLOCK);
            let blocks = block..(block + self.ahead).min(count);
            let made: Vec<(usize, Arc<Vec<f64>>)> = std::thread::scope(|scope| {
                let make = &make;
                let threads: Vec<_> = blocks
                    .map(|b| (b, scope.spawn(move || Arc::new(make(b)))))
                    .collect();
                (threads.into_iter())
                    .map(|(b, t)| {
                        let rows = t.join();
                        (b, rows.unwrap_or_else(|p| std::panic::resume_unwind(p)))
                    })
                    .collect()
            });
            let rows = made[0].1.clone();
            ready().extend(made);
            rows
        });
        let start = (j - block * BLOCK) * self.warp.width;
        out.copy_from_slice(&rows[start..start + self.warp.width]);
        if start + self.warp.width == rows.len() {
            ready().remove(&block);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const REGION: LonLatBounds = LonLatBounds {
        west: 170.0,
        east: 200.0,
        south: -20.0,
        north: 35.0,
    };

    #[test]
    fn the_plane_of_the_world_is_the_whole_projection() {
        for kind in ProjectionKind::ALL {
            let spec = ProjectionSpec::new(kind, 30.0, 40.0);
            let plane = Plane::new(spec, LonLatBounds::WORLD).unwrap();
            let bounds = Projection::new(spec, 1.0).unwrap().bounds();
            assert!((plane.extent.width() - bounds.width()).abs() < 1e-5);
            assert!((plane.extent.height() - bounds.height()).abs() < 1e-5);
        }
        // A plain image starts 180 degrees west of its center.
        let spec = ProjectionSpec::new(ProjectionKind::Equirectangular, 30.0, 0.0);
        let plane = Plane::new(spec, LonLatBounds::WORLD).unwrap();
        assert!(plane.plain);
        assert_eq!((plane.cover.west, plane.cover.east), (-150.0, 210.0));
        let plane = Plane::new(equirectangular(), LonLatBounds::WORLD).unwrap();
        assert_eq!(plane.cover, LonLatBounds::WORLD);
        assert_eq!(plane.native_size(64), (256, 128));
    }

    #[test]
    fn the_plane_of_a_region_holds_each_place_of_the_region() {
        let polar = LonLatBounds::from_degrees(-180.0, 180.0, 60.0, 90.0);
        for bounds in [REGION, polar] {
            for kind in ProjectionKind::ALL {
                for azimuth in [None, Some(45.0)] {
                    let mut spec = ProjectionSpec::new(kind, 180.0, 50.0);
                    spec.azimuth = azimuth;
                    let plane = Plane::new(spec, bounds).unwrap();
                    let projection = Projection::new(plane.spec, 1.0).unwrap();
                    let room = plane.extent.inflate(1e-4, 1e-4);
                    for i in 0..=20 {
                        for j in 0..=20 {
                            let lon = bounds.west + bounds.lon_span() * f64::from(i) / 20.0;
                            let lat = bounds.south + bounds.lat_span() * f64::from(j) / 20.0;
                            let Some(p) = projection.forward([lon, lat]) else {
                                continue;
                            };
                            assert!(room.contains(p), "{spec:?} {lon} {lat}");
                            assert!(plane.cover.contains(lon, lat, 1e-6), "{spec:?} {lon} {lat}");
                        }
                    }
                }
            }
        }
        let south = ProjectionSpec::new(ProjectionKind::PolarStereographic, 0.0, -90.0);
        assert_eq!(Plane::new(south, polar), Err(NOT_SHOWN));
    }

    /// The place of each pixel is the inverse projection of its center.
    #[test]
    fn a_warp_finds_the_place_of_each_pixel() {
        for kind in ProjectionKind::ALL {
            for azimuth in [None, Some(30.0)] {
                let mut spec = ProjectionSpec::new(kind, 20.0, 35.0);
                spec.azimuth = azimuth;
                let plane = Plane::new(spec, LonLatBounds::WORLD).unwrap();
                let width = 600;
                let height = plane.height_for(width);
                let warp = Warp::new(plane, (width, height), 1.0);
                let projection = Projection::new(plane.spec, 1.0).unwrap();
                let (dx, dy) = (warp.dx, warp.dy);
                let found: Vec<Vec<f64>> =
                    (0..3).map(|i| warp.means(0..height, |d| d[i])).collect();
                let mut wrong = 0;
                for (at, first) in found[0].iter().enumerate() {
                    let (x, y) = ((at % width) as f64 + 0.5, (at / width) as f64 + 0.5);
                    let p = Point::new(plane.extent.x0 + x * dx, plane.extent.y1 - y * dy);
                    let place = projection.inverse(p).map(|[a, b]| lonlat_to_dir(a, b));
                    let same = match place {
                        Some(d) => (0..3).all(|i| (found[i][at] - d[i]).abs() < 0.2 * dx),
                        None => first.is_nan(),
                    };
                    wrong += usize::from(!same);
                }
                assert!(wrong <= 4, "{spec:?}: {wrong} pixels");
            }
        }
    }

    #[test]
    fn the_rows_are_the_same_in_order_and_in_strips() {
        let spec = ProjectionSpec::new(ProjectionKind::EqualEarth, 0.0, 0.0);
        let plane = Plane::new(spec, LonLatBounds::WORLD).unwrap();
        let rows = |in_order| {
            let warp = Warp::new(plane, (120, 58), 0.02);
            let rows = WarpRows::new(warp, |d: V3| d[2], in_order);
            let mut out = vec![0.0f64; 120 * 58];
            for (j, out) in out.as_chunks_mut::<120>().0.iter_mut().enumerate() {
                rows.row(j, out);
            }
            assert!(rows.ready.lock().unwrap().is_empty());
            out
        };
        let (a, b) = (rows(true), rows(false));
        assert!(a.iter().zip(&b).all(|(a, b)| a.to_bits() == b.to_bits()));
        assert!(a[0].is_nan(), "the corner is off the map");
        assert!(!a[120 * 29 + 60].is_nan());
    }
}
