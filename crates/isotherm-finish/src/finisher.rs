//! The finishing step: the temperature, the rain, and the snow of a month
//! on the finishing grid, from the monthly means on the simulation grid.

use std::f64::consts::FRAC_PI_4;

use isotherm_sim::circulation::east_north;
use isotherm_sim::grid::{FACES, Grid, Vector, add, dot, face_dir, face_of, normalize, scale, sub};
use isotherm_sim::{Fine, Params};
use isotherm_world::World;
use vale_terrain::TexelRect;

use crate::fft::Fft;
use crate::orographic::{self, Air, Moist, Scratch};

/// Seconds in a day.
const DAY_S: f64 = 86_400.0;

// The constants below are numerical choices of this step, not values of a
// source.

/// The wind below which a tile has no orographic rain, in m/s.
const CALM_M_S: f64 = 0.5;

/// The passes of the smooth scale of the rain to the budget of each cell
/// of the simulation grid.
const SMOOTH_PASSES: usize = 6;

/// The bounds of the last scale of each cell of the simulation grid.
const CAP: (f64, f64) = (0.8, 1.25);

/// The least weight of the rain of a cell, as a share of the spline of the
/// rain of the simulation grid. The orographic rain of a lee slope cannot
/// take the weight below it, so each cell of the simulation grid with rain
/// has weight.
const FLOOR: f32 = 0.05;

/// The tiles of the orographic rain along each edge of a face. The core of
/// a tile is `size / TILES` cells wide, and its margin is 1.5 cores on each
/// side, so the tile is as wide as the face.
const TILES: usize = 4;

/// The band of the blend of two tiles is `core / BAND` cells on each side
/// of their line. The rest of the margin is the taper of the heights.
const BAND: usize = 4;

/// The constants of the planet that the step needs.
#[derive(Clone, Copy, Debug)]
pub struct Constants {
    pub radius_m: f64,
    pub gravity: f64,
    pub pressure_pa: f64,
    pub gas_constant: f64,
    pub cp: f64,
    /// The lapse rate of the model, in K/m.
    pub lapse: f64,
    pub rain_snow_k: f64,
    pub temperature_sd_k: f64,
}

impl Constants {
    pub fn new(world: &World, params: &Params) -> Constants {
        let planet = &world.planet;
        Constants {
            radius_m: planet.radius_m,
            gravity: planet.gravity,
            pressure_pa: planet.atmosphere.surface_pressure_pa,
            gas_constant: params.gas_constant,
            cp: params.cp,
            lapse: params.lapse(planet.gravity),
            rain_snow_k: params.rain_snow_k,
            temperature_sd_k: params.temperature_sd_k,
        }
    }

    /// The share of the precipitation that falls as snow at `t`, in K, as
    /// in the model.
    fn snow_share(&self, t: f64) -> f64 {
        0.5 * isotherm_sim::model::erfc(
            (t - self.rain_snow_k) / (std::f64::consts::SQRT_2 * self.temperature_sd_k),
        )
    }
}

/// The monthly means of the simulation grid that the step reads.
#[derive(Clone, Copy, Debug)]
pub struct MonthInputs<'a> {
    /// In °C.
    pub temperature: &'a [f32],
    /// In mm/day.
    pub precipitation: &'a [f32],
    /// In m/s.
    pub wind_east: &'a [f32],
    pub wind_north: &'a [f32],
    /// The specific humidity of the air near the ground, in g/kg.
    pub humidity: Option<&'a [f32]>,
}

/// The values of one month on the finishing grid, face by face.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct FinishedMonth {
    /// The surface air temperature, in °C.
    pub temperature: Vec<f32>,
    /// The rain and the snow, as water, in mm/day.
    pub precipitation: Vec<f32>,
    /// The snow, as water, in mm/day.
    pub snowfall: Vec<f32>,
}

/// The geometry of one tile of the orographic rain.
#[derive(Clone, Copy, Debug)]
struct Tile {
    /// The first cell of the core on its face.
    x0: usize,
    y0: usize,
    /// The spacing of the cells along x and y, in m.
    dx: f64,
    dy: f64,
    /// The unit vectors along x and y at the center.
    ex: Vector,
    ey: Vector,
}

/// The tables of the finishing grid of one world.
pub struct Finisher {
    constants: Constants,
    /// The face size of the simulation grid.
    n: usize,
    /// The face size of the finishing grid, a multiple of `n`.
    size: usize,
    land: Vec<bool>,
    /// The mean height of the land of each cell, in m. 0 on the sea.
    height_m: Vec<f32>,
    /// The relative area of each cell.
    area: Vec<f32>,
    /// The sum of `area` of the cells in each cell of the simulation grid.
    parent_area: Vec<f64>,
    /// The orographic rain, if the grid is finer than the simulation grid.
    rain: Option<Rain>,
}

/// The tables of the orographic rain. The rain of two tiles blends over a
/// band of `2 band` cells across the line between them, and the rain of
/// two faces over a band of the same width across their edge, so the rain
/// has no steps where the wind of the tiles changes.
struct Rain {
    fft: Fft,
    core: usize,
    margin: usize,
    /// Half the width of the blend, a quarter of the core. The heights of
    /// the outer `margin − band` cells of a tile taper to 0.
    band: usize,
    /// For each face, the cells of the bands of the other faces that fall
    /// on its cells.
    incoming: Vec<Vec<Incoming>>,
    /// The height of each cell of a face and of its margin, with the sea at
    /// 0, face by face, rows of `size + 2 margin`.
    padded: Vec<f32>,
    /// The taper of the heights at the edges of a tile.
    window: Vec<f32>,
    tiles: Vec<Tile>,
}

/// A cell of the band of a face around its edge that falls on a cell of
/// another face.
#[derive(Clone, Copy, Debug)]
struct Incoming {
    /// The cell on its face.
    cell: u32,
    /// The face of the band.
    face: u32,
    /// The cell of the band, in rows of `size + 2 band`.
    at: u32,
    /// The weight of the face at the cell of the band.
    weight: f32,
}

