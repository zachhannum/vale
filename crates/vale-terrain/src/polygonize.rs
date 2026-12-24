//! The outlines of the bands of a raster on the sphere.
//!
//! The texel centers of all six faces are the vertices of one mesh. A cell of
//! the mesh is a quad in a face, a quad across a face edge, or a triangle at
//! a cube corner. Marching squares on that mesh gives each limit as closed
//! rings. Two cells that share a mesh edge put a crossing on that edge at the
//! same point, so the rings have no gap at a face edge or a cube corner. The
//! rings of two limits do not cross, because the larger limit is inside the
//! smaller limit in each cell.
//!
//! A ring goes where the edge value of its limit is 0, as in `band_edge.rs`,
//! so the rings match the band edges of the display.
//!
//! The trace reads the whole face size. It filters and traces one face at a
//! time, so the memory holds the values of one face and of the texels at the
//! edges of the faces.

use std::collections::HashMap;
use std::f64::consts::FRAC_PI_2;
use std::ops::Range;

use crate::band_edge::{Place, Window, between, between_near, corner_part};
use crate::cube::{FACES, face_dir, unwarp};
use crate::heightmap::{Heightmap, TexelRect};
use crate::math::{V3, add, cross, dot, normalize, scale};

/// The rings of one band, each with the band on its left.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct BandRings {
    pub rings: Vec<Vec<V3>>,
    /// The band covers the whole sphere. It then has no ring.
    pub whole: bool,
}

/// The rings of each limit. Two bands share the rings of the limit between
/// them, so each ring is here one time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Contours {
    /// The rings of each limit, each with the higher values on its left.
    pub limits: Vec<Vec<Vec<V3>>>,
    /// The band of the first texel. With no ring, this band covers the
    /// whole sphere.
    first: usize,
}

impl Contours {
    /// The number of bands.
    pub fn bands_len(&self) -> usize {
        self.limits.len() + 1
    }

    /// The rings of band `band`: the rings of the limit below it, and the
    /// rings of the limit above it in reverse.
    pub fn band(&self, band: usize) -> BandRings {
        let mut rings = Vec::new();
        if band > 0 {
            rings.extend(self.limits[band - 1].iter().cloned());
        }
        if band < self.limits.len() {
            let above = self.limits[band].iter();
            rings.extend(above.map(|r| r.iter().rev().copied().collect()));
        }
        BandRings {
            whole: rings.is_empty() && band == self.first,
            rings,
        }
    }

    /// The rings of band `band`, each with a flag that is true for a ring
    /// to read in reverse, with no copy.
    pub fn band_rings(&self, band: usize) -> impl Iterator<Item = (&[V3], bool)> {
        let below = (band > 0).then(|| &self.limits[band - 1]);
        let above = self.limits.get(band);
        let below = below.into_iter().flatten().map(|r| (r.as_slice(), false));
        below.chain(above.into_iter().flatten().map(|r| (r.as_slice(), true)))
    }

    /// True if band `band` covers the whole sphere.
    pub fn is_whole(&self, band: usize) -> bool {
        self.band_rings(band).next().is_none() && band == self.first
    }

    /// The rings of each band.
    pub fn bands(&self) -> Vec<BandRings> {
        (0..self.bands_len()).map(|b| self.band(b)).collect()
    }
}

/// The parameters of `polygonize`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trace {
    /// The width of the Gaussian filter on the levels, in texels.
    pub sigma: f64,
    /// The largest distance of a removed vertex from the simpler ring, in
    /// texels.
    pub tolerance: f64,
}

/// The rings of each limit of `map`. `limits` are the levels of the edges
/// between the bands, in ascending order, so band `i` goes from limit
/// `i - 1` to limit `i`. A texel at a limit is in the upper band.
///
/// `progress` gets the share of the work that is done, from 0 to 1. If it
/// returns `false`, the trace stops and returns `None`.
pub fn polygonize(
    map: &Heightmap,
    limits: &[f64],
    trace: Trace,
    progress: &dyn Fn(f64) -> bool,
) -> Option<Contours> {
    let n = map.face_size();
    let mesh = Mesh::new(map);
    let filter = Filter::new(trace.sigma, n);
    let threads = std::thread::available_parallelism().map_or(4, |t| t.get());
    let mut lines: Vec<Lines> = limits.iter().map(|_| Lines::default()).collect();
    let mut borders = Vec::with_capacity(FACES);
    let mut first = 0.0;
    let stops: Vec<f64> = limits.iter().map(|l| l / 65535.0).collect();
    // The number of stops at each level or below it.
    let below: Vec<u16> = (0..=u16::MAX)
        .map(|level| between([f64::from(level) / 65535.0], &stops).0 as u16)
        .collect();
    for face in 0..FACES {
        let field = filter.face(map, face, threads);
        if face == 0 {
            first = f32::from(field[PAD * (n + 2 * PAD) + PAD]);
        }
        // The cells of the corners of the texel grid inside the face, in
        // bands of rows.
        let rows = 1..n;
        let step = rows.len().div_ceil(threads).max(1);
        let parts: Vec<Vec<Lines>> = std::thread::scope(|s| {
            let jobs: Vec<_> = (rows.step_by(step))
                .map(|j| {
                    let (mesh, field, stops, below) = (&mesh, &field, &stops, &below);
                    s.spawn(move || {
                        mesh.march_inside(face, field, j..(j + step).min(n), stops, below)
                    })
                })
                .collect();
            jobs.into_iter()
                .map(|j| j.join().expect("a trace"))
                .collect()
        });
        for part in parts {
            for (all, part) in lines.iter_mut().zip(part) {
                all.absorb(part);
            }
        }
        borders.push(Border::of(&field, n, &stops));
        drop(field);
        if !progress((face + 1) as f64 / (FACES + 1) as f64) {
            return None;
        }
    }
    mesh.for_each_edge_cell(|ids| {
        let mut below = Segments::default();
        for t in 0..lines.len() {
            let mut values = [0.0f32; 4];
            for (v, &id) in values.iter_mut().zip(ids) {
                *v = mesh.border_value(&borders, id, t);
            }
            let mut find = |l: &mut Lines, _: usize, a: Corner, b: Corner| l.crossing(a, b);
            let made = mesh.march(&mut lines[t], ids, &values[..ids.len()], None, &mut find);
            if t > 0 {
                keep_apart(&mut lines[t - 1..=t], &below, &made);
            }
            below = made;
        }
    });
    let texel = FRAC_PI_2 / n as f64;
    let tolerance = trace.tolerance * texel;
    let least = (trace.tolerance - APART_TO).max(0.0) * PAST_APART * texel;
    let rings: Vec<Vec<Vec<V3>>> = std::thread::scope(|s| {
        let jobs: Vec<_> = (lines.into_iter())
            .map(|l| s.spawn(move || l.rings(tolerance, least)))
            .collect();
        jobs.into_iter()
            .map(|j| j.join().expect("a ring"))
            .collect()
    });
    progress(1.0);
    Some(Contours {
        limits: rings,
        first: limits.partition_point(|&t| t <= first as f64),
    })
}

