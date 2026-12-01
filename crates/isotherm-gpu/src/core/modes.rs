//! The batched multigrid of the implicit step. One dispatch takes the
//! Helmholtz problems of all vertical modes. See `modes.wgsl`.

use isotherm_sim::dycore::horizontal::helmholtz_stencil;
use isotherm_sim::grid::{FACES, Grid};
use isotherm_sim::solver::{diagonals, face_sizes};

use crate::device::Gpu;

/// The WGSL source of the multigrid.
pub const MODES_WGSL: &str = include_str!("../shaders/modes.wgsl");

const GROUP: usize = 64;

struct Level {
    n: usize,
    /// The stencil of the grid.
    cols: wgpu::Buffer,
    wts: wgpu::Buffer,
    uniform: wgpu::Buffer,
    /// The solution of the level, and its second copy for the sweeps. The
    /// finest level has the buffer of the core as `x`.
    x: wgpu::Buffer,
    y: wgpu::Buffer,
    /// The right-hand side. The finest level has the buffer of the core.
    b: wgpu::Buffer,
    /// The children of each cell and their weights, from the finer level.
    child: Option<(wgpu::Buffer, wgpu::Buffer)>,
    /// The interpolation of each cell from the next coarser level.
    ptab: Option<wgpu::Buffer>,
}

struct Groups {
    sweep_xy: wgpu::BindGroup,
    sweep_yx: wgpu::BindGroup,
    /// Restriction from this level to the next coarser one.
    restrict: Option<wgpu::BindGroup>,
    /// Prolongation from the next coarser level to this one.
    prolong: Option<wgpu::BindGroup>,
}

/// The multigrid of the modes.
pub struct GpuModes {
    gpu: Gpu,
    levels: Vec<Level>,
    groups: Vec<Groups>,
    sweep: wgpu::ComputePipeline,
    restrict: wgpu::ComputePipeline,
    prolong: wgpu::ComputePipeline,
    dense: wgpu::ComputePipeline,
    dense_group: wgpu::BindGroup,
    /// `c_m` of the two schemes.
    cm: wgpu::Buffer,
    dinv: wgpu::Buffer,
    mode: wgpu::Buffer,
    modes: usize,
    groups_of_modes: usize,
    dense_n: usize,
}

fn words<T: bytemuck::Pod>(v: &[T]) -> &[u8] {
    bytemuck::cast_slice(v)
}

