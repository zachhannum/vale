//! The column physics of the atmosphere on the GPU, in f32: radiation,
//! convection, condensation, the dry adjustment, and the boundary layer with
//! the three tiles. One thread takes one column of the core, and the stages
//! share a scratch buffer where each column is contiguous. The kernels are in
//! `shaders/physics.wgsl` and follow `isotherm_sim::atmos::column`.
//!
//! The kernels read the state of the columns (`set_columns`, or `gather` from
//! a core) and write the tendencies of `T`, `q`, and the wind of the cells,
//! with the outputs that the coupling needs.

#![allow(clippy::needless_range_loop)]

use std::collections::HashMap;

use isotherm_sim::atmos::radiation;
use isotherm_sim::atmos::{BANDS, Cache, Physics, TILES, Tile};
use isotherm_sim::dycore::vertical::Levels;

use crate::core::MAX_LEVELS;
use crate::device::Gpu;

const SRC: &str = include_str!("shaders/physics.wgsl");

/// The stages of one call, in order.
pub const STAGES: [&str; 7] = [
    "phys_prep",
    "phys_rad",
    "phys_conv",
    "phys_condense",
    "phys_dry",
    "phys_bound",
    "phys_finish",
];

/// The fields of the scratch of a column, each of `L + 1` values.
pub mod field {
    pub const T: usize = 0;
    pub const Q: usize = 1;
    /// 3 fields.
    pub const W: usize = 2;
    pub const P_HALF: usize = 5;
    pub const P_FULL: usize = 6;
    pub const PHI: usize = 7;
    pub const PHI_HALF: usize = 8;
    pub const TAU: usize = 9;
    pub const UP: usize = 10;
    pub const DOWN: usize = 11;
    pub const COUNT: usize = 34;
}

/// The values of an output of a column (`ColumnOut`), by index.
pub mod out {
    pub const PRECIP_CONV: usize = 0;
    pub const PRECIP_LS: usize = 1;
    pub const OLR: usize = 2;
    pub const LW_DOWN: usize = 3;
    pub const SW_AIR: usize = 4;
    /// 2 values.
    pub const SW_DOWN: usize = 5;
    /// 2 values.
    pub const REFLECTANCE: usize = 7;
    pub const SW_REFLECTED: usize = 9;
    pub const COVER: usize = 10;
    pub const LAPSE: usize = 11;
    pub const T_A: usize = 12;
    pub const Q_A: usize = 13;
    /// 3 values.
    pub const WIND_A: usize = 14;
    pub const LW_MISMATCH: usize = 17;
    pub const LW_MISMATCH_SINCE: usize = 18;
    pub const CONV_TOP: usize = 19;
    pub const CONV_BASE: usize = 20;
    /// 3 tiles of 10: sensible, latent, evaporation, lw_net, conduction,
    /// stress (3), exchange, delta_t.
    pub const TILE: usize = 24;
    pub const TILE_STRIDE: usize = 10;
    /// 3 values.
    pub const STRESS: usize = 54;
    /// 3 values.
    pub const ORO_STRESS: usize = 57;
    pub const Z_A: usize = 60;
    pub const HEIGHT: usize = 61;
    pub const LW_CORRECTION: usize = 62;
    pub const KE_HEATING: usize = 63;
    pub const STRIDE: usize = 64;
}

const TILE_WORDS: usize = 12;
const BINDINGS: [&str; 13] = [
    "ps", "tt", "qq", "ww", "lv", "cin", "tiles", "cache", "scr", "outp", "tend_t", "tend_q",
    "tend_w",
];

struct Kernel {
    pipeline: wgpu::ComputePipeline,
    group: wgpu::BindGroup,
}

/// The column physics of `n` columns on the GPU.
pub struct GpuPhysics {
    gpu: Gpu,
    n: usize,
    l: usize,
    phys: Physics,
    bufs: HashMap<&'static str, wgpu::Buffer>,
    params: wgpu::Buffer,
    kernels: HashMap<String, Kernel>,
}