/// The texels past each side of a face that its filtered levels have.
const PAD: usize = 4;

/// The filtered values around a place of a face with `size` texels on a side.
/// `at` is the middle of the texel 3, 3 in texels from the corner of the face.
struct Around {
    texels: Window,
    at: [f64; 2],
    size: f64,
}

/// The filtered values around a place between the texel `x`, `y` of a face
/// and the next texels, from 0 to 1.
fn window(field: &[u16], n: usize, x: usize, y: usize) -> Around {
    let wide = n + 2 * PAD;
    let texels = std::array::from_fn(|j| {
        std::array::from_fn(|i| {
            f64::from(field[(y + j + PAD - 3) * wide + x + i + PAD - 3]) / 65535.0
        })
    });
    Around {
        texels,
        at: [x, y].map(|v| v as f64 + 0.5),
        size: n as f64,
    }
}

/// The edge value of each stop at `t` between a texel and the next texels,
/// in `out`.
fn edge_values(around: &Around, t: [f64; 2], stops: &[f64], out: &mut Vec<f64>) {
    let w = &around.texels;
    let (from, to) = between_near(w, stops);
    out.clear();
    out.resize(from, 1.0);
    if from < to {
        let mut values = Vec::with_capacity(to - from);
        let at = [around.at[0] + t[0], around.at[1] + t[1]];
        Place::new(w, t, corner_part(at, around.size)).values(w, stops, (from, to), &mut values);
        out.extend(values.iter().map(|v| v[0]));
    }
    out.resize(stops.len(), -1.0);
}

/// The edge values of the texels of two rows, so the 4 cells around a texel
/// find them one time.
struct Corners {
    /// The row of each entry, or `usize::MAX`.
    keys: [Vec<usize>; 2],
    values: [Vec<Vec<f64>>; 2],
}

impl Corners {
    fn new(n: usize) -> Corners {
        Corners {
            keys: [vec![usize::MAX; n], vec![usize::MAX; n]],
            values: [vec![Vec::new(); n], vec![Vec::new(); n]],
        }
    }

    /// Finds the values of the texel `x`, `y`.
    fn find(&mut self, field: &[u16], n: usize, (x, y): (usize, usize), stops: &[f64]) {
        if self.keys[y % 2][x] != y {
            self.keys[y % 2][x] = y;
            let out = &mut self.values[y % 2][x];
            edge_values(&window(field, n, x, y), [0.0; 2], stops, out);
        }
    }

    fn get(&self, (x, y): (usize, usize), t: usize) -> f64 {
        self.values[y % 2][x][t]
    }
}

/// The edge values of the texels at the four edges of one face, for each
/// limit: the first row, the last row, the first column, and the last
/// column.
struct Border([Vec<Vec<f32>>; 4]);

impl Border {
    fn of(field: &[u16], n: usize, stops: &[f64]) -> Border {
        let mut values = Vec::new();
        let mut side = |at: &dyn Fn(usize) -> (usize, usize)| {
            let mut out = vec![Vec::with_capacity(n); stops.len()];
            for i in 0..n {
                let (x, y) = at(i);
                edge_values(&window(field, n, x, y), [0.0; 2], stops, &mut values);
                for (row, &v) in out.iter_mut().zip(&values) {
                    row.push(v as f32);
                }
            }
            out
        };
        Border([
            side(&|i| (i, 0)),
            side(&|i| (i, n - 1)),
            side(&|i| (0, i)),
            side(&|i| (n - 1, i)),
        ])
    }
}

/// The Gaussian filter on the levels.
struct Filter {
    kernel: Vec<f32>,
    reach: usize,
}

/// The number of rows that one job of the filter makes.
const FILTER_ROWS: usize = 256;

impl Filter {
    /// A filter of width `sigma` texels for a face size of `n`. A width of
    /// 0 keeps the levels.
    fn new(sigma: f64, n: usize) -> Filter {
        let reach = ((3.0 * sigma).ceil() as usize).min((n / 2).saturating_sub(1));
        let raw: Vec<f64> = (0..=2 * reach)
            .map(|i| {
                let x = i as f64 - reach as f64;
                match reach {
                    0 => 1.0,
                    _ => (-x * x / (2.0 * sigma * sigma)).exp(),
                }
            })
            .collect();
        let sum: f64 = raw.iter().sum();
        let kernel = raw.iter().map(|w| (w / sum) as f32).collect();
        Filter { kernel, reach }
    }

