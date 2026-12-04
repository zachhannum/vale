//! What the model grid gives the atmosphere (`SurfaceBlocks`) and what the
//! atmosphere gives back (`CoreMeans`), per cell of the core grid, and the
//! two steps between the grids: the block means that go up ([`reduce`]) and
//! the spline that brings the means down to the model cells ([`Downscale`]).
//! PLAN 5.1 to 5.3.

#![allow(clippy::needless_range_loop)]

use crate::atmos::{BANDS, TILES, Tile};
use crate::grid::{Grid, Vector, dot, scale, sub};
use crate::model::saturation;
use crate::setup::{Setup, State};
use crate::spline::{Corners, SplineTable};
use crate::water::{self, WaterState};

/// The surface of each core cell for one model step: the block means of the
/// model cells, by tile (land, open water, ice). A field of a tile with no
/// share is not read.
#[derive(Clone, Debug, PartialEq)]
pub struct SurfaceBlocks {
    cells: usize,
    /// `[cell * TILES + tile]`.
    pub share: Vec<f64>,
    /// The temperature of the surface, in K.
    pub ts: Vec<f64>,
    /// The albedo of each band, `[(cell * TILES + tile) * BANDS + band]`.
    pub albedo: Vec<f64>,
    /// The wetness `β` of the evaporation.
    pub wetness: Vec<f64>,
    /// The natural logarithm of the roughness length, in ln m.
    pub ln_z0: Vec<f64>,
    /// The heat capacity of the surface, in J/(m² K).
    pub capacity: Vec<f64>,
    /// The conduction of the ice to `t_deep`, in W/(m² K), and that
    /// temperature, in K.
    pub ice_k: Vec<f64>,
    pub t_deep: Vec<f64>,
    /// The flux of the star at the top of each band, `[cell * BANDS + band]`,
    /// averaged over the model step, in W/m².
    pub insolation: Vec<f64>,
    /// The energy (J/m²) and the water (kg/m²) that the surface step of the
    /// last model step could not place, for the lowest level of the air.
    pub carry_e: Vec<f64>,
    pub carry_w: Vec<f64>,
}

impl SurfaceBlocks {
    /// A surface of open water at 288 K with no light, no carry.
    pub fn new(cells: usize) -> SurfaceBlocks {
        let tiles = cells * TILES;
        let mut b = SurfaceBlocks {
            cells,
            share: vec![0.0; tiles],
            ts: vec![288.0; tiles],
            albedo: vec![0.1; tiles * BANDS],
            wetness: vec![1.0; tiles],
            ln_z0: vec![(1e-3_f64).ln(); tiles],
            capacity: vec![1e6; tiles],
            ice_k: vec![0.0; tiles],
            t_deep: vec![288.0; tiles],
            insolation: vec![0.0; cells * BANDS],
            carry_e: vec![0.0; cells],
            carry_w: vec![0.0; cells],
        };
        for i in 0..cells {
            b.share[i * TILES + 1] = 1.0;
        }
        b
    }

    pub fn cells(&self) -> usize {
        self.cells
    }

    /// The bytes of the blocks of `cells` core cells.
    pub fn bytes(cells: usize) -> u64 {
        SurfaceBlocks::new(0).heap_bytes() + cells as u64 * Self::BYTES_PER_CELL
    }

    /// The f64 values of each core cell.
    const BYTES_PER_CELL: u64 = 8 * (TILES as u64 * (7 + BANDS as u64) + BANDS as u64 + 2);

    pub fn heap_bytes(&self) -> u64 {
        [
            &self.share,
            &self.ts,
            &self.albedo,
            &self.wetness,
            &self.ln_z0,
            &self.capacity,
            &self.ice_k,
            &self.t_deep,
            &self.insolation,
            &self.carry_e,
            &self.carry_w,
        ]
        .iter()
        .map(|v| v.capacity() as u64 * 8)
        .sum()
    }

    /// The tile `t` of cell `i` for the column physics.
    pub fn tile(&self, i: usize, t: usize) -> Tile {
        let j = i * TILES + t;
        Tile {
            share: self.share[j],
            t_s: self.ts[j],
            wetness: self.wetness[j],
            z0: self.ln_z0[j].exp(),
            albedo: [self.albedo[j * BANDS], self.albedo[j * BANDS + 1]],
            capacity: self.capacity[j],
            conductance: self.ice_k[j],
            t_deep: self.t_deep[j],
        }
    }