fn bytes<T: bytemuck::Pod>(v: &[T]) -> &[u8] {
    bytemuck::cast_slice(v)
}

fn f(x: f64) -> u32 {
    (x as f32).to_bits()
}

impl GpuPhysics {
    /// The physics of `n` columns with the levels `vert` and the constants
    /// `phys`.
    pub fn new(gpu: &Gpu, n: usize, vert: &Levels, phys: &Physics) -> Result<GpuPhysics, String> {
        let l = vert.count();
        if !(3..=MAX_LEVELS).contains(&l) {
            return Err(format!(
                "The column physics has 3 to {MAX_LEVELS} levels, not {l}"
            ));
        }
        let stride = l + 1;
        let size = |count: usize| (count * 4) as u64;
        let mut bufs: HashMap<&'static str, wgpu::Buffer> = HashMap::new();
        let sizes = [
            ("ps", n),
            ("tt", n * l),
            ("qq", n * l),
            ("ww", 4 * n * l),
            ("lv", 4 * (l + 1)),
            ("cin", 8 * n),
            ("tiles", 3 * TILE_WORDS * n),
            ("cache", n * (3 * stride + 16)),
            ("scr", n * field::COUNT * stride),
            ("outp", n * out::STRIDE),
            ("tend_t", n * l),
            ("tend_q", n * l),
            ("tend_w", 4 * n * l),
        ];
        for (name, count) in sizes {
            bufs.insert(name, gpu.zeros(name, size(count)));
        }
        let mut table = Vec::with_capacity(4 * (l + 1));
        for k in 0..=l {
            let (da, db) = if k < l {
                (vert.a[k + 1] - vert.a[k], vert.b[k + 1] - vert.b[k])
            } else {
                (0.0, 0.0)
            };
            table.extend([f(vert.a[k]), f(vert.b[k]), f(da), f(db)]);
        }
        gpu.queue.write_buffer(&bufs["lv"], 0, bytes(&table));
        let params = gpu.uniform("physics params", &[0u8; 256]);
        let gray = phys.gray_profile;
        let vis_sun = isotherm_world::black_body_fraction(isotherm_world::VISIBLE_EDGE_M, 5772.0);
        let words: Vec<u32> = vec![
            n as u32,
            l as u32,
            1,
            stride as u32,
            0,
            f(phys.g),
            f(phys.p0),
            f(phys.lv),
            f(phys.diffusivity),
            f(phys.pressure_exponent),
            f(phys.k_h2o),
            f(phys.w_ref),
            f(phys.tau_cloud),
            f(phys.rh_sbm),
            f(phys.tau_sbm),
            f(phys.rh_crit),
            f(phys.r_clear[0]),
            f(phys.r_clear[1]),
            f(phys.r_cloud[0]),
            f(phys.r_cloud[1]),
            f(phys.a_clear[0]),
            f(phys.a_clear[1]),
            f(phys.a_cloud[0]),
            f(phys.a_cloud[1]),
            f(phys.conv_cloud[0]),
            f(phys.conv_cloud[1]),
            f(phys.conv_cloud_max),
            u32::from(phys.clouds),
            f(phys.stratus[0]),
            f(phys.stratus[1]),
            f(phys.stratus_top),
            f(phys.stratus_layer),
            f(phys.kappa_vk),
            f(phys.ri_c),
            f(phys.f_b),
            f(phys.gust),
            f(phys.tofd[0]),
            f(phys.tofd[1]),
            f(phys.tofd[2]),
            f(phys.tofd[3]),
            f(gray.unwrap_or(0.0)),
            u32::from(gray.is_some()),
            0,
            0,
            f(radiation::BYRNE_A),
            f(radiation::BYRNE_B),
            f(radiation::DRY_EARTH),
            f(radiation::MU0_EFFECTIVE),
            f(vis_sun),
            f(1.0 - vis_sun),
            f(phys.cloud_water),
            f(radiation::CLOUD_HEIGHT_A),
            f(radiation::CLOUD_DIFFUSIVITY),
            f(radiation::CLOUD_KAPPA_LIQUID),
            f(phys.cloud_radius),
            f(phys.cloud_inhomogeneity),
            f(phys.ozone_lw),
            0,
            0,
            0,
        ];
        gpu.queue.write_buffer(&params, 0, bytes(&words));

        let module = naga::front::wgsl::parse_str(SRC).map_err(|e| {
            format!(
                "The physics shader does not parse: {}",
                e.emit_to_string(SRC)
            )
        })?;
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .map_err(|e| format!("The physics shader is not valid: {}", e.emit_to_string(SRC)))?;
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("isotherm physics"),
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
                let resource = if name == "P" {
                    params.as_entire_binding()
                } else {
                    let at = BINDINGS
                        .iter()
                        .position(|n| *n == name)
                        .ok_or("An unknown binding")?;
                    debug_assert_eq!(b.binding as usize, at + 1);
                    bufs[BINDINGS[at]].as_entire_binding()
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
            kernels.insert(ep.name.clone(), Kernel { pipeline, group });
        }
        Ok(GpuPhysics {
            gpu: gpu.clone(),
            n,
            l,
            phys: phys.clone(),
            bufs,
            params,
            kernels,
        })
    }

