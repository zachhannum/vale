//! The outputs at the resolution of the terrain. The model gives each
//! output on its grid. A fine texel takes the temperature at sea level
//! between the cells of its kind, land or sea, less the lapse rate times its
//! height. The ice and snow cover of a cell goes to its coldest texels.
//! `docs/isotherm/SCIENCE.md` gives the rules under "Lapse rate" and "Snow,
//! ice, and albedo feedback".

use isotherm_world::World;
use vale_terrain::TexelRect;

use crate::grid::{FACES, Grid, Vector, face_dir, face_of};
use crate::setup::sample_terrain;

/// The width of the ramp of the fine cover, in K. A texel this much colder
/// than the threshold of its place is under full cover.
pub const COVER_RAMP_K: f32 = 2.0;
/// The texels along one side of a cell that the threshold of its cover
/// reads, at most.
const COVER_SAMPLES: usize = 4;

/// The tables that turn the outputs on a grid into the outputs at the
/// resolution of the terrain of one world.
#[derive(Clone, Debug)]
pub struct Fine {
    n: usize,
    face_size: usize,
    terrain_face_size: usize,
    /// The level of each texel of the terrain, face by face.
    levels: Vec<u16>,
    /// The lowest land level, the height of level 0 above the sea level,
    /// and the meters of one level.
    sea: u16,
    base_m: f64,
    level_m: f64,
    lapse: f32,
    land: Vec<bool>,
    height_m: Vec<f32>,
    /// The cell at each place `(i + 1, j + 1)` of each face, with `i` and
    /// `j` from −1 to `n`. A place past the face edge gives the cell of the
    /// next face there.
    cells: Vec<u32>,
    /// The first of the two cells and the weight of the second, for each
    /// column or row of fine texels.
    axis: Vec<(i32, f32)>,
}

/// The cells around a place, with the weight of each.
type Corners = [(usize, f32); 4];

impl Fine {
    /// The tables of `world` and `grid`, with the lapse rate in K/m. The
    /// fine face size is the face size of the terrain, or of the grid if
    /// the grid is larger.
    pub fn new(world: &World, grid: &Grid, lapse: f64) -> Fine {
        let terrain = sample_terrain(world, grid);
        let n = grid.n();
        let terrain_face_size = world.terrain.heights.face_size();
        let face_size = terrain_face_size.max(n);
        let flat =
            |i: isize| ((i as f64 + 0.5) / n as f64 * 2.0 - 1.0) * std::f64::consts::FRAC_PI_4;
        let mut cells = Vec::with_capacity(FACES * (n + 2) * (n + 2));
        for face in 0..FACES {
            for j in -1..=n as isize {
                for i in -1..=n as isize {
                    let inside = |k: isize| (0..n as isize).contains(&k);
                    let cell = if inside(i) && inside(j) {
                        grid.index(face, i as usize, j as usize)
                    } else {
                        grid.cell_of(face_dir(face, flat(i).tan(), flat(j).tan()))
                    };
                    cells.push(cell as u32);
                }
            }
        }
        let axis = (0..face_size)
            .map(|t| {
                let c = (t as f64 + 0.5) * n as f64 / face_size as f64 - 0.5;
                let i0 = c.floor();
                (i0 as i32, (c - i0) as f32)
            })
            .collect();
        let t = &world.terrain;
        let mut levels = Vec::with_capacity(FACES * terrain_face_size * terrain_face_size);
        let all = TexelRect {
            x0: 0,
            y0: 0,
            x1: terrain_face_size,
            y1: terrain_face_size,
        };
        for face in 0..FACES {
            t.heights.read_rect(face, all, &mut levels);
        }
        Fine {
            n,
            face_size,
            terrain_face_size,
            levels,
            sea: t.level(t.sea_level_m),
            base_m: t.meters(0) - t.sea_level_m,
            level_m: t.meters(1) - t.meters(0),
            lapse: lapse as f32,
            land: terrain.land,
            height_m: terrain.height_m.iter().map(|&h| h as f32).collect(),
            cells,
            axis,
        }
    }