    /// True when the shares of each cell sum to 1 and the values are finite.
    pub fn is_valid(&self) -> bool {
        (0..self.cells).all(|i| {
            let s: f64 = self.share[i * TILES..(i + 1) * TILES].iter().sum();
            (s - 1.0).abs() < 1e-9
        }) && self.ts.iter().all(|t| t.is_finite() && *t > 0.0)
            && self.insolation.iter().all(|x| x.is_finite())
    }
}

/// The time means of one model step of the atmosphere, per core cell. The
/// fields with `TILES` values are `[cell * TILES + tile]`, the vectors are
/// 3D in the frame of the grid (tangent to the sphere), and the fluxes of a
/// tile are per m² of the tile.
#[derive(Clone, Debug, PartialEq)]
pub struct CoreMeans {
    cells: usize,
    /// The temperature (K), the relative humidity, and the mixing ratio of
    /// the lowest level.
    pub ta: Vec<f64>,
    pub rh: Vec<f64>,
    pub qa: Vec<f64>,
    /// The surface pressure (Pa) and the sea-level pressure (Pa) after
    /// Trenberth, Berry, and Buja (1993).
    pub ps: Vec<f64>,
    pub slp: Vec<f64>,
    /// `ρ C |V_a|` of each tile, in kg/(m² s).
    pub exchange: Vec<f64>,
    /// The speed of the lowest level, in m/s.
    pub speed: Vec<f64>,
    /// The wind at 10 m, `[cell * 3 + axis]`, in m/s.
    pub wind10: Vec<f64>,
    /// The stress of the air on the surface including the form drag, in
    /// N/m².
    pub stress: Vec<f64>,
    /// The weight of the lowest level in the temperature at 2 m of each
    /// tile: `T_2m = T_s + w (T_a − T_s)`.
    pub weight_2m: Vec<f64>,
    /// The rain, the convective part of it (kg/(m² s)), and the cloud cover.
    pub precip: Vec<f64>,
    pub precip_conv: Vec<f64>,
    pub cloud: Vec<f64>,
    /// The light that reaches the ground at the first pass and the
    /// reflection of the air, per band, `[cell * BANDS + band]`.
    pub sw_down: Vec<f64>,
    pub r_up: Vec<f64>,
    pub lw_down: Vec<f64>,
    /// The lapse rate of the lowest three levels, in K/km.
    pub lapse: Vec<f64>,
    /// The fluxes of each tile: sensible and latent heat from the surface,
    /// the net longwave and the conduction into it, in W/m², and the
    /// evaporation in kg/(m² s).
    pub sensible: Vec<f64>,
    pub latent: Vec<f64>,
    pub lw_net: Vec<f64>,
    pub conduction: Vec<f64>,
    pub evaporation: Vec<f64>,
    /// The temperature of each tile at the end of the step, in K.
    pub ts_end: Vec<f64>,
    /// The outgoing longwave, the shortwave that the air absorbs and the
    /// light that the column sends back, in W/m².
    pub olr: Vec<f64>,
    pub sw_air: Vec<f64>,
    pub sw_reflected: Vec<f64>,
    /// The longwave that the surface emitted and the held radiation did not
    /// take from the ground (W/m²), and the kinetic energy that the friction
    /// turned to heat.
    pub lw_mismatch: Vec<f64>,
    pub ke_heating: Vec<f64>,
    /// The height of the lowest level above the ground, in m, and its
    /// pressure, in Pa.
    pub height_a: Vec<f64>,
    pub pressure_a: Vec<f64>,
}

impl CoreMeans {
    pub fn new(cells: usize) -> CoreMeans {
        let c = || vec![0.0; cells];
        let t = || vec![0.0; cells * TILES];
        let b = || vec![0.0; cells * BANDS];
        CoreMeans {
            cells,
            ta: c(),
            rh: c(),
            qa: c(),
            ps: c(),
            slp: c(),
            exchange: t(),
            speed: c(),
            wind10: vec![0.0; cells * 3],
            stress: vec![0.0; cells * 3],
            weight_2m: t(),
            precip: c(),
            precip_conv: c(),
            cloud: c(),
            sw_down: b(),
            r_up: b(),
            lw_down: c(),
            lapse: c(),
            sensible: t(),
            latent: t(),
            lw_net: t(),
            conduction: t(),
            evaporation: t(),
            ts_end: t(),
            olr: c(),
            sw_air: c(),
            sw_reflected: c(),
            lw_mismatch: c(),
            ke_heating: c(),
            height_a: c(),
            pressure_a: c(),
        }
    }