    /// The filtered levels of one face and of `PAD` texels past each side,
    /// row by row, to the nearest level.
    fn face(&self, map: &Heightmap, face: usize, threads: usize) -> Vec<u16> {
        let n = map.face_size() + 2 * PAD;
        let mut out = vec![0u16; n * n];
        let mut jobs: Vec<Vec<(usize, &mut [u16])>> = (0..threads).map(|_| Vec::new()).collect();
        for (k, chunk) in out.chunks_mut(FILTER_ROWS * n).enumerate() {
            jobs[k % threads].push((k * FILTER_ROWS, chunk));
        }
        std::thread::scope(|s| {
            for job in jobs {
                s.spawn(move || {
                    for (y0, chunk) in job {
                        self.rows(map, face, y0, chunk);
                    }
                });
            }
        });
        out
    }

    /// The filtered levels of the rows from `y0`, as many as `out` holds.
    /// Row 0 is `PAD` rows before the face.
    fn rows(&self, map: &Heightmap, face: usize, y0: usize, out: &mut [u16]) {
        let n = map.face_size();
        let (face_size, n) = (n, n + 2 * PAD);
        let r = self.reach;
        // The texels of a line before the face.
        let before = r + PAD;
        let count = out.len() / n;
        let wide = n + 2 * r;
        let mut line = vec![0.0f32; wide];
        let mut texels = Vec::with_capacity(face_size);
        // The rows of the margin first get the filter along the row.
        let mut across = vec![0.0f32; (count + 2 * r) * n];
        for (k, row) in across.chunks_mut(n).enumerate() {
            let fy = (y0 + k) as i64 - before as i64;
            if (0..face_size as i64).contains(&fy) {
                texels.clear();
                let y = fy as usize;
                let rect = TexelRect {
                    x0: 0,
                    y0: y,
                    x1: face_size,
                    y1: y + 1,
                };
                map.read_rect(face, rect, &mut texels);
                for (l, &t) in line[before..before + face_size].iter_mut().zip(&texels) {
                    *l = f32::from(t);
                }
                for i in 0..before {
                    line[i] = f32::from(map.get(face, i as i64 - before as i64, fy));
                    let past = (face_size + i) as i64;
                    line[before + face_size + i] = f32::from(map.get(face, past, fy));
                }
            } else {
                for (x, l) in line.iter_mut().enumerate() {
                    *l = f32::from(map.get(face, x as i64 - before as i64, fy));
                }
            }
            if r == 0 {
                row.copy_from_slice(&line);
                continue;
            }
            for (x, o) in row.iter_mut().enumerate() {
                let window = &line[x..x + self.kernel.len()];
                *o = window.iter().zip(&self.kernel).map(|(v, w)| v * w).sum();
            }
        }
        let mut sum = vec![0.0f32; n];
        for (y, row) in out.chunks_mut(n).enumerate() {
            sum.fill(0.0);
            for (i, w) in self.kernel.iter().enumerate() {
                let source = &across[(y + i) * n..(y + i + 1) * n];
                for (o, v) in sum.iter_mut().zip(source) {
                    *o += v * w;
                }
            }
            for (o, v) in row.iter_mut().zip(&sum) {
                *o = v.round() as u16;
            }
        }
    }
}

/// The mesh of the texel centers of all faces.
struct Mesh<'a> {
    map: &'a Heightmap,
    n: usize,
}

