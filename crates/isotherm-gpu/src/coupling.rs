//! The coupling of the model grid and the core grid on the GPU, in f32, as
//! `isotherm_sim::coupling`: the block means of the surface that go up to the
//! column physics, the time means of the core, the spline that brings the
//! means down to the model cells, and the carry of the energy and the water of
//! each block. The kernels are in `shaders/coupling.wgsl`.
//!
//! The buffers of the model cells are the state of the surface in the layout
//! of the GPU model (8 values of each cell, and 4 of the water). The buffers
//! of the core cells are the blocks, the means, and the physics buffers of
//! `GpuPhysics`.

#![allow(clippy::needless_range_loop)]

use std::collections::HashMap;

use isotherm_sim::atmos::{BANDS, TILES};
use isotherm_sim::coupling::{CellAir, CoreMeans, Downscale, RAIN_PASSES, SurfaceBlocks};
use isotherm_sim::setup::{Setup, State};
use isotherm_sim::water::WaterState;
use isotherm_sim::{Grid, Vector};

use crate::device::Gpu;
use crate::physics::GpuPhysics;

const SRC: &str = include_str!("shaders/coupling.wgsl");

/// The fields of the means of a core cell, `[field * cells + cell]`. A field
/// of a tile or a band is the first of its values, the next ones follow.
pub mod mean {
    pub const TA: usize = 0;
    pub const RH: usize = 1;
    pub const QA: usize = 2;
    pub const PS: usize = 3;
    pub const SLP: usize = 4;
    pub const SPEED: usize = 5;
    pub const WIND10: usize = 6;
    pub const STRESS: usize = 9;
    pub const EXCHANGE: usize = 12;
    pub const WEIGHT_2M: usize = 15;
    pub const PRECIP: usize = 18;
    pub const PRECIP_CONV: usize = 19;
    pub const CLOUD: usize = 20;
    pub const SW_DOWN: usize = 21;
    pub const R_UP: usize = 23;
    pub const LW_DOWN: usize = 25;
    pub const LAPSE: usize = 26;
    pub const SENSIBLE: usize = 27;
    pub const LATENT: usize = 30;
    pub const LW_NET: usize = 33;
    pub const CONDUCTION: usize = 36;
    pub const EVAPORATION: usize = 39;
    pub const TS_END: usize = 42;
    pub const OLR: usize = 45;
    pub const SW_AIR: usize = 46;
    pub const SW_REFLECTED: usize = 47;
    pub const LW_MISMATCH: usize = 48;
    pub const KE_HEATING: usize = 49;
    pub const HEIGHT_A: usize = 50;
    pub const PRESSURE_A: usize = 51;
    pub const COUNT: usize = 52;
}

/// The fields of the air of a model cell, `[field * cells + cell]`.
pub mod cell {
    pub const TA: usize = 0;
    pub const T_REF: usize = 1;
    pub const QA: usize = 2;
    pub const RH: usize = 3;
    pub const PS: usize = 4;
    pub const LW_DN: usize = 5;
    pub const SW_DN: usize = 6;
    pub const R_UP: usize = 8;
    pub const SLP: usize = 10;
    pub const CLOUD: usize = 11;
    pub const PRECIP: usize = 12;
    pub const EXCHANGE: usize = 13;
    pub const WEIGHT_2M: usize = 16;
    pub const WIND: usize = 19;
    pub const STRESS: usize = 22;
    pub const COUNT: usize = 25;
}

/// The values of a block, `[cell * BLOCK + ...]`.
pub mod block {
    pub const SHARE: usize = 0;
    pub const TS: usize = 3;
    pub const ALBEDO: usize = 6;
    pub const WETNESS: usize = 12;
    pub const LN_Z0: usize = 15;
    pub const CAPACITY: usize = 18;
    pub const ICE_K: usize = 21;
    pub const T_DEEP: usize = 24;
    pub const INSOLATION: usize = 27;
    pub const CARRY_E: usize = 29;
    pub const CARRY_W: usize = 30;
    pub const AREA: usize = 31;
    pub const STRIDE: usize = 32;
}

