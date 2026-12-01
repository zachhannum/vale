//! The worlds and the surfaces of the tests of `Atmosphere`.
#![allow(dead_code, clippy::needless_range_loop)]

use isotherm_sim::atmos::TILES;
use isotherm_sim::coupling::{CoreMeans, SurfaceBlocks};
use isotherm_sim::model::Params;
use isotherm_sim::{Grid, Setup};
use isotherm_world::{Planet, World};

pub const S0: f64 = 1361.0;
pub const DAY: f64 = 86_400.0;

/// A world of sea over the whole surface with the Earth planet that `edit`
/// changes.
pub fn ocean_world(edit: impl FnOnce(&mut Planet)) -> World {
    let mut planet = Planet::earth();
    edit(&mut planet);
    let mut world = World::flat("Ocean", planet, 16);
    world.terrain.sea_level_m = 100.0;
    world
}

/// A world of land over the whole surface.
pub fn land_world(edit: impl FnOnce(&mut Planet)) -> World {
    let mut planet = Planet::earth();
    edit(&mut planet);
    let mut world = World::flat("Land", planet, 16);
    world.terrain.sea_level_m = -100.0;
    world
}

pub fn setup_of(world: &World, grid: &Grid) -> Setup {
    Setup::new(world, grid, Params::earth())
}

/// The mean flux of the star over a year at the latitude, in W/m²: `S0 / 4`
/// times the second Legendre polynomial of North (1975).
pub fn annual_insolation(lat: f64) -> f64 {
    let p2 = 0.5 * (3.0 * lat.sin().powi(2) - 1.0);
    S0 / 4.0 * (1.0 - 0.477 * p2)
}

/// The Earth surface of sea at the temperature `sst(lat, lon)` and the
/// insolation `sun(lat, lon)`, split in the two bands of the world. The
/// capacity of the sea is huge, so the temperature stays.
pub fn sea_surface(
    setup: &Setup,
    grid: &Grid,
    sst: impl Fn(f64, f64) -> f64,
    sun: impl Fn(f64, f64) -> f64,
) -> SurfaceBlocks {
    let mut s = SurfaceBlocks::new(grid.len());
    for i in 0..grid.len() {
        let (lat, lon) = grid.lat_lon(i);
        for t in 0..TILES {
            s.share[i * TILES + t] = if t == 1 { 1.0 } else { 0.0 };
        }
        let j = i * TILES + 1;
        s.ts[j] = sst(lat, lon);
        s.albedo[2 * j] = 0.07;
        s.albedo[2 * j + 1] = 0.07;
        s.ln_z0[j] = (3.21e-5_f64).ln();
        s.capacity[j] = 1e14;
        let q = sun(lat, lon);
        s.insolation[2 * i] = q * setup.visible;
        s.insolation[2 * i + 1] = q * (1.0 - setup.visible);
    }
    s
}

/// The sea surface temperature of the APE experiment "control" of Neale and
/// Hoskins (2000), in K.
pub fn ape_sst(lat: f64) -> f64 {
    if lat.abs() < std::f64::consts::PI / 3.0 {
        273.15 + 27.0 * (1.0 - (3.0 * lat / 2.0).sin().powi(2))
    } else {
        273.15
    }
}

/// The mean of a field over the cells of a latitude band, weighted by area.
pub fn band_mean(grid: &Grid, field: &[f64], lat0: f64, lat1: f64) -> f64 {
    let (mut s, mut w) = (0.0, 0.0);
    for i in 0..grid.len() {
        let lat = grid.lat_lon(i).0.to_degrees();
        if lat >= lat0 && lat < lat1 {
            s += field[i] * grid.area(i);
            w += grid.area(i);
        }
    }
    s / w
}

pub fn global_mean(grid: &Grid, field: &[f64]) -> f64 {
    band_mean(grid, field, -91.0, 91.0)
}

/// The zonal means of a cell field in bands of `width` degrees, from the
/// south, with `NaN` where a band has no cell.
pub fn zonal(grid: &Grid, field: &[f64], width: f64) -> Vec<f64> {
    let bands = (180.0 / width).round() as usize;
    let mut sum = vec![0.0; bands];
    let mut w = vec![0.0; bands];
    for i in 0..grid.len() {
        let lat = grid.lat_lon(i).0.to_degrees();
        let b = (((lat + 90.0) / width) as usize).min(bands - 1);
        sum[b] += field[i] * grid.area(i);
        w[b] += grid.area(i);
    }
    (0..bands)
        .map(|b| if w[b] > 0.0 { sum[b] / w[b] } else { f64::NAN })
        .collect()
}