/// The weight of a blend at the signed distance `d` from its line, in
/// cells, positive inside: 1/2 on the line, 0 and 1 at `band` cells from
/// it.
fn ramp(d: f64, band: usize) -> f64 {
    (0.5 + d / (2 * band) as f64).clamp(0.0, 1.0)
}

/// The weight of a face at the cell `(x, y)` of its face coordinates, in
/// the face or in its band.
fn face_weight(x: isize, y: isize, size: usize, band: usize) -> f64 {
    let inside = |c: isize| {
        let c = c as f64 + 0.5;
        c.min(size as f64 - c)
    };
    ramp(inside(x), band) * ramp(inside(y), band)
}

/// The weight of the tile whose core starts at `x0` along one axis, at the
/// cell `x` of that axis. At the edge of the face, the tile keeps the
/// weight 1 into the band.
fn tile_weight(x: isize, x0: usize, core: usize, size: usize, band: usize) -> f64 {
    let c = x as f64 + 0.5;
    let low = if x0 == 0 {
        1.0
    } else {
        ramp(c - x0 as f64, band)
    };
    let high = if x0 + core == size {
        1.0
    } else {
        ramp((x0 + core) as f64 - c, band)
    };
    low * high
}

/// The direction of the center of a cell of face coordinates `(sx, sy)`,
/// from −1 to 1 across the face, and beyond in the margin.
fn direction(face: usize, sx: f64, sy: f64) -> Vector {
    face_dir(face, (sx * FRAC_PI_4).tan(), (sy * FRAC_PI_4).tan())
}

/// The face coordinate of the center of cell `i` of `size`.
fn coord(i: f64, size: usize) -> f64 {
    (2.0 * i + 1.0) / size as f64 - 1.0
}

/// The cell of `size` that holds a direction.
fn cell_of(d: Vector, size: usize) -> usize {
    let (face, a, b) = face_of(d);
    let index = |f: f64| {
        let s = f.atan() / FRAC_PI_4;
        (((s + 1.0) / 2.0 * size as f64).floor() as isize).clamp(0, size as isize - 1) as usize
    };
    (face * size + index(b)) * size + index(a)
}

impl Finisher {
    /// The face size of the finishing grid of the quality `quality` for a
    /// world with the terrain of face size `terrain` and the simulation
    /// grid of face size `n`: the quality, or the terrain if it is smaller,
    /// and never less than `n`.
    pub fn size_for(quality: usize, terrain: usize, n: usize) -> usize {
        let mut size = n;
        while size * 2 <= quality.min(terrain) {
            size *= 2;
        }
        size
    }

    /// The tables of `world` for the simulation grid `grid` and the
    /// finishing grid of face size `size`, a power of two times the face
    /// size of `grid`.
    pub fn new(world: &World, grid: &Grid, size: usize, constants: Constants) -> Finisher {
        let n = grid.n();
        assert!(
            size >= n && size.is_multiple_of(n) && (size / n).is_power_of_two(),
            "the finishing grid is a power of two times the simulation grid"
        );
        let cells = FACES * size * size;
        let (land, height_m, relief) = sample(world, size);
        let mut area = Vec::with_capacity(cells);
        let mut parent_area = vec![0.0; grid.len()];
        for face in 0..FACES {
            for y in 0..size {
                for x in 0..size {
                    let a = (coord(x as f64, size) * FRAC_PI_4).tan();
                    let b = (coord(y as f64, size) * FRAC_PI_4).tan();
                    let w =
                        ((1.0 + a * a) * (1.0 + b * b) / (1.0 + a * a + b * b).powf(1.5)) as f32;
                    area.push(w);
                    let r = size / n;
                    parent_area[grid.index(face, x / r, y / r)] += f64::from(w);
                }
            }
        }
        let rain = (size > n).then(|| Rain::new(&relief, size, constants.radius_m));
        Finisher {
            constants,
            n,
            size,
            land,
            height_m,
            area,
            parent_area,
            rain,
        }
    }

    pub fn size(&self) -> usize {
        self.size
    }

    /// The relative area of each cell.
    pub fn areas(&self) -> &[f32] {
        &self.area
    }

    /// True for each land cell.
    pub fn land(&self) -> &[bool] {
        &self.land
    }

    /// The index on the simulation grid of the cell that holds cell `i`.
    pub fn parent(&self, i: usize) -> usize {
        let s = self.size;
        let (face, y, x) = (i / (s * s), i / s % s, i % s);
        let r = s / self.n;
        (face * self.n + y / r) * self.n + x / r
    }

    /// The bytes that the tables allocate on the heap.
    pub fn heap_bytes(&self) -> u64 {
        let rain = self.rain.as_ref().map_or(0, |r| {
            let incoming: usize = r.incoming.iter().map(Vec::capacity).sum();
            r.fft.heap_bytes()
                + (r.padded.capacity() + r.window.capacity()) as u64 * 4
                + (r.tiles.capacity() * std::mem::size_of::<Tile>()) as u64
                + (incoming * std::mem::size_of::<Incoming>()) as u64
        });
        (self.land.capacity() + self.height_m.capacity() * 4 + self.area.capacity() * 4) as u64
            + self.parent_area.capacity() as u64 * 8
            + rain
    }

    /// The estimate of the bytes of the tables of a finishing grid of face
    /// size `size` for the simulation grid of face size `n`: the land, the
    /// height, and the area of each cell, the padded heights of the faces,
    /// the area of each cell of the simulation grid, the tiles, and the
    /// cells of the bands of the faces.
    pub fn table_bytes(size: usize, n: usize) -> u64 {
        let cells = (FACES * size * size) as u64;
        let band = (size / TILES / BAND).max(1) as u64;
        let bands = FACES as u64 * (4 * band * size as u64 + 4 * band * band);
        cells * 9
            + cells * 49 / 16 * 4
            + (FACES * n * n) as u64 * 8
            + (FACES * TILES * TILES * std::mem::size_of::<Tile>()) as u64
            + bands * std::mem::size_of::<Incoming>() as u64
    }