/// The values of a model cell in the terrain buffer.
const TERRAIN_STRIDE: usize = 12;

/// The buffers of the surface of the model cells: 8 values of each cell
/// (the temperature of the sea, the ground, the ice, its share, and the
/// snow of 4 bands), 4 of the water (the humidity, the soil, the leaf area,
/// the canopy), and the insolation in W/m².
#[derive(Clone)]
pub struct SurfaceBuffers {
    pub state: wgpu::Buffer,
    pub water: wgpu::Buffer,
    pub sun: wgpu::Buffer,
}

/// The stages that give the rain of the model cells the water of the core,
/// after `downscale`, with the passes of `isotherm_sim::coupling::RAIN_PASSES`.
pub const RAIN: [&str; 21] = [
    "precip_init",
    "precip_fill",
    "precip_update",
    "precip_fill",
    "precip_update",
    "precip_fill",
    "precip_update",
    "precip_fill",
    "precip_update",
    "precip_fill",
    "precip_update",
    "precip_fill",
    "precip_update",
    "precip_fill",
    "precip_update",
    "precip_fill",
    "precip_update",
    "precip_fill",
    "precip_blocks",
    "precip_total",
    "precip_finish",
];
const _: () = assert!(RAIN.len() == 5 + 2 * RAIN_PASSES);

struct Kernel {
    pipeline: wgpu::ComputePipeline,
    group: wgpu::BindGroup,
    /// The threads of the kernel: one for each model cell, one for each core
    /// cell, or one.
    threads: usize,
}

/// The coupling of a model grid of `n` cells to a core grid.
pub struct GpuCoupling {
    gpu: Gpu,
    mn: usize,
    nc: usize,
    nm: usize,
    ratio: usize,
    levels: usize,
    params: wgpu::Buffer,
    bufs: HashMap<&'static str, wgpu::Buffer>,
    kernels: HashMap<String, Kernel>,
}

fn bytes<T: bytemuck::Pod>(v: &[T]) -> &[u8] {
    bytemuck::cast_slice(v)
}

fn f(x: f64) -> u32 {
    (x as f32).to_bits()
}

/// Calls `$m!` with the fields of the means and their first index and number
/// of values in a core cell, with the kind of reference `$r`.
macro_rules! mean_layout {
    ($m:expr; $($r:tt)+) => {
        [
            ($($r)+ $m.ta, mean::TA, 1usize),
            ($($r)+ $m.rh, mean::RH, 1),
            ($($r)+ $m.qa, mean::QA, 1),
            ($($r)+ $m.ps, mean::PS, 1),
            ($($r)+ $m.slp, mean::SLP, 1),
            ($($r)+ $m.speed, mean::SPEED, 1),
            ($($r)+ $m.wind10, mean::WIND10, 3),
            ($($r)+ $m.stress, mean::STRESS, 3),
            ($($r)+ $m.exchange, mean::EXCHANGE, 3),
            ($($r)+ $m.weight_2m, mean::WEIGHT_2M, 3),
            ($($r)+ $m.precip, mean::PRECIP, 1),
            ($($r)+ $m.precip_conv, mean::PRECIP_CONV, 1),
            ($($r)+ $m.cloud, mean::CLOUD, 1),
            ($($r)+ $m.sw_down, mean::SW_DOWN, 2),
            ($($r)+ $m.r_up, mean::R_UP, 2),
            ($($r)+ $m.lw_down, mean::LW_DOWN, 1),
            ($($r)+ $m.lapse, mean::LAPSE, 1),
            ($($r)+ $m.sensible, mean::SENSIBLE, 3),
            ($($r)+ $m.latent, mean::LATENT, 3),
            ($($r)+ $m.lw_net, mean::LW_NET, 3),
            ($($r)+ $m.conduction, mean::CONDUCTION, 3),
            ($($r)+ $m.evaporation, mean::EVAPORATION, 3),
            ($($r)+ $m.ts_end, mean::TS_END, 3),
            ($($r)+ $m.olr, mean::OLR, 1),
            ($($r)+ $m.sw_air, mean::SW_AIR, 1),
            ($($r)+ $m.sw_reflected, mean::SW_REFLECTED, 1),
            ($($r)+ $m.lw_mismatch, mean::LW_MISMATCH, 1),
            ($($r)+ $m.ke_heating, mean::KE_HEATING, 1),
            ($($r)+ $m.height_a, mean::HEIGHT_A, 1),
            ($($r)+ $m.pressure_a, mean::PRESSURE_A, 1),
        ]
    };
}

