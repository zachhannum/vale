//! The surface step of the model on the GPU, in f32, as
//! `Model::step_surface` of the CPU: the ground, the slab of the sea, the sea
//! ice, the snow, the soil, and the leaves, with the air of `CellAir`. The
//! kernels are in `shaders/surface.wgsl`. They work in place on the surface
//! buffers of the `GpuCoupling` and write the flux into the air and the
//! evaporation of each cell for its carry.

use std::collections::HashMap;

use isotherm_sim::Grid;
use isotherm_sim::setup::Setup;

use crate::GpuCoupling;
use crate::device::Gpu;

const SRC: &str = include_str!("shaders/surface.wgsl");

/// The fields of the outputs of a cell, `[field * cells + cell]`.
pub mod out {
    /// The temperature 2 m above the surface, in K.
    pub const T2M: usize = 0;
    /// The snowfall, in kg/(m² s).
    pub const SNOWFALL: usize = 1;
    /// The runoff, in kg/(m² s).
    pub const RUNOFF: usize = 2;
    /// The water that the cell gave the sea or the rivers in the step, in
    /// kg/m².
    pub const WATER_OUT: usize = 3;
    /// The heat of the snow that left the cell, in J/m².
    pub const ENERGY_OUT: usize = 4;
    /// The light that the surface absorbed, in W/m².
    pub const SW: usize = 5;
    /// The heat that melted the snow of a land cell, in J/m².
    pub const MELT: usize = 6;
    pub const PRECIP: usize = 7;
    pub const COUNT: usize = 8;
}

/// The surface of the model cells that the step changes.
pub struct SurfaceState {
    pub temperature: Vec<f64>,
    pub ground: Vec<f64>,
    pub ice: Vec<f64>,
    pub ice_fraction: Vec<f64>,
    pub snow: Vec<f64>,
    pub humidity: Vec<f64>,
    pub soil: Vec<f64>,
    pub lai: Vec<f64>,
    pub canopy: Vec<f64>,
}

struct Kernel {
    pipeline: wgpu::ComputePipeline,
    group: wgpu::BindGroup,
    per_model_cell: bool,
}

/// The surface step of a model grid.
pub struct GpuSurface {
    gpu: Gpu,
    nm: usize,
    nc: usize,
    bufs: HashMap<&'static str, wgpu::Buffer>,
    kernels: HashMap<String, Kernel>,
}

fn f(x: f64) -> f32 {
    x as f32
}

