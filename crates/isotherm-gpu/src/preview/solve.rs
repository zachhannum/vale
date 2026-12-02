//! The multigrid solve of the implicit step on the GPU, in f32.
//!
//! Each step encodes a fixed number of V-cycles. Each cycle starts with the
//! norm of the residual and a gate. The gate sets the dispatch arguments of
//! the rest of the solve to 0 once the solve stops, so the solve needs no
//! readback.

use isotherm_sim::Grid;
use isotherm_sim::ops::{STENCIL_WIDTH, Stencil};
use isotherm_sim::solver::{COARSEST, OMEGA, diagonals, face_sizes};

use crate::device::Gpu;

/// The WGSL source of the solve.
pub const SOLVE_WGSL: &str = include_str!("../shaders/preview_solve.wgsl");

/// The residual, relative to `b`, where a solve on the GPU stops.
pub const TOLERANCE: f32 = 1e-5;
/// The V-cycles that each step encodes.
pub const CYCLES: u32 = 12;
/// The residual, relative to its `b`, where the solve of the coarsest grid
/// stops.
pub const COARSE_TOLERANCE: f32 = 1e-4;
/// The largest number of iterations of the solve of the coarsest grid.
pub const COARSE_ITERATIONS: u32 = 200;
/// The most cells of the coarsest grid, the size of its buffers in the
/// memory of a workgroup.
pub const MAX_COARSE_CELLS: usize = 384;

const GROUP: u32 = 64;

/// The size of the buffers of a row of `Row` in `solve.wgsl`.
const ROW_BYTES: u64 = 20;

/// The buffers of one grid of the multigrid.
struct Level {
    count: u32,
    uniform: wgpu::Buffer,
    cols: wgpu::Buffer,
    wts: wgpu::Buffer,
    rows: wgpu::Buffer,
    xa: wgpu::Buffer,
    xb: wgpu::Buffer,
    /// The interpolation table of each cell from the next coarser grid.
    table: Option<wgpu::Buffer>,
}

/// The bind groups of one level.
struct Groups {
    sweep_ab: wgpu::BindGroup,
    sweep_ba: wgpu::BindGroup,
    /// To the next coarser grid: its preparation and the restriction.
    prepare_coarse: Option<wgpu::BindGroup>,
    restrict: Option<wgpu::BindGroup>,
    prolong: Option<wgpu::BindGroup>,
}

struct Pipelines {
    prepare_fine: wgpu::ComputePipeline,
    prepare_coarse: wgpu::ComputePipeline,
    sweep: wgpu::ComputePipeline,
    restrict: wgpu::ComputePipeline,
    prolong: wgpu::ComputePipeline,
    norm: wgpu::ComputePipeline,
    gate: wgpu::ComputePipeline,
    reset: wgpu::ComputePipeline,
    coarse_solve: wgpu::ComputePipeline,
}

/// The state of a solve, as `SolveState` in `solve.wgsl`.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SolveStats {
    pub cycles: u32,
    pub limit: f32,
    pub residual: f32,
}

/// The multigrid on the GPU.
pub struct GpuSolver {
    levels: Vec<Level>,
    groups: Vec<Groups>,
    pipelines: Pipelines,
    hemi: wgpu::Buffer,
    state: wgpu::Buffer,
    args: wgpu::Buffer,
    args_len: u32,
    prepare_fine: wgpu::BindGroup,
    norm: wgpu::BindGroup,
    gate: wgpu::BindGroup,
    reset: wgpu::BindGroup,
    coarse: wgpu::BindGroup,
}

/// The stencil of a grid in the layout of `solve.wgsl`: 14 words for each
/// row, and 13 weights for each row and then 26 for each mixed row.
fn stencil_tables(stencil: &Stencil) -> (Vec<u32>, Vec<f32>) {
    let rows = stencil.columns().len();
    let mut index = vec![0u32; rows];
    for (k, (row, _, _)) in stencil.mixed().iter().enumerate() {
        index[*row as usize] = k as u32;
    }
    let mut cols = Vec::with_capacity(rows * (STENCIL_WIDTH + 1));
    for (i, (c, class)) in stencil.columns().iter().zip(stencil.class()).enumerate() {
        cols.extend_from_slice(c);
        cols.push(u32::from(*class) | (index[i] << 2));
    }
    let mut wts: Vec<f32> = stencil
        .weights()
        .iter()
        .flat_map(|w| w.map(|x| x as f32))
        .collect();
    for (_, base, part) in stencil.mixed() {
        wts.extend(base.map(|x| x as f32));
        wts.extend(part.map(|x| x as f32));
    }
    (cols, wts)
}