    pub fn cells(&self) -> usize {
        self.cells
    }

    /// Sets the sums to 0, before the means of a step add up.
    pub fn clear(&mut self) {
        for v in self.fields_mut() {
            v.fill(0.0);
        }
    }

    pub fn is_finite(&self) -> bool {
        self.fields()
            .iter()
            .all(|v| v.iter().all(|x| x.is_finite()))
    }

    fn fields(&self) -> [&Vec<f64>; 30] {
        [
            &self.ta,
            &self.rh,
            &self.qa,
            &self.ps,
            &self.slp,
            &self.exchange,
            &self.speed,
            &self.wind10,
            &self.stress,
            &self.weight_2m,
            &self.precip,
            &self.precip_conv,
            &self.cloud,
            &self.sw_down,
            &self.r_up,
            &self.lw_down,
            &self.lapse,
            &self.sensible,
            &self.latent,
            &self.lw_net,
            &self.conduction,
            &self.evaporation,
            &self.ts_end,
            &self.olr,
            &self.sw_air,
            &self.sw_reflected,
            &self.lw_mismatch,
            &self.ke_heating,
            &self.height_a,
            &self.pressure_a,
        ]
    }

    fn fields_mut(&mut self) -> [&mut Vec<f64>; 30] {
        [
            &mut self.ta,
            &mut self.rh,
            &mut self.qa,
            &mut self.ps,
            &mut self.slp,
            &mut self.exchange,
            &mut self.speed,
            &mut self.wind10,
            &mut self.stress,
            &mut self.weight_2m,
            &mut self.precip,
            &mut self.precip_conv,
            &mut self.cloud,
            &mut self.sw_down,
            &mut self.r_up,
            &mut self.lw_down,
            &mut self.lapse,
            &mut self.sensible,
            &mut self.latent,
            &mut self.lw_net,
            &mut self.conduction,
            &mut self.evaporation,
            &mut self.ts_end,
            &mut self.olr,
            &mut self.sw_air,
            &mut self.sw_reflected,
            &mut self.lw_mismatch,
            &mut self.ke_heating,
            &mut self.height_a,
            &mut self.pressure_a,
        ]
    }

    pub fn heap_bytes(&self) -> u64 {
        self.fields().iter().map(|v| v.capacity() as u64 * 8).sum()
    }
}

/// The tiles of a model cell: land for a land cell; open water for a sea cell
/// without ice; floes with the open water between them, at the freezing
/// point, for a sea cell with ice.
pub fn cell_tiles(setup: &Setup, st: &State, moisture: &WaterState, i: usize) -> [Tile; TILES] {
    let p = &setup.params;
    let factor = setup.evaporation_factor;
    let mut tiles = [Tile::EMPTY; TILES];
    if setup.land[i] {
        let f = setup.cover(st, i);
        let snow = water::snow_under_canopy(p, moisture.canopy[i]);
        let vegetation = water::vegetation_cover(p, moisture.lai[i]);
        let bare = p.roughness_bare_m * (1.0 - vegetation) + p.roughness_forest_m * vegetation;
        tiles[0] = Tile {
            share: 1.0,
            t_s: st.ground[i],
            wetness: water::wetness(p, moisture.soil[i]) * factor,
            z0: bare * (1.0 - f) + p.roughness_snow_m * f,
            albedo: std::array::from_fn(|b| p.albedo_land[b] * (1.0 - f) + snow[b] * f),
            capacity: p.land_capacity,
            conductance: 0.0,
            t_deep: st.ground[i],
        };
        return tiles;
    }
    let open = Tile {
        share: 1.0,
        t_s: st.temperature[i],
        wetness: factor,
        z0: p.roughness_sea_m,
        albedo: p.albedo_sea,
        capacity: p.ocean_capacity,
        conductance: 0.0,
        t_deep: st.temperature[i],
    };
    if st.ice[i] <= 0.0 {
        tiles[1] = open;
        return tiles;
    }
    let a = st.ice_fraction[i];
    let s = setup.snow_on_ice(st, i);
    tiles[1] = Tile {
        share: 1.0 - a,
        t_s: p.freezing_k,
        t_deep: p.freezing_k,
        ..open
    };
    tiles[2] = Tile {
        share: a,
        t_s: st.ground[i].min(p.melting_k),
        wetness: factor,
        z0: p.roughness_ice_m,
        albedo: std::array::from_fn(|b| p.albedo_ice[b] * (1.0 - s) + p.albedo_snow[b] * s),
        capacity: 0.0,
        conductance: setup.floe_conductance(st, i),
        t_deep: p.freezing_k,
    };
    tiles
}