impl<'a> Mesh<'a> {
    fn new(map: &'a Heightmap) -> Mesh<'a> {
        Mesh {
            map,
            n: map.face_size(),
        }
    }

    fn id(&self, face: usize, x: usize, y: usize) -> u32 {
        ((face * self.n + y) * self.n + x) as u32
    }

    fn split(&self, id: u32) -> (usize, usize, usize) {
        let (id, n) = (id as usize, self.n);
        (id / (n * n), id % n, id / n % n)
    }

    fn dir(&self, id: u32) -> V3 {
        let (face, x, y) = self.split(id);
        self.map.texel_dir(face, x, y)
    }

    /// The edge value of a texel at the edge of its face for limit `t`.
    fn border_value(&self, borders: &[Border], id: u32, t: usize) -> f32 {
        let (face, x, y) = self.split(id);
        let b = &borders[face].0;
        let last = self.n - 1;
        match (x, y) {
            (_, 0) => b[0][t][x],
            (_, y) if y == last => b[1][t][x],
            (0, _) => b[2][t][y],
            _ => b[3][t][y],
        }
    }

    /// The texel at a place that can be past the face edge on one axis.
    fn past_edge(&self, face: usize, x: i64, y: i64) -> u32 {
        let n = self.n as i64;
        if (0..n).contains(&x) && (0..n).contains(&y) {
            return self.id(face, x as usize, y as usize);
        }
        let flat = |i: i64| unwarp((i as f64 + 0.5) / self.n as f64 * 2.0 - 1.0);
        let (f, x, y) = self.map.texel_of(face_dir(face, flat(x), flat(y)));
        self.id(f, x, y)
    }

    /// The segments of the cells of the corners `(i, j)` of the texel grid
    /// of a face, for `i` from 1 to `n - 1` and `j` in `rows`. All texels of
    /// these cells are in the face.
    ///
    /// Two cells of the rows share a crossing through a buffer of the row,
    /// not through a key. Only a crossing on the first row or the last row
    /// of texels of the rows, or on the first or the last column, has a key,
    /// because a cell of other rows or of a face edge shares it.
    ///
    /// `below` has the number of stops at each level or below it.
    fn march_inside(
        &self,
        face: usize,
        field: &[u16],
        rows: Range<usize>,
        stops: &[f64],
        below: &[u16],
    ) -> Vec<Lines> {
        let n = self.n;
        let mut lines: Vec<Lines> = stops.iter().map(|_| Lines::default()).collect();
        // Each entry holds the row of its crossing in the high half, so a
        // buffer needs no reset. A row of texels uses the buffer of its
        // parity, because a cell reads the row below it and writes the row
        // above it.
        let empty = u64::MAX;
        let mut across = vec![[vec![empty; n], vec![empty; n]]; stops.len()];
        let mut up = vec![vec![empty; n]; stops.len()];
        let (first, last) = (rows.start, rows.end - 1);
        // A face of a negative axis looks at its grid from behind.
        let flip = face % 2 == 1;
        let wide = n + 2 * PAD;
        let mut known = Corners::new(n);
        let mut values = Vec::new();
        // The smallest and the largest level of 4 rows in each column.
        let (mut low, mut high) = (vec![0u16; wide], vec![0u16; wide]);
        for j in rows {
            low.fill(u16::MAX);
            high.fill(0);
            for row in field[(j + PAD - 2) * wide..(j + PAD + 2) * wide].chunks(wide) {
                for ((low, high), &v) in low.iter_mut().zip(&mut high).zip(row) {
                    *low = (*low).min(v);
                    *high = (*high).max(v);
                }
            }
            for i in 1..n {
                // An edge goes through the cell only if the 4 by 4 texels
                // around it are on both sides of the stop.
                let columns = i + PAD - 2..i + PAD + 2;
                let low = low[columns.clone()].iter().min().expect("4 columns");
                let high = high[columns].iter().max().expect("4 columns");
                let from = usize::from(below[usize::from(*low)]);
                let to = usize::from(below[usize::from(*high)]);
                if from == to {
                    continue;
                }
                let mut corners = [(i - 1, j - 1), (i, j - 1), (i, j), (i - 1, j)];
                if flip {
                    corners.reverse();
                }
                for at in corners {
                    known.find(field, n, at, stops);
                }
                let ids = corners.map(|(x, y)| self.id(face, x, y));
                // The segments of the limit before in this cell.
                let mut before = Segments::default();
                for t in from..to {
                    // The share of the crossing on the side from the texel
                    // with the lower id.
                    // The value of a stop depends only on the stops before it.
                    let stops = &stops[..=t];
                    let mut share = |x: usize, y: usize, along: usize| {
                        let w = window(field, n, x, y);
                        let first = known.get((x, y), t) >= 0.0;
                        let mut up = |s: f64| {
                            let mut at = [0.0; 2];
                            at[along] = s;
                            edge_values(&w, at, stops, &mut values);
                            values[t] >= 0.0
                        };
                        let (mut low, mut high) = (0.0, 1.0);
                        for _ in 0..HALVINGS {
                            let mid = (low + high) / 2.0;
                            if up(mid) == first {
                                low = mid;
                            } else {
                                high = mid;
                            }
                        }
                        (low + high) / 2.0
                    };
                    let mut find = |lines: &mut Lines, edge: usize, a: Corner, b: Corner| {
                        // The edges of the cell from corner `edge` to the next
                        // corner, in the order of `corners`.
                        let side = match (edge, flip) {
                            (0, false) | (2, true) => Side::Below,
                            (1, _) => Side::Right,
                            (2, false) | (0, true) => Side::Above,
                            _ => Side::Left,
                        };
                        let mut share = || match side {
                            Side::Below => share(i - 1, j - 1, 0),
                            Side::Above => share(i - 1, j, 0),
                            Side::Left => share(i - 1, j - 1, 1),
                            Side::Right => share(i, j - 1, 1),
                        };
                        let (keyed, slot, tag) = match side {
                            Side::Below => (j == first, &mut across[t][(j - 1) % 2][i - 1], j - 1),
                            Side::Above => (j == last, &mut across[t][j % 2][i - 1], j),
                            Side::Left => (i == 1, &mut up[t][i - 1], j),
                            Side::Right => (i == n - 1, &mut up[t][i], j),
                        };
                        if keyed {
                            return lines.crossing_at(a, b, share);
                        }
                        if *slot != empty && (*slot >> 32) as usize == tag {
                            return *slot as u32;
                        }
                        let c = lines.point(a, b, share());
                        *slot = ((tag as u64) << 32) | u64::from(c);
                        c
                    };
                    let at = corners.map(|at| known.get(at, t) as f32);
                    let high = at.map(|v| v >= 0.0);
                    let saddle = high[0] != high[1] && high[1] != high[2] && high[2] != high[3];
                    let middle = saddle.then(|| {
                        let cell = window(field, n, i - 1, j - 1);
                        let mut values = Vec::new();
                        edge_values(&cell, [0.5; 2], stops, &mut values);
                        values[t] >= 0.0
                    });
                    let made = self.march(&mut lines[t], &ids, &at, middle, &mut find);
                    if t > from {
                        keep_apart(&mut lines[t - 1..=t], &before, &made);
                    }
                    before = made;
                }
            }
        }
        lines
    }

    /// Adds the segments of one cell to the lines of a limit, and returns
    /// them. `values` has the edge value of each corner. `middle` is true if
    /// the middle of the cell is above the limit, and `None` finds it from the
    /// corners.
    fn march(
        &self,
        lines: &mut Lines,
        ids: &[u32],
        values: &[f32],
        middle: Option<bool>,
        find: &mut Find,
    ) -> Segments {
        let up = values.iter().filter(|&&v| v >= 0.0).count();
        if up == 0 || up == values.len() {
            return Segments::default();
        }
        let mut dirs = [[0.0; 3]; 4];
        for (d, &id) in dirs.iter_mut().zip(ids) {
            *d = self.dir(id);
        }
        lines.march(ids, values, &dirs[..ids.len()], middle, find)
    }

    /// Calls `f` with the texels of each cell of a corner of the texel grid
    /// on a face edge, counterclockwise seen from outside the sphere. A cell
    /// on a face edge has four texels, and a cell at a cube corner has
    /// three.
    fn for_each_edge_cell(&self, mut f: impl FnMut(&[u32])) {
        let n = self.n;
        let edge = (0..=n).flat_map(|j| {
            let inner = (1..n).filter(move |_| j == 0 || j == n);
            [0, n].into_iter().chain(inner).map(move |i| (i, j))
        });
        let corners: Vec<(usize, usize)> = edge.collect();
        for face in 0..FACES {
            for &(i, j) in &corners {
                let (i, j) = (i as i64, j as i64);
                let n = n as i64;
                let around = [(i - 1, j - 1), (i, j - 1), (i, j), (i - 1, j)];
                let mut ids: Vec<u32> = Vec::with_capacity(4);
                for (x, y) in around {
                    let out_x = !(0..n).contains(&x);
                    let out_y = !(0..n).contains(&y);
                    if out_x && out_y {
                        continue;
                    }
                    ids.push(self.past_edge(face, x, y));
                }
                // Each cell of a face edge belongs to the face with the least
                // index.
                let owner = ids.iter().map(|&id| self.split(id).0);
                if owner.min() != Some(face) {
                    continue;
                }
                if self.clockwise(&ids) {
                    ids.reverse();
                }
                f(&ids);
            }
        }
    }

    fn clockwise(&self, ids: &[u32]) -> bool {
        let dirs: Vec<V3> = ids.iter().map(|&id| self.dir(id)).collect();
        let mut normal = [0.0; 3];
        let mut center = [0.0; 3];
        for (k, &d) in dirs.iter().enumerate() {
            normal = add(normal, cross(d, dirs[(k + 1) % dirs.len()]));
            center = add(center, d);
        }
        dot(normal, center) < 0.0
    }
}

/// The segments of one limit. A crossing that a cell of another part of
/// the work can share has the key of its mesh edge.
#[derive(Default)]
struct Lines {
    crossings: HashMap<u64, u32>,
    points: Vec<V3>,
    next: Vec<u32>,
    /// How far the ring can move at each crossing with no contact with the
    /// ring of the next limit, in radians.
    room: Vec<f32>,
}

/// The segments of one limit in one cell, each from a crossing to a
/// crossing.
type Segments = [Option<[u32; 2]>; 2];

/// The part of the distance between the rings of two limits that each ring
/// can move.
const ROOM: f64 = 0.45;

/// The largest tolerance, in texels, that keeps the rings of two limits in
/// one cell apart. With a larger tolerance, the rings have fewer vertices,
/// and near rings can cross.
const APART_TO: f64 = 0.5;

/// The part of the tolerance past `APART_TO` that a vertex near another ring
/// has.
const PAST_APART: f64 = 0.25;

/// Sets the room of the crossings of two limits in one cell. `lines` has the
/// lines of the two limits.
fn keep_apart(lines: &mut [Lines], below: &Segments, above: &Segments) {
    let [low, high] = lines else { return };
    for a in below.iter().flatten() {
        for b in above.iter().flatten() {
            let [pa, pb] = [
                a.map(|c| low.points[c as usize]),
                b.map(|c| high.points[c as usize]),
            ];
            let gap = (pa.iter().map(|&p| arc_distance(p, pb[0], pb[1])))
                .chain(pb.iter().map(|&p| arc_distance(p, pa[0], pa[1])))
                .fold(f64::INFINITY, f64::min);
            for (lines, ends) in [(&mut *low, a), (&mut *high, b)] {
                for &c in ends {
                    let room = &mut lines.room[c as usize];
                    *room = room.min((ROOM * gap) as f32);
                }
            }
        }
    }
}

/// A texel of a cell: its id, its edge value, and its direction.
type Corner = (u32, f32, V3);

/// Gives the crossing on an edge of a cell, from one corner to the next.
type Find<'a> = dyn FnMut(&mut Lines, usize, Corner, Corner) -> u32 + 'a;

/// An edge of a cell inside a face.
enum Side {
    Below,
    Right,
    Above,
    Left,
}

/// A crossing is never closer than this to a texel center, as a share of
/// the mesh edge. Two cells that meet at a texel at the limit then still
/// have two crossings.
const MIN_SHARE: f64 = 1e-3;

/// The halvings of a side of a cell that find a crossing.
const HALVINGS: usize = 7;

impl Lines {
    /// Adds the crossings and the segments of `other`. A crossing with the
    /// key of a crossing here is the same crossing.
    fn absorb(&mut self, other: Lines) {
        const NEW: u32 = u32::MAX;
        let mut index = vec![NEW; other.points.len()];
        let mut keyed: Vec<(u32, u64)> = (other.crossings.iter()).map(|(&k, &i)| (i, k)).collect();
        // In the order of `other`, so each run gives the same rings.
        keyed.sort_unstable();
        for &(i, key) in &keyed {
            if let Some(&here) = self.crossings.get(&key) {
                index[i as usize] = here;
            }
        }
        for (i, slot) in index.iter_mut().enumerate() {
            if *slot == NEW {
                self.points.push(other.points[i]);
                self.next.push(u32::MAX);
                self.room.push(f32::INFINITY);
                *slot = (self.points.len() - 1) as u32;
            }
            let room = &mut self.room[*slot as usize];
            *room = room.min(other.room[i]);
        }
        for (i, key) in keyed {
            self.crossings.entry(key).or_insert(index[i as usize]);
        }
        for (i, &to) in other.next.iter().enumerate() {
            if to != u32::MAX {
                self.next[index[i] as usize] = index[to as usize];
            }
        }
    }