/// The mean of the fields of a list of means at a core cell, for the
/// averages over many model steps.
pub struct Accumulator {
    pub count: f64,
    pub means: CoreMeans,
}

use isotherm_sim::atmos::Atmosphere;
use isotherm_sim::grid::{cross, dot, normalize};
use std::fmt::Write as _;

/// Bands of 5° centered on the latitudes −90, −85, …, 90.
pub const BANDS: usize = 37;

/// The band of a latitude in degrees.
pub fn band_of(lat_deg: f64) -> usize {
    (((lat_deg + 90.0 + 2.5) / 5.0) as usize).min(BANDS - 1)
}

pub fn band_lat(b: usize) -> f64 {
    -90.0 + 5.0 * b as f64
}

/// Time means of the fields of an atmosphere on the core grid, from samples
/// of the state at the end of model steps.
pub struct Acc {
    pub n: f64,
    pub levels: usize,
    pub weight: Vec<f64>,
    /// `[level][band]`: east wind, temperature, humidity, and `v δp`.
    pub u: Vec<Vec<f64>>,
    pub t: Vec<Vec<f64>>,
    pub q: Vec<Vec<f64>>,
    pub vdp: Vec<Vec<f64>>,
    pub precip: Vec<f64>,
    pub u_low: Vec<f64>,
    pub slp: Vec<f64>,
    pub speed10: Vec<f64>,
    /// Per cell: sea-level pressure, rain, surface pressure, and the
    /// geopotential, east wind, and north wind of `level`.
    pub cell_slp: Vec<f64>,
    pub cell_precip: Vec<f64>,
    pub cell_ps: Vec<f64>,
    pub cell_phi: Vec<f64>,
    pub cell_u: Vec<f64>,
    pub cell_v: Vec<f64>,
    pub cell_t: Vec<f64>,
    pub cell_div: Vec<f64>,
    pub level: usize,
    pub p_nominal: Vec<f64>,
    pub p_half_nominal: Vec<f64>,
    pub max_wind: f64,
}

impl Acc {
    pub fn new(atm: &Atmosphere, grid: &Grid, level: usize) -> Acc {
        let l = atm.levels();
        let cells = grid.len();
        let p0 = atm.core.vert.p_ref;
        let p_half_nominal: Vec<f64> = (0..=l).map(|k| atm.core.vert.half(k, p0)).collect();
        let mut weight = vec![0.0; BANDS];
        for i in 0..cells {
            weight[band_of(grid.lat_lon(i).0.to_degrees())] += grid.area(i);
        }
        let m = || vec![vec![0.0; BANDS]; l];
        Acc {
            n: 0.0,
            levels: l,
            weight,
            u: m(),
            t: m(),
            q: m(),
            vdp: m(),
            precip: vec![0.0; BANDS],
            u_low: vec![0.0; BANDS],
            slp: vec![0.0; BANDS],
            speed10: vec![0.0; BANDS],
            cell_slp: vec![0.0; cells],
            cell_precip: vec![0.0; cells],
            cell_ps: vec![0.0; cells],
            cell_phi: vec![0.0; cells],
            cell_u: vec![0.0; cells],
            cell_v: vec![0.0; cells],
            cell_t: vec![0.0; cells],
            cell_div: vec![0.0; cells],
            level,
            p_nominal: (0..l)
                .map(|k| 0.5 * (p_half_nominal[k] + p_half_nominal[k + 1]))
                .collect(),
            p_half_nominal,
            max_wind: 0.0,
        }
    }