    /// The constants of the physics.
    pub fn constants(&self) -> &Physics {
        &self.phys
    }

    pub fn columns(&self) -> usize {
        self.n
    }

    pub fn levels(&self) -> usize {
        self.l
    }

    /// A buffer of the physics, by the name of its binding.
    pub fn buffer(&self, name: &str) -> &wgpu::Buffer {
        &self.bufs[name]
    }

    /// Sets the length of the step, and whether the radiation is computed.
    /// (It is computed in any case where the cache is not valid.)
    pub fn set_step(&self, dt: f64, refresh: bool) {
        self.gpu
            .queue
            .write_buffer(&self.params, 16, bytes(&[f(dt)]));
        self.gpu
            .queue
            .write_buffer(&self.params, 8, bytes(&[u32::from(refresh)]));
    }

    /// Sets the cosine of the zenith angle of the shortwave
    /// (`radiation::MU0_EFFECTIVE` at the start).
    pub fn set_mu0(&self, mu0: f64) {
        self.gpu
            .queue
            .write_buffer(&self.params, 188, bytes(&[f(mu0)]));
    }

    /// The surface pressure of each column, and the temperature, the
    /// humidity, and the wind (3 components) of each level, at `[i * L + k]`.
    pub fn set_columns(&self, ps: &[f64], t: &[f64], q: &[f64], w: &[[f64; 3]]) {
        let v32 = |v: &[f64]| v.iter().map(|&x| x as f32).collect::<Vec<f32>>();
        let queue = &self.gpu.queue;
        queue.write_buffer(&self.bufs["ps"], 0, bytes(&v32(ps)));
        queue.write_buffer(&self.bufs["tt"], 0, bytes(&v32(t)));
        queue.write_buffer(&self.bufs["qq"], 0, bytes(&v32(q)));
        let wind: Vec<f32> = w
            .iter()
            .flat_map(|v| [v[0] as f32, v[1] as f32, v[2] as f32, 0.0])
            .collect();
        queue.write_buffer(&self.bufs["ww"], 0, bytes(&wind));
    }

    /// The geopotential of the ground, the amplitude of the terrain spectrum,
    /// the dry optical depth, and the insolation of each column.
    pub fn set_inputs(
        &self,
        phi_s: &[f64],
        oro_a1: &[f64],
        dry_tau: &[f64],
        insolation: &[[f64; BANDS]],
    ) {
        let mut v = Vec::with_capacity(8 * self.n);
        for i in 0..self.n {
            v.extend([
                f(phi_s[i]),
                f(oro_a1[i]),
                f(dry_tau[i]),
                0,
                f(insolation[i][0]),
                f(insolation[i][1]),
                0,
                0,
            ]);
        }
        self.gpu.queue.write_buffer(&self.bufs["cin"], 0, bytes(&v));
    }