    /// The number of fine texels along one side of a face.
    pub fn face_size(&self) -> usize {
        self.face_size
    }

    /// The face size of the grid.
    pub fn grid_size(&self) -> usize {
        self.n
    }

    /// The lapse rate, in K/m.
    pub fn lapse(&self) -> f32 {
        self.lapse
    }

    /// True for each land cell of the grid.
    pub fn land(&self) -> &[bool] {
        &self.land
    }

    /// The bytes that the tables allocate on the heap.
    pub fn heap_bytes(&self) -> u64 {
        (self.land.capacity()
            + self.height_m.capacity() * 4
            + self.cells.capacity() * 4
            + self.axis.capacity() * size_of::<(i32, f32)>()
            + self.levels.capacity() * 2) as u64
    }

    /// The bytes of the tables of a grid of face size `n`, without the copy
    /// of the terrain.
    pub fn grid_bytes(n: usize) -> u64 {
        let cells = (FACES * n * n) as u64;
        let places = (FACES * (n + 2) * (n + 2)) as u64;
        cells * (1 + 4) + places * 4
    }

    /// The bytes of the copy of a terrain of face size `face_size`, with
    /// the axis table of its fine texels.
    pub fn terrain_bytes(face_size: usize) -> u64 {
        let texels = (FACES * face_size * face_size) as u64;
        texels * 2 + face_size as u64 * size_of::<(i32, f32)>() as u64
    }

    /// The fine texel of a direction.
    pub fn texel_of(&self, d: Vector) -> (usize, usize, usize) {
        let (face, a, b) = face_of(d);
        let m = self.face_size;
        let index = |f: f64| {
            let s = f.atan() / std::f64::consts::FRAC_PI_4;
            (((s + 1.0) / 2.0 * m as f64).floor() as isize).clamp(0, m as isize - 1) as usize
        };
        (face, index(a), index(b))
    }

    /// The height of a fine texel above the sea level, in m, and true if it
    /// is land. A sea texel has the height 0.
    pub fn texel_height(&self, face: usize, x: usize, y: usize) -> (f32, bool) {
        let m = self.terrain_face_size;
        self.height_of(self.levels[(face * m + self.scale(y)) * m + self.scale(x)])
    }

    /// The height of a level above the sea level, in m, and true if it is
    /// land. A sea texel has the height 0.
    fn height_of(&self, level: u16) -> (f32, bool) {
        if level >= self.sea {
            let h = self.base_m + f64::from(level) * self.level_m;
            (h.max(0.0) as f32, true)
        } else {
            (0.0, false)
        }
    }

    /// The texel of the terrain under a column or a row of fine texels.
    fn scale(&self, t: usize) -> usize {
        t * self.terrain_face_size / self.face_size
    }

    /// The four cells around a fine texel, with the bilinear weights of
    /// their centers.
    fn corners(&self, face: usize, x: usize, y: usize) -> Corners {
        let (i, fx) = self.axis[x];
        let (j, fy) = self.axis[y];
        let w = self.n + 2;
        let base = face * w * w;
        let at = |di: i32, dj: i32| {
            self.cells[base + (j + 1 + dj) as usize * w + (i + 1 + di) as usize] as usize
        };
        [
            (at(0, 0), (1.0 - fx) * (1.0 - fy)),
            (at(1, 0), fx * (1.0 - fy)),
            (at(0, 1), (1.0 - fx) * fy),
            (at(1, 1), fx * fy),
        ]
    }

    /// The weighted mean of `value` over the corners of the kind `land`. A
    /// place with no corner of its kind takes the mean over all corners.
    fn blend(&self, corners: &Corners, land: bool, value: impl Fn(usize) -> f32) -> f32 {
        let (mut sum, mut weight) = (0.0, 0.0);
        for &(c, w) in corners {
            if self.land[c] == land {
                sum += w * value(c);
                weight += w;
            }
        }
        if weight > 1e-4 {
            return sum / weight;
        }
        corners.iter().map(|&(c, w)| w * value(c)).sum()
    }