    /// The estimate of the bytes of the work of one month on a finishing
    /// grid of face size `size`: the temperature, the weight, the
    /// orographic rain with its bands, and three copies of the rain of
    /// each cell, and the arrays of a tile on the thread of each face.
    pub fn work_bytes(size: usize) -> u64 {
        let cells = (FACES * size * size) as u64;
        let tile = (size as u64).pow(2);
        cells * 20 + cells * 81 / 64 * 4 + FACES as u64 * tile * 16
    }

    /// The bytes of the results of one month on a finishing grid of face
    /// size `size`.
    pub fn month_bytes(size: usize) -> u64 {
        (FACES * size * size) as u64 * 12
    }

    /// The values of one month on the finishing grid. `fine` holds the
    /// tables of the terrain for the simulation grid.
    pub fn finish(&self, fine: &Fine, inputs: &MonthInputs) -> FinishedMonth {
        let faces = self.each_face(|face| self.weigh_face(fine, inputs, face));
        let (temperature, mut weight): (Vec<_>, Vec<_>) = faces.into_iter().unzip();
        if let Some(rain) = &self.rain {
            let wind = self.winds(inputs);
            let bands =
                self.each_face(|face| rain.extended(self, face, &wind, inputs, &temperature[face]));
            let orographic = self.each_face(|face| rain.blend(self.size, face, &bands));
            for (w, o) in weight.iter_mut().flatten().zip(orographic.iter().flatten()) {
                *w = (*w + o).max(FLOOR * *w);
            }
        }
        let precipitation = self.smooth_budget(fine, inputs.precipitation, &weight);
        let mut out = FinishedMonth {
            temperature: temperature.concat(),
            precipitation: precipitation.concat(),
            snowfall: Vec::new(),
        };
        out.snowfall = (out.precipitation.iter().zip(&out.temperature))
            .map(|(&p, &t)| {
                (f64::from(p) * self.constants.snow_share(f64::from(t) + 273.15)) as f32
            })
            .collect();
        out
    }

    /// `f` of each face, on one thread for each face.
    fn each_face<T: Send>(&self, f: impl Fn(usize) -> T + Sync) -> Vec<T> {
        std::thread::scope(|scope| {
            let f = &f;
            let handles: Vec<_> = (0..FACES)
                .map(|face| scope.spawn(move || f(face)))
                .collect();
            (handles.into_iter())
                .map(|h| h.join().expect("a face of the finishing step"))
                .collect()
        })
    }

    /// The wind of each cell of the simulation grid as a vector, from its
    /// east and north parts at its center.
    fn winds(&self, inputs: &MonthInputs) -> Vec<Vector> {
        let n = self.n;
        (0..FACES * n * n)
            .map(|c| {
                let (face, y, x) = (c / (n * n), c / n % n, c % n);
                let d = direction(face, coord(x as f64, n), coord(y as f64, n));
                let (east, north) = east_north(d);
                add(
                    scale(east, f64::from(inputs.wind_east[c])),
                    scale(north, f64::from(inputs.wind_north[c])),
                )
            })
            .collect()
    }

    /// The temperature of each cell of a face, and the spline of the rain
    /// of the simulation grid there.
    fn weigh_face(&self, fine: &Fine, inputs: &MonthInputs, face: usize) -> (Vec<f32>, Vec<f32>) {
        let s = self.size;
        let first = face * s * s;
        let mut temperature = Vec::with_capacity(s * s);
        let mut weight = Vec::with_capacity(s * s);
        for y in 0..s {
            for x in 0..s {
                let i = first + y * s + x;
                let d = direction(face, coord(x as f64, s), coord(y as f64, s));
                let land = self.land[i];
                temperature.push(fine.temperature_at_height(
                    inputs.temperature,
                    d,
                    self.height_m[i],
                    land,
                ));
                weight.push(fine.value_at(inputs.precipitation, d, land).max(0.0));
            }
        }
        (temperature, weight)
    }