    /// The tiles of each column.
    pub fn set_tiles(&self, tiles: &[[Tile; TILES]]) {
        let n = self.n;
        let mut v = vec![0u32; n * 3 * TILE_WORDS];
        for (c, col) in tiles.iter().enumerate() {
            for (i, t) in col.iter().enumerate() {
                let words = [
                    f(t.share),
                    f(t.t_s),
                    f(t.wetness),
                    f(t.z0),
                    f(t.albedo[0]),
                    f(t.albedo[1]),
                    f(t.capacity),
                    f(t.conductance),
                    f(t.t_deep),
                ];
                for (j, w) in words.into_iter().enumerate() {
                    v[(i * TILE_WORDS + j) * n + c] = w;
                }
            }
        }
        self.gpu
            .queue
            .write_buffer(&self.bufs["tiles"], 0, bytes(&v));
    }

    /// The temperatures of the surface of the tiles, `[i * 3 + tile]`.
    pub fn read_tile_temperatures(&self) -> Vec<f64> {
        let n = self.n;
        let raw = self.gpu.read_f32(&self.bufs["tiles"], n * 3 * TILE_WORDS);
        (0..n * 3)
            .map(|j| f64::from(raw[((j % 3) * TILE_WORDS + 1) * n + j / 3]))
            .collect()
    }

    /// The cache of each column, as the CPU keeps it.
    pub fn set_cache(&self, caches: &[Cache]) {
        let (l, stride, n) = (self.l, self.l + 1, self.n);
        let mut v = vec![0.0f32; n * (3 * stride + 16)];
        for (i, c) in caches.iter().enumerate() {
            let mut put = |row: usize, x: f64| v[row * n + i] = x as f32;
            for k in 0..l {
                put(k, c.lw_heating[k]);
                put(stride + k, c.sw_heating[k]);
                put(2 * stride + k, c.cloud[k]);
            }
            let s = 3 * stride;
            put(s, f64::from(u8::from(c.valid)));
            put(s + 1, c.cover);
            put(s + 2, c.olr);
            put(s + 3, c.lw_down);
            put(s + 4, c.lw_up);
            put(s + 5, c.sw_air);
            put(s + 6, c.sw_down[0]);
            put(s + 7, c.sw_down[1]);
            put(s + 8, c.reflectance[0]);
            put(s + 9, c.reflectance[1]);
            put(s + 10, c.conv_rain);
            put(s + 11, c.conv_base as f64);
            put(s + 12, c.conv_top.map_or(-1.0, |t| t as f64));
            put(s + 13, c.lw_mismatch_j);
        }
        self.gpu
            .queue
            .write_buffer(&self.bufs["cache"], 0, bytes(&v));
    }

    /// The cache of each column: `[i * (3 (L + 1) + 16) + ...]`, with the
    /// heating of the longwave, of the shortwave, and the clouds, then the
    /// scalars.
    pub fn read_cache(&self) -> Vec<f32> {
        let (n, width) = (self.n, 3 * (self.l + 1) + 16);
        let raw = self.gpu.read_f32(&self.bufs["cache"], n * width);
        let mut v = vec![0.0; n * width];
        for i in 0..n {
            for r in 0..width {
                v[i * width + r] = raw[r * n + i];
            }
        }
        v
    }

    /// The outputs of each column, `[i * out::STRIDE + ...]`.
    pub fn read_out(&self) -> Vec<f32> {
        let n = self.n;
        let raw = self.gpu.read_f32(&self.bufs["outp"], n * out::STRIDE);
        let mut v = vec![0.0; n * out::STRIDE];
        for i in 0..n {
            for j in 0..out::STRIDE {
                v[i * out::STRIDE + j] = raw[j * n + i];
            }
        }
        v
    }

    /// The scratch field `fld` of each column, `[i * (L + 1) + k]`.
    pub fn read_scratch(&self, fld: usize) -> Vec<f32> {
        let (n, stride) = (self.n, self.l + 1);
        let all = self
            .gpu
            .read_f32(&self.bufs["scr"], n * field::COUNT * stride);
        let mut v = Vec::with_capacity(n * stride);
        for i in 0..n {
            for k in 0..stride {
                v.push(all[(fld * stride + k) * n + i]);
            }
        }
        v
    }

