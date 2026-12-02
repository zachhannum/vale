//! The dry core of the atmosphere on the GPU, in f32. It follows the C-grid
//! core of `isotherm_sim::dycore`: the hydrostatic primitive equations,
//! Adams-Bashforth of the third order for the slow terms and AI2* for the
//! gravity waves, one Helmholtz solve for each vertical mode (a batched
//! multigrid with a fixed count of cycles), the transport of the humidity
//! every few steps, and the damping.
//!
//! The fields are cell major, with the level fastest. The state stays on the
//! GPU. The temperature is stored as the difference from the mean of its
//! level at the upload, and the surface pressure as a compensated pair.

#![allow(clippy::needless_range_loop)]

use std::collections::HashMap;

use isotherm_sim::dycore::Mesh;
use isotherm_sim::dycore::forcing::HeldSuarez;
use isotherm_sim::dycore::implicit::Implicit;
use isotherm_sim::dycore::state::{History, State};
use isotherm_sim::dycore::step::{MAX_TRACER_STEPS, Params};
use isotherm_sim::dycore::vertical::{CP, KAPPA, Levels, R, Reference};
use isotherm_sim::grid::Grid;

use crate::device::Gpu;

pub mod layout;
pub mod mesh;
pub mod modes;

use layout::{
    BUFFERS, Counts, SUB_MAX, Variant, axes_of, binding_of, declarations, physical, roles,
};
use modes::GpuModes;

/// The most levels of a core on the GPU: a column is a workgroup of 32.
pub const MAX_LEVELS: usize = 32;

/// The steps in a command buffer: the GPU runs one while the CPU encodes the
/// next.
const STEPS_PER_SUBMIT: usize = 4;

/// The fractional bits of the exact sums.
pub const FRAC_BITS: u32 = 56;

const COMMON: &str = include_str!("../shaders/core_common.wgsl");
const DYN: &str = include_str!("../shaders/core_dyn.wgsl");
const TRACER: &str = include_str!("../shaders/core_tracer.wgsl");
const SUMS: &str = include_str!("../shaders/core_sums.wgsl");

/// The WGSL source of the kernels of the core.
pub fn core_wgsl() -> String {
    format!("{}\n{COMMON}\n{DYN}\n{TRACER}\n{SUMS}", declarations())
}

/// The set of threads of a kernel.
#[derive(Clone, Copy)]
enum Dom {
    /// One thread for each cell and level.
    Cl,
    /// One for each edge and level.
    El,
    /// One for each vertex and level.
    Vl,
    /// A workgroup of 32 for each cell.
    Col,
    E,
    C,
    /// One for each cell and group of 4 modes.
    Cg,
}

use Dom::*;

const TENDENCY: &[(&str, Dom)] = &[
    ("vbase_cells", Cl),
    ("vcorr1", Cl),
    ("vcorr2", Cl),
    ("edge_diag", El),
    ("vert_diag", Vl),
    ("cell_div", Cl),
    ("columns", Col),
    ("tend_u", El),
    ("tend_t", Cl),
    ("lin_g", Cl),
    ("lin_div", Cl),
    ("slow_edges", El),
    ("slow_cells", Cl),
];

const PREDICTOR: &[(&str, Dom)] = &[
    ("star_u", El),
    ("star_f", El),
    ("star_cells", Cl),
    ("fsum_star", E),
    ("star_ps", C),
    ("star_g", Cl),
    ("cov_star", Cl),
    ("div_star", Cl),
    ("star_rhs", Cg),
];

const UPDATE: &[(&str, Dom)] = &[
    ("back_g", Cl),
    ("new_u", El),
    ("cov_new", Cl),
    ("div_new", Cl),
    ("new_feff", El),
    ("new_t", Cl),
    ("fsum_new", E),
    ("new_ps", C),
];

/// A kernel: its pipeline, the roles that it binds, and its bind groups for
/// the variants that it has.
struct Kernel {
    pipeline: wgpu::ComputePipeline,
    binds: Vec<(u32, String)>,
    axes: u8,
    wg: usize,
    groups: HashMap<(usize, usize, usize), wgpu::BindGroup>,
}

/// The dry core on the GPU.
pub struct GpuCore {
    gpu: Gpu,
    cells: usize,
    edges: usize,
    verts: usize,
    l: usize,
    g: usize,
    bufs: HashMap<String, wgpu::Buffer>,
    params_buf: wgpu::Buffer,
    kernels: HashMap<String, Kernel>,
    modes: GpuModes,
    vert: Levels,
    p: Params,
    imp: Implicit,
    area: Vec<f64>,
    nu4: f64,
    dx_ratio: f64,
    /// The mean temperature of each level at the upload.
    t_mean: Vec<f64>,
    dt: f64,
    hist_steps: usize,
    counter: usize,
    tr_count: usize,
    written_class: Option<usize>,
    forcing: Option<HeldSuarez>,
    reference: Option<Reference>,
    /// The link to the column physics: its tendencies are added in each step.
    couple: Option<std::sync::Arc<crate::physics::Couple>>,
    /// The V-cycles of each solve.
    pub cycles: usize,
}