    /// The finished precipitation of each face: the weight of each cell
    /// times a smooth factor, the spline of a factor of each cell of the
    /// simulation grid. The factors start as the rain of each cell of the
    /// simulation grid over its mean weight, and [`SMOOTH_PASSES`] passes
    /// scale them by the rain of the cell over its mean finished rain, as
    /// in the smooth interpolation of Tobler (1979). A last scale of each
    /// cell of the simulation grid, within [`CAP`], brings its mean near
    /// its rain, and one scale of all cells makes the total exact.
    fn smooth_budget(
        &self,
        fine: &Fine,
        precipitation: &[f32],
        weight: &[Vec<f32>],
    ) -> Vec<Vec<f32>> {
        let rain = |c: usize| f64::from(precipitation[c].max(0.0));
        let n2 = self.n * self.n;
        let means = self.each_face(|face| self.cell_means(face, &weight[face]));
        let mut factor: Vec<f32> = (0..FACES * n2)
            .map(|c| {
                let m = means[c / n2][c % n2];
                if m > 0.0 { (rain(c) / m) as f32 } else { 1.0 }
            })
            .collect();
        let mut finished =
            self.each_face(|face| self.scale_face(fine, &factor, face, &weight[face]));
        if self.size == self.n {
            return self.each_face(|face| self.budget(face, precipitation, &finished[face]));
        }
        for _ in 0..SMOOTH_PASSES {
            let means = self.each_face(|face| self.cell_means(face, &finished[face]));
            for (c, f) in factor.iter_mut().enumerate() {
                let m = means[c / n2][c % n2];
                if m > 0.0 {
                    *f = (f64::from(*f) * rain(c) / m) as f32;
                }
            }
            finished = self.each_face(|face| self.scale_face(fine, &factor, face, &weight[face]));
        }
        let capped =
            self.each_face(|face| self.capped_budget(face, precipitation, &finished[face]));
        let means = self.each_face(|face| self.cell_means(face, &capped[face]));
        let n = self.n;
        let block: Vec<f32> = (0..FACES * n2)
            .map(|c| {
                let (face, x, y) = (c / n2, (c % n2 % n) as isize, (c % n2 / n) as isize);
                // At a corner of the cube, two of the 9 directions fall in
                // the same cell, which counts once.
                let mut cells = [0usize; 9];
                for (k, cell) in cells.iter_mut().enumerate() {
                    let (dx, dy) = (k as isize % 3 - 1, k as isize / 3 - 1);
                    let d = direction(face, coord((x + dx) as f64, n), coord((y + dy) as f64, n));
                    *cell = cell_of(d, n);
                }
                cells.sort_unstable();
                let (mut want, mut got) = (0.0, 0.0);
                let mut last = usize::MAX;
                for b in cells {
                    if b != last {
                        want += self.parent_area[b] * rain(b);
                        got += self.parent_area[b] * means[b / n2][b % n2];
                        last = b;
                    }
                }
                if got > 0.0 { (want / got) as f32 } else { 1.0 }
            })
            .collect();
        let mut finished =
            self.each_face(|face| self.scale_face(fine, &block, face, &capped[face]));
        let (mut want, mut got) = (0.0f64, 0.0f64);
        for (face, values) in finished.iter().enumerate() {
            let means = self.cell_means(face, values);
            for (local, m) in means.iter().enumerate() {
                let c = face * n2 + local;
                want += self.parent_area[c] * rain(c);
                got += self.parent_area[c] * m;
            }
        }
        if got > 0.0 {
            let scale = (want / got) as f32;
            for p in finished.iter_mut().flatten() {
                *p *= scale;
            }
        }
        finished
    }

    /// The precipitation of each cell of a face, `values` times the rain of
    /// its cell of the simulation grid over the mean of `values` there, by
    /// area, with that scale in [`CAP`]. A cell of the simulation grid with
    /// no rain in `values` spreads its rain evenly.
    fn capped_budget(&self, face: usize, precipitation: &[f32], values: &[f32]) -> Vec<f32> {
        let (s, n) = (self.size, self.n);
        let r = s / n;
        let means = self.cell_means(face, values);
        (0..s * s)
            .map(|k| {
                let local = (k / s / r) * n + (k % s) / r;
                let pc = f64::from(precipitation[face * n * n + local].max(0.0));
                let p = if means[local] > 0.0 {
                    f64::from(values[k]) * (pc / means[local]).clamp(CAP.0, CAP.1)
                } else {
                    pc
                };
                p as f32
            })
            .collect()
    }

    /// The weight of each cell of a face times the spline of `factor`,
    /// over the cells of both kinds.
    fn scale_face(&self, fine: &Fine, factor: &[f32], face: usize, weight: &[f32]) -> Vec<f32> {
        let s = self.size;
        (0..s * s)
            .map(|k| {
                let (x, y) = (k % s, k / s);
                let d = direction(face, coord(x as f64, s), coord(y as f64, s));
                weight[k] * fine.spline_at(factor, d).max(0.0)
            })
            .collect()
    }
}

impl Finisher {
    /// The mean of `values` over the cells of each cell of the simulation
    /// grid on a face, by area.
    fn cell_means(&self, face: usize, values: &[f32]) -> Vec<f64> {
        let (s, n) = (self.size, self.n);
        let r = s / n;
        let first = face * s * s;
        let mut sums = vec![0.0f64; n * n];
        for y in 0..s {
            for x in 0..s {
                let k = y * s + x;
                sums[(y / r) * n + x / r] += f64::from(self.area[first + k] * values[k]);
            }
        }
        for (local, sum) in sums.iter_mut().enumerate() {
            *sum /= self.parent_area[face * n * n + local];
        }
        sums
    }

    /// The finished precipitation of each cell of a face: the
    /// precipitation of its cell of the simulation grid, times its weight
    /// over the mean weight of that cell, by area. A cell of the simulation
    /// grid with no weight spreads its rain evenly.
    fn budget(&self, face: usize, precipitation: &[f32], weight: &[f32]) -> Vec<f32> {
        let (s, n) = (self.size, self.n);
        let r = s / n;
        let means = self.cell_means(face, weight);
        (0..s * s)
            .map(|k| {
                let local = (k / s / r) * n + (k % s) / r;
                let pc = f64::from(precipitation[face * n * n + local].max(0.0));
                let p = if means[local] > 0.0 {
                    pc * f64::from(weight[k]) / means[local]
                } else {
                    pc
                };
                p as f32
            })
            .collect()
    }
}

impl Rain {
    fn new(relief: &[f32], size: usize, radius_m: f64) -> Rain {
        let (core, margin, band) = layout(size);
        let tile = core + 2 * margin;
        let width = size + 2 * margin;
        let mut padded = Vec::with_capacity(FACES * width * width);
        for face in 0..FACES {
            for py in 0..width {
                for px in 0..width {
                    let (x, y) = (px as isize - margin as isize, py as isize - margin as isize);
                    let i = if (0..size as isize).contains(&x) && (0..size as isize).contains(&y) {
                        (face * size + y as usize) * size + x as usize
                    } else {
                        let d = direction(face, coord(x as f64, size), coord(y as f64, size));
                        cell_of(d, size)
                    };
                    padded.push(relief[i]);
                }
            }
        }
        let window = window(tile, margin - band);
        let step = 2.0 / size as f64;
        let mut tiles = Vec::new();
        for face in 0..FACES {
            for ty in 0..TILES {
                for tx in 0..TILES {
                    let (x0, y0) = (tx * core, ty * core);
                    let cx = coord(x0 as f64 + core as f64 / 2.0 - 0.5, size);
                    let cy = coord(y0 as f64 + core as f64 / 2.0 - 0.5, size);
                    let c = direction(face, cx, cy);
                    let gx = sub(direction(face, cx + step, cy), c);
                    let gy = sub(direction(face, cx, cy + step), c);
                    tiles.push(Tile {
                        x0,
                        y0,
                        dx: dot(gx, gx).sqrt() * radius_m,
                        dy: dot(gy, gy).sqrt() * radius_m,
                        ex: normalize(gx),
                        ey: normalize(gy),
                    });
                }
            }
        }
        Rain {
            fft: Fft::new(tile),
            core,
            margin,
            band,
            incoming: incoming(size, band),
            padded,
            window,
            tiles,
        }
    }