    /// A new crossing on the mesh edge between two corners, at `share` of the
    /// edge from the corner of the lower id.
    fn point(&mut self, a: Corner, b: Corner, share: f64) -> u32 {
        let (da, db) = if a.0 < b.0 { (a.2, b.2) } else { (b.2, a.2) };
        let share = share.clamp(MIN_SHARE, 1.0 - MIN_SHARE);
        self.points
            .push(normalize(add(scale(da, 1.0 - share), scale(db, share))));
        self.next.push(u32::MAX);
        self.room.push(f32::INFINITY);
        (self.points.len() - 1) as u32
    }

    /// The crossing on the mesh edge between two corners, where the edge
    /// value between them changes evenly.
    fn crossing(&mut self, a: Corner, b: Corner) -> u32 {
        let (low, high) = if a.0 < b.0 { (a.1, b.1) } else { (b.1, a.1) };
        self.crossing_at(a, b, || f64::from(low / (low - high)))
    }

    /// The crossing on the mesh edge between two corners. A new crossing is
    /// at `share` of the edge. Both cells of the edge get the same point.
    fn crossing_at(&mut self, a: Corner, b: Corner, share: impl FnOnce() -> f64) -> u32 {
        let key = (u64::from(a.0.min(b.0)) << 32) | u64::from(a.0.max(b.0));
        if let Some(&c) = self.crossings.get(&key) {
            return c;
        }
        let c = self.point(a, b, share());
        self.crossings.insert(key, c);
        c
    }