    /// Writes the state of the columns in the scratch (the temperature, the
    /// humidity, and the wind), at `[i * L + k]`: the stages can then start
    /// from the state of another implementation.
    pub fn write_scratch_state(&self, t: &[f64], q: &[f64], w: &[[f64; 3]]) {
        let (l, stride, n) = (self.l, self.l + 1, self.n);
        for (fld, get) in [
            (field::T, 0usize),
            (field::Q, 1),
            (field::W, 2),
            (field::W + 1, 3),
            (field::W + 2, 4),
        ] {
            let mut v = vec![0.0f32; stride * n];
            for i in 0..n {
                for k in 0..l {
                    let x = i * l + k;
                    v[k * n + i] = match get {
                        0 => t[x],
                        1 => q[x],
                        c => w[x][c - 2],
                    } as f32;
                }
            }
            let at = (fld * stride * n * 4) as u64;
            self.gpu
                .queue
                .write_buffer(&self.bufs["scr"], at, bytes(&v));
        }
    }

    /// The tendencies of `T`, `q`, and the wind, at `[i * L + k]` (the wind
    /// has 4 floats for each level).
    pub fn read_tendencies(&self) -> (Vec<f32>, Vec<f32>, Vec<f32>) {
        let nl = self.n * self.l;
        (
            self.gpu.read_f32(&self.bufs["tend_t"], nl),
            self.gpu.read_f32(&self.bufs["tend_q"], nl),
            self.gpu.read_f32(&self.bufs["tend_w"], 4 * nl),
        )
    }

    /// Runs the stages in one pass.
    pub fn run(&self, stages: &[&str]) {
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            self.encode(&mut pass, stages);
        }
        self.gpu.queue.submit([enc.finish()]);
    }

    /// Encodes the stages in a pass.
    pub fn encode(&self, pass: &mut wgpu::ComputePass<'_>, stages: &[&str]) {
        let groups = (self.n as u32).div_ceil(64);
        for s in stages {
            let k = &self.kernels[*s];
            pass.set_pipeline(&k.pipeline);
            pass.set_bind_group(0, &k.group, &[]);
            pass.dispatch_workgroups(groups, 1, 1);
        }
    }

    /// The physics of one core step of `dt`, with the radiation computed if
    /// `refresh`.
    pub fn step(&self, dt: f64, refresh: bool) {
        self.set_step(dt, refresh);
        self.run(&STAGES);
    }

    /// Waits for the GPU to finish what was submitted.
    pub fn wait(&self) {
        let _ = self.gpu.read(&[(&self.bufs["ps"], 4)]);
    }
}

const COUPLE_SRC: &str = include_str!("shaders/physics_couple.wgsl");

/// The link of the column physics to a core: the state of the core goes to
/// the columns, the tendencies of the columns go to the edges, and the core
/// adds them in each step.
pub struct Couple {
    gpu: Gpu,
    n: usize,
    ne: usize,
    l: usize,
    params: wgpu::Buffer,
    tend_u: wgpu::Buffer,
    kernels: HashMap<String, Kernel>,
}