/// The core cell of each model cell.
pub fn block_of(model: &Grid, core: &Grid) -> Vec<u32> {
    let ratio = model.n() / core.n();
    (0..model.len())
        .map(|i| {
            let (f, x, y) = model.face_xy(i);
            core.index(f, x / ratio, y / ratio) as u32
        })
        .collect()
}

/// The block means of the surface of the model cells for the atmosphere,
/// area-weighted by tile, and the insolation of the step, `sun` in W/m² of
/// each model cell. The carry is not touched. PLAN 5.1.
#[allow(clippy::too_many_arguments)]
pub fn reduce(
    model: &Grid,
    core: &Grid,
    block: &[u32],
    setup: &Setup,
    st: &State,
    moisture: &WaterState,
    sun: &[f64],
    out: &mut SurfaceBlocks,
) {
    let cells = core.len();
    assert_eq!(out.cells(), cells);
    let n = cells * TILES;
    let mut share = vec![0.0; n];
    let mut ts = vec![0.0; n];
    let mut albedo = vec![0.0; n * BANDS];
    let mut wetness = vec![0.0; n];
    let mut ln_z0 = vec![0.0; n];
    let mut capacity = vec![0.0; n];
    let mut ice_k = vec![0.0; n];
    let mut t_deep = vec![0.0; n];
    let mut insolation = vec![0.0; cells * BANDS];
    let mut area = vec![0.0; cells];
    for i in 0..model.len() {
        let c = block[i] as usize;
        let a = model.area(i);
        area[c] += a;
        let visible = setup.visible;
        insolation[c * BANDS] += a * sun[i] * visible;
        insolation[c * BANDS + 1] += a * sun[i] * (1.0 - visible);
        let tiles = cell_tiles(setup, st, moisture, i);
        for (t, tile) in tiles.iter().enumerate() {
            if tile.share <= 0.0 {
                continue;
            }
            let w = a * tile.share;
            let j = c * TILES + t;
            share[j] += w;
            ts[j] += w * tile.t_s;
            for b in 0..BANDS {
                albedo[j * BANDS + b] += w * tile.albedo[b];
            }
            wetness[j] += w * tile.wetness;
            ln_z0[j] += w * tile.z0.ln();
            capacity[j] += w * tile.capacity;
            ice_k[j] += w * tile.conductance;
            t_deep[j] += w * tile.t_deep;
        }
    }
    for c in 0..cells {
        for t in 0..TILES {
            let j = c * TILES + t;
            let w = share[j];
            if w <= 0.0 {
                out.share[j] = 0.0;
                continue;
            }
            out.share[j] = w / area[c];
            out.ts[j] = ts[j] / w;
            for b in 0..BANDS {
                out.albedo[j * BANDS + b] = albedo[j * BANDS + b] / w;
            }
            out.wetness[j] = wetness[j] / w;
            out.ln_z0[j] = ln_z0[j] / w;
            out.capacity[j] = capacity[j] / w;
            out.ice_k[j] = ice_k[j] / w;
            out.t_deep[j] = t_deep[j] / w;
        }
        for b in 0..BANDS {
            out.insolation[c * BANDS + b] = insolation[c * BANDS + b] / area[c];
        }
    }
}

/// The first cell and the four weights of a column or a row of model cells.
pub type SplineAxis = (i32, [f32; 4]);

/// The weight of the corners of the kind of a place above which they alone
/// give its value, as in `fine.rs`.
const OWN_KIND: f64 = 0.05;

