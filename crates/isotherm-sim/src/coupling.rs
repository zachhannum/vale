//! What the model grid gives the atmosphere (`SurfaceBlocks`) and what the
//! atmosphere gives back (`CoreMeans`), per cell of the core grid. PLAN 5.1
//! and 5.2.

use crate::atmos::{BANDS, TILES, Tile};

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

    fn fields(&self) -> [&Vec<f64>; 28] {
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
        ]
    }

    fn fields_mut(&mut self) -> [&mut Vec<f64>; 28] {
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
        ]
    }

    pub fn heap_bytes(&self) -> u64 {
        self.fields().iter().map(|v| v.capacity() as u64 * 8).sum()
    }
}