impl GpuSurface {
    /// The surface step on the buffers of `coupling`, for the model grid
    /// `model` and its `setup`.
    pub fn new(
        gpu: &Gpu,
        coupling: &GpuCoupling,
        model: &Grid,
        setup: &Setup,
    ) -> Result<GpuSurface, String> {
        let (nm, nc) = (model.len(), coupling.core_cells());
        if nm != coupling.model_cells() {
            return Err("The coupling has another model grid".into());
        }
        let mut bufs: HashMap<&'static str, wgpu::Buffer> = HashMap::new();
        for (name, key) in [
            ("mstate", "mstate"),
            ("mwater", "mwater"),
            ("mterr", "mterr"),
            ("blk", "blk"),
            ("means", "means"),
            ("air", "air"),
            ("cflux", "cflux"),
            ("cevap", "cevap"),
        ] {
            bufs.insert(name, coupling.buffer(key).clone());
        }
        let mut sterr = vec![0f32; nm * 8];
        for i in 0..nm {
            let shares = setup.band_shares(i);
            for k in 0..4 {
                sterr[i * 8 + k] = f(setup.band_height_m[i][k] - setup.height_m[i]);
                sterr[i * 8 + 4 + k] = f(shares[k]);
            }
        }
        bufs.insert(
            "sterr",
            gpu.storage("surface terrain", bytemuck::cast_slice(&sterr)),
        );
        bufs.insert("sscale", gpu.zeros("surface scale", (nc * 4) as u64));
        bufs.insert(
            "sout",
            gpu.zeros("surface outputs", (nm * out::COUNT * 4) as u64),
        );

        let p = &setup.params;
        let dt = setup.dt;
        let consts: [f32; 48] = [
            f(dt),
            f(p.lv),
            f(p.land_capacity),
            f(p.ocean_capacity),
            f(p.ice_density),
            f(p.fusion),
            f(p.freezing_k),
            f(p.melting_k),
            f(p.new_ice_m),
            f(p.max_ice_fraction),
            f(p.degree_day_snow),
            f(p.max_snow_kg),
            f(p.rain_snow_k),
            f(p.temperature_sd_k),
            f(p.surface_layer_m),
            f(setup.lapse),
            f(p.wet_share),
            f(p.field_capacity_kg),
            f(p.lai_max),
            f(p.growing_k[0]),
            f(p.growing_k[1]),
            f(1.0 - (-dt / p.lai_time_s).exp()),
            f(1.0 - (-dt / p.canopy_time_s).exp()),
            f(setup.evaporation_factor),
            f(p.snow_density),
            f(p.snow_cover_m),
            f(p.ice_conductivity),
            f(p.snow_conductivity),
            f(p.min_ice_m),
            f(p.light_extinction),
            f(p.roughness_bare_m),
            f(p.roughness_forest_m),
            f(p.roughness_snow_m),
            f(p.roughness_sea_m),
            f(p.roughness_ice_m),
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
            0.0,
            0.0,
            0.0,
        ];
        let consts = gpu.uniform("surface constants", bytemuck::cast_slice(&consts));
        let mn = coupling.face_size();
        let ratio = coupling.ratio();
        let cn = mn / ratio;
        let words: [u32; 8] = [
            mn as u32,
            cn as u32,
            ratio as u32,
            nc as u32,
            nm as u32,
            0,
            0,
            0,
        ];
        let params = gpu.uniform("surface params", bytemuck::cast_slice(&words));

        let module = naga::front::wgsl::parse_str(SRC).map_err(|e| {
            format!(
                "The surface shader does not parse: {}",
                e.emit_to_string(SRC)
            )
        })?;
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .map_err(|e| format!("The surface shader is not valid: {}", e.emit_to_string(SRC)))?;
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("isotherm surface"),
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
                        .ok_or_else(|| format!("The surface step has no buffer {other}"))?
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
                    per_model_cell: ep.name == "surface_step",
                },
            );
        }
        Ok(GpuSurface {
            gpu: gpu.clone(),
            nm,
            nc,
            bufs,
            kernels,
        })
    }

    /// Encodes the light of the blocks and the step of the cells in two
    /// passes of `enc`.
    pub fn encode(&self, enc: &mut wgpu::CommandEncoder) {
        for name in ["surface_light", "surface_step"] {
            let k = &self.kernels[name];
            let n = if k.per_model_cell { self.nm } else { self.nc };
            let mut pass = enc.begin_compute_pass(&Default::default());
            pass.set_pipeline(&k.pipeline);
            pass.set_bind_group(0, &k.group, &[]);
            pass.dispatch_workgroups((n as u32).div_ceil(64), 1, 1);
        }
    }

    /// A buffer of the surface step, by name: `sout` is the outputs.
    pub fn buffer(&self, name: &str) -> &wgpu::Buffer {
        &self.bufs[name]
    }

    /// Runs one surface step.
    pub fn run(&self) {
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        self.encode(&mut enc);
        self.gpu.queue.submit([enc.finish()]);
    }

    /// The outputs of the last step, `[field * cells + cell]` (see `out`).
    pub fn read_outputs(&self) -> Vec<f32> {
        self.gpu.read_f32(&self.bufs["sout"], self.nm * out::COUNT)
    }

    /// The scale of the light of each block in the last step.
    pub fn read_light_scale(&self) -> Vec<f32> {
        self.gpu.read_f32(&self.bufs["sscale"], self.nc)
    }

    /// The surface of the model cells.
    pub fn read_state(&self) -> SurfaceState {
        let nm = self.nm;
        let s = self.gpu.read_f32(&self.bufs["mstate"], nm * 8);
        let w = self.gpu.read_f32(&self.bufs["mwater"], nm * 4);
        let col = |v: &[f32], width: usize, k: usize| -> Vec<f64> {
            (0..nm).map(|i| f64::from(v[i * width + k])).collect()
        };
        SurfaceState {
            temperature: col(&s, 8, 0),
            ground: col(&s, 8, 1),
            ice: col(&s, 8, 2),
            ice_fraction: col(&s, 8, 3),
            snow: (0..nm * 4)
                .map(|j| f64::from(s[(j / 4) * 8 + 4 + j % 4]))
                .collect(),
            humidity: col(&w, 4, 0),
            soil: col(&w, 4, 1),
            lai: col(&w, 4, 2),
            canopy: col(&w, 4, 3),
        }
    }

    /// The flux into the air and the evaporation of each cell.
    pub fn read_fluxes(&self, coupling: &GpuCoupling) -> (Vec<f32>, Vec<f32>) {
        (
            self.gpu.read_f32(coupling.buffer("cflux"), self.nm),
            self.gpu.read_f32(coupling.buffer("cevap"), self.nm),
        )
    }
}