impl Couple {
    /// The link of `phys` to `core`. Both must have the same cells and
    /// levels.
    pub fn new(phys: &GpuPhysics, core: &crate::GpuCore) -> Result<Couple, String> {
        let gpu = &phys.gpu;
        let (n, ne, l) = (core.cells(), core.edges(), core.levels());
        if phys.n != n || phys.l != l {
            return Err("The physics and the core have different columns".into());
        }
        let params = gpu.uniform("couple params", &[0u8; 32]);
        let words: [u32; 4] = [n as u32, ne as u32, l as u32, 0];
        gpu.queue.write_buffer(&params, 0, bytes(&words));
        let tend_u = gpu.zeros("physics wind tendency of the edges", (ne * l * 4) as u64);
        let module = naga::front::wgsl::parse_str(COUPLE_SRC).map_err(|e| {
            format!(
                "The coupling shader does not parse: {}",
                e.emit_to_string(COUPLE_SRC)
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
                e.emit_to_string(COUPLE_SRC)
            )
        })?;
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("isotherm physics coupling"),
                source: wgpu::ShaderSource::Wgsl(COUPLE_SRC.into()),
            });
        let resource = |name: &str| -> Result<&wgpu::Buffer, String> {
            Ok(match name {
                "cps" => core.buffer("ps"),
                "ct" => core.buffer("t"),
                "cq" => core.buffer("q"),
                "cu" => core.buffer("u"),
                "cA" => core.buffer("cA"),
                "cB" => core.buffer("cB"),
                "eT" => core.buffer("eT"),
                "lev" => core.buffer("lev"),
                "pps" => &phys.bufs["ps"],
                "ptt" => &phys.bufs["tt"],
                "pqq" => &phys.bufs["qq"],
                "pww" => &phys.bufs["ww"],
                "ptend_t" => &phys.bufs["tend_t"],
                "ptend_q" => &phys.bufs["tend_q"],
                "ptend_w" => &phys.bufs["tend_w"],
                "ptend_u" => &tend_u,
                other => return Err(format!("An unknown binding {other}")),
            })
        };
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
                let res = if name == "P" {
                    params.as_entire_binding()
                } else {
                    resource(&name)?.as_entire_binding()
                };
                entries.push(wgpu::BindGroupEntry {
                    binding: b.binding,
                    resource: res,
                });
            }
            let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(&ep.name),
                layout: &pipeline.get_bind_group_layout(0),
                entries: &entries,
            });
            kernels.insert(ep.name.clone(), Kernel { pipeline, group });
        }
        Ok(Couple {
            gpu: gpu.clone(),
            n,
            ne,
            l,
            params,
            tend_u,
            kernels,
        })
    }

    /// Sets the length of the core step that the tendencies are added for.
    pub fn set_dt(&self, dt: f64) {
        self.gpu
            .queue
            .write_buffer(&self.params, 16, bytes(&[f(dt)]));
    }

    /// The wind tendency of the edges, `[e * L + k]`, for tests.
    pub fn read_edge_tendency(&self) -> Vec<f32> {
        self.gpu.read_f32(&self.tend_u, self.ne * self.l)
    }

    /// Writes the wind tendency of the edges, for tests.
    pub fn write_edge_tendency(&self, v: &[f32]) {
        self.gpu.queue.write_buffer(&self.tend_u, 0, bytes(v));
    }

    fn go(&self, pass: &mut wgpu::ComputePass<'_>, name: &str, count: usize) {
        let k = &self.kernels[name];
        let groups = count.div_ceil(64) as u32;
        pass.set_pipeline(&k.pipeline);
        pass.set_bind_group(0, &k.group, &[]);
        pass.dispatch_workgroups(groups.min(65535), groups.div_ceil(65535), 1);
    }

    /// The state of the core to the columns.
    pub fn encode_gather(&self, pass: &mut wgpu::ComputePass<'_>) {
        self.go(pass, "gather_cells", self.n * self.l);
    }

    /// The wind tendency of the cells to the edges.
    pub fn encode_scatter(&self, pass: &mut wgpu::ComputePass<'_>) {
        self.go(pass, "scatter_edges", self.ne * self.l);
    }

    /// The tendencies added to the state of the core, for one core step.
    pub fn encode_add(&self, pass: &mut wgpu::ComputePass<'_>) {
        self.go(pass, "add_cells", self.n * self.l);
        self.go(pass, "add_edges", self.ne * self.l);
    }
}

impl GpuPhysics {
    /// The physics of one block from the state of the core: gather, the
    /// columns, scatter. The core then adds the tendencies in each step.
    pub fn step_block(&self, couple: &Couple, dt: f64, refresh: bool) {
        self.set_step(dt, refresh);
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            couple.encode_gather(&mut pass);
            self.encode(&mut pass, &STAGES);
            couple.encode_scatter(&mut pass);
        }
        self.gpu.queue.submit([enc.finish()]);
    }
}