    /// Adds the state of the atmosphere and the means of its last step.
    pub fn add(&mut self, atm: &mut Atmosphere, grid: &Grid) {
        let (cells, l) = (grid.len(), self.levels);
        self.n += 1.0;
        let east: Vec<_> = (0..cells)
            .map(|i| normalize(cross([0.0, 0.0, 1.0], grid.center(i))))
            .collect();
        let north: Vec<_> = (0..cells).map(|i| cross(grid.center(i), east[i])).collect();
        let band: Vec<usize> = (0..cells)
            .map(|i| band_of(grid.lat_lon(i).0.to_degrees()))
            .collect();
        let g = atm.phys.g;
        let ps: Vec<f64> = atm.core.s.ps.clone();
        for k in 0..l {
            let w = atm.core.wind(k);
            for i in 0..cells {
                let b = band[i];
                let (ue, vn) = (dot(w[i], east[i]), dot(w[i], north[i]));
                let sp = (ue * ue + vn * vn).sqrt();
                self.max_wind = self.max_wind.max(sp);
                let dp = atm.core.vert.terms(k, ps[i]).dp;
                let a = grid.area(i) / self.weight[b];
                self.u[k][b] += ue * a;
                self.t[k][b] += atm.core.s.t[k * cells + i] * a;
                self.q[k][b] += atm.core.s.q[k * cells + i] * a;
                self.vdp[k][b] += vn * dp / g * a;
                if k == l - 1 {
                    self.u_low[b] += ue * a;
                }
                if k == self.level {
                    self.cell_u[i] += ue;
                    self.cell_v[i] += vn;
                    self.cell_t[i] += atm.core.s.t[k * cells + i];
                }
            }
        }
        // The geopotential of the chosen level.
        for i in 0..cells {
            let terms: Vec<_> = (0..l).map(|k| atm.core.vert.terms(k, ps[i])).collect();
            let t: Vec<f64> = (0..l).map(|k| atm.core.s.t[k * cells + i]).collect();
            let mut phi = vec![0.0; l];
            atm.core
                .vert
                .geopotential(&terms, &t, atm.core.phis[i], &mut phi);
            self.cell_phi[i] += phi[self.level];
            self.cell_ps[i] += ps[i];
        }
        let m = atm.means();
        for i in 0..cells {
            let b = band[i];
            let a = grid.area(i) / self.weight[b];
            self.precip[b] += m.precip[i] * 86_400.0 * a;
            self.slp[b] += m.slp[i] * a;
            let s10 = (m.wind10[3 * i].powi(2)
                + m.wind10[3 * i + 1].powi(2)
                + m.wind10[3 * i + 2].powi(2))
            .sqrt();
            self.speed10[b] += s10 * a;
            self.cell_slp[i] += m.slp[i];
            self.cell_precip[i] += m.precip[i] * 86_400.0;
        }
    }

    pub fn mean(&self, v: &[f64]) -> Vec<f64> {
        v.iter().map(|x| x / self.n).collect()
    }

    pub fn mean_cells(&self, v: &[f64]) -> Vec<f64> {
        self.mean(v)
    }

    /// The mass streamfunction at the pressure `p` fraction `frac` of the
    /// surface pressure, in 1e9 kg/s, per band.
    pub fn streamfunction(&self, a: f64, frac: f64) -> Vec<f64> {
        let p_target = frac * self.p_half_nominal[self.levels];
        (0..BANDS)
            .map(|b| {
                let lat = band_lat(b).to_radians();
                let mut psi = 0.0;
                let mut prev = (0.0, 0.0); // (p, psi) at the half level above
                let mut out = 0.0;
                for k in 0..self.levels {
                    psi += self.vdp[k][b] / self.n;
                    let p = self.p_half_nominal[k + 1];
                    if p >= p_target {
                        let w = (p_target - prev.0) / (p - prev.0);
                        out = prev.1 + w * (psi - prev.1);
                        break;
                    }
                    prev = (p, psi);
                }
                out * 2.0 * std::f64::consts::PI * a * lat.cos() / 1e9
            })
            .collect()
    }

    /// The pressure of the level (Pa) nearest to `p` in the reference
    /// atmosphere.
    pub fn level_near(&self, p: f64) -> usize {
        (0..self.levels)
            .min_by(|&a, &b| {
                (self.p_nominal[a] - p)
                    .abs()
                    .total_cmp(&(self.p_nominal[b] - p).abs())
            })
            .unwrap()
    }
}