    /// The orographic rain of a face and of its band, in mm/day, in rows
    /// of `size + 2 band`: the sum of the rain of each tile times its
    /// weight. `wind` is the wind of each cell of the simulation grid.
    fn extended(
        &self,
        f: &Finisher,
        face: usize,
        wind: &[Vector],
        inputs: &MonthInputs,
        temperature: &[f32],
    ) -> Vec<f32> {
        let s = f.size;
        let (tile, core, band) = (self.fft.len(), self.core, self.band);
        let width = s + 2 * self.margin;
        let row_len = s + 2 * band;
        let mut out = vec![0.0; row_len * row_len];
        let mut h = vec![0.0f32; tile * tile];
        let mut rain = vec![0.0f32; tile * tile];
        let mut scratch = Scratch::default();
        let c = &f.constants;
        for t in &self.tiles[face * TILES * TILES..(face + 1) * TILES * TILES] {
            // The mean wind, sea-level temperature, and humidity over the
            // core. The wind of each cell is a vector, so the mean does not
            // depend on the east and north of the cells.
            let (mut w, mut temp, mut q, mut total) = ([0.0; 3], 0.0, 0.0, 0.0);
            for y in t.y0..t.y0 + core {
                for x in t.x0..t.x0 + core {
                    let i = (face * s + y) * s + x;
                    let a = f64::from(f.area[i]);
                    let p = f.parent(i);
                    w = add(w, scale(wind[p], a));
                    q += a * inputs.humidity.map_or(0.0, |h| f64::from(h[p]) * 1e-3);
                    let local = y * s + x;
                    temp +=
                        a * (f64::from(temperature[local]) + c.lapse * f64::from(f.height_m[i]));
                    total += a;
                }
            }
            let (temp, q) = (temp / total + 273.15, q / total);
            let (u, v) = (dot(w, t.ex) / total, dot(w, t.ey) / total);
            if (u * u + v * v).sqrt() < CALM_M_S {
                continue;
            }
            for j in 0..tile {
                let row = (face * width + t.y0 + j) * width + t.x0;
                h[j * tile..(j + 1) * tile].copy_from_slice(&self.padded[row..row + tile]);
            }
            taper(&mut h, &self.window);
            let moist = Moist::new(&Air {
                temperature_k: temp,
                pressure_pa: c.pressure_pa,
                lapse: c.lapse,
                gravity: c.gravity,
                gas_constant: c.gas_constant,
                cp: c.cp,
                humidity: inputs.humidity.is_some().then_some(q),
            });
            orographic::rain(
                &self.fft,
                &h,
                t.dx,
                t.dy,
                (u, v),
                &moist,
                &mut scratch,
                &mut rain,
            );
            // The core and the band around it: cell `k` of the span is
            // cell `x0 − band + k` of the face, cell `x0 + k` of a row of
            // `out`, and cell `margin − band + k` of the tile.
            let span = core + 2 * band;
            let skip = self.margin - band;
            let weights = |x0: usize| -> Vec<f64> {
                (0..span)
                    .map(|k| {
                        tile_weight(x0 as isize - band as isize + k as isize, x0, core, s, band)
                    })
                    .collect()
            };
            let (wx, wy) = (weights(t.x0), weights(t.y0));
            for y in 0..span {
                for x in 0..span {
                    let p = rain[(skip + y) * tile + skip + x];
                    out[(t.y0 + y) * row_len + t.x0 + x] +=
                        (wx[x] * wy[y] * f64::from(p) * DAY_S) as f32;
                }
            }
        }
        out
    }

    /// The orographic rain of each cell of a face: the mean of the rain of
    /// its face and of the bands of the other faces at the cell, by the
    /// weight of each face.
    fn blend(&self, s: usize, face: usize, bands: &[Vec<f32>]) -> Vec<f32> {
        let band = self.band;
        let row_len = s + 2 * band;
        let own = &bands[face];
        let mut sum = vec![0.0f64; s * s];
        let mut weight = vec![0.0f64; s * s];
        for y in 0..s {
            for x in 0..s {
                let w = face_weight(x as isize, y as isize, s, band);
                let k = y * s + x;
                sum[k] = w * f64::from(own[(y + band) * row_len + x + band]);
                weight[k] = w;
            }
        }
        for c in &self.incoming[face] {
            let w = f64::from(c.weight);
            sum[c.cell as usize] += w * f64::from(bands[c.face as usize][c.at as usize]);
            weight[c.cell as usize] += w;
        }
        (sum.iter().zip(&weight))
            .map(|(&s, &w)| if w > 0.0 { (s / w) as f32 } else { 0.0 })
            .collect()
    }
}

/// The core, the margin, and the band of the tiles of a face of `size`.
fn layout(size: usize) -> (usize, usize, usize) {
    let core = size / TILES;
    (core, 3 * core / 2, (core / BAND).max(1))
}

/// The taper of the heights of a tile of `tile` cells: 0 to 1 over the
/// outer `taper` cells on each side, so the tile is periodic. The core and
/// the band have the full heights.
fn window(tile: usize, taper: usize) -> Vec<f32> {
    (0..tile)
        .map(|i| {
            let edge = i.min(tile - 1 - i);
            if edge >= taper {
                1.0
            } else {
                let t = (edge as f64 + 0.5) / taper as f64;
                (0.5 - 0.5 * (std::f64::consts::PI * t).cos()) as f32
            }
        })
        .collect()
}