    /// Adds the segments of a cell with values on both sides of 0. Each
    /// segment has the values of 0 or higher on its left. Returns the
    /// segments.
    fn march(
        &mut self,
        ids: &[u32],
        values: &[f32],
        dirs: &[V3],
        middle: Option<bool>,
        find: &mut Find,
    ) -> Segments {
        let mut out = Segments::default();
        let k = ids.len();
        let up = |i: usize| values[i] >= 0.0;
        // The exits go from a high corner to a low corner, the entries from a
        // low corner to a high corner, counterclockwise.
        let mut exits = [0u32; 2];
        let mut entries = [0u32; 2];
        let (mut ne, mut nn) = (0, 0);
        let mut order = [(false, 0u32); 4];
        for i in 0..k {
            let j = (i + 1) % k;
            if up(i) == up(j) {
                continue;
            }
            let corner = |i: usize| (ids[i], values[i], dirs[i]);
            let c = find(self, i, corner(i), corner(j));
            order[ne + nn] = (up(i), c);
            if up(i) {
                exits[ne] = c;
                ne += 1;
            } else {
                entries[nn] = c;
                nn += 1;
            }
        }
        match ne {
            1 => {
                self.next[exits[0] as usize] = entries[0];
                out[0] = Some([exits[0], entries[0]]);
            }
            2 => {
                // A saddle: the middle decides if the high corners join
                // through the cell.
                let joined = middle.unwrap_or(values.iter().sum::<f32>() >= 0.0);
                for e in 0..4 {
                    let (is_exit, c) = order[e];
                    if !is_exit {
                        continue;
                    }
                    // Joined: the next entry counterclockwise. Apart: the
                    // entry before.
                    let to = match joined {
                        true => order[(e + 1) % 4].1,
                        false => order[(e + 3) % 4].1,
                    };
                    self.next[c as usize] = to;
                    out[e / 2] = Some([c, to]);
                }
            }
            _ => {}
        }
        out
    }