impl GpuCoupling {
    /// The coupling of the model grid `model` to the core grid `core`, with the
    /// column physics `phys` (of the cells of the core). The surface of the
    /// model cells is in `surface`, or in buffers that the coupling makes
    /// (see `upload_surface`).
    pub fn new(
        gpu: &Gpu,
        model: &Grid,
        core: &Grid,
        setup: &Setup,
        downscale: &Downscale,
        phys: &GpuPhysics,
        surface: Option<SurfaceBuffers>,
    ) -> Result<GpuCoupling, String> {
        let (mn, cn) = (model.n(), core.n());
        if cn == 0 || !mn.is_multiple_of(cn) {
            return Err(format!("The core grid {cn} does not divide the grid {mn}"));
        }
        let (nm, nc) = (model.len(), core.len());
        if phys.columns() != nc {
            return Err("The physics has the columns of another core grid".into());
        }
        let ratio = mn / cn;
        let levels = phys.levels();
        let mut bufs: HashMap<&'static str, wgpu::Buffer> = HashMap::new();
        let surface = surface.unwrap_or_else(|| SurfaceBuffers {
            state: gpu.zeros("coupling state", (nm * 8 * 4) as u64),
            water: gpu.zeros("coupling water", (nm * 4 * 4) as u64),
            sun: gpu.zeros("coupling sun", (nm * 4) as u64),
        });
        bufs.insert("mstate", surface.state);
        bufs.insert("mwater", surface.water);
        bufs.insert("msun", surface.sun);

        let mean_area = 4.0 * std::f64::consts::PI / nm as f64;
        let mut terrain = vec![0f32; nm * TERRAIN_STRIDE];
        for i in 0..nm {
            let t = &mut terrain[i * TERRAIN_STRIDE..(i + 1) * TERRAIN_STRIDE];
            t[0] = f32::from(u8::from(setup.land[i]));
            for k in 0..4 {
                t[1 + k] = setup.band_relief_m[i][k] as f32;
            }
            t[5] = setup.height_m[i] as f32;
            t[6] = (model.area(i) / mean_area) as f32;
            t[7] = setup.air_mass[i] as f32;
            let c = model.center(i);
            for a in 0..3 {
                t[8 + a] = c[a] as f32;
            }
        }
        bufs.insert("mterr", gpu.storage("coupling terrain", bytes(&terrain)));
        let size = |count: usize| (count * 4) as u64;
        bufs.insert(
            "blk",
            gpu.zeros("coupling blocks", size(nc * block::STRIDE)),
        );
        bufs.insert("means", gpu.zeros("coupling means", size(nc * mean::COUNT)));
        bufs.insert("air", gpu.zeros("coupling air", size(nm * cell::COUNT)));
        let height: Vec<f32> = downscale.core_height().iter().map(|&h| h as f32).collect();
        bufs.insert("cheight", gpu.storage("coupling height", bytes(&height)));
        let (_, cells, axes) = downscale.spline_tables();
        bufs.insert("sp_cells", gpu.storage("spline cells", bytes(cells)));
        let ai: Vec<i32> = axes.iter().map(|a| a.0).collect();
        let aw: Vec<[f32; 4]> = axes.iter().map(|a| a.1).collect();
        bufs.insert("sp_ai", gpu.storage("spline axis", bytes(&ai)));
        bufs.insert("sp_w", gpu.storage("spline weights", bytes(&aw)));
        bufs.insert("cflux", gpu.zeros("coupling flux", size(nm)));
        bufs.insert("cevap", gpu.zeros("coupling evaporation", size(nm)));
        bufs.insert("prain", gpu.zeros("coupling rain", size(3 * nc + 1)));
        for name in ["outp", "tiles", "ps", "cin", "scr"] {
            bufs.insert(name, phys.buffer(name).clone());
        }

        let p = &setup.params;
        let consts = [
            f(setup.visible),
            f(p.freezing_k),
            f(p.melting_k),
            f(p.snow_density),
            f(p.snow_cover_m),
            f(p.ice_conductivity),
            f(p.snow_conductivity),
            f(p.min_ice_m),
            f(p.wet_share),
            f(p.field_capacity_kg),
            f(p.light_extinction),
            f(setup.evaporation_factor),
            f(p.roughness_bare_m),
            f(p.roughness_forest_m),
            f(p.roughness_snow_m),
            f(p.roughness_sea_m),
            f(p.roughness_ice_m),
            f(p.land_capacity),
            f(p.ocean_capacity),
            f(p.albedo_land[0]),
            f(p.albedo_land[1]),
            f(p.albedo_snow[0]),
            f(p.albedo_snow[1]),
            f(p.albedo_canopy[0]),
            f(p.albedo_canopy[1]),
            f(p.albedo_sea[0]),
            f(p.albedo_sea[1]),
            f(p.albedo_ice[0]),
            f(p.albedo_ice[1]),
            f(setup.gravity / p.cp),
            f(setup.atmosphere.surface_pressure_pa),
            f(0.05),
            f(p.albedo_melt_ice[0]),
            f(p.albedo_melt_ice[1]),
            f(p.albedo_melt_snow[0]),
            f(p.albedo_melt_snow[1]),
        ];
        let consts = gpu.uniform("coupling constants", bytes(&consts));
        let words = [
            mn as u32,
            cn as u32,
            ratio as u32,
            nc as u32,
            nm as u32,
            levels as u32,
            (levels + 1) as u32,
            0,
            f(1800.0),
            f(1.0),
            f(phys.constants().g),
            0,
        ];
        let params = gpu.uniform("coupling params", bytes(&words));

        let module = naga::front::wgsl::parse_str(SRC).map_err(|e| {
            format!(
                "The coupling shader does not parse: {}",
                e.emit_to_string(SRC)
            )
        })?;
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .map_err(|e| {
            format!(
                "The coupling shader is not valid: {}",
                e.emit_to_string(SRC)
            )
        })?;
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("isotherm coupling"),
                source: wgpu::ShaderSource::Wgsl(SRC.into()),
            });
        let mut kernels = HashMap::new();
        for (idx, ep) in module.entry_points.iter().enumerate() {
            let pipeline = gpu
                .device
                .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(&ep.name),
                    layout: None,
                    module: &shader,
                    entry_point: Some(&ep.name),
                    compilation_options: Default::default(),
                    cache: None,
                });
            let fi = info.get_entry_point(idx);
            let mut entries = Vec::new();
            for (handle, var) in module.global_variables.iter() {
                let Some(b) = &var.binding else { continue };
                if fi[handle].is_empty() {
                    continue;
                }
                let name = var.name.clone().unwrap_or_default();
                let resource = match name.as_str() {
                    "P" => params.as_entire_binding(),
                    "C" => consts.as_entire_binding(),
                    other => bufs
                        .get(other)
                        .ok_or_else(|| format!("The coupling has no buffer {other}"))?
                        .as_entire_binding(),
                };
                entries.push(wgpu::BindGroupEntry {
                    binding: b.binding,
                    resource,
                });
            }
            let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&ep.name),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            });
            kernels.insert(
                ep.name.clone(),
                Kernel {
                    pipeline,
                    group,
                    threads: match ep.name.as_str() {
                        "downscale" | "precip_fill" | "precip_finish" => nm,
                        "precip_total" => 1,
                        _ => nc,
                    },
                },
            );
        }
        Ok(GpuCoupling {
            gpu: gpu.clone(),
            mn,
            nc,
            nm,
            ratio,
            levels,
            params,
            bufs,
            kernels,
        })
    }

    pub fn core_cells(&self) -> usize {
        self.nc
    }

    pub fn model_cells(&self) -> usize {
        self.nm
    }

    pub fn ratio(&self) -> usize {
        self.ratio
    }

    pub fn levels(&self) -> usize {
        self.levels
    }

    pub fn face_size(&self) -> usize {
        self.mn
    }

    /// A buffer of the coupling, by the name of its binding.
    pub fn buffer(&self, name: &str) -> &wgpu::Buffer {
        &self.bufs[name]
    }

    /// Sets the length `dt` of the model step in s, and the weight of the
    /// next call of `means_add` in the means of the step (the length of the
    /// block over `dt`).
    pub fn set_step(&self, dt: f64, weight: f64) {
        self.gpu
            .queue
            .write_buffer(&self.params, 32, bytes(&[f(dt), f(weight)]));
    }

    /// Writes the surface of the model cells and the insolation `sun` in
    /// W/m² of each cell, in the layout of the GPU model.
    pub fn upload_surface(&self, st: &State, water: &WaterState, sun: &[f64]) {
        let n = self.nm;
        let mut s = Vec::with_capacity(n * 8);
        let mut w = Vec::with_capacity(n * 4);
        for i in 0..n {
            s.extend(
                [
                    st.temperature[i],
                    st.ground[i],
                    st.ice[i],
                    st.ice_fraction[i],
                ]
                .map(|x| x as f32),
            );
            s.extend(st.snow[i * 4..i * 4 + 4].iter().map(|&x| x as f32));
            w.extend(
                [
                    water.humidity[i],
                    water.soil[i],
                    water.lai[i],
                    water.canopy[i],
                ]
                .map(|x| x as f32),
            );
        }
        let sun: Vec<f32> = sun.iter().map(|&x| x as f32).collect();
        let q = &self.gpu.queue;
        q.write_buffer(&self.bufs["mstate"], 0, bytes(&s));
        q.write_buffer(&self.bufs["mwater"], 0, bytes(&w));
        q.write_buffer(&self.bufs["msun"], 0, bytes(&sun));
    }

    /// Writes the insolation of each model cell, in W/m².
    pub fn set_sun(&self, sun: &[f64]) {
        let sun: Vec<f32> = sun.iter().map(|&x| x as f32).collect();
        self.gpu
            .queue
            .write_buffer(&self.bufs["msun"], 0, bytes(&sun));
    }

    /// Writes the flux into the air (W/m², with the heat of the snowfall) and
    /// the evaporation (kg/(m² s)) of each model cell, for the carry.
    pub fn set_cell_fluxes(&self, flux: &[f64], evaporation: &[f64]) {
        let a: Vec<f32> = flux.iter().map(|&x| x as f32).collect();
        let b: Vec<f32> = evaporation.iter().map(|&x| x as f32).collect();
        self.gpu
            .queue
            .write_buffer(&self.bufs["cflux"], 0, bytes(&a));
        self.gpu
            .queue
            .write_buffer(&self.bufs["cevap"], 0, bytes(&b));
    }

    /// Writes the blocks (for a test, or a restart).
    pub fn write_blocks(&self, b: &SurfaceBlocks, area: &[f64]) {
        let nc = self.nc;
        let mut v = vec![0f32; nc * block::STRIDE];
        for c in 0..nc {
            let o = c * block::STRIDE;
            for t in 0..TILES {
                let j = c * TILES + t;
                v[o + block::SHARE + t] = b.share[j] as f32;
                v[o + block::TS + t] = b.ts[j] as f32;
                for k in 0..BANDS {
                    v[o + block::ALBEDO + 2 * t + k] = b.albedo[j * BANDS + k] as f32;
                }
                v[o + block::WETNESS + t] = b.wetness[j] as f32;
                v[o + block::LN_Z0 + t] = b.ln_z0[j] as f32;
                v[o + block::CAPACITY + t] = b.capacity[j] as f32;
                v[o + block::ICE_K + t] = b.ice_k[j] as f32;
                v[o + block::T_DEEP + t] = b.t_deep[j] as f32;
            }
            for k in 0..BANDS {
                v[o + block::INSOLATION + k] = b.insolation[c * BANDS + k] as f32;
            }
            v[o + block::CARRY_E] = b.carry_e[c] as f32;
            v[o + block::CARRY_W] = b.carry_w[c] as f32;
            v[o + block::AREA] = area[c] as f32;
        }
        self.gpu.queue.write_buffer(&self.bufs["blk"], 0, bytes(&v));
    }

    /// The blocks: the surface of the core cells and the carry.
    pub fn read_blocks(&self) -> SurfaceBlocks {
        let nc = self.nc;
        let v = self.gpu.read_f32(&self.bufs["blk"], nc * block::STRIDE);
        let mut b = SurfaceBlocks::new(nc);
        let x = |c: usize, k: usize| f64::from(v[c * block::STRIDE + k]);
        for c in 0..nc {
            for t in 0..TILES {
                let j = c * TILES + t;
                b.share[j] = x(c, block::SHARE + t);
                b.ts[j] = x(c, block::TS + t);
                for k in 0..BANDS {
                    b.albedo[j * BANDS + k] = x(c, block::ALBEDO + 2 * t + k);
                }
                b.wetness[j] = x(c, block::WETNESS + t);
                b.ln_z0[j] = x(c, block::LN_Z0 + t);
                b.capacity[j] = x(c, block::CAPACITY + t);
                b.ice_k[j] = x(c, block::ICE_K + t);
                b.t_deep[j] = x(c, block::T_DEEP + t);
            }
            for k in 0..BANDS {
                b.insolation[c * BANDS + k] = x(c, block::INSOLATION + k);
            }
            b.carry_e[c] = x(c, block::CARRY_E);
            b.carry_w[c] = x(c, block::CARRY_W);
        }
        b
    }

    /// Writes the means of the core (for a test).
    pub fn write_means(&self, m: &CoreMeans) {
        let nc = self.nc;
        let mut v = vec![0f32; nc * mean::COUNT];
        for (data, first, count) in mean_layout!(m; &) {
            for c in 0..nc {
                for k in 0..count {
                    v[(first + k) * nc + c] = data[c * count + k] as f32;
                }
            }
        }
        self.gpu
            .queue
            .write_buffer(&self.bufs["means"], 0, bytes(&v));
    }

    /// The means of the core.
    pub fn read_means(&self) -> CoreMeans {
        let nc = self.nc;
        let v = self.gpu.read_f32(&self.bufs["means"], nc * mean::COUNT);
        let mut m = CoreMeans::new(nc);
        for (data, first, count) in mean_layout!(m; &mut) {
            for c in 0..nc {
                for k in 0..count {
                    data[c * count + k] = f64::from(v[(first + k) * nc + c]);
                }
            }
        }
        m
    }

    /// The air of the model cells.
    pub fn read_air(&self) -> CellAir {
        let nm = self.nm;
        let v = self.gpu.read_f32(&self.bufs["air"], nm * cell::COUNT);
        let x = |fld: usize, i: usize| f64::from(v[fld * nm + i]);
        let mut a = CellAir::new(nm);
        for i in 0..nm {
            a.ta[i] = x(cell::TA, i);
            a.t_ref[i] = x(cell::T_REF, i);
            a.qa[i] = x(cell::QA, i);
            a.rh[i] = x(cell::RH, i);
            a.ps[i] = x(cell::PS, i);
            a.lw_dn[i] = x(cell::LW_DN, i);
            a.slp[i] = x(cell::SLP, i);
            a.cloud[i] = x(cell::CLOUD, i);
            a.precip[i] = x(cell::PRECIP, i);
            for b in 0..BANDS {
                a.sw_dn[i][b] = x(cell::SW_DN + b, i);
                a.r_up[i][b] = x(cell::R_UP + b, i);
            }
            for t in 0..TILES {
                a.exchange[i][t] = x(cell::EXCHANGE + t, i);
                a.weight_2m[i][t] = x(cell::WEIGHT_2M + t, i);
            }
            let vec3 = |first: usize| -> Vector { std::array::from_fn(|k| x(first + k, i)) };
            a.wind[i] = vec3(cell::WIND);
            a.stress[i] = vec3(cell::STRESS);
        }
        a
    }

    /// Writes the air of the model cells (for a test, or a restart).
    pub fn write_air(&self, a: &CellAir) {
        let nm = self.nm;
        let mut v = vec![0f32; nm * cell::COUNT];
        let mut put = |fld: usize, i: usize, x: f64| v[fld * nm + i] = x as f32;
        for i in 0..nm {
            put(cell::TA, i, a.ta[i]);
            put(cell::T_REF, i, a.t_ref[i]);
            put(cell::QA, i, a.qa[i]);
            put(cell::RH, i, a.rh[i]);
            put(cell::PS, i, a.ps[i]);
            put(cell::LW_DN, i, a.lw_dn[i]);
            put(cell::SLP, i, a.slp[i]);
            put(cell::CLOUD, i, a.cloud[i]);
            put(cell::PRECIP, i, a.precip[i]);
            for b in 0..BANDS {
                put(cell::SW_DN + b, i, a.sw_dn[i][b]);
                put(cell::R_UP + b, i, a.r_up[i][b]);
            }
            for t in 0..TILES {
                put(cell::EXCHANGE + t, i, a.exchange[i][t]);
                put(cell::WEIGHT_2M + t, i, a.weight_2m[i][t]);
            }
            for k in 0..3 {
                put(cell::WIND + k, i, a.wind[i][k]);
                put(cell::STRESS + k, i, a.stress[i][k]);
            }
        }
        self.gpu.queue.write_buffer(&self.bufs["air"], 0, bytes(&v));
    }

    /// Encodes the kernels in a pass. The names are `reduce_blocks`,
    /// `pack_physics`, `carry_blocks`, `means_clear`, `means_add`,
    /// `means_finish`, `downscale`, and the stages of [`RAIN`]. A kernel that reads
    /// what an earlier one writes needs a pass of its own after it, as the
    /// pass boundary orders the writes (dispatches in one pass are ordered
    /// too, when they bind the same buffer as read-write).
    pub fn encode(&self, pass: &mut wgpu::ComputePass<'_>, stages: &[&str]) {
        for s in stages {
            let k = &self.kernels[*s];
            pass.set_pipeline(&k.pipeline);
            pass.set_bind_group(0, &k.group, &[]);
            pass.dispatch_workgroups((k.threads as u32).div_ceil(64), 1, 1);
        }
    }

    /// Runs the kernels, one pass each.
    pub fn run(&self, stages: &[&str]) {
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        for s in stages {
            let mut pass = enc.begin_compute_pass(&Default::default());
            self.encode(&mut pass, &[s]);
        }
        self.gpu.queue.submit([enc.finish()]);
    }

    /// The reduction of the surface of the model cells to the blocks, and
    /// its copy to the tiles of the physics.
    pub fn up(&self) {
        self.run(&["reduce_blocks", "pack_physics"]);
    }

    /// The means of the step to the model cells.
    pub fn down(&self) {
        let mut stages = vec!["means_finish", "downscale"];
        stages.extend(RAIN);
        self.run(&stages);
    }

    /// The means as they are in the buffer to the model cells.
    pub fn downscale(&self) {
        let mut stages = vec!["downscale"];
        stages.extend(RAIN);
        self.run(&stages);
    }
}