/// The fields of the model cells that [`Downscale::apply`] fills, one value
/// for each model cell.
#[derive(Clone, Debug, Default)]
pub struct CellAir {
    /// The temperature of the lowest level at the height of the cell, in K,
    /// and the temperature that has the same dry static energy at the ground
    /// (`T_a + g z_a / c_p`).
    pub ta: Vec<f64>,
    pub t_ref: Vec<f64>,
    /// The mixing ratio and the relative humidity of the lowest level.
    pub qa: Vec<f64>,
    pub rh: Vec<f64>,
    /// The surface pressure of the cell, in Pa.
    pub ps: Vec<f64>,
    /// The downward longwave at the ground, in W/m².
    pub lw_dn: Vec<f64>,
    /// The light that reaches the ground at the first pass, and the
    /// reflection of the air, per band.
    pub sw_dn: Vec<[f64; BANDS]>,
    pub r_up: Vec<[f64; BANDS]>,
    /// The sea-level pressure, in Pa, and the cloud cover.
    pub slp: Vec<f64>,
    pub cloud: Vec<f64>,
    /// The rain of the cell, in kg/(m² s), with the exact global total.
    pub precip: Vec<f64>,
    /// `ρ C |V_a|` and the weight of the lowest level in the temperature at
    /// 2 m, of each tile.
    pub exchange: Vec<[f64; TILES]>,
    pub weight_2m: Vec<[f64; TILES]>,
    /// The wind at 10 m and the stress, as tangent vectors, in m/s and N/m².
    pub wind: Vec<Vector>,
    pub stress: Vec<Vector>,
}

impl CellAir {
    pub fn new(cells: usize) -> CellAir {
        let z = || vec![0.0; cells];
        CellAir {
            ta: z(),
            t_ref: z(),
            qa: z(),
            rh: z(),
            ps: z(),
            lw_dn: z(),
            sw_dn: vec![[0.0; BANDS]; cells],
            r_up: vec![[0.0; BANDS]; cells],
            slp: z(),
            cloud: z(),
            precip: z(),
            exchange: vec![[0.0; TILES]; cells],
            weight_2m: vec![[0.0; TILES]; cells],
            wind: vec![[0.0; 3]; cells],
            stress: vec![[0.0; 3]; cells],
        }
    }

    pub fn cells(&self) -> usize {
        self.ta.len()
    }

    /// The f64 values of each cell.
    pub const F64_PER_CELL: usize = 9 + 2 * BANDS + 2 * TILES + 6;

    pub fn heap_bytes(&self) -> u64 {
        let f = [
            &self.ta,
            &self.t_ref,
            &self.qa,
            &self.rh,
            &self.ps,
            &self.lw_dn,
            &self.slp,
            &self.cloud,
            &self.precip,
        ]
        .iter()
        .map(|v| v.capacity() * 8)
        .sum::<usize>();
        (f + self.sw_dn.capacity() * 8 * BANDS
            + self.r_up.capacity() * 8 * BANDS
            + self.exchange.capacity() * 8 * TILES
            + self.weight_2m.capacity() * 8 * TILES
            + self.wind.capacity() * 24
            + self.stress.capacity() * 24) as u64
    }
}

/// The spline from the core grid to the model cells (PLAN 5.3).
#[derive(Clone, Debug)]
pub struct Downscale {
    table: SplineTable,
    block: Vec<u32>,
    /// The mean height of each core cell, in m.
    core_height: Vec<f64>,
    block_area: Vec<f64>,
}

impl Downscale {
    pub fn new(model: &Grid, core: &Grid, setup: &Setup) -> Downscale {
        let block = block_of(model, core);
        let mut block_area = vec![0.0; core.len()];
        let mut sum = vec![0.0; core.len()];
        for i in 0..model.len() {
            let c = block[i] as usize;
            block_area[c] += model.area(i);
            sum[c] += model.area(i) * setup.height_m[i];
        }
        let core_height = sum.iter().zip(&block_area).map(|(s, a)| s / a).collect();
        Downscale {
            table: SplineTable::new(core, model.n()),
            block,
            core_height,
            block_area,
        }
    }

    pub fn block(&self) -> &[u32] {
        &self.block
    }

    /// The mean height of each core cell, in m.
    pub fn core_height(&self) -> &[f64] {
        &self.core_height
    }

    /// The area of each core cell as the sum of the areas of its model cells.
    pub fn block_area(&self) -> &[f64] {
        &self.block_area
    }