    /// The temperature at sea level of a cell, from the surface air
    /// temperature at its mean height.
    fn sea_level(&self, temperature: &[f32], c: usize) -> f32 {
        temperature[c] + self.lapse * self.height_m[c]
    }

    /// The fine temperature at a texel of height `height_m` and of the kind
    /// `land`, from the surface air temperature of each cell at its mean
    /// height.
    fn temperature_of(
        &self,
        temperature: &[f32],
        corners: &Corners,
        height_m: f32,
        land: bool,
    ) -> f32 {
        self.blend(corners, land, |c| self.sea_level(temperature, c)) - self.lapse * height_m
    }

    /// The fine temperature of one texel.
    pub fn texel_temperature(&self, temperature: &[f32], face: usize, x: usize, y: usize) -> f32 {
        let (h, land) = self.texel_height(face, x, y);
        self.temperature_of(temperature, &self.corners(face, x, y), h, land)
    }

    /// The fine temperature at a direction, from the surface air temperature
    /// of each cell at its mean height.
    pub fn temperature_at(&self, temperature: &[f32], d: Vector) -> f32 {
        let (face, x, y) = self.texel_of(d);
        self.texel_temperature(temperature, face, x, y)
    }

    /// The fine temperature at a direction for a place of the height
    /// `height_m` and of the kind `land`.
    pub fn temperature_at_height(
        &self,
        temperature: &[f32],
        d: Vector,
        height_m: f32,
        land: bool,
    ) -> f32 {
        let (face, x, y) = self.texel_of(d);
        self.temperature_of(temperature, &self.corners(face, x, y), height_m, land)
    }

    /// `map` of the fine temperature of each texel of one face.
    pub fn temperature_face<T>(
        &self,
        temperature: &[f32],
        face: usize,
        map: impl Fn(f32) -> T,
        out: &mut [T],
    ) {
        let m = self.face_size;
        for y in 0..m {
            for x in 0..m {
                out[y * m + x] = map(self.texel_temperature(temperature, face, x, y));
            }
        }
    }

    /// `map` of the fine temperature of each texel, face by face.
    pub fn temperature<T: Send + Clone + Default>(
        &self,
        temperature: &[f32],
        map: impl Fn(f32) -> T + Sync,
    ) -> Vec<T> {
        self.faces(|face, out| self.temperature_face(temperature, face, &map, out))
    }

    /// The cover of a fine texel of the temperature `t` under the threshold
    /// `threshold`.
    fn ramp(t: f32, threshold: f32) -> f32 {
        (0.5 - (t - threshold) / COVER_RAMP_K).clamp(0.0, 1.0)
    }

    /// The threshold of the cover of one cell: the temperature that gives
    /// the cover of the cell as the mean cover of the texels of its kind.
    fn cell_threshold(&self, temperature: &[f32], cover: &[f32], c: usize) -> f32 {
        let n = self.n;
        let (face, cx, cy) = (c / (n * n), c % n, c / n % n);
        let span = |k: usize| (k * self.face_size / n, (k + 1) * self.face_size / n);
        let ((x0, x1), (y0, y1)) = (span(cx), span(cy));
        let step = (x1 - x0).div_ceil(COVER_SAMPLES).max(1);
        // The temperatures of the texels of the kind of the cell, and of
        // the others.
        let mut kinds = [[0.0; COVER_SAMPLES * COVER_SAMPLES]; 2];
        let mut counts = [0; 2];
        for y in (y0 + step / 2..y1).step_by(step) {
            for x in (x0 + step / 2..x1).step_by(step) {
                let (h, land) = self.texel_height(face, x, y);
                let t = self.temperature_of(temperature, &self.corners(face, x, y), h, land);
                let k = usize::from(land != self.land[c]);
                kinds[k][counts[k]] = t;
                counts[k] += 1;
            }
        }
        let k = if counts[0] > 0 { 0 } else { 1 };
        let temps = &kinds[k][..counts[k]];
        let f = cover[c].clamp(0.0, 1.0);
        let (lo, hi) = temps
            .iter()
            .fold((f32::MAX, f32::MIN), |(lo, hi), &t| (lo.min(t), hi.max(t)));
        let half = 0.5 * COVER_RAMP_K;
        if f <= 0.0 {
            return lo - half;
        }
        if f >= 1.0 {
            return hi + half;
        }
        // The mean cover grows with the threshold.
        let mean =
            |th: f32| temps.iter().map(|&t| Fine::ramp(t, th)).sum::<f32>() / temps.len() as f32;
        let (mut a, mut b) = (lo - half, hi + half);
        for _ in 0..16 {
            let mid = 0.5 * (a + b);
            if mean(mid) < f {
                a = mid;
            } else {
                b = mid;
            }
        }
        0.5 * (a + b)
    }