/// Tapers the heights `h` of a square tile with `window`. The heights first
/// lose their mean over the cells that the window tapers. The rain depends
/// only on the slopes, so this changes nothing in the core, and the taper of
/// a plateau makes no slopes.
fn taper(h: &mut [f32], window: &[f32]) {
    let n = window.len();
    let (mut sum, mut count) = (0.0f64, 0usize);
    for j in 0..n {
        for i in 0..n {
            if window[i] < 1.0 || window[j] < 1.0 {
                sum += f64::from(h[j * n + i]);
                count += 1;
            }
        }
    }
    let mean = (sum / count.max(1) as f64) as f32;
    for j in 0..n {
        for i in 0..n {
            h[j * n + i] = (h[j * n + i] - mean) * window[i] * window[j];
        }
    }
}

/// For each face, the cells of the bands of the other faces that fall on
/// its cells, with their weights.
fn incoming(size: usize, band: usize) -> Vec<Vec<Incoming>> {
    let mut incoming = vec![Vec::new(); FACES];
    let row_len = size + 2 * band;
    for face in 0..FACES {
        for by in 0..row_len {
            for bx in 0..row_len {
                let (x, y) = (bx as isize - band as isize, by as isize - band as isize);
                let inside = |c: isize| (0..size as isize).contains(&c);
                if inside(x) && inside(y) {
                    continue;
                }
                let weight = face_weight(x, y, size, band);
                if weight <= 0.0 {
                    continue;
                }
                let d = direction(face, coord(x as f64, size), coord(y as f64, size));
                let target = cell_of(d, size);
                let (target_face, cell) = (target / (size * size), target % (size * size));
                if target_face != face {
                    incoming[target_face].push(Incoming {
                        cell: cell as u32,
                        face: face as u32,
                        at: (by * row_len + bx) as u32,
                        weight: weight as f32,
                    });
                }
            }
        }
    }
    for cells in &mut incoming {
        cells.shrink_to_fit();
    }
    incoming
}