    /// The tables of the spline: the width of the table of cells of a face,
    /// the cells of all faces with the margin, and the first cell and the
    /// four weights of each column or row of model cells.
    pub fn spline_tables(&self) -> (usize, &[u32], &[SplineAxis]) {
        (self.table.width(), self.table.cells(), self.table.axes())
    }

    pub fn heap_bytes(&self) -> u64 {
        self.table.heap_bytes()
            + (self.block.capacity() * 4
                + (self.core_height.capacity() + self.block_area.capacity()) * 8)
                as u64
    }

    /// The bytes of the spline from the core grid of `core` cells along a
    /// face to the model grid of `n`.
    pub fn bytes(n: usize, core: usize) -> u64 {
        SplineTable::cells_bytes(core)
            + SplineTable::axis_bytes(n)
            + (6 * n * n * 4 + 2 * 6 * core * core * 8) as u64
    }

    /// Fills `out` from the means of the core, with the lapse-rate
    /// adjustment of the temperature to the height of each cell, relative
    /// humidity for the humidity, and the rain rescaled so that it has the
    /// water of the core.
    pub fn apply(
        &self,
        model: &Grid,
        setup: &Setup,
        blocks: &SurfaceBlocks,
        means: &CoreMeans,
        out: &mut CellAir,
    ) {
        let cells = means.cells();
        let g_over_cp = setup.gravity / setup.params.cp;
        let land_core: Vec<bool> = (0..cells).map(|c| blocks.share[c * TILES] >= 0.5).collect();
        // The reduction of the lowest level to sea level.
        let t_sl: Vec<f64> = (0..cells)
            .map(|c| {
                means.ta[c] + means.lapse[c] * 1e-3 * (self.core_height[c] + means.height_a[c])
            })
            .collect();
        let p_ratio: Vec<f64> = (0..cells)
            .map(|c| means.pressure_a[c] / means.ps[c])
            .collect();
        let lapse = setup.params.lapse(setup.gravity);
        let _ = lapse;
        let n = model.n();
        for i in 0..model.len() {
            let (f, x, y) = model.face_xy(i);
            let corners = self.table.corners(f, x, y);
            let land = setup.land[i];
            let mean = |v: &[f64]| kind_mean(&corners, &land_core, land, |c| v[c]);
            let z_a = mean(&means.height_a);
            let gamma = mean(&means.lapse) * 1e-3;
            let sea_level = mean(&t_sl);
            let ta = sea_level - gamma * (setup.height_m[i] + z_a);
            let ta_raw = mean(&means.ta);
            out.ta[i] = ta;
            out.t_ref[i] = ta + g_over_cp * z_a;
            let ps = setup.atmosphere.surface_pressure_pa * setup.air_mass[i];
            out.ps[i] = ps;
            let p_a = ps * mean(&p_ratio);
            let rh = mean(&means.rh).max(0.0);
            out.rh[i] = rh;
            out.qa[i] = rh * saturation(ta, p_a).0;
            out.lw_dn[i] = mean(&means.lw_down) * (ta / ta_raw).powi(4);
            for b in 0..BANDS {
                out.sw_dn[i][b] = mean_band(&corners, &land_core, land, &means.sw_down, b).max(0.0);
                out.r_up[i][b] = mean_band(&corners, &land_core, land, &means.r_up, b);
            }
            out.slp[i] = mean(&means.slp);
            out.cloud[i] = mean(&means.cloud).clamp(0.0, 1.0);
            let c0 = self.block[i] as usize;
            for t in 0..TILES {
                let (ex, w2) = tile_means(&corners, blocks, means, t, c0);
                out.exchange[i][t] = ex;
                out.weight_2m[i][t] = w2;
            }
            let centre = model.center(i);
            let tangent = |v: Vector| sub(v, scale(centre, dot(v, centre)));
            let vector = |field: &[f64]| -> Vector {
                tangent(std::array::from_fn(|a| {
                    kind_mean(&corners, &land_core, land, |c| field[3 * c + a])
                }))
            };
            out.wind[i] = vector(&means.wind10);
            out.stress[i] = vector(&means.stress);
        }
        let _ = n;
        self.rain(model, setup, &land_core, means, &mut out.precip);
    }