/// The interpolation table of each cell of `fine` from `coarse`.
fn prolong_table(fine: &Grid, coarse: &Grid) -> Vec<[u32; 4]> {
    let n = fine.n();
    let diagonal: Vec<[u32; 4]> = (0..coarse.len()).map(|c| diagonals(coarse, c)).collect();
    let mut table = vec![[0; 4]; fine.len()];
    for face in 0..FACES {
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

/// The four children of each cell of `coarse` in `fine`, and their areas
/// over the area of the parent.
fn child_table(fine: &Grid, coarse: &Grid) -> (Vec<[u32; 4]>, Vec<[f32; 4]>) {
    let n = coarse.n();
    let mut children = vec![[0u32; 4]; coarse.len()];
    let mut weights = vec![[0f32; 4]; coarse.len()];
    for face in 0..FACES {
        for y in 0..n {
            for x in 0..n {
                let c = coarse.index(face, x, y);
                for (k, (dx, dy)) in [(0, 0), (1, 0), (0, 1), (1, 1)].into_iter().enumerate() {
                    let f = fine.index(face, 2 * x + dx, 2 * y + dy);
                    children[c][k] = f as u32;
                    weights[c][k] = (fine.area(f) / coarse.area(c)) as f32;
                }
            }
        }
    }
    (children, weights)
}

/// The inverse of a dense matrix by Gauss-Jordan elimination with pivoting.
fn invert(a: &mut [f64], n: usize) -> Vec<f64> {
    let mut inv = vec![0.0; n * n];
    for i in 0..n {
        inv[i * n + i] = 1.0;
    }
    for col in 0..n {
        let p = (col..n)
            .max_by(|&x, &y| a[x * n + col].abs().total_cmp(&a[y * n + col].abs()))
            .unwrap();
        if p != col {
            for j in 0..n {
                a.swap(col * n + j, p * n + j);
                inv.swap(col * n + j, p * n + j);
            }
        }
        let d = 1.0 / a[col * n + col];
        for j in 0..n {
            a[col * n + j] *= d;
            inv[col * n + j] *= d;
        }
        for r in 0..n {
            if r != col {
                let f = a[r * n + col];
                if f != 0.0 {
                    for j in 0..n {
                        a[r * n + j] -= f * a[col * n + j];
                        inv[r * n + j] -= f * inv[col * n + j];
                    }
                }
            }
        }
    }
    inv
}

impl GpuModes {
    /// The multigrid of `modes` modes on a grid of face size `n`, for the
    /// right-hand sides `rho` and the solutions `x` of the core.
    pub fn new(
        gpu: &Gpu,
        n: usize,
        modes: usize,
        rho: &wgpu::Buffer,
        x: &wgpu::Buffer,
    ) -> GpuModes {
        let g = modes.div_ceil(4);
        let sizes = face_sizes(n);
        let grids: Vec<Grid> = sizes.iter().map(|&s| Grid::new(s)).collect();
        let mut levels: Vec<Level> = Vec::new();
        for (l, grid) in grids.iter().enumerate() {
            let stencil = helmholtz_stencil(grid);
            let cols: Vec<[u32; 13]> = stencil.columns().to_vec();
            let wts: Vec<[f32; 13]> = stencil
                .weights()
                .iter()
                .map(|w| w.map(|x| x as f32))
                .collect();
            let count = grid.len();
            let vec4 = (count * g * 16) as u64;
            let child = (l > 0).then(|| {
                let (c, w) = child_table(&grids[l - 1], grid);
                (
                    gpu.storage("modes children", words(&c)),
                    gpu.storage("modes child weights", words(&w)),
                )
            });
            let ptab = (l + 1 < grids.len()).then(|| {
                let t = prolong_table(grid, &grids[l + 1]);
                gpu.storage("modes prolong", words(&t))
            });
            levels.push(Level {
                n: count,
                cols: gpu.storage("modes cols", words(&cols)),
                wts: gpu.storage("modes wts", words(&wts)),
                uniform: gpu.uniform(
                    "modes level",
                    words(&[count as u32, g as u32, modes as u32, 0]),
                ),
                x: if l == 0 {
                    x.clone()
                } else {
                    gpu.zeros("modes x", vec4)
                },
                y: gpu.zeros("modes y", vec4),
                b: if l == 0 {
                    rho.clone()
                } else {
                    gpu.zeros("modes b", vec4)
                },
                child,
                ptab,
            });
        }
        let dense_n = grids.last().unwrap().len();
        let mode = gpu.uniform("modes scheme", words(&[0u32, 0, 0, 0]));
        let cm = gpu.zeros("modes c", (2 * g * 16) as u64);
        let dinv = gpu.zeros(
            "modes dense inverse",
            (2 * modes * dense_n * dense_n * 4) as u64,
        );
        let sweep = gpu.pipeline("modes sweep", MODES_WGSL, "sweep");
        let restrict = gpu.pipeline("modes restrict", MODES_WGSL, "resid_restrict");
        let prolong = gpu.pipeline("modes prolong", MODES_WGSL, "prolong_add");
        let dense = gpu.pipeline("modes dense", MODES_WGSL, "coarse_dense");
        let mut groups = Vec::new();
        let nl = levels.len();
        for l in 0..nl {
            let lv = &levels[l];
            let sweep_with = |a: &wgpu::Buffer, b2: &wgpu::Buffer| {
                gpu.group(
                    &sweep,
                    &[
                        (0, &lv.uniform),
                        (1, &lv.cols),
                        (2, &lv.wts),
                        (3, &cm),
                        (4, &lv.b),
                        (5, a),
                        (6, b2),
                        (7, &mode),
                    ],
                )
            };
            let restrict_g = (l + 1 < nl).then(|| {
                let c = &levels[l + 1];
                let (ch, cw) = c.child.as_ref().unwrap();
                gpu.group(
                    &restrict,
                    &[
                        (0, &c.uniform),
                        (1, &lv.cols),
                        (2, &lv.wts),
                        (3, &cm),
                        (4, &lv.b),
                        (5, &lv.x),
                        (6, &c.b),
                        (7, &mode),
                        (8, ch),
                        (9, cw),
                        (10, &c.x),
                    ],
                )
            });
            let prolong_g = (l + 1 < nl).then(|| {
                let c = &levels[l + 1];
                gpu.group(
                    &prolong,
                    &[
                        (0, &lv.uniform),
                        (4, &c.x),
                        (6, &lv.x),
                        (11, lv.ptab.as_ref().unwrap()),
                    ],
                )
            });
            groups.push(Groups {
                sweep_xy: sweep_with(&lv.x, &lv.y),
                sweep_yx: sweep_with(&lv.y, &lv.x),
                restrict: restrict_g,
                prolong: prolong_g,
            });
        }
        let last = levels.last().unwrap();
        let dense_group = gpu.group(
            &dense,
            &[
                (0, &last.uniform),
                (4, &last.b),
                (6, &last.x),
                (7, &mode),
                (12, &dinv),
            ],
        );
        GpuModes {
            gpu: gpu.clone(),
            levels,
            groups,
            sweep,
            restrict,
            prolong,
            dense,
            dense_group,
            cm,
            dinv,
            mode,
            modes,
            groups_of_modes: g,
            dense_n,
        }
    }

    /// The uniform that selects the scheme: 1 for the trapezoid steps at the
    /// start of a history, 0 otherwise.
    pub fn set_trap(&self, trap: bool) {
        self.gpu
            .queue
            .write_buffer(&self.mode, 0, words(&[u32::from(trap), 0, 0, 0]));
    }

    /// Sets `c_m = (b dt)² λ_m / a²` of the two schemes, and the inverses of
    /// the dense problems of the coarsest grid. The scheme 0 has `b = 0.75`, and
    /// the scheme 1, for the trapezoid steps, `b = 0.5`.
    pub fn set_dt(&self, dt: f64, a: f64, lambda: &[f64]) {
        let g = self.groups_of_modes;
        let mut cm = vec![0f32; 2 * g * 4];
        let n = self.dense_n;
        let stencil = helmholtz_stencil(&Grid::new(face_sizes_last(&self.levels)));
        let mut inv_t = vec![0f32; 2 * self.modes * n * n];
        for (scheme, b) in [0.75, 0.5].into_iter().enumerate() {
            let beta = b * dt;
            for m in 0..self.modes {
                let c = beta * beta * lambda[m] / (a * a);
                cm[scheme * g * 4 + m] = c as f32;
                let mut dense = vec![0.0; n * n];
                for i in 0..n {
                    dense[i * n + i] += 1.0;
                    for (k, &col) in stencil.columns()[i].iter().enumerate() {
                        dense[i * n + col as usize] -= c * stencil.weights()[i][k];
                    }
                }
                let inv = invert(&mut dense, n);
                let base = (scheme * self.modes + m) * n * n;
                for i in 0..n {
                    for j in 0..n {
                        inv_t[base + j * n + i] = inv[i * n + j] as f32;
                    }
                }
            }
        }
        self.gpu.queue.write_buffer(&self.cm, 0, words(&cm));
        self.gpu.queue.write_buffer(&self.dinv, 0, words(&inv_t));
    }

    fn dispatch(
        &self,
        pass: &mut wgpu::ComputePass,
        pipeline: &wgpu::ComputePipeline,
        group: &wgpu::BindGroup,
        threads: usize,
    ) {
        let groups = threads.div_ceil(GROUP) as u32;
        let x = groups.min(65535);
        pass.set_pipeline(pipeline);
        pass.set_bind_group(0, group, &[]);
        pass.dispatch_workgroups(x, groups.div_ceil(x), 1);
    }

    /// Encodes `cycles` V-cycles, from the solution in `x` of the core.
    pub fn encode(&self, pass: &mut wgpu::ComputePass, cycles: usize) {
        let g = self.groups_of_modes;
        let nl = self.levels.len();
        if nl == 1 {
            self.dispatch(
                pass,
                &self.dense,
                &self.dense_group,
                self.dense_n * self.modes,
            );
            return;
        }
        for _ in 0..cycles {
            for l in 0..nl - 1 {
                let lv = &self.levels[l];
                let gr = &self.groups[l];
                self.dispatch(pass, &self.sweep, &gr.sweep_xy, lv.n * g);
                self.dispatch(pass, &self.sweep, &gr.sweep_yx, lv.n * g);
                let coarse = &self.levels[l + 1];
                self.dispatch(
                    pass,
                    &self.restrict,
                    gr.restrict.as_ref().unwrap(),
                    coarse.n * g,
                );
            }
            self.dispatch(
                pass,
                &self.dense,
                &self.dense_group,
                self.dense_n * self.modes,
            );
            for l in (0..nl - 1).rev() {
                let lv = &self.levels[l];
                let gr = &self.groups[l];
                self.dispatch(pass, &self.prolong, gr.prolong.as_ref().unwrap(), lv.n * g);
                self.dispatch(pass, &self.sweep, &gr.sweep_xy, lv.n * g);
                self.dispatch(pass, &self.sweep, &gr.sweep_yx, lv.n * g);
            }
        }
    }

    /// The seconds of each kind of dispatch of the cycle, from `reps`
    /// dispatches of it, for the measurement of the kernels.
    pub fn profile(&self, reps: usize) -> Vec<(String, f64)> {
        let g = self.groups_of_modes;
        let nl = self.levels.len();
        let mut out = Vec::new();
        let mut time = |label: String,
                        pipeline: &wgpu::ComputePipeline,
                        group: &wgpu::BindGroup,
                        threads: usize| {
            let run = |n: usize| {
                let mut enc = self.gpu.device.create_command_encoder(&Default::default());
                {
                    let mut pass = enc.begin_compute_pass(&Default::default());
                    for _ in 0..n {
                        self.dispatch(&mut pass, pipeline, group, threads);
                    }
                }
                self.gpu.queue.submit([enc.finish()]);
                let _ = self.gpu.read_f32(&self.levels[0].y, 1);
            };
            run(4);
            let t0 = std::time::Instant::now();
            run(reps);
            out.push((label, t0.elapsed().as_secs_f64() / reps as f64));
        };
        for l in 0..nl {
            let lv = &self.levels[l];
            let gr = &self.groups[l];
            if l + 1 < nl {
                time(
                    format!("sweep {}", lv.n),
                    &self.sweep,
                    &gr.sweep_xy,
                    lv.n * g,
                );
                time(
                    format!("restrict {}", lv.n),
                    &self.restrict,
                    gr.restrict.as_ref().unwrap(),
                    self.levels[l + 1].n * g,
                );
                time(
                    format!("prolong {}", lv.n),
                    &self.prolong,
                    gr.prolong.as_ref().unwrap(),
                    lv.n * g,
                );
            } else {
                time(
                    format!("dense {}", lv.n),
                    &self.dense,
                    &self.dense_group,
                    self.dense_n * self.modes,
                );
            }
        }
        out
    }

    /// The number of dispatches of `cycles` V-cycles.
    pub fn dispatches(&self, cycles: usize) -> usize {
        let nl = self.levels.len();
        if nl == 1 {
            1
        } else {
            cycles * (6 * (nl - 1) + 1)
        }
    }

    /// The solution buffer of the finest level.
    pub fn fine_x(&self) -> &wgpu::Buffer {
        &self.levels[0].x
    }
}

/// The face size of the coarsest level.
fn face_sizes_last(levels: &[Level]) -> usize {
    ((levels.last().unwrap().n / FACES) as f64).sqrt().round() as usize
}