/// The interpolation table of each cell of `fine` from `coarse`.
fn prolong_table(fine: &Grid, coarse: &Grid) -> Vec<[u32; 4]> {
    let n = fine.n();
    let diagonal: Vec<[u32; 4]> = (0..coarse.len()).map(|c| diagonals(coarse, c)).collect();
    let mut table = vec![[0; 4]; fine.len()];
    for face in 0..isotherm_sim::grid::FACES {
        for y in 0..n {
            for x in 0..n {
                let c = coarse.index(face, x / 2, y / 2);
                let edges = coarse.edges(c);
                table[fine.index(face, x, y)] = [
                    c as u32,
                    edges[x % 2].neighbor,
                    edges[2 + y % 2].neighbor,
                    diagonal[c][x % 2 + 2 * (y % 2)],
                ];
            }
        }
    }
    table
}

fn level_uniform(
    count: usize,
    coarse_count: usize,
    n: usize,
    c: f64,
    tolerance: f32,
    max_iterations: u32,
) -> Vec<u8> {
    let mut bytes = Vec::with_capacity(32);
    for v in [count as u32, coarse_count as u32, n as u32, max_iterations] {
        bytes.extend(v.to_le_bytes());
    }
    for v in [c as f32, OMEGA as f32, tolerance] {
        bytes.extend(v.to_le_bytes());
    }
    bytes.extend(CYCLES.to_le_bytes());
    bytes
}