    /// The closed rings, with vertices that are less than `tolerance`
    /// radians from the simpler ring removed. A vertex near the ring of the
    /// next limit has a smaller tolerance, `least` or more, so the two rings
    /// do not cross. See `APART_TO`.
    fn rings(self, tolerance: f64, least: f64) -> Vec<Vec<V3>> {
        let mut seen = vec![false; self.points.len()];
        let mut out = Vec::new();
        for start in 0..self.points.len() {
            if seen[start] {
                continue;
            }
            let (mut ring, mut room) = (Vec::new(), Vec::new());
            let mut at = start;
            while !seen[at] {
                seen[at] = true;
                ring.push(self.points[at]);
                room.push(f64::from(self.room[at]).clamp(least, tolerance));
                at = self.next[at] as usize;
                if at == u32::MAX as usize {
                    break;
                }
            }
            debug_assert_eq!(at, start, "each crossing has a next crossing");
            let ring = simplify_ring(&ring, &room);
            if ring.len() >= 3 {
                out.push(ring);
            }
        }
        out
    }
}

/// The distance in radians from `p` to the great-circle arc from `a` to `b`.
fn arc_distance(p: V3, a: V3, b: V3) -> f64 {
    let normal = cross(a, b);
    let len = dot(normal, normal).sqrt();
    if len < 1e-15 {
        let d = add(p, scale(a, -1.0));
        return dot(d, d).sqrt();
    }
    let normal = scale(normal, 1.0 / len);
    let off = dot(p, normal);
    // The foot of `p` on the great circle must be between `a` and `b`.
    let foot = add(p, scale(normal, -off));
    if dot(cross(a, foot), normal) >= 0.0 && dot(cross(foot, b), normal) >= 0.0 {
        off.abs().asin()
    } else {
        let da = add(p, scale(a, -1.0));
        let db = add(p, scale(b, -1.0));
        dot(da, da).sqrt().min(dot(db, db).sqrt())
    }
}

/// A closed ring with fewer vertices, by Douglas and Peucker. The ring is
/// split at its first vertex and at the vertex farthest from it. `tolerance`
/// has the largest distance of each vertex from the simpler ring.
fn simplify_ring(ring: &[V3], tolerance: &[f64]) -> Vec<V3> {
    if ring.len() < 4 || tolerance.iter().all(|&t| t <= 0.0) {
        return ring.to_vec();
    }
    let far = (1..ring.len())
        .max_by(|&a, &b| {
            let d = |i: usize| -dot(ring[0], ring[i]);
            d(a).total_cmp(&d(b))
        })
        .unwrap_or(1);
    let mut keep = vec![false; ring.len()];
    keep[0] = true;
    keep[far] = true;
    let mut closed: Vec<V3> = ring.to_vec();
    closed.push(ring[0]);
    let mut stack = vec![(0, far), (far, ring.len())];
    while let Some((a, b)) = stack.pop() {
        // The vertex that is farthest past its tolerance, in tolerances.
        let mut best = (0.0, 0);
        for i in a + 1..b {
            let d = arc_distance(closed[i], closed[a], closed[b]);
            let d = d / tolerance[i].max(1e-12);
            if d > best.0 {
                best = (d, i);
            }
        }
        if best.0 > 1.0 {
            keep[best.1] = true;
            stack.push((a, best.1));
            stack.push((best.1, b));
        }
    }
    (0..ring.len())
        .filter(|&i| keep[i])
        .map(|i| ring[i])
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::math::{angle, lonlat_to_dir};

    /// The signed area of a ring on the unit sphere, positive for a ring
    /// that goes counterclockwise around its inside.
    fn area(ring: &[V3]) -> f64 {
        let k = ring.len();
        let mut sum = 0.0;
        for i in 0..k {
            let (a, b) = (ring[i], ring[(i + 1) % k]);
            // The signed area of the triangle from the pole of the ring.
            let c = normalize(ring.iter().fold([0.0; 3], |s, &p| add(s, p)));
            let num = dot(c, cross(a, b));
            let den = 1.0 + dot(a, b) + dot(b, c) + dot(c, a);
            sum += 2.0 * num.atan2(den);
        }
        sum
    }

    /// A map of face size `n` with a level from `f` at each texel center.
    fn map_of(n: usize, f: impl Fn(V3) -> u16) -> Heightmap {
        let mut map = Heightmap::new(n, 0);
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    let d = map.texel_dir(face, x, y);
                    map.set(face, x, y, f(d));
                }
            }
        }
        map
    }

    const SHARP: Trace = Trace {
        sigma: 0.0,
        tolerance: 0.0,
    };

    #[test]
    fn a_cap_gives_one_ring_on_each_side() {
        let pole = lonlat_to_dir(20.0, 10.0);
        let map = map_of(32, |d| if angle(d, pole) < 0.5 { 1000 } else { 0 });
        let bands = polygonize(&map, &[500.0], SHARP, &|_| true)
            .unwrap()
            .bands();
        assert_eq!(bands.len(), 2);
        assert_eq!(bands[0].rings.len(), 1);
        assert_eq!(bands[1].rings.len(), 1);
        // The upper band is the cap, on the left of its ring.
        let cap = area(&bands[1].rings[0]);
        let expected = std::f64::consts::TAU * (1.0 - 0.5f64.cos());
        assert!((cap - expected).abs() < 0.05 * expected, "{cap} {expected}");
        assert!(area(&bands[0].rings[0]) < 0.0);
    }

    #[test]
    fn a_ring_over_a_cube_corner_and_three_face_edges_is_closed() {
        // A cube corner is at the direction (1, 1, 1).
        let corner = normalize([1.0, 1.0, 1.0]);
        let map = map_of(16, |d| if angle(d, corner) < 0.4 { 1000 } else { 0 });
        let bands = polygonize(&map, &[500.0], SHARP, &|_| true)
            .unwrap()
            .bands();
        assert_eq!(bands[1].rings.len(), 1);
        let ring = &bands[1].rings[0];
        for p in ring {
            assert!((angle(*p, corner) - 0.4).abs() < 0.15);
        }
        // No step of the ring is longer than a cell, so there is no gap.
        let step = FRAC_PI_2 / 16.0;
        for (i, &p) in ring.iter().enumerate() {
            assert!(angle(p, ring[(i + 1) % ring.len()]) < 2.0 * step);
        }
    }

    #[test]
    fn an_island_in_a_lake_on_an_island_gives_nested_rings() {
        let c = lonlat_to_dir(45.0, 45.0);
        let map = map_of(32, |d| match angle(d, c) {
            a if a < 0.15 => 1000,
            a if a < 0.3 => 0,
            a if a < 0.6 => 1000,
            _ => 0,
        });
        let bands = polygonize(&map, &[500.0], SHARP, &|_| true)
            .unwrap()
            .bands();
        // The coast, the shore of the lake, and the coast of the small
        // island are rings of both bands.
        assert_eq!(bands[0].rings.len(), 3);
        assert_eq!(bands[1].rings.len(), 3);
        let land: f64 = bands[1].rings.iter().map(|r| area(r)).sum();
        let ring = |a: f64| std::f64::consts::TAU * (1.0 - a.cos());
        let expected = ring(0.6) - ring(0.3) + ring(0.15);
        assert!(
            (land - expected).abs() < 0.1 * expected,
            "{land} {expected}"
        );
    }

    #[test]
    fn a_band_with_no_ring_is_whole_or_empty() {
        let map = map_of(8, |_| 700);
        let bands = polygonize(&map, &[500.0, 900.0], SHARP, &|_| true)
            .unwrap()
            .bands();
        let whole: Vec<bool> = bands.iter().map(|b| b.whole).collect();
        assert_eq!(whole, [false, true, false]);
    }

    #[test]
    fn a_texel_at_a_limit_is_in_the_upper_band() {
        let c = lonlat_to_dir(0.0, 0.0);
        let map = map_of(16, |d| if angle(d, c) < 0.3 { 500 } else { 0 });
        let bands = polygonize(&map, &[500.0], SHARP, &|_| true)
            .unwrap()
            .bands();
        assert_eq!(bands[1].rings.len(), 1);
    }

    #[test]
    fn the_bands_share_their_rings() {
        let c = lonlat_to_dir(-30.0, 20.0);
        let map = map_of(24, |d| (3000.0 * (1.0 - angle(d, c) / 3.2)) as u16);
        let trace = Trace {
            sigma: 1.0,
            tolerance: 0.2,
        };
        let bands = polygonize(&map, &[1000.0, 2000.0], trace, &|_| true)
            .unwrap()
            .bands();
        // The hole of band 1 is the outer ring of band 2, in reverse.
        let upper = &bands[2].rings[0];
        let hole: Vec<V3> = bands[1]
            .rings
            .last()
            .unwrap()
            .iter()
            .rev()
            .copied()
            .collect();
        assert_eq!(&hole, upper);
    }

    #[test]
    fn the_rings_of_a_busy_field_close_over_all_edges_and_corners() {
        let wave = |d: V3| {
            let s = (5.0 * d[0]).sin() + (7.0 * d[1]).cos() + (6.0 * d[2] + 1.0).sin();
            ((s + 3.0) * 1000.0) as u16
        };
        let map = map_of(16, wave);
        let limits = [1500.0, 2500.0, 3000.0, 3500.0, 4500.0];
        let bands = polygonize(&map, &limits, SHARP, &|_| true).unwrap().bands();
        let step = FRAC_PI_2 / 16.0;
        let mut count = 0;
        for band in &bands {
            for ring in &band.rings {
                count += 1;
                for (i, &p) in ring.iter().enumerate() {
                    assert!(angle(p, ring[(i + 1) % ring.len()]) < 2.0 * step);
                }
            }
        }
        assert!(count > 10);
    }

    #[test]
    #[ignore]
    fn manual_time_of_a_busy_world_of_2048_pixel_faces() {
        let wave = |d: V3| {
            let s = (40.0 * d[0]).sin() + (50.0 * d[1]).cos() + (45.0 * d[2] + 1.0).sin();
            ((s + 3.0) * 1000.0) as u16
        };
        let map = map_of(2048, wave);
        let limits: Vec<f64> = (1..12).map(|i| i as f64 * 500.0).collect();
        let trace = Trace {
            sigma: 1.2,
            tolerance: 0.1,
        };
        let start = std::time::Instant::now();
        let bands = polygonize(&map, &limits, trace, &|_| true).unwrap().bands();
        let points: usize = bands.iter().flat_map(|b| &b.rings).map(|r| r.len()).sum();
        eprintln!("{:?}, {points} points", start.elapsed());
    }

    #[test]
    fn a_snapshot_shares_its_tiles_until_a_change() {
        let mut map = map_of(8, |d| (d[0] * 100.0 + 200.0) as u16);
        let snapshot = map.snapshot();
        assert!(map.same_tiles(&snapshot));
        map.set(0, 1, 1, 7);
        assert!(!map.same_tiles(&snapshot));
    }

    #[test]
    #[ignore]
    fn manual_time_of_a_painted_world_of_8192_pixel_faces() {
        // Continents with coasts that have detail at each scale.
        let level = |d: V3| {
            let mut s = 0.0;
            for k in 0..9 {
                let f = 3.0 * 2f64.powi(k);
                let a = 1.0 / 2f64.powi(k);
                s += a
                    * ((f * d[0] + k as f64).sin() * (f * d[1] + 2.0 * k as f64).cos()
                        + (f * d[2] + 0.5 * k as f64).sin());
            }
            (32768.0 + s * 6000.0).clamp(0.0, 65535.0) as u16
        };
        let n = 8192;
        let mut map = Heightmap::new(n, 0);
        let start = std::time::Instant::now();
        for face in 0..FACES {
            let levels: Vec<u16> = (0..n * n)
                .map(|i| level(map.texel_dir(face, i % n, i / n)))
                .collect();
            map.store_face(face, &levels);
        }
        eprintln!("paint {:?}", start.elapsed());
        let limits: Vec<f64> = (1..12).map(|i| i as f64 * 5461.0).collect();
        let trace = Trace {
            sigma: 1.2,
            tolerance: 0.1,
        };
        let start = std::time::Instant::now();
        let bands = polygonize(&map, &limits, trace, &|_| true).unwrap().bands();
        let points: usize = bands.iter().flat_map(|b| &b.rings).map(|r| r.len()).sum();
        eprintln!("trace {:?}, {points} points", start.elapsed());
    }

    #[test]
    fn simplify_keeps_a_corner_and_drops_points_on_a_line() {
        let ring: Vec<V3> = [
            [0.0, 0.0],
            [5.0, 0.0],
            [10.0, 0.0],
            [10.0, 10.0],
            [0.0, 10.0],
        ]
        .map(|p| lonlat_to_dir(p[0], p[1]))
        .to_vec();
        let out = simplify_ring(&ring, &[1e-3; 5]);
        assert_eq!(out.len(), 4);
    }
}