/// The latitude of the first zero of the streamfunction poleward of its
/// extreme in the northern tropics, in degrees (90 if it has none).
pub fn hadley_edge(psi: &[f64]) -> f64 {
    let eq = BANDS / 2;
    let mut best = eq + 1;
    for b in eq + 1..BANDS - 6 {
        if psi[b].abs() > psi[best].abs() {
            best = b;
        }
    }
    for b in best..BANDS - 1 {
        if psi[b] * psi[b + 1] <= 0.0 && psi[b] != psi[b + 1] {
            let w = psi[b] / (psi[b] - psi[b + 1]);
            return band_lat(b) + 5.0 * w;
        }
    }
    90.0
}

/// Writes a table with a header and rows of numbers to a file under
/// `target/proto/core/aqua/`.
pub fn write_tsv(name: &str, header: &[&str], rows: &[Vec<f64>]) {
    let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/proto/core/aqua");
    std::fs::create_dir_all(&dir).unwrap();
    let mut s = header.join("\t");
    s.push('\n');
    for r in rows {
        let line: Vec<String> = r.iter().map(|x| format!("{x:.5}")).collect();
        writeln!(s, "{}", line.join("\t")).unwrap();
    }
    std::fs::write(dir.join(name), s).unwrap();
}

/// The zonal means of a run as files: the surface fields and the fields of
/// the levels.
pub fn write_zonal(name: &str, acc: &Acc, a: f64) {
    let psi = acc.streamfunction(a, 0.5);
    let rows: Vec<Vec<f64>> = (0..BANDS)
        .map(|b| {
            vec![
                band_lat(b),
                acc.precip[b] / acc.n,
                acc.u_low[b] / acc.n,
                acc.slp[b] / acc.n / 100.0,
                acc.speed10[b] / acc.n,
                psi[b],
            ]
        })
        .collect();
    write_tsv(
        &format!("{name}_surface.tsv"),
        &[
            "lat",
            "precip_mm_day",
            "u_lowest_m_s",
            "slp_hPa",
            "wind10_m_s",
            "psi500_1e9kg_s",
        ],
        &rows,
    );
    for (field, data) in [("u", &acc.u), ("t", &acc.t), ("q", &acc.q)] {
        let rows: Vec<Vec<f64>> = (0..BANDS)
            .map(|b| {
                let mut r = vec![band_lat(b)];
                r.extend((0..acc.levels).map(|k| data[k][b] / acc.n));
                r
            })
            .collect();
        let head: Vec<String> = std::iter::once("lat".to_string())
            .chain((0..acc.levels).map(|k| format!("p{:.0}", acc.p_nominal[k] / 100.0)))
            .collect();
        let head: Vec<&str> = head.iter().map(|s| s.as_str()).collect();
        write_tsv(&format!("{name}_{field}.tsv"), &head, &rows);
    }
}

/// One experiment: a world, its atmosphere, and a surface that the sea
/// updates if it is a slab.
pub struct Experiment {
    pub grid: Grid,
    pub setup: Setup,
    pub atm: Atmosphere,
    pub surface: SurfaceBlocks,
    pub slab: bool,
    pub dt: f64,
}

impl Experiment {
    pub fn new(
        n: usize,
        threads: usize,
        world: &World,
        surface: impl FnOnce(&Setup, &Grid) -> SurfaceBlocks,
    ) -> Experiment {
        let grid = Grid::new(n);
        let setup = setup_of(world, &grid);
        let atm = Atmosphere::with_config(
            &grid,
            &setup,
            isotherm_sim::atmos::Config {
                core_n: Some(n),
                threads,
                // The manual timings set these.
                levels: std::env::var("LEVELS")
                    .ok()
                    .and_then(|v| v.parse().ok())
                    .unwrap_or(16),
                parallel_solve: std::env::var("PARALLEL_SOLVE").is_ok(),
                ..Default::default()
            },
        );
        let surface = surface(&setup, &grid);
        let dt = setup.dt;
        Experiment {
            grid,
            setup,
            atm,
            surface,
            slab: false,
            dt,
        }
    }

    /// Runs `days` model steps, with a callback after each.
    pub fn run(&mut self, steps: usize, mut each: impl FnMut(&mut Experiment, usize)) {
        for s in 0..steps {
            self.atm.step(&self.setup, &self.surface, self.dt);
            if self.slab {
                let ts = self.atm.means().ts_end.clone();
                for i in 0..self.grid.len() {
                    self.surface.ts[i * TILES + 1] = ts[i * TILES + 1];
                }
            }
            each(self, s);
        }
    }
}