impl GpuSolver {
    /// The solver of `diag·x − c ∇²(w·x) = b` on `grid`. `Err` if the
    /// coarsest grid has more than [`MAX_COARSE_CELLS`] cells.
    pub fn new(gpu: &Gpu, grid: &Grid, c: f64) -> Result<GpuSolver, String> {
        let sizes = face_sizes(grid.n());
        let coarsest = sizes.last().copied().unwrap_or(grid.n());
        if isotherm_sim::grid::FACES * coarsest * coarsest > MAX_COARSE_CELLS {
            return Err(format!(
                "The GPU solve needs a grid that halves to {COARSEST} cells, and {} does not.",
                grid.n()
            ));
        }
        let coarse: Vec<Grid> = sizes[1..].iter().map(|&n| Grid::new(n)).collect();
        let grid_of = |k: usize| if k == 0 { grid } else { &coarse[k - 1] };
        let mut levels: Vec<Level> = Vec::with_capacity(sizes.len());
        for (k, &n) in sizes.iter().enumerate() {
            let g = grid_of(k);
            let count = g.len();
            let coarse_count = sizes.get(k + 1).map_or(0, |&m| 6 * m * m);
            let (tolerance, iterations) = if k + 1 == sizes.len() {
                (COARSE_TOLERANCE, COARSE_ITERATIONS)
            } else {
                (TOLERANCE, 0)
            };
            let (cols, wts) = stencil_tables(&Stencil::new(g));
            let mut rows = vec![0f32; count * 5];
            for i in 0..count {
                rows[i * 5 + 4] = g.area(i) as f32;
            }
            let x = vec![0u8; count * 4];
            if k > 0 {
                let table = prolong_table(grid_of(k - 1), g);
                levels[k - 1].table =
                    Some(gpu.storage("isotherm prolong", bytemuck::cast_slice(&table)));
            }
            levels.push(Level {
                count: count as u32,
                uniform: gpu.uniform(
                    "isotherm level",
                    &level_uniform(count, coarse_count, n, c, tolerance, iterations),
                ),
                cols: gpu.storage("isotherm stencil columns", bytemuck::cast_slice(&cols)),
                wts: gpu.storage("isotherm stencil weights", bytemuck::cast_slice(&wts)),
                rows: gpu.storage("isotherm rows", bytemuck::cast_slice(&rows)),
                xa: gpu.storage("isotherm x", &x),
                xb: gpu.storage("isotherm x", &x),
                table: None,
            });
        }
        let pipelines = Pipelines {
            prepare_fine: gpu.pipeline("preview prepare fine", SOLVE_WGSL, "prepare_fine"),
            prepare_coarse: gpu.pipeline("preview prepare coarse", SOLVE_WGSL, "prepare_coarse"),
            sweep: gpu.pipeline("isotherm sweep", SOLVE_WGSL, "sweep"),
            restrict: gpu.pipeline("isotherm restrict", SOLVE_WGSL, "restrict_residual"),
            prolong: gpu.pipeline("isotherm prolong", SOLVE_WGSL, "prolong"),
            norm: gpu.pipeline("isotherm norm", SOLVE_WGSL, "norm"),
            gate: gpu.pipeline("isotherm gate", SOLVE_WGSL, "gate"),
            reset: gpu.pipeline("isotherm reset", SOLVE_WGSL, "reset"),
            coarse_solve: gpu.pipeline("isotherm coarse solve", SOLVE_WGSL, "coarse_solve"),
        };
        let hemi = gpu.uniform(
            "isotherm hemispheres",
            bytemuck::cast_slice(&[1.0f32, 1.0, 0.0, 0.0]),
        );
        // One entry of arguments for each level, one for the coarsest solve,
        // and one for the norm.
        let mut full: Vec<u32> = levels
            .iter()
            .flat_map(|l| [l.count.div_ceil(GROUP), 1, 1])
            .collect();
        full.extend([1, 1, 1, levels[0].count.div_ceil(256), 1, 1]);
        let args_len = full.len() as u32;
        let args = gpu.buffer(
            "isotherm solve arguments",
            bytemuck::cast_slice(&full),
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::INDIRECT
                | wgpu::BufferUsages::COPY_DST,
        );
        let full_args = gpu.storage("isotherm full arguments", bytemuck::cast_slice(&full));
        let state = gpu.zeros("isotherm solve state", 32);
        let partials = gpu.zeros(
            "isotherm partial norms",
            u64::from(levels[0].count.div_ceil(256)) * 4,
        );
        let p = &pipelines;
        let mut groups = Vec::with_capacity(levels.len());
        for k in 0..levels.len() {
            let l = &levels[k];
            let next = levels.get(k + 1);
            let common = |x: &wgpu::Buffer, out: &wgpu::Buffer| {
                gpu.group(
                    &p.sweep,
                    &[
                        (0, &l.uniform),
                        (1, &hemi),
                        (2, &l.cols),
                        (3, &l.wts),
                        (4, &l.rows),
                        (5, x),
                        (6, out),
                    ],
                )
            };
            groups.push(Groups {
                sweep_ab: common(&l.xa, &l.xb),
                sweep_ba: common(&l.xb, &l.xa),
                prepare_coarse: next.map(|c| {
                    gpu.group(
                        &p.prepare_coarse,
                        &[
                            (0, &l.uniform),
                            (1, &hemi),
                            (4, &l.rows),
                            (7, &c.cols),
                            (8, &c.wts),
                            (9, &c.rows),
                            (10, &c.xa),
                        ],
                    )
                }),
                restrict: next.map(|c| {
                    gpu.group(
                        &p.restrict,
                        &[
                            (0, &l.uniform),
                            (1, &hemi),
                            (2, &l.cols),
                            (3, &l.wts),
                            (4, &l.rows),
                            (5, &l.xa),
                            (9, &c.rows),
                            (10, &c.xa),
                        ],
                    )
                }),
                prolong: next.map(|c| {
                    gpu.group(
                        &p.prolong,
                        &[
                            (0, &l.uniform),
                            (5, &l.xa),
                            (10, &c.xa),
                            (11, l.table.as_ref().expect("a table")),
                        ],
                    )
                }),
            });
        }
        let first = &levels[0];
        let last = levels.last().expect("a level");
        let prepare_fine = gpu.group(
            &p.prepare_fine,
            &[
                (0, &first.uniform),
                (1, &hemi),
                (2, &first.cols),
                (3, &first.wts),
                (4, &first.rows),
                (5, &first.xa),
            ],
        );
        let norm = gpu.group(
            &p.norm,
            &[
                (0, &first.uniform),
                (1, &hemi),
                (2, &first.cols),
                (3, &first.wts),
                (4, &first.rows),
                (5, &first.xa),
                (12, &partials),
            ],
        );
        let gate = gpu.group(
            &p.gate,
            &[
                (0, &first.uniform),
                (12, &partials),
                (13, &state),
                (14, &args),
            ],
        );
        let reset = gpu.group(&p.reset, &[(13, &state), (14, &args), (15, &full_args)]);
        let coarse = gpu.group(
            &p.coarse_solve,
            &[
                (0, &last.uniform),
                (1, &hemi),
                (2, &last.cols),
                (3, &last.wts),
                (4, &last.rows),
                (5, &last.xa),
            ],
        );
        Ok(GpuSolver {
            levels,
            groups,
            pipelines,
            hemi,
            state,
            args,
            args_len,
            prepare_fine,
            norm,
            gate,
            reset,
            coarse,
        })
    }