fn bytes<T: bytemuck::Pod>(v: &[T]) -> &[u8] {
    bytemuck::cast_slice(v)
}

impl GpuCore {
    /// A core on `grid` with the levels `vert`, the planet and the
    /// numerical choices of `params`, and the geopotential of the ground.
    /// `mesh` is the mesh of `grid`.
    pub fn new(
        gpu: &Gpu,
        grid: &Grid,
        mesh: &Mesh,
        vert: &Levels,
        params: &Params,
        phis: &[f64],
    ) -> Result<GpuCore, String> {
        let l = vert.count();
        if l > MAX_LEVELS {
            return Err(format!("The GPU core has at most {MAX_LEVELS} levels"));
        }
        let limits = gpu.device.limits();
        if limits.max_storage_buffers_per_shader_stage < 12 {
            return Err("The GPU core needs 12 storage buffers in a shader".into());
        }
        let g = l.div_ceil(4);
        let counts = Counts {
            cells: mesh.cells,
            edges: mesh.edges,
            verts: mesh.vertices,
            levels: l,
            groups: g,
        };
        let mut bufs: HashMap<String, wgpu::Buffer> = HashMap::new();
        for (name, ty, size) in BUFFERS {
            let n = size.count(&counts);
            bufs.insert(
                (*name).to_string(),
                gpu.zeros(name, (n * ty.bytes()) as u64),
            );
        }
        let tables = mesh::tables(grid, mesh, params.omega, params.axis, phis);
        for (name, words) in [
            ("cA", &tables.cell_a),
            ("cB", &tables.cell_b),
            ("cC", &tables.cell_c),
            ("qd", &tables.quad),
            ("eT", &tables.edge_t),
            ("eM", &tables.edge_m),
            ("vT", &tables.vert_t),
        ] {
            gpu.queue.write_buffer(&bufs[name], 0, bytes(words));
        }
        let imp = Implicit::new(vert, params.t_ref, phis);
        let mut matrices: Vec<f32> = Vec::new();
        for m in [&imp.gamma, &imp.tau, &imp.e, &imp.e_inv] {
            matrices.extend(m.iter().map(|&x| x as f32));
        }
        matrices.extend(imp.lambda.iter().map(|&x| x as f32));
        gpu.queue.write_buffer(&bufs["imp"], 0, bytes(&matrices));

        let source = core_wgsl();
        let module = naga::front::wgsl::parse_str(&source).map_err(|e| {
            format!(
                "The core shader does not parse: {}",
                e.emit_to_string(&source)
            )
        })?;
        let info = naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::empty(),
        )
        .validate(&module)
        .map_err(|e| {
            format!(
                "The core shader is not valid: {}",
                e.emit_to_string(&source)
            )
        })?;
        let shader = gpu
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("isotherm core"),
                source: wgpu::ShaderSource::Wgsl(source.clone().into()),
            });
        let params_buf = gpu.uniform("core params", &[0u8; 192]);
        let sub_bufs: Vec<wgpu::Buffer> = (0..SUB_MAX)
            .map(|s| gpu.uniform("core sub-step", bytes(&[s as u32, 0, 0, 0])))
            .collect();
        let modes = GpuModes::new(gpu, grid.n(), l, &bufs["rho"], &bufs["modes"]);

        let role_list = roles();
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
            let mut binds = Vec::new();
            let mut axes = 0u8;
            for (handle, var) in module.global_variables.iter() {
                let Some(b) = &var.binding else { continue };
                if fi[handle].is_empty() {
                    continue;
                }
                let name = var.name.clone().unwrap_or_default();
                debug_assert_eq!(b.group, 0);
                if name != "P" && name != "SUB" {
                    debug_assert_eq!(Some(b.binding), binding_of(&role_list, &name));
                }
                axes |= axes_of(&name);
                binds.push((b.binding, name));
            }
            binds.sort();
            let mut k = Kernel {
                pipeline,
                binds,
                axes,
                wg: ep.workgroup_size[0] as usize,
                groups: HashMap::new(),
            };
            let pars = if axes & 1 != 0 { 6 } else { 1 };
            let stages = if axes & 2 != 0 { 3 } else { 1 };
            let subs = if axes & 4 != 0 { SUB_MAX } else { 1 };
            for par in 0..pars {
                for stage in 0..stages {
                    for sub in 0..subs {
                        let v = Variant { par, stage, sub };
                        let entries: Vec<wgpu::BindGroupEntry> = k
                            .binds
                            .iter()
                            .map(|(binding, name)| wgpu::BindGroupEntry {
                                binding: *binding,
                                resource: match name.as_str() {
                                    "P" => params_buf.as_entire_binding(),
                                    "SUB" => sub_bufs[sub].as_entire_binding(),
                                    role => bufs[&physical(role, v)].as_entire_binding(),
                                },
                            })
                            .collect();
                        let group = gpu.device.create_bind_group(&wgpu::BindGroupDescriptor {
                            label: Some(&ep.name),
                            layout: &k.pipeline.get_bind_group_layout(0),
                            entries: &entries,
                        });
                        k.groups.insert((par, stage, sub), group);
                    }
                }
            }
            kernels.insert(ep.name.clone(), k);
        }

        let dist = &mesh.edge_dist;
        let mean = dist.iter().sum::<f64>() / dist.len() as f64;
        let min = dist.iter().cloned().fold(f64::INFINITY, f64::min);
        let nu4 = (params.a * mean).powi(4) / (64.0 * params.tau4);
        let core = GpuCore {
            gpu: gpu.clone(),
            cells: mesh.cells,
            edges: mesh.edges,
            verts: mesh.vertices,
            l,
            g,
            bufs,
            params_buf,
            kernels,
            modes,
            vert: vert.clone(),
            p: params.clone(),
            imp,
            area: mesh.cell_area.clone(),
            nu4,
            dx_ratio: mean / min,
            t_mean: vec![params.t_ref; l],
            dt: 0.0,
            hist_steps: 0,
            counter: 0,
            tr_count: 0,
            written_class: None,
            forcing: None,
            reference: None,
            couple: None,
            cycles: 3,
        };
        core.write_levels();
        Ok(core)
    }

    pub fn levels(&self) -> usize {
        self.l
    }

    /// The mean temperature of each level at the upload, which the stored
    /// temperature is the difference from.
    pub fn t_mean(&self) -> &[f64] {
        &self.t_mean
    }

    pub fn cells(&self) -> usize {
        self.cells
    }

    pub fn edges(&self) -> usize {
        self.edges
    }

    /// The step of the history: the number of steps since it started.
    pub fn history_steps(&self) -> usize {
        self.hist_steps
    }

    /// The Held and Suarez forcing that [`GpuCore::step`] applies after each
    /// step, or none.
    pub fn set_forcing(&mut self, hs: Option<HeldSuarez>) {
        self.forcing = hs;
        self.written_class = None;
    }

    /// The reference profile of the pressure force, as
    /// [`isotherm_sim::dycore::step::Core::reference`].
    pub fn set_reference(&mut self, r: Option<Reference>) {
        self.reference = r;
        self.written_class = None;
    }

    /// Adds the tendencies of the column physics to the state in each step
    /// (as `physics_mut` of the CPU core), or stops doing so with `None`.
    pub fn set_physics(&mut self, couple: Option<std::sync::Arc<crate::physics::Couple>>) {
        self.couple = couple;
    }

    /// A buffer of the core, for tests.
    pub fn buffer(&self, name: &str) -> &wgpu::Buffer {
        &self.bufs[name]
    }

    /// The values of the buffer `name`, for tests.
    pub fn read_field(&self, name: &str) -> Vec<f32> {
        let (_, ty, size) = BUFFERS
            .iter()
            .find(|(n, _, _)| *n == name)
            .expect("a buffer");
        let counts = Counts {
            cells: self.cells,
            edges: self.edges,
            verts: self.verts,
            levels: self.l,
            groups: self.g,
        };
        let n = size.count(&counts) * ty.bytes() / 4;
        self.gpu.read_f32(&self.bufs[name], n)
    }

    /// The values of the buffer `name` as words, for tests.
    pub fn read_words(&self, name: &str) -> Vec<u32> {
        let (_, ty, size) = BUFFERS
            .iter()
            .find(|(n, _, _)| *n == name)
            .expect("a buffer");
        let counts = Counts {
            cells: self.cells,
            edges: self.edges,
            verts: self.verts,
            levels: self.l,
            groups: self.g,
        };
        let n = size.count(&counts) * ty.bytes() / 4;
        let raw = self
            .gpu
            .read(&[(&self.bufs[name], (n * 4) as u64)])
            .expect("the GPU reads back");
        crate::device::u32s(&raw[0])
    }

    /// Writes words to the buffer `name`, for tests.
    pub fn write_words(&self, name: &str, words: &[u32]) {
        self.gpu
            .queue
            .write_buffer(&self.bufs[name], 0, bytes(words));
    }

    /// Writes the level tables: the hybrid coefficients, the vertical
    /// terms of the pressure, and the mean temperature.
    fn write_levels(&self) {
        let v = &self.vert;
        let mut w: Vec<f32> = Vec::new();
        for k in 0..self.l {
            w.extend([
                v.a[k] as f32,
                v.b[k] as f32,
                v.a[k + 1] as f32,
                v.b[k + 1] as f32,
            ]);
            w.extend([
                (v.a[k + 1] - v.a[k]) as f32,
                v.delta_b(k) as f32,
                v.c_coef(k) as f32,
                self.imp.dp_ref[k] as f32,
            ]);
            w.extend([
                self.t_mean[k] as f32,
                (self.t_mean[k] - self.imp.t_ref) as f32,
                0.0,
                0.0,
            ]);
        }
        self.gpu.queue.write_buffer(&self.bufs["lev"], 0, bytes(&w));
    }

    /// Takes the state and the history of a CPU core.
    pub fn upload(&mut self, s: &State, h: &History) {
        let (n, ne, l) = (self.cells, self.edges, self.l);
        // The mean temperature of each level, by area.
        let total: f64 = self.area.iter().sum();
        for k in 0..l {
            let sum: f64 = (0..n).map(|i| self.area[i] * s.t[k * n + i]).sum();
            self.t_mean[k] = (sum / total).round();
        }
        self.write_levels();
        let q = &self.gpu.queue;
        let hi: Vec<f32> = s.ps.iter().map(|&p| p as f32).collect();
        let lo: Vec<f32> =
            s.ps.iter()
                .zip(&hi)
                .map(|(&p, &h)| (p - f64::from(h)) as f32)
                .collect();
        q.write_buffer(&self.bufs["ps"], 0, bytes(&hi));
        q.write_buffer(&self.bufs["pslo"], 0, bytes(&lo));
        let put = |name: &str, src: &[f64], count: usize, offset: &[f64]| {
            let mut out = vec![0f32; count * l];
            for k in 0..l {
                for i in 0..count {
                    out[i * l + k] = (src[k * count + i] - offset[k]) as f32;
                }
            }
            q.write_buffer(&self.bufs[name], 0, bytes(&out));
        };
        let zero = vec![0.0; l];
        put("u", &s.u, ne, &zero);
        put("t", &s.t, n, &self.t_mean);
        put("q", &s.q, n, &zero);
        // The history. The step `n` has the slow terms of the steps before
        // it in the roles 1 and 2, and the linear terms of the step before in
        // the old buffer.
        self.counter = 0;
        let slow = |role: usize| format!("{}", (3 - role) % 3);
        for (base, count, arrays) in [
            ("slow_u", ne, &h.slow_u),
            ("slow_t", n, &h.slow_t),
            ("slow_f", ne, &h.slow_f),
        ] {
            for role in 1..3 {
                put(
                    &format!("{base}_p{}", slow(role)),
                    &arrays[role - 1],
                    count,
                    &zero,
                );
            }
        }
        put("lin_u_p1", &h.lin_u, ne, &zero);
        put("lin_t_p1", &h.lin_t, n, &zero);
        put("un_p1", &h.un, ne, &zero);
        put("tr_flux", &h.tr_flux, ne, &zero);
        put("tr_mass", &h.tr_mass, n, &zero);
        // The modes: `modes[i * 4g + m]`.
        let gg = self.g * 4;
        let mut m = vec![0f32; n * gg];
        for mode in 0..l {
            for i in 0..n {
                m[i * gg + mode] = h.modes[mode * n + i] as f32;
            }
        }
        q.write_buffer(&self.bufs["modes"], 0, bytes(&m));
        self.hist_steps = h.steps;
        self.tr_count = h.tr_count;
        if h.dt > 0.0 {
            self.prepare_dt(h.dt);
        } else {
            self.dt = 0.0;
        }
        self.written_class = None;
    }

    /// The state: the surface pressure, the wind, the temperature, and the
    /// mixing ratio, in the layout of the CPU core.
    pub fn read_state(&self) -> State {
        let (n, ne, l) = (self.cells, self.edges, self.l);
        let mut s = State::new(n, ne, l);
        let hi = self.read_field("ps");
        let lo = self.read_field("pslo");
        for i in 0..n {
            s.ps[i] = f64::from(hi[i]) + f64::from(lo[i]);
        }
        let get = |name: &str, count: usize, offset: &[f64], out: &mut [f64]| {
            let v = self.read_field(name);
            for k in 0..l {
                for i in 0..count {
                    out[k * count + i] = f64::from(v[i * l + k]) + offset[k];
                }
            }
        };
        let zero = vec![0.0; l];
        get("u", ne, &zero, &mut s.u);
        get("t", n, &self.t_mean, &mut s.t);
        get("q", n, &zero, &mut s.q);
        s
    }

    /// A cell-level field of the core as `[level][cell]`, in f64.
    pub fn level_major(&self, values: &[f32], count: usize) -> Vec<f64> {
        let l = self.l;
        let mut out = vec![0.0; count * l];
        for k in 0..l {
            for i in 0..count {
                out[k * count + i] = f64::from(values[i * l + k]);
            }
        }
        out
    }

    /// The length of the last step, in s.
    pub fn step_length(&self) -> f64 {
        self.dt
    }

    /// Sets the steps of the core in one move of the tracers; 0 takes them
    /// from the tracer step of the parameters.
    pub fn set_tracer_every(&mut self, steps: usize) {
        self.p.tracer_every = steps;
    }

    /// The steps of the core in one move of the tracers that the model set,
    /// or 0.
    pub fn tracer_setting(&self) -> usize {
        self.p.tracer_every
    }

    fn tracer_every(&self, dt: f64) -> usize {
        match self.p.tracer_every {
            0 => ((self.p.tracer_step / dt + 0.25).floor() as usize).clamp(1, MAX_TRACER_STEPS),
            k => k,
        }
    }

    /// The number of sub-steps of the damping.
    fn damp_substeps(&self, dt: f64) -> usize {
        let rate = self.p.div_factor.max(1.0) * self.dx_ratio.powi(4) / self.p.tau4;
        ((rate * dt).ceil() as usize).max(1)
    }

    /// Prepares the solve for the step length `dt`.
    fn prepare_dt(&mut self, dt: f64) {
        self.dt = dt;
        self.modes.set_dt(dt, self.p.a, &self.imp.lambda);
        self.written_class = None;
    }

    /// The parameters of a step of the class `class`: 0 and 1 are the
    /// first two steps of a history, 2 the steps after them.
    fn write_params(&mut self, class: usize) {
        let dt = self.dt;
        let (ws, trap): ([f64; 3], bool) = match class {
            0 => ([1.0, 0.0, 0.0], true),
            1 => ([1.5, -0.5, 0.0], true),
            _ => ([23.0 / 12.0, -16.0 / 12.0, 5.0 / 12.0], false),
        };
        let (old, b) = if trap { (0.5, 0.5) } else { (0.25, 0.75) };
        let nsub = self.damp_substeps(dt);
        let hs = self.forcing.unwrap_or_default();
        let top = self.p.sponge.map(|t| t.max(4.0 * dt));
        let sponge = top.map_or(1.0, |t| 1.0 / (1.0 + dt / t));
        let rf = self
            .reference
            .unwrap_or_else(|| Reference::isothermal(self.imp.t_ref, self.vert.p_ref));
        let f = |x: f64| (x as f32).to_bits();
        let words: [u32; 48] = [
            self.cells as u32,
            self.edges as u32,
            self.verts as u32,
            self.l as u32,
            f(1.0 / self.p.a),
            f(self.p.a),
            f(dt),
            f(b * dt),
            f(ws[0]),
            f(ws[1]),
            f(ws[2]),
            f(old),
            f(b),
            u32::from(trap),
            class as u32,
            self.g as u32,
            f(R * self.imp.t_ref / self.imp.p_ref),
            f(self.vert.p_ref),
            f(self.imp.t_ref),
            f(KAPPA),
            f(self.nu4),
            f(self.p.div_factor),
            f(dt / nsub as f64),
            f(sponge),
            nsub as u32,
            u32::from(self.p.heating),
            SUB_MAX as u32,
            64,
            f(CP),
            f(R),
            f(self.p.gravity),
            0,
            f(hs.k_a),
            f(hs.k_s),
            f(hs.k_f),
            f(hs.sigma_b),
            f(hs.delta_t),
            f(hs.delta_theta),
            f(hs.t_min),
            f(hs.p0),
            FRAC_BITS,
            0,
            0,
            0,
            f(rf.t0),
            f(rf.p0),
            f(rf.c),
            f(rf.t_top),
        ];
        self.gpu
            .queue
            .write_buffer(&self.params_buf, 0, bytes(&words));
        self.modes.set_trap(trap);
        self.written_class = Some(class);
    }

    /// One dispatch of the kernel `name` over `threads` threads, or over
    /// `threads / workgroup size` groups.
    fn go(&self, pass: &mut wgpu::ComputePass, name: &str, v: Variant, threads: usize) {
        let k = &self.kernels[name];
        let key = (
            if k.axes & 1 != 0 { v.par } else { 0 },
            if k.axes & 2 != 0 { v.stage } else { 0 },
            if k.axes & 4 != 0 { v.sub } else { 0 },
        );
        let groups = threads.div_ceil(k.wg).max(1);
        let x = groups.min(65535);
        pass.set_pipeline(&k.pipeline);
        pass.set_bind_group(0, &k.groups[&key], &[]);
        pass.dispatch_workgroups(x as u32, groups.div_ceil(x) as u32, 1);
    }

    /// The number of threads of a kernel of a domain.
    fn threads(&self, dom: Dom) -> usize {
        match dom {
            Dom::Cl => self.cells * self.l,
            Dom::El => self.edges * self.l,
            Dom::Vl => self.verts * self.l,
            Dom::Col => self.cells * 32,
            Dom::E => self.edges,
            Dom::C => self.cells,
            Dom::Cg => self.cells * self.g,
        }
    }

    fn encode_list(&self, pass: &mut wgpu::ComputePass, v: Variant, list: &[(&str, Dom)]) {
        for (name, dom) in list {
            self.go(pass, name, v, self.threads(*dom));
        }
    }

    /// Encodes one step of the dynamics, from the state to the new state.
    fn encode_dynamics(&self, pass: &mut wgpu::ComputePass, v: Variant) {
        self.go(pass, "terms_cells", v, self.threads(Dom::Cl));
        if self.tr_count == 0 {
            self.go(pass, "tr_mass_copy", v, self.threads(Dom::Cl));
        }
        self.encode_list(pass, v, TENDENCY);
        self.encode_list(pass, v, PREDICTOR);
        // The first steps of a history start from modes at rest.
        let cycles = if self.hist_steps < 3 {
            self.cycles + 3
        } else {
            self.cycles
        };
        self.modes.encode(pass, cycles);
        self.encode_list(pass, v, UPDATE);
    }

    /// The seconds that each kernel of a step takes, from `reps` dispatches
    /// of it one after the other. For the measurement of the kernels.
    pub fn profile(&mut self, dt: f64, reps: usize) -> Vec<(String, f64)> {
        if (dt - self.dt).abs() > 1e-9 * dt {
            self.prepare_dt(dt);
        }
        self.write_params(2);
        let v = Variant {
            par: 0,
            stage: 0,
            sub: 0,
        };
        let mut out = Vec::new();
        let all: Vec<(&str, Dom)> =
            [&[("terms_cells", Dom::Cl)][..], TENDENCY, PREDICTOR, UPDATE].concat();
        for (name, dom) in all {
            let run = |this: &Self, n: usize| {
                let mut enc = this.gpu.device.create_command_encoder(&Default::default());
                {
                    let mut pass = enc.begin_compute_pass(&Default::default());
                    for _ in 0..n {
                        this.go(&mut pass, name, v, this.threads(dom));
                    }
                }
                this.gpu.queue.submit([enc.finish()]);
                let _ = this.gpu.read_f32(&this.bufs["ps"], 1);
            };
            run(self, 4);
            let t0 = std::time::Instant::now();
            run(self, reps);
            out.push((name.to_string(), t0.elapsed().as_secs_f64() / reps as f64));
        }
        let run_modes = |this: &Self, n: usize| {
            let mut enc = this.gpu.device.create_command_encoder(&Default::default());
            {
                let mut pass = enc.begin_compute_pass(&Default::default());
                for _ in 0..n {
                    this.modes.encode(&mut pass, this.cycles);
                }
            }
            this.gpu.queue.submit([enc.finish()]);
            let _ = this.gpu.read_f32(&this.bufs["ps"], 1);
        };
        run_modes(self, 2);
        let t0 = std::time::Instant::now();
        run_modes(self, reps / 4);
        out.push((
            format!("modes, {} cycles", self.cycles),
            t0.elapsed().as_secs_f64() / (reps / 4) as f64,
        ));
        out.extend(self.modes.profile(reps));
        out
    }

    /// Encodes the move of the tracers with the sum of the fluxes.
    fn encode_move(&self, pass: &mut wgpu::ComputePass, v: Variant) {
        let (nc, ne) = (self.cells * self.l, self.edges * self.l);
        let go = |pass: &mut wgpu::ComputePass, name: &str, var: Variant, threads: usize| {
            self.go(pass, name, var, threads)
        };
        go(pass, "tr_courant", v, self.l * 256);
        go(pass, "tr_work_init", v, nc);
        for sub in 0..SUB_MAX {
            let sv = Variant { sub, ..v };
            go(pass, "tr_start", sv, nc);
            for (stage, apply) in ["tr_apply0", "tr_apply1", "tr_apply2"].iter().enumerate() {
                let sv = Variant { sub, stage, ..v };
                go(pass, "tr_edge_flux", sv, ne);
                go(pass, "tr_ratio_cells", sv, nc);
                go(pass, apply, sv, nc);
            }
        }
        go(pass, "tr_divf", v, nc);
        go(pass, "tr_vert", v, self.cells * 32);
        go(pass, "tr_clear", v, ne);
    }

    /// Encodes the damping of a step.
    fn encode_damping(&self, pass: &mut wgpu::ComputePass, v: Variant, dt: f64) {
        let (nc, ne, nv) = (
            self.cells * self.l,
            self.edges * self.l,
            self.verts * self.l,
        );
        let go = |pass: &mut wgpu::ComputePass, name: &str, threads: usize| {
            self.go(pass, name, v, threads)
        };
        for s in 0..self.damp_substeps(dt) {
            go(pass, if s == 0 { "cov_d0" } else { "cov_new" }, nc);
            go(pass, "div_d1", nc);
            go(pass, "zeta_d1", nv);
            go(pass, "lap_e2", ne);
            go(pass, "cov_e2", nc);
            go(pass, "div_d2", nc);
            go(pass, "zeta_d2", nv);
            go(pass, "apply_u", ne);
            go(pass, "lap_t1", nc);
            go(pass, "lap_t2", nc);
        }
        if self.p.sponge.is_some() {
            go(pass, "sponge_u", self.edges);
        }
        if self.p.heating {
            go(pass, "cov_new", nc);
            go(pass, "heat_t", nc);
        }
    }

    /// Moves the tracers with the fluxes of the steps since the last move.
    /// Call it before the code reads or changes `q`.
    pub fn flush_tracers(&mut self) {
        if self.tr_count == 0 {
            return;
        }
        if self.written_class.is_none() {
            self.write_params(self.hist_steps.min(2));
        }
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            let v = Variant {
                par: self.counter % 6,
                stage: 0,
                sub: 0,
            };
            self.encode_move(&mut pass, v);
        }
        self.gpu.queue.submit([enc.finish()]);
        self.tr_count = 0;
    }

    /// Runs `steps` steps of `dt` seconds, with the forcing if there is one.
    /// A new `dt` restarts the history, as the CPU core does.
    pub fn step(&mut self, steps: usize, dt: f64) {
        if (dt - self.dt).abs() > 1e-9 * dt {
            self.flush_tracers();
            self.hist_steps = 0;
            self.prepare_dt(dt);
        }
        let every = self.tracer_every(dt);
        if let Some(c) = &self.couple {
            c.set_dt(dt);
        }
        let mut enc = Some(self.gpu.device.create_command_encoder(&Default::default()));
        let mut pass = Some(
            enc.as_mut()
                .unwrap()
                .begin_compute_pass(&Default::default())
                .forget_lifetime(),
        );
        let mut encoded = 0;
        for _ in 0..steps {
            let class = self.hist_steps.min(2);
            if self.written_class != Some(class) {
                drop(pass.take());
                self.gpu.queue.submit([enc.take().unwrap().finish()]);
                self.write_params(class);
                enc = Some(self.gpu.device.create_command_encoder(&Default::default()));
                pass = Some(
                    enc.as_mut()
                        .unwrap()
                        .begin_compute_pass(&Default::default())
                        .forget_lifetime(),
                );
            }
            let v = Variant {
                par: self.counter % 6,
                stage: 0,
                sub: 0,
            };
            let p = pass.as_mut().unwrap();
            self.encode_dynamics(p, v);
            self.tr_count += 1;
            if self.tr_count >= every {
                self.encode_move(p, v);
                self.tr_count = 0;
            }
            self.encode_damping(p, v, dt);
            if self.forcing.is_some() {
                self.go(p, "hs_t", v, self.cells * self.l);
                self.go(p, "hs_u", v, self.edges * self.l);
            }
            if let Some(c) = &self.couple {
                c.encode_add(p);
            }
            self.counter += 1;
            self.hist_steps += 1;
            encoded += 1;
            if encoded % STEPS_PER_SUBMIT == 0 {
                drop(pass.take());
                self.gpu.queue.submit([enc.take().unwrap().finish()]);
                enc = Some(self.gpu.device.create_command_encoder(&Default::default()));
                pass = Some(
                    enc.as_mut()
                        .unwrap()
                        .begin_compute_pass(&Default::default())
                        .forget_lifetime(),
                );
            }
        }
        drop(pass.take());
        self.gpu.queue.submit([enc.take().unwrap().finish()]);
    }

    /// Runs the phases of one step that the CPU `probe_step` runs, without
    /// the transport, the damping, and the history: the tendency, the slow
    /// terms, the implicit step. The buffers of the phases stay for the
    /// tests, and the state is the new state of the implicit step.
    pub fn probe_step(&mut self, dt: f64) {
        if (dt - self.dt).abs() > 1e-9 * dt {
            self.flush_tracers();
            self.hist_steps = 0;
            self.prepare_dt(dt);
        }
        let class = self.hist_steps.min(2);
        self.write_params(class);
        let v = Variant {
            par: self.counter % 6,
            stage: 0,
            sub: 0,
        };
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            self.encode_dynamics(&mut pass, v);
        }
        self.gpu.queue.submit([enc.finish()]);
    }

    /// Runs the damping of a step of `dt`.
    pub fn damp(&mut self, dt: f64) {
        if (dt - self.dt).abs() > 1e-9 * dt {
            self.prepare_dt(dt);
        }
        self.write_params(self.hist_steps.min(2));
        let v = Variant {
            par: self.counter % 6,
            stage: 0,
            sub: 0,
        };
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            self.encode_damping(&mut pass, v, dt);
        }
        self.gpu.queue.submit([enc.finish()]);
    }

    /// Applies the Held and Suarez forcing for a step of `dt`.
    pub fn apply_forcing(&mut self, dt: f64) {
        if (dt - self.dt).abs() > 1e-9 * dt {
            self.prepare_dt(dt);
        }
        self.write_params(self.hist_steps.min(2));
        let v = Variant {
            par: self.counter % 6,
            stage: 0,
            sub: 0,
        };
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            self.go(&mut pass, "hs_t", v, self.cells * self.l);
            self.go(&mut pass, "hs_u", v, self.edges * self.l);
        }
        self.gpu.queue.submit([enc.finish()]);
    }

    /// The exact sums and the largest wind of the state.
    pub fn sums(&mut self) -> Sums {
        if self.dt == 0.0 {
            self.dt = 1.0;
        }
        self.write_params(self.hist_steps.min(2));
        let v = Variant {
            par: 0,
            stage: 0,
            sub: 0,
        };
        let mut out = Vec::new();
        for name in [
            "sum_mass",
            "sum_kinetic",
            "sum_internal",
            "sum_potential",
            "sum_tracer",
        ] {
            let mut enc = self.gpu.device.create_command_encoder(&Default::default());
            {
                let mut pass = enc.begin_compute_pass(&Default::default());
                self.go(&mut pass, name, v, 64 * 256);
                self.go(&mut pass, "sum_final", v, 16);
            }
            self.gpu.queue.submit([enc.finish()]);
            out.push(decode(&self.read_words("sum_out")[..16]));
        }
        self.gpu
            .queue
            .write_buffer(&self.bufs["wmax"], 0, bytes(&[0u32; 4]));
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            self.go(&mut pass, "max_wind", v, self.cells * self.l);
        }
        self.gpu.queue.submit([enc.finish()]);
        let w = self.read_words("wmax")[0];
        let area = self.p.a * self.p.a;
        let g = self.p.gravity;
        Sums {
            mass: out[0] * area / g,
            kinetic: out[1] * area / g,
            internal: out[2] * area / g,
            potential: out[3] * area / g,
            tracer_mass: out[4] * area / g,
            max_wind: f64::from(f32::from_bits(w)).sqrt(),
        }
    }

    /// The sum of the values of `probe[..cells * levels]`, exactly, as an
    /// integer number of units of 2^-FRAC_BITS and as f64. For tests.
    pub fn sum_probe(&mut self, values: &[f32]) -> (i128, f64) {
        if self.dt == 0.0 {
            self.dt = 1.0;
        }
        self.write_params(self.hist_steps.min(2));
        let mut padded = vec![0f32; self.cells * self.l];
        padded[..values.len()].copy_from_slice(values);
        self.gpu
            .queue
            .write_buffer(&self.bufs["probe"], 0, bytes(&padded));
        let v = Variant {
            par: 0,
            stage: 0,
            sub: 0,
        };
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            self.go(&mut pass, "sum_probe", v, 64 * 256);
            self.go(&mut pass, "sum_final", v, 16);
        }
        self.gpu.queue.submit([enc.finish()]);
        let digits = self.read_words("sum_out");
        let fixed = fixed_of(&digits[..16]);
        (fixed, fixed as f64 / (FRAC_BITS as f64).exp2())
    }

    /// Adds the increment `inc` to the surface pressure of each cell
    /// `count` times, in the compensated pair of the step. For tests.
    pub fn add_to_surface_pressure(&mut self, inc: f32, count: usize) {
        if self.dt == 0.0 {
            self.dt = 1.0;
        }
        self.write_params(self.hist_steps.min(2));
        let mut p = vec![0f32; self.cells * self.l];
        p[0] = inc;
        self.gpu
            .queue
            .write_buffer(&self.bufs["probe"], 0, bytes(&p));
        self.gpu
            .queue
            .write_buffer(&self.params_buf, 14 * 4, bytes(&[count as u32]));
        let v = Variant {
            par: 0,
            stage: 0,
            sub: 0,
        };
        let mut enc = self.gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = enc.begin_compute_pass(&Default::default());
            self.go(&mut pass, "ps_add_test", v, self.cells);
        }
        self.gpu.queue.submit([enc.finish()]);
        self.written_class = None;
    }
}

/// The values of [`GpuCore::sums`] in SI units.
#[derive(Clone, Copy, Debug)]
pub struct Sums {
    /// The mass of the air in kg.
    pub mass: f64,
    pub kinetic: f64,
    pub internal: f64,
    pub potential: f64,
    /// The mass of the tracer in kg.
    pub tracer_mass: f64,
    /// The largest speed of the vectors of the cells, in m/s.
    pub max_wind: f64,
}

/// The integer of 16 digits: 8 digits of 12 bits for the positive terms and
/// 8 for the negative ones.
fn fixed_of(d: &[u32]) -> i128 {
    let side = |o: usize| -> i128 {
        (0..8)
            .map(|k| (i128::from(d[o + k])) << (12 * k))
            .sum::<i128>()
    };
    side(0) - side(8)
}

fn decode(d: &[u32]) -> f64 {
    fixed_of(d) as f64 / (FRAC_BITS as f64).exp2()
}