    /// The rain of the model cells, with the water of the core and no steps
    /// at the edges of the blocks. The spline of the coefficients of the
    /// core cells gives the rain, at least 0. The coefficients start at the
    /// rain of the core, and each of [`RAIN_PASSES`] passes adds to the
    /// coefficient of a core cell the rain of the core less the mean rain of
    /// its block. One global factor then makes the total exact.
    fn rain(
        &self,
        model: &Grid,
        setup: &Setup,
        land_core: &[bool],
        means: &CoreMeans,
        precip: &mut [f64],
    ) {
        let cells = means.cells();
        let target: Vec<f64> = means.precip.iter().map(|p| p.max(0.0)).collect();
        let fill = |coef: &[f64], precip: &mut [f64]| {
            for (i, p) in precip.iter_mut().enumerate() {
                let (f, x, y) = model.face_xy(i);
                let corners = self.table.corners(f, x, y);
                *p = kind_mean(&corners, land_core, setup.land[i], |c| coef[c]).max(0.0);
            }
        };
        let mut coef = target.clone();
        let mut water = vec![0.0; cells];
        for _ in 0..RAIN_PASSES {
            fill(&coef, precip);
            water.iter_mut().for_each(|w| *w = 0.0);
            for (i, p) in precip.iter().enumerate() {
                water[self.block[i] as usize] += p * model.area(i);
            }
            for c in 0..cells {
                coef[c] += target[c] - water[c] / self.block_area[c];
            }
        }
        fill(&coef, precip);
        let total: f64 = precip
            .iter()
            .enumerate()
            .map(|(i, p)| p * model.area(i))
            .sum();
        let all: f64 = (0..cells).map(|c| target[c] * self.block_area[c]).sum();
        if total > 0.0 {
            let scale = all / total;
            precip.iter_mut().for_each(|p| *p *= scale);
        } else {
            for (i, p) in precip.iter_mut().enumerate() {
                *p = target[self.block[i] as usize];
            }
        }
    }
}

/// The passes of the coefficients of the rain of the core cells.
pub const RAIN_PASSES: usize = 8;

/// The weighted mean of `v` over the corners of the kind `land`: the cells
/// of the other kind add only where the cells of the kind have too little
/// weight. The weights are those of the spline.
fn kind_mean(corners: &Corners, land_core: &[bool], land: bool, v: impl Fn(usize) -> f64) -> f64 {
    let (mut land_sum, mut land_weight, mut all, mut total) = (0.0, 0.0, 0.0, 0.0);
    for &(c, w) in corners {
        let w = f64::from(w);
        let x = w * v(c);
        if land_core[c] {
            land_sum += x;
            land_weight += w;
        }
        all += x;
        total += w;
    }
    let (own, weight) = if land {
        (land_sum, land_weight)
    } else {
        (all - land_sum, total - land_weight)
    };
    let everything = all / total;
    if weight >= OWN_KIND * total {
        return own / weight;
    }
    let share = weight.max(0.0) / (OWN_KIND * total);
    if share > 0.0 {
        share * own / weight + (1.0 - share) * everything
    } else {
        everything
    }
}

fn mean_band(corners: &Corners, land_core: &[bool], land: bool, v: &[f64], b: usize) -> f64 {
    kind_mean(corners, land_core, land, |c| v[c * BANDS + b])
}

/// The exchange and the weight at 2 m of the tile `t` at a place: the mean
/// over the corners that have the tile, weighted by their share of it. A
/// place with no corner that has the tile takes the mean over the tiles of
/// its own core cell `c0`.
fn tile_means(
    corners: &Corners,
    blocks: &SurfaceBlocks,
    means: &CoreMeans,
    t: usize,
    c0: usize,
) -> (f64, f64) {
    let (mut w_sum, mut ex, mut w2) = (0.0, 0.0, 0.0);
    for &(c, w) in corners {
        let s = f64::from(w) * blocks.share[c * TILES + t];
        w_sum += s;
        ex += s * means.exchange[c * TILES + t];
        w2 += s * means.weight_2m[c * TILES + t];
    }
    if w_sum > 1e-6 {
        return (ex / w_sum, w2 / w_sum);
    }
    let (mut ex, mut w2) = (0.0, 0.0);
    for k in 0..TILES {
        let s = blocks.share[c0 * TILES + k];
        ex += s * means.exchange[c0 * TILES + k];
        w2 += s * means.weight_2m[c0 * TILES + k];
    }
    (ex, w2)
}