/// The land, the mean height of the land, and the mean height with the sea
/// at 0, of each cell of the grid of face size `size`, from the terrain.
/// A cell is land if most of its texels are land.
fn sample(world: &World, size: usize) -> (Vec<bool>, Vec<f32>, Vec<f32>) {
    let t = &world.terrain;
    let big = t.heights.face_size();
    let sea = t.level(t.sea_level_m);
    let cells = FACES * size * size;
    let mut land = Vec::with_capacity(cells);
    let mut height = Vec::with_capacity(cells);
    let mut relief = Vec::with_capacity(cells);
    let span = |c: usize| {
        let lo = c * big / size;
        (lo, ((c + 1) * big / size).max(lo + 1))
    };
    let mut texels = Vec::new();
    for face in 0..FACES {
        for y in 0..size {
            for x in 0..size {
                let (x0, x1) = span(x);
                let (y0, y1) = span(y);
                texels.clear();
                t.heights
                    .read_rect(face, TexelRect { x0, y0, x1, y1 }, &mut texels);
                let (mut count, mut sum) = (0usize, 0.0f64);
                for &l in &texels {
                    if l >= sea {
                        count += 1;
                        sum += (t.meters(l) - t.sea_level_m).max(0.0);
                    }
                }
                let is_land = 2 * count >= texels.len();
                land.push(is_land);
                height.push(if is_land && count > 0 {
                    (sum / count as f64) as f32
                } else {
                    0.0
                });
                relief.push((sum / texels.len() as f64) as f32);
            }
        }
    }
    (land, height, relief)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn earth() -> World {
        isotherm_import::earth().expect("the Earth preset")
    }

    fn inputs(grid: &Grid) -> [Vec<f32>; 4] {
        let mut t = Vec::new();
        let mut p = Vec::new();
        let mut ue = Vec::new();
        let mut vn = Vec::new();
        for i in 0..grid.len() {
            let (lat, lon) = grid.lat_lon(i);
            t.push((30.0 * lat.cos() - 10.0) as f32);
            p.push((2.0 + 1.5 * (3.0 * lon).sin()) as f32);
            ue.push((10.0 * (2.0 * lat).sin().abs()) as f32);
            vn.push(2.0);
        }
        [t, p, ue, vn]
    }

    fn finish(world: &World, n: usize, size: usize) -> (Grid, Finisher, FinishedMonth) {
        let grid = Grid::new(n);
        let params = Params::earth();
        let constants = Constants::new(world, &params);
        let fine = Fine::new(world, &grid, constants.lapse);
        let finisher = Finisher::new(world, &grid, size, constants);
        let [t, p, ue, vn] = inputs(&grid);
        let month = finisher.finish(
            &fine,
            &MonthInputs {
                temperature: &t,
                precipitation: &p,
                wind_east: &ue,
                wind_north: &vn,
                humidity: None,
            },
        );
        (grid, finisher, month)
    }

    #[test]
    fn the_size_follows_the_quality_and_the_terrain() {
        assert_eq!(Finisher::size_for(128, 512, 32), 128);
        assert_eq!(Finisher::size_for(256, 128, 32), 128);
        assert_eq!(Finisher::size_for(32, 512, 32), 32);
        assert_eq!(Finisher::size_for(256, 16, 32), 32);
    }

    /// The total of the finished rain, by area, is the total of the rain of
    /// the simulation grid, and the mean of the finished rain over each
    /// cell of the simulation grid is within 25 % of the rain of the cell
    /// in at least 85 % of the cells with more than 0.5 mm/day. The test
    /// winds and the saturated air give more orographic rain than a run.
    #[test]
    fn keeps_the_rain_of_each_cell() {
        let world = earth();
        let (grid, finisher, month) = finish(&world, 32, 128);
        let [_, p, _, _] = inputs(&grid);
        let mut sums = vec![(0.0f64, 0.0f64); grid.len()];
        for (i, &v) in month.precipitation.iter().enumerate() {
            let a = f64::from(finisher.areas()[i]);
            let s = &mut sums[finisher.parent(i)];
            s.0 += a * f64::from(v);
            s.1 += a;
        }
        let total: f64 = sums.iter().map(|s| s.0).sum();
        let want: f64 = (sums.iter().zip(&p))
            .map(|(s, &pc)| s.1 * f64::from(pc))
            .sum();
        assert!((total / want - 1.0).abs() < 1e-5, "{total} for {want}");
        let wet: Vec<_> = (sums.iter().zip(&p)).filter(|&(_, &pc)| pc > 0.5).collect();
        let within = (wet.iter())
            .filter(|&&(&(rain, area), &pc)| (rain / area / f64::from(pc) - 1.0).abs() <= 0.25)
            .count();
        assert!(within * 100 >= 85 * wet.len(), "{within} of {}", wet.len());
        // The rain moves inside the cells.
        let moved = month
            .precipitation
            .iter()
            .enumerate()
            .filter(|&(i, &v)| (v - p[finisher.parent(i)]).abs() > 0.1)
            .count();
        assert!(
            moved > month.precipitation.len() / 10,
            "{moved} cells moved"
        );
    }

    /// The mean relative change of the rain between two land cells next to
    /// each other along x, for the pairs across a line of `lines` and for
    /// the other pairs.
    fn changes(finisher: &Finisher, month: &FinishedMonth, lines: usize) -> (f64, f64) {
        let size = finisher.size;
        let (mut across, mut other) = ((0.0f64, 0usize), (0.0f64, 0usize));
        for face in 0..FACES {
            for y in 0..size {
                for x in 0..size - 1 {
                    let i = (face * size + y) * size + x;
                    if !(finisher.land[i] && finisher.land[i + 1]) {
                        continue;
                    }
                    let a = f64::from(month.precipitation[i]);
                    let b = f64::from(month.precipitation[i + 1]);
                    let change = (a - b).abs() / (0.5 * (a + b)).max(1e-3);
                    let sum = if (x + 1) % lines == 0 {
                        &mut across
                    } else {
                        &mut other
                    };
                    sum.0 += change;
                    sum.1 += 1;
                }
            }
        }
        (across.0 / across.1 as f64, other.0 / other.1 as f64)
    }

    /// With no orographic rain, the finished rain has no steps at the
    /// edges of the cells of the simulation grid: on land, the mean change
    /// of the rain between two cells next to each other across such an
    /// edge is not much more than inside the cells.
    #[test]
    fn the_rain_has_no_steps_at_the_edges_of_the_cells() {
        let world = earth();
        let (n, size) = (8, 64);
        let grid = Grid::new(n);
        let constants = Constants::new(&world, &Params::earth());
        let fine = Fine::new(&world, &grid, constants.lapse);
        let mut finisher = Finisher::new(&world, &grid, size, constants);
        finisher.rain = None;
        let [t, p, ue, vn] = inputs(&grid);
        let month = finisher.finish(
            &fine,
            &MonthInputs {
                temperature: &t,
                precipitation: &p,
                wind_east: &ue,
                wind_north: &vn,
                humidity: None,
            },
        );
        let (edge, inside) = changes(&finisher, &month, size / n);
        assert!(edge < 1.5 * inside, "{edge} at the edges, {inside} inside");
    }

    /// The finished month of the Earth preset at the simulation grid `n`
    /// and the finishing grid `size`, with all cells land and a smooth
    /// relief of large hills in place of the terrain, so that a step of
    /// the orographic rain shows over the change of the relief.
    fn smooth_hills(n: usize, size: usize) -> (Finisher, FinishedMonth) {
        let world = earth();
        let grid = Grid::new(n);
        let constants = Constants::new(&world, &Params::earth());
        let fine = Fine::new(&world, &grid, constants.lapse);
        let mut finisher = Finisher::new(&world, &grid, size, constants);
        let relief: Vec<f32> = (0..FACES * size * size)
            .map(|i| {
                let (face, y, x) = (i / (size * size), i / size % size, i % size);
                let d = direction(face, coord(x as f64, size), coord(y as f64, size));
                let (lat, lon) = (d[2].asin(), d[1].atan2(d[0]));
                (600.0 * (1.0 + (5.0 * lon).sin() * (4.0 * lat).cos())) as f32
            })
            .collect();
        finisher.land = vec![true; relief.len()];
        finisher.height_m = relief.clone();
        finisher.rain = Some(Rain::new(&relief, size, constants.radius_m));
        let [t, p, ue, vn] = inputs(&grid);
        let month = finisher.finish(
            &fine,
            &MonthInputs {
                temperature: &t,
                precipitation: &p,
                wind_east: &ue,
                wind_north: &vn,
                humidity: None,
            },
        );
        (finisher, month)
    }

    /// With the orographic rain, the finished rain has no steps at the
    /// edges of the cells of the simulation grid, on the terrain of the
    /// Earth and on smooth hills.
    #[test]
    fn the_orographic_rain_has_no_steps_at_the_edges_of_the_cells() {
        let world = earth();
        let (_, finisher, month) = finish(&world, 16, 128);
        let (edge, inside) = changes(&finisher, &month, 128 / 16);
        assert!(
            edge < 1.5 * inside,
            "Earth: {edge} at the edges, {inside} inside"
        );
        let (finisher, month) = smooth_hills(16, 128);
        let (edge, inside) = changes(&finisher, &month, 128 / 16);
        assert!(
            edge < 1.5 * inside,
            "hills: {edge} at the edges, {inside} inside"
        );
    }

    /// The orographic rain has no steps at the lines between its tiles,
    /// where the wind of the tiles changes: across those lines, the change
    /// of the rain is not much more than elsewhere.
    #[test]
    fn the_orographic_rain_has_no_steps_at_the_lines_of_the_tiles() {
        let (finisher, month) = smooth_hills(16, 128);
        let (line, other) = changes(&finisher, &month, 128 / TILES);
        assert!(line < 1.5 * other, "{line} at the lines, {other} elsewhere");
    }

    /// The orographic rain has no steps at the edges of the faces: across
    /// an edge of a face, the change of the rain is not much more than
    /// between the other cells.
    #[test]
    fn the_orographic_rain_has_no_steps_at_the_edges_of_the_faces() {
        let (finisher, month) = smooth_hills(16, 128);
        let s = finisher.size;
        let p = &month.precipitation;
        let (mut edge, mut inside) = ((0.0f64, 0usize), (0.0f64, 0usize));
        for i in 0..p.len() {
            let (face, y, x) = (i / (s * s), i / s % s, i % s);
            // The next cell along x, on the next face at the edge.
            let d = direction(face, coord(x as f64 + 1.0, s), coord(y as f64, s));
            let j = cell_of(d, s);
            let (a, b) = (f64::from(p[i]), f64::from(p[j]));
            let change = (a - b).abs() / (0.5 * (a + b)).max(1e-3);
            let sum = if j / (s * s) == face {
                &mut inside
            } else {
                &mut edge
            };
            sum.0 += change;
            sum.1 += 1;
        }
        let (edge, inside) = (edge.0 / edge.1 as f64, inside.0 / inside.1 as f64);
        assert!(edge < 1.5 * inside, "{edge} at the edges, {inside} inside");
    }

    #[test]
    fn the_snow_is_a_share_of_the_rain() {
        let world = earth();
        let (_, _, month) = finish(&world, 8, 32);
        for ((&p, &s), &t) in month
            .precipitation
            .iter()
            .zip(&month.snowfall)
            .zip(&month.temperature)
        {
            assert!((0.0..=p + 1e-6).contains(&s));
            if t > 20.0 {
                assert!(s < 1e-3 * p.max(1.0));
            }
        }
    }

    #[test]
    fn the_coarse_grid_keeps_the_rain() {
        let world = earth();
        let (grid, _, month) = finish(&world, 8, 8);
        let [_, p, _, _] = inputs(&grid);
        for (a, b) in month.precipitation.iter().zip(&p) {
            assert!((a - b).abs() < 1e-5);
        }
    }

    /// The estimate of the tables is within 10 % of the bytes that they
    /// allocate.
    #[test]
    fn the_bytes_are_close_to_the_tables() {
        let world = earth();
        let grid = Grid::new(32);
        let constants = Constants::new(&world, &Params::earth());
        for size in [64, 128] {
            let finisher = Finisher::new(&world, &grid, size, constants);
            let got = finisher.heap_bytes() as f64;
            let estimate = Finisher::table_bytes(size, 32) as f64;
            assert!(
                (0.9..=1.1).contains(&(got / estimate)),
                "{size}: {got} for {estimate}"
            );
        }
    }

    /// The time of the step for one month at each quality, on the Earth
    /// preset with the simulation grid of 32.
    #[test]
    #[ignore = "manual"]
    fn manual_finish_time() {
        let world = earth();
        for size in [64, 128, 256] {
            let start = std::time::Instant::now();
            let (_, finisher, _) = finish(&world, 32, size);
            let built = start.elapsed();
            let grid = Grid::new(32);
            let fine = Fine::new(&world, &grid, finisher.constants.lapse);
            let [t, p, ue, vn] = inputs(&grid);
            let inputs = MonthInputs {
                temperature: &t,
                precipitation: &p,
                wind_east: &ue,
                wind_north: &vn,
                humidity: None,
            };
            let start = std::time::Instant::now();
            for _ in 0..5 {
                finisher.finish(&fine, &inputs);
            }
            println!(
                "{size}: tables and one month {:.0} ms, one month {:.1} ms",
                built.as_secs_f64() * 1e3,
                start.elapsed().as_secs_f64() * 1e3 / 5.0
            );
        }
    }

    /// A step of 5,000 m in the taper of a tile at Medium, with a plateau
    /// beyond it, leaks little into the core and the band: there, the rain
    /// of the tile is close to the rain on a tile four times as wide.
    #[test]
    fn a_tall_step_in_the_taper_leaks_little_into_the_band() {
        let (core, margin, band) = layout(64);
        let tile = core + 2 * margin;
        let taper_cells = margin - band;
        let big = 4 * tile;
        let air = Air {
            temperature_k: 288.0,
            pressure_pa: 101_325.0,
            lapse: 0.0065,
            gravity: 9.81,
            gas_constant: 287.0,
            cp: 1004.0,
            humidity: None,
        };
        let moist = Moist::new(&air);
        let dx = 156_000.0;
        let solve = |n: usize, taper_n: usize, step: usize, u: f64| {
            let mut h = vec![0.0f32; n * n];
            for j in 0..n {
                for i in step..n {
                    h[j * n + i] = 5000.0;
                }
            }
            taper(&mut h, &window(n, taper_n));
            let mut p = vec![0.0; n * n];
            let fft = Fft::new(n);
            orographic::rain(
                &fft,
                &h,
                dx,
                dx,
                (u, 0.0),
                &moist,
                &mut Scratch::default(),
                &mut p,
            );
            p[n / 2 * n..n / 2 * n + n].to_vec()
        };
        let mut worst = 0.0f32;
        for u in [10.0, -10.0] {
            // The step is in the middle of the taper of the small tile. The
            // big tile holds the small one at its center.
            let step = tile - taper_cells / 2;
            let small = solve(tile, taper_cells, step, u);
            let offset = (big - tile) / 2;
            let reference = solve(big, tile, offset + step, u);
            let peak = reference.iter().fold(0.0f32, |m, &v| m.max(v.abs()));
            for i in taper_cells..tile - taper_cells {
                worst = worst.max((small[i] - reference[offset + i]).abs() / peak);
            }
        }
        assert!(worst < 0.05, "{worst} of the peak in the band");
    }
}