    /// The rows of the finest grid: `diag`, `w`, the inverse of the
    /// diagonal, `b`, and the area, as 5 floats for each cell.
    pub fn rows(&self) -> &wgpu::Buffer {
        &self.levels[0].rows
    }

    /// The stencil columns and weights of the finest grid.
    pub fn finest_stencil(&self) -> (&wgpu::Buffer, &wgpu::Buffer) {
        (&self.levels[0].cols, &self.levels[0].wts)
    }

    /// The solution on the finest grid.
    pub fn x(&self) -> &wgpu::Buffer {
        &self.levels[0].xa
    }

    /// The uniform buffer of the coefficients of the Laplacian in the south
    /// and in the north, as 4 floats.
    pub fn hemispheres(&self) -> &wgpu::Buffer {
        &self.hemi
    }

    /// The buffer of the state of the last solve, 32 bytes.
    pub fn state(&self) -> &wgpu::Buffer {
        &self.state
    }

    /// The bytes of the tables and the buffers on the GPU.
    pub fn bytes(&self) -> u64 {
        self.levels
            .iter()
            .map(|l| {
                l.cols.size()
                    + l.wts.size()
                    + l.rows.size()
                    + l.xa.size()
                    + l.xb.size()
                    + l.table.as_ref().map_or(0, wgpu::Buffer::size)
            })
            .sum::<u64>()
            + u64::from(self.args_len) * 8
            + u64::from(self.levels[0].count.div_ceil(256)) * 4
    }

    /// Encodes a solve from `x = 0`, with the rows of the finest grid and
    /// the coefficients of the hemispheres in their buffers.
    pub fn encode(&self, pass: &mut wgpu::ComputePass) {
        self.encode_in(pass, CYCLES);
    }

    /// Encodes a solve from `x = 0` in at most `cycles` V-cycles.
    pub fn encode_in(&self, pass: &mut wgpu::ComputePass, cycles: u32) {
        let p = &self.pipelines;
        pass.set_pipeline(&p.reset);
        pass.set_bind_group(0, &self.reset, &[]);
        pass.dispatch_workgroups(self.args_len.div_ceil(GROUP), 1, 1);
        pass.set_pipeline(&p.prepare_fine);
        pass.set_bind_group(0, &self.prepare_fine, &[]);
        pass.dispatch_workgroups(self.levels[0].count.div_ceil(GROUP), 1, 1);
        pass.set_pipeline(&p.prepare_coarse);
        for k in 0..self.levels.len() - 1 {
            pass.set_bind_group(
                0,
                self.groups[k].prepare_coarse.as_ref().expect("a group"),
                &[],
            );
            pass.dispatch_workgroups(self.levels[k + 1].count.div_ceil(GROUP), 1, 1);
        }
        for _ in 0..cycles.min(CYCLES) {
            self.encode_check(pass);
            self.encode_cycle(pass, 0);
        }
        self.encode_check(pass);
    }

    fn level_args(&self, k: usize) -> u64 {
        (k * 12) as u64
    }

