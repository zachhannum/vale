//! The outputs at the resolution of the terrain. The model gives each
//! output on its grid. A fine texel takes the temperature at sea level
//! from a cubic B-spline over the cells of its kind, land or sea, less the
//! lapse rate times its height. The ice and snow cover of a cell goes to its coldest texels.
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
    /// The cell at each place `(i + MARGIN, j + MARGIN)` of each face,
    /// with `i` and `j` from `−MARGIN` to `n + MARGIN − 1`. A place past the
    /// face edge gives the cell of the next face there.
    cells: Vec<u32>,
    /// The first of the four cells of the spline and the weight of each,
    /// for each column or row of fine texels.
    axis: Vec<(i32, [f32; 4])>,
}

/// The weight of the corners of the kind of a texel above which they alone
/// give its value.
const OWN_KIND: f32 = 0.05;
/// The places past each face edge in the table of cells.
const MARGIN: usize = 2;

/// The cells around a place, with the weight of each.
type Corners = [(usize, f32); 16];

/// The weights of the uniform cubic B-spline at the cells `i − 1` to
/// `i + 2`, for a place at `i + t`.
fn spline(t: f32) -> [f32; 4] {
    let (t2, t3) = (t * t, t * t * t);
    let u = 1.0 - t;
    [
        u * u * u / 6.0,
        (3.0 * t3 - 6.0 * t2 + 4.0) / 6.0,
        (-3.0 * t3 + 3.0 * t2 + 3.0 * t + 1.0) / 6.0,
        t3 / 6.0,
    ]
}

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
        let (lo, hi) = (-(MARGIN as isize), (n + MARGIN) as isize);
        let mut cells = Vec::with_capacity(FACES * (n + 2 * MARGIN) * (n + 2 * MARGIN));
        for face in 0..FACES {
            for j in lo..hi {
                for i in lo..hi {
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
                (i0 as i32, spline((c - i0) as f32))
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
            + self.axis.capacity() * size_of::<(i32, [f32; 4])>()
            + self.levels.capacity() * 2) as u64
    }

    /// The bytes of the tables of a grid of face size `n`, without the copy
    /// of the terrain.
    pub fn grid_bytes(n: usize) -> u64 {
        let cells = (FACES * n * n) as u64;
        let places = (FACES * (n + 2 * MARGIN) * (n + 2 * MARGIN)) as u64;
        cells * (1 + 4) + places * 4
    }

    /// The bytes of the copy of a terrain of face size `face_size`, with
    /// the axis table of its fine texels.
    pub fn terrain_bytes(face_size: usize) -> u64 {
        let texels = (FACES * face_size * face_size) as u64;
        texels * 2 + face_size as u64 * size_of::<(i32, [f32; 4])>() as u64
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

    /// The 4 by 4 cells around a fine texel, with the weights of the cubic
    /// B-spline on their centers.
    fn corners(&self, face: usize, x: usize, y: usize) -> Corners {
        let (i, wx) = self.axis[x];
        let (j, wy) = self.axis[y];
        let w = self.n + 2 * MARGIN;
        let base = face * w * w;
        let m = MARGIN as i32;
        std::array::from_fn(|k| {
            let (di, dj) = ((k % 4) as i32, (k / 4) as i32);
            let row = (j - 1 + dj + m) as usize;
            let col = (i - 1 + di + m) as usize;
            (
                self.cells[base + row * w + col] as usize,
                wx[k % 4] * wy[k / 4],
            )
        })
    }

    /// The weighted mean of `value` over the corners of the kind `land`,
    /// as in [`mix`].
    fn blend(&self, corners: &Corners, land: bool, value: impl Fn(usize) -> f32) -> f32 {
        let mut sums = [0.0; 3];
        for &(c, w) in corners {
            let v = w * value(c);
            if self.land[c] {
                sums[0] += v;
                sums[1] += w;
            }
            sums[2] += v;
        }
        mix(sums, land)
    }

    /// The sums of [`mix`] of the 4 rows of cells of fine row `y` of a
    /// face, at each column of the table of cells, from `value` of each
    /// cell. The weights are those of the spline across the rows.
    fn row_sums(&self, face: usize, y: usize, value: &[f32], out: &mut Vec<[f32; 3]>) {
        let (j, wy) = self.axis[y];
        let w = self.n + 2 * MARGIN;
        let base = face * w * w;
        out.clear();
        out.extend((0..w).map(|col| {
            let mut sums = [0.0; 3];
            for (dj, &wj) in wy.iter().enumerate() {
                let row = (j - 1 + dj as i32 + MARGIN as i32) as usize;
                let c = self.cells[base + row * w + col] as usize;
                let v = wj * value[c];
                if self.land[c] {
                    sums[0] += v;
                    sums[1] += wj;
                }
                sums[2] += v;
            }
            sums
        }));
    }

    /// The spline of fine column `x` over the sums of [`Fine::row_sums`],
    /// for a texel of the kind `land`.
    fn column(&self, sums: &[[f32; 3]], x: usize, land: bool) -> f32 {
        mix(self.column_sums(sums, x), land)
    }

    /// The sums of [`mix`] of fine column `x` over the sums of
    /// [`Fine::row_sums`].
    fn column_sums(&self, sums: &[[f32; 3]], x: usize) -> [f32; 3] {
        let (i, wx) = self.axis[x];
        let first = (i - 1 + MARGIN as i32) as usize;
        let mut total = [0.0; 3];
        for (di, &wi) in wx.iter().enumerate() {
            let s = sums[first + di];
            total[0] += wi * s[0];
            total[1] += wi * s[1];
            total[2] += wi * s[2];
        }
        total
    }

    /// The temperature at sea level of each cell.
    fn sea_levels(&self, temperature: &[f32]) -> Vec<f32> {
        (0..temperature.len())
            .map(|c| self.sea_level(temperature, c))
            .collect()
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
        let sea = self.sea_levels(temperature);
        let mut sums = Vec::new();
        for y in 0..m {
            self.row_sums(face, y, &sea, &mut sums);
            for x in 0..m {
                let (h, land) = self.texel_height(face, x, y);
                out[y * m + x] = map(self.column(&sums, x, land) - self.lapse * h);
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
    fn cell_threshold(&self, temperature: &[f32], cover: &[f32], c: usize) -> Threshold {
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
            return Threshold::None(lo - half);
        }
        if f >= 1.0 {
            return Threshold::Full(hi + half);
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
        Threshold::Partial(0.5 * (a + b))
    }

    /// The threshold of the cover of each cell, from the surface air
    /// temperature and the ice and snow cover of each cell.
    pub fn thresholds(&self, temperature: &[f32], cover: &[f32]) -> Vec<Threshold> {
        let cells = FACES * self.n * self.n;
        let mut out = vec![Threshold::None(0.0); cells];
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

    /// The fine cover of a texel of the temperature `t` and of the kind
    /// `land`, from the sums of [`Fine::row_sums`] of the parts of
    /// [`parts`] over the cells around it, with those cells in `corners`.
    ///
    /// The cells of partial cover give an estimate of the threshold. A
    /// cell of no cover holds only a bound above it, and a cell of full
    /// cover a bound below it, so they take the estimate within their
    /// bound. With no cell of partial cover, the texel takes the mean of
    /// the covers of the cells. The cells of the kind of the texel give the
    /// cover, as in [`mix`].
    fn cover_from(
        &self,
        t: f32,
        land: bool,
        sums: [[f32; 3]; 4],
        thresholds: &[Threshold],
        corners: impl Fn() -> Corners,
    ) -> f32 {
        let pick = |s: [f32; 3], own: bool| match (own, land) {
            (false, _) => s[2],
            (true, true) => s[0],
            (true, false) => s[2] - s[0],
        };
        let of_kind = |own: bool, weight: f32| {
            let [none, full, partial, value] = sums.map(|s| pick(s, own));
            if partial < 1e-6 {
                return (full / weight).clamp(0.0, 1.0);
            }
            let estimate = value / partial;
            if none < 1e-6 && full < 1e-6 {
                return Fine::ramp(t, estimate);
            }
            let mut sum = value;
            for (c, w) in corners() {
                if own && self.land[c] != land {
                    continue;
                }
                sum += w * match thresholds[c] {
                    Threshold::None(bound) => bound.min(estimate),
                    Threshold::Full(bound) => bound.max(estimate),
                    Threshold::Partial(_) => 0.0,
                };
            }
            Fine::ramp(t, sum / weight)
        };
        let weight = if land { sums[0][1] } else { 1.0 - sums[0][1] };
        if weight < 1e-6 {
            return of_kind(false, 1.0);
        }
        let mine = of_kind(true, weight);
        if weight >= OWN_KIND {
            return mine;
        }
        let share = weight / OWN_KIND;
        share * mine + (1.0 - share) * of_kind(false, 1.0)
    }

    /// The fine cover of one texel.
    fn texel_cover(
        &self,
        temperature: &[f32],
        thresholds: &[Threshold],
        face: usize,
        x: usize,
        y: usize,
    ) -> f32 {
        let (h, land) = self.texel_height(face, x, y);
        let corners = self.corners(face, x, y);
        let t = self.temperature_of(temperature, &corners, h, land);
        let sums = parts().map(|part| {
            let mut out = [0.0; 3];
            for &(c, w) in &corners {
                let v = w * part(thresholds[c]);
                if self.land[c] {
                    out[0] += v;
                    out[1] += w;
                }
                out[2] += v;
            }
            out
        });
        self.cover_from(t, land, sums, thresholds, || corners)
    }

    /// The fine ice and snow cover at a direction, from the surface air
    /// temperature and the cover of each cell.
    pub fn cover_at(&self, temperature: &[f32], cover: &[f32], d: Vector) -> f32 {
        let (face, x, y) = self.texel_of(d);
        let corners = self.corners(face, x, y);
        let mut thresholds = vec![Threshold::None(0.0); self.land.len()];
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
        thresholds: &[Threshold],
        face: usize,
        map: impl Fn(f32) -> T,
        out: &mut [T],
    ) {
        let m = self.face_size;
        let sea = self.sea_levels(temperature);
        let cells = parts().map(|part| thresholds.iter().map(|&t| part(t)).collect::<Vec<f32>>());
        let mut temps = Vec::new();
        let mut rows: [Vec<[f32; 3]>; 4] = Default::default();
        for y in 0..m {
            self.row_sums(face, y, &sea, &mut temps);
            for (row, values) in rows.iter_mut().zip(&cells) {
                self.row_sums(face, y, values, row);
            }
            for x in 0..m {
                let (h, land) = self.texel_height(face, x, y);
                let t = self.column(&temps, x, land) - self.lapse * h;
                let sums = std::array::from_fn(|k| self.column_sums(&rows[k], x));
                let corners = || self.corners(face, x, y);
                out[y * m + x] = map(self.cover_from(t, land, sums, thresholds, corners));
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

    /// The months of a land texel of height `height_m`, from the spline of
    /// each month over the land cells around it.
    fn months_of(
        &self,
        corners: &Corners,
        height_m: f32,
        sea: &[Vec<f32>; 12],
        precipitation: &[&[f32]; 12],
    ) -> Months {
        Months {
            temperature: std::array::from_fn(|m| {
                self.blend(corners, true, |c| sea[m][c]) - self.lapse * height_m
            }),
            precipitation: std::array::from_fn(|m| {
                self.blend(corners, true, |c| precipitation[m][c])
            }),
        }
    }

    /// The months at a direction: the fine temperature of each month, as
    /// [`Fine::temperature_at`], and the precipitation of each month from
    /// the spline over the land cells. `None` over the sea.
    pub fn months_at(
        &self,
        temperature: &[&[f32]; 12],
        precipitation: &[&[f32]; 12],
        d: Vector,
    ) -> Option<Months> {
        let (face, x, y) = self.texel_of(d);
        let (h, land) = self.texel_height(face, x, y);
        if !land {
            return None;
        }
        let corners = self.corners(face, x, y);
        let sea: [Vec<f32>; 12] = std::array::from_fn(|m| {
            let mut out = vec![0.0; self.land.len()];
            for &(c, _) in &corners {
                out[c] = self.sea_level(temperature[m], c);
            }
            out
        });
        Some(self.months_of(&corners, h, &sea, precipitation))
    }

    /// `map` of the months of each texel of one face, with the temperature
    /// at sea level of each cell in `sea`. A sea texel gives `map(None)`.
    fn months_face<T>(
        &self,
        sea: &[Vec<f32>; 12],
        precipitation: &[&[f32]; 12],
        face: usize,
        map: impl Fn(Option<&Months>) -> T,
        out: &mut [T],
    ) {
        let m = self.face_size;
        let mut rows: [Vec<[f32; 3]>; 24] = Default::default();
        let mut land = vec![(0.0, false); m];
        for y in 0..m {
            for (x, slot) in land.iter_mut().enumerate() {
                *slot = self.texel_height(face, x, y);
            }
            let row = &mut out[y * m..(y + 1) * m];
            if !land.iter().any(|&(_, l)| l) {
                row.iter_mut().for_each(|v| *v = map(None));
                continue;
            }
            for (k, sums) in rows.iter_mut().enumerate() {
                let values = if k < 12 {
                    &sea[k][..]
                } else {
                    precipitation[k - 12]
                };
                self.row_sums(face, y, values, sums);
            }
            for (x, slot) in row.iter_mut().enumerate() {
                let (h, is_land) = land[x];
                if !is_land {
                    *slot = map(None);
                    continue;
                }
                let months = Months {
                    temperature: std::array::from_fn(|k| {
                        self.column(&rows[k], x, true) - self.lapse * h
                    }),
                    precipitation: std::array::from_fn(|k| self.column(&rows[12 + k], x, true)),
                };
                *slot = map(Some(&months));
            }
        }
    }

    /// `map` of the months of each texel, face by face: the fine
    /// temperature of each month, as [`Fine::temperature`], and the
    /// precipitation of each month from the spline over the land cells. A
    /// sea texel gives `map(None)`.
    pub fn land_months<T: Send + Clone + Default>(
        &self,
        temperature: &[&[f32]; 12],
        precipitation: &[&[f32]; 12],
        map: impl Fn(Option<&Months>) -> T + Sync,
    ) -> Vec<T> {
        let sea: [Vec<f32>; 12] = std::array::from_fn(|m| self.sea_levels(temperature[m]));
        self.faces(|face, out| self.months_face(&sea, precipitation, face, &map, out))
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

/// The weighted mean over the cells of the kind `land`, from the sums of
/// the weighted values of the land cells, of the weights of the land cells,
/// and of the weighted values of all cells. The weights of all cells add up
/// to 1. Where the cells of that kind have less than [`OWN_KIND`] of the
/// weight, the mean over all cells takes the rest.
fn mix([land_sum, land_weight, all]: [f32; 3], land: bool) -> f32 {
    let (own, weight) = if land {
        (land_sum, land_weight)
    } else {
        (all - land_sum, 1.0 - land_weight)
    };
    if weight >= OWN_KIND {
        return own / weight;
    }
    let share = weight.max(0.0) / OWN_KIND;
    if share > 0.0 {
        share * own / weight + (1.0 - share) * all
    } else {
        all
    }
}

/// The twelve monthly values of a fine texel.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Months {
    /// The surface air temperature, in °C.
    pub temperature: [f32; 12],
    /// The precipitation, in the unit of the cells.
    pub precipitation: [f32; 12],
}

/// The threshold of the cover of a cell, in °C.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Threshold {
    /// A cell with no cover: the threshold is below each texel of the
    /// cell, and this bound is above it.
    None(f32),
    /// A cell with partial cover: the threshold that gives the cover of
    /// the cell.
    Partial(f32),
    /// A cell with full cover: the threshold is above each texel of the
    /// cell, and this bound is below it.
    Full(f32),
}

/// The parts of a threshold that [`Fine::cover_from`] sums: 1 for no
/// cover, 1 for full cover, 1 for partial cover, and the threshold of
/// partial cover.
fn parts() -> [fn(Threshold) -> f32; 4] {
    [
        |t| f32::from(matches!(t, Threshold::None(_))),
        |t| f32::from(matches!(t, Threshold::Full(_))),
        |t| f32::from(matches!(t, Threshold::Partial(_))),
        |t| match t {
            Threshold::Partial(v) => v,
            _ => 0.0,
        },
    ]
}

/// The number of threads for the thresholds.
fn threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .clamp(1, 8)
}