    /// The threshold of the cover of each cell, from the surface air
    /// temperature and the ice and snow cover of each cell.
    pub fn thresholds(&self, temperature: &[f32], cover: &[f32]) -> Vec<f32> {
        let cells = FACES * self.n * self.n;
        let mut out = vec![0.0; cells];
        let chunk = cells.div_ceil(threads());
        std::thread::scope(|s| {
            for (k, part) in out.chunks_mut(chunk).enumerate() {
                s.spawn(move || {
                    for (j, v) in part.iter_mut().enumerate() {
                        *v = self.cell_threshold(temperature, cover, k * chunk + j);
                    }
                });
            }
        });
        out
    }

    /// The fine cover of one texel.
    fn texel_cover(
        &self,
        temperature: &[f32],
        thresholds: &[f32],
        face: usize,
        x: usize,
        y: usize,
    ) -> f32 {
        let (h, land) = self.texel_height(face, x, y);
        let corners = self.corners(face, x, y);
        let t = self.temperature_of(temperature, &corners, h, land);
        Fine::ramp(t, self.blend(&corners, land, |c| thresholds[c]))
    }

    /// The fine ice and snow cover at a direction, from the surface air
    /// temperature and the cover of each cell.
    pub fn cover_at(&self, temperature: &[f32], cover: &[f32], d: Vector) -> f32 {
        let (face, x, y) = self.texel_of(d);
        let corners = self.corners(face, x, y);
        let mut thresholds = vec![0.0; self.land.len()];
        for &(c, _) in &corners {
            thresholds[c] = self.cell_threshold(temperature, cover, c);
        }
        self.texel_cover(temperature, &thresholds, face, x, y)
    }

    /// `map` of the fine cover of each texel of one face, with the
    /// thresholds of [`Fine::thresholds`].
    pub fn cover_face<T>(
        &self,
        temperature: &[f32],
        thresholds: &[f32],
        face: usize,
        map: impl Fn(f32) -> T,
        out: &mut [T],
    ) {
        let m = self.face_size;
        for y in 0..m {
            for x in 0..m {
                out[y * m + x] = map(self.texel_cover(temperature, thresholds, face, x, y));
            }
        }
    }

    /// `map` of the fine ice and snow cover of each texel, face by face.
    pub fn cover<T: Send + Clone + Default>(
        &self,
        temperature: &[f32],
        cover: &[f32],
        map: impl Fn(f32) -> T + Sync,
    ) -> Vec<T> {
        let thresholds = self.thresholds(temperature, cover);
        self.faces(|face, out| self.cover_face(temperature, &thresholds, face, &map, out))
    }

    /// The values of each face from `fill`, with the faces on threads.
    fn faces<T: Send + Clone + Default>(&self, fill: impl Fn(usize, &mut [T]) + Sync) -> Vec<T> {
        let m = self.face_size * self.face_size;
        let mut out = vec![T::default(); FACES * m];
        std::thread::scope(|s| {
            for (face, part) in out.chunks_mut(m).enumerate() {
                let fill = &fill;
                s.spawn(move || fill(face, part));
            }
        });
        out
    }
}

/// The number of threads for the thresholds.
fn threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 8)
}