    fn encode_check(&self, pass: &mut wgpu::ComputePass) {
        let p = &self.pipelines;
        let n = self.levels.len();
        pass.set_pipeline(&p.norm);
        pass.set_bind_group(0, &self.norm, &[]);
        pass.dispatch_workgroups_indirect(&self.args, self.level_args(n + 1));
        pass.set_pipeline(&p.gate);
        pass.set_bind_group(0, &self.gate, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }

    fn encode_cycle(&self, pass: &mut wgpu::ComputePass, k: usize) {
        let p = &self.pipelines;
        let n = self.levels.len();
        if k + 1 == n {
            pass.set_pipeline(&p.coarse_solve);
            pass.set_bind_group(0, &self.coarse, &[]);
            pass.dispatch_workgroups_indirect(&self.args, self.level_args(n));
            return;
        }
        let g = &self.groups[k];
        let here = self.level_args(k);
        pass.set_pipeline(&p.sweep);
        pass.set_bind_group(0, &g.sweep_ab, &[]);
        pass.dispatch_workgroups_indirect(&self.args, here);
        pass.set_bind_group(0, &g.sweep_ba, &[]);
        pass.dispatch_workgroups_indirect(&self.args, here);
        pass.set_pipeline(&p.restrict);
        pass.set_bind_group(0, g.restrict.as_ref().expect("a group"), &[]);
        pass.dispatch_workgroups_indirect(&self.args, self.level_args(k + 1));
        self.encode_cycle(pass, k + 1);
        pass.set_pipeline(&p.prolong);
        pass.set_bind_group(0, g.prolong.as_ref().expect("a group"), &[]);
        pass.dispatch_workgroups_indirect(&self.args, here);
        pass.set_pipeline(&p.sweep);
        pass.set_bind_group(0, &g.sweep_ab, &[]);
        pass.dispatch_workgroups_indirect(&self.args, here);
        pass.set_bind_group(0, &g.sweep_ba, &[]);
        pass.dispatch_workgroups_indirect(&self.args, here);
    }

    /// Solves for `x` with the given rows and coefficients of the
    /// hemispheres, and reads back `x` and the state. For tests.
    pub fn solve(
        &self,
        gpu: &Gpu,
        diag: &[f64],
        w: &[f64],
        b: &[f64],
        hemispheres: [f64; 2],
    ) -> (Vec<f32>, SolveStats) {
        let n = self.levels[0].count as usize;
        assert!(diag.len() == n && w.len() == n && b.len() == n);
        let areas = gpu.read_f32(self.rows(), 5 * n);
        let rows: Vec<f32> = (0..n)
            .flat_map(|i| {
                [
                    diag[i] as f32,
                    w[i] as f32,
                    0.0,
                    b[i] as f32,
                    areas[5 * i + 4],
                ]
            })
            .collect();
        gpu.queue
            .write_buffer(self.rows(), 0, bytemuck::cast_slice(&rows));
        let [north, south] = hemispheres.map(|h| h as f32);
        gpu.queue.write_buffer(
            &self.hemi,
            0,
            bytemuck::cast_slice(&[south, north, 0.0, 0.0]),
        );
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            self.encode(&mut pass);
        }
        gpu.queue.submit([encoder.finish()]);
        let x = gpu.read_f32(self.x(), n);
        (x, self.stats(gpu))
    }

    /// The state of the last solve. Blocks until the GPU is done.
    pub fn stats(&self, gpu: &Gpu) -> SolveStats {
        let bytes = &gpu.read(&[(&self.state, 32)]).expect("the GPU reads back")[0];
        stats_of(bytes)
    }
}

/// The state of a solve from the bytes of its buffer.
pub(crate) fn stats_of(bytes: &[u8]) -> SolveStats {
    let u = crate::device::u32s(bytes);
    let f = crate::device::f32s(bytes);
    SolveStats {
        cycles: u[2],
        limit: f[4],
        residual: f[6],
    }
}

/// The bytes of the solver of face size `n` on the GPU.
pub fn solver_bytes(n: usize) -> u64 {
    let sizes = face_sizes(n);
    let mut bytes = 0;
    for (k, &m) in sizes.iter().enumerate() {
        let cells = (6 * m * m) as u64;
        // The columns, the weights, the rows, and two x.
        bytes +=
            cells * ((STENCIL_WIDTH as u64 + 1) * 4 + STENCIL_WIDTH as u64 * 4 + ROW_BYTES + 8);
        bytes += (8 * m) as u64 * 26 * 4;
        if k + 1 < sizes.len() {
            bytes += cells * 16;
        }
    }
    bytes
}
