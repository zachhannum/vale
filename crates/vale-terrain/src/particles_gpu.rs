//! The run of the particles of water on the GPU. Each cell gets the same
//! bits as on the CPU.

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use crate::particles::{EDGE, Momentum, Particles, RunWater, WIDTHS, Water, WaterMaps, bell};

/// The passes, in the order of `Entry`.
const ENTRIES: [&str; 14] = [
    "surface",
    "blur_x",
    "blur_y",
    "prepare",
    "trace",
    "read_sums",
    "first_width",
    "next_width",
    "weigh",
    "lay",
    "blend",
    "arm_trace",
    "arm_width",
    "arm_lay",
];

#[derive(Clone, Copy)]
enum Entry {
    Surface,
    BlurX,
    BlurY,
    Prepare,
    Trace,
    ReadSums,
    FirstWidth,
    NextWidth,
    Weigh,
    Lay,
    Blend,
    ArmTrace,
    ArmWidth,
    ArmLay,
}

// The planes of `maps` in the shader.
const LEVEL: u32 = 0;
const NOISE: u32 = 2;
const AREA: u32 = 3;
const SUM: u32 = 6;
const ALL: u32 = 9;
const OUT: u32 = 15;
const PLANES: u64 = 20;

/// The words of `control` before its lists, the word of the widest bell, and
/// the word of the last run.
const CONTROL: u64 = 8;
const LAST: usize = 3;
const DONE: usize = 4;

/// The rows of `args`: the trace, the next width, and the blurs of `lay`.
const ARGS: u64 = 2 + WIDTHS as u64 + 1;

/// The distance between two passes in their buffer, in bytes, and the most
/// passes of one submit. The distance is the largest alignment that a device
/// can ask for.
const APART: u64 = 256;
const MOST: usize = 160;

/// The time of one submit on the GPU, in seconds. A frame of the globe waits
/// at most this long for the particles.
const SUBMIT_SECONDS: f64 = 0.0005;

/// The limits of the moves of the particles between two counts.
const MOVES: std::ops::RangeInclusive<u32> = 4..=32;

/// The time after which a submit counts as lost.
const LOST: Duration = Duration::from_secs(10);

/// No run starts a submit while this is true.
static PAUSED: AtomicBool = AtomicBool::new(false);

/// The time between two looks at the work of the GPU.
const LOOK: Duration = Duration::from_micros(30);

const STORAGE_BUFFERS: u32 = 8;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Settings {
    side: u32,
    cells: u32,
    zero: u32,
    momentum: u32,
    cell_km: f32,
    rain: f32,
    push: f32,
    confine: f32,
    turn_km: f32,
    keep_scale: f32,
    width_km: f32,
    least_km: f32,
    sea_km: f32,
    far_edge: f32,
    pad: [u32; 2],
}

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
struct Pass {
    src: u32,
    dst: u32,
    bell: u32,
    reach: u32,
    k: u32,
    count: u32,
    width: f32,
    wider: f32,
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Walker {
    at: [f32; 2],
    d: [f32; 2],
    area: f32,
    low: f32,
    sea: f32,
    lost: u32,
    nearest: u32,
    idle: u32,
    pad: [u32; 2],
}

/// The groups of a pass.
#[derive(Clone, Copy)]
enum Groups {
    /// All cells of this number of planes.
    Cells(u32),
    One,
    /// The groups of this row of `args`.
    Row(u64),
}

struct Step {
    entry: Entry,
    pass: Pass,
    groups: Groups,
    /// The estimated work, in reads of a cell.
    work: f64,
}

/// The buffers for windows of `side` cells along one side.
struct Buffers {
    side: usize,
    walkers: usize,
    links: usize,
    settings: wgpu::Buffer,
    passes: wgpu::Buffer,
    maps: wgpu::Buffer,
    link: wgpu::Buffer,
    sum: wgpu::Buffer,
    walker: wgpu::Buffer,
    control: wgpu::Buffer,
    args: wgpu::Buffer,
    /// The counts, and then the maps of the water.
    read: wgpu::Buffer,
    main: wgpu::BindGroup,
    arm: wgpu::BindGroup,
    /// The result whose maps of the water are in `maps`.
    holds: Option<u64>,
}

struct State {
    buffers: Option<Buffers>,
    /// The time of one unit of work of each kind, in seconds.
    pace: [f64; KINDS],
}

impl State {
    fn new() -> State {
        State {
            buffers: None,
            pace: [2e-9, 2e-8, 2e-8],
        }
    }
}

/// The pipelines of the particles, and the buffers of the last stroke.
pub struct GpuParticles {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipelines: Arc<Vec<wgpu::ComputePipeline>>,
    main: wgpu::BindGroupLayout,
    arm: wgpu::BindGroupLayout,
    state: Mutex<State>,
    run: AtomicU32,
    /// A submit failed, so the CPU does all later runs.
    failed: Arc<AtomicBool>,
}

fn entry(binding: u32, ty: wgpu::BufferBindingType, offset: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty,
            has_dynamic_offset: offset,
            min_binding_size: None,
        },
        count: None,
    }
}

/// The whole buffer at a binding.
fn whole(binding: u32, buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry {
        binding,
        resource: buffer.as_entire_binding(),
    }
}

impl GpuParticles {
    /// Whether this GPU can run the particles and is not a software renderer.
    pub fn supports(adapter: &wgpu::Adapter, device: &wgpu::Device) -> bool {
        let needs =
            wgpu::DownlevelFlags::COMPUTE_SHADERS | wgpu::DownlevelFlags::INDIRECT_EXECUTION;
        let limits = device.limits();
        adapter.get_info().device_type != wgpu::DeviceType::Cpu
            && adapter.get_downlevel_capabilities().flags.contains(needs)
            && limits.max_storage_buffers_per_shader_stage >= STORAGE_BUFFERS
            && limits.max_compute_invocations_per_workgroup >= 64
            && limits.max_compute_workgroup_size_x >= 64
            && limits.max_compute_workgroups_per_dimension >= 16_384
    }

    /// Compiles the pipelines. It takes a long time on some devices.
    pub fn new(device: &wgpu::Device, queue: &wgpu::Queue) -> Result<GpuParticles, String> {
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("particles"),
            source: wgpu::ShaderSource::Wgsl(include_str!("particles.wgsl").into()),
        });
        let write = wgpu::BufferBindingType::Storage { read_only: false };
        let read = wgpu::BufferBindingType::Storage { read_only: true };
        let uniform = wgpu::BufferBindingType::Uniform;
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("particles"),
                entries,
            })
        };
        let main = layout(&[
            entry(0, uniform, false),
            entry(1, uniform, true),
            entry(2, write, false),
            entry(3, read, false),
            entry(4, write, false),
            entry(5, write, false),
            entry(6, write, false),
            entry(7, write, false),
        ]);
        let arm = layout(&[entry(0, write, false)]);
        // A pass that reads `args` for its groups cannot also bind it.
        let pipeline_layout = |groups: &[Option<&wgpu::BindGroupLayout>]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("particles"),
                bind_group_layouts: groups,
                immediate_size: 0,
            })
        };
        let work = pipeline_layout(&[Some(&main)]);
        let arms = pipeline_layout(&[Some(&main), Some(&arm)]);
        let pipelines = ENTRIES
            .iter()
            .map(|name| {
                let layout = if name.starts_with("arm") {
                    &arms
                } else {
                    &work
                };
                device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(name),
                    layout: Some(layout),
                    module: &module,
                    entry_point: Some(name),
                    compilation_options: Default::default(),
                    cache: None,
                })
            })
            .collect();
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(error.to_string());
        }
        Ok(GpuParticles {
            device: device.clone(),
            queue: queue.clone(),
            pipelines: Arc::new(pipelines),
            main,
            arm,
            state: Mutex::new(State::new()),
            run: AtomicU32::new(0),
            failed: Arc::default(),
        })
    }

    /// The same pipelines with buffers of their own, for a second worker. A
    /// run of one does not wait for a run of the other.
    pub fn sibling(&self) -> GpuParticles {
        GpuParticles {
            device: self.device.clone(),
            queue: self.queue.clone(),
            pipelines: self.pipelines.clone(),
            main: self.main.clone(),
            arm: self.arm.clone(),
            state: Mutex::new(State::new()),
            run: AtomicU32::new(0),
            failed: self.failed.clone(),
        }
    }

    /// Stops all submits of the particles, or lets them go on. The CPU does
    /// the runs of a pause, also a run that is in work. iOS ignores all GPU
    /// work of the app after a submit from the background.
    pub fn pause(paused: bool) {
        PAUSED.store(paused, Ordering::SeqCst);
    }

    /// Whether a run failed. The CPU then does all the runs.
    pub fn failed(&self) -> bool {
        self.failed.load(Ordering::Relaxed)
    }

    /// `None`: a buffer is too large for the device or for its memory.
    fn buffers(&self, side: usize, walkers: usize, links: usize) -> Option<Buffers> {
        use wgpu::BufferUsages as Usage;
        let cells = (side * side) as u64;
        let limits = self.device.limits();
        let most = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        let storage = Usage::STORAGE | Usage::COPY_DST | Usage::COPY_SRC;
        let sizes = [
            (PLANES * cells * 4, storage),
            (links as u64 * 4, storage),
            (cells * 32, storage),
            (cells * 24, storage),
            ((walkers * size_of::<Walker>()) as u64, storage),
            ((CONTROL + 2 * walkers as u64) * 4, storage),
            (ARGS * 12, Usage::STORAGE | Usage::INDIRECT),
            (
                size_of::<Settings>() as u64,
                Usage::UNIFORM | Usage::COPY_DST,
            ),
            (APART * MOST as u64, Usage::UNIFORM | Usage::COPY_DST),
            ((CONTROL + 3 * cells) * 4, Usage::MAP_READ | Usage::COPY_DST),
        ];
        if sizes.iter().any(|&(size, _)| size > most) {
            return None;
        }
        let scope = self.device.push_error_scope(wgpu::ErrorFilter::OutOfMemory);
        let buffers = sizes.map(|(size, usage)| {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("particles"),
                size,
                usage,
                mapped_at_creation: false,
            })
        });
        if pollster::block_on(scope.pop()).is_some() {
            return None;
        }
        let [
            maps,
            link,
            place,
            sum,
            walker,
            control,
            args,
            settings,
            passes,
            read,
        ] = buffers;
        let pass = wgpu::BindGroupEntry {
            binding: 1,
            resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                buffer: &passes,
                offset: 0,
                size: wgpu::BufferSize::new(size_of::<Pass>() as u64),
            }),
        };
        let main = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particles"),
            layout: &self.main,
            entries: &[
                whole(0, &settings),
                pass,
                whole(2, &maps),
                whole(3, &link),
                whole(4, &place),
                whole(5, &sum),
                whole(6, &walker),
                whole(7, &control),
            ],
        });
        let arm = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("particles"),
            layout: &self.arm,
            entries: &[whole(0, &args)],
        });
        Some(Buffers {
            side,
            walkers,
            links,
            settings,
            passes,
            maps,
            link,
            sum,
            walker,
            control,
            args,
            read,
            main,
            arm,
            holds: None,
        })
    }
}

/// The bells of the blurs in one buffer.
struct Bells {
    weights: Vec<f32>,
    /// The first weight and the reach of the blur of the ground, of each blur
    /// of the flow, and of each blur of `lay`.
    smooth: (u32, u32),
    flow: Vec<(u32, u32)>,
    lay: Vec<(u32, u32)>,
}

impl Bells {
    /// `from` is the place of the first weight in the buffer.
    fn new(water: &Particles, from: usize) -> Bells {
        let mut weights = Vec::new();
        let mut put = |sigma: f32| {
            let bell = bell(sigma);
            let at = (from + weights.len()) as u32;
            weights.extend_from_slice(&bell);
            (at, bell.len() as u32 / 2)
        };
        let smooth = put(water.smooth());
        let flow = (0..=WIDTHS).map(|k| put(water.flow_sigma(k))).collect();
        let lay = (0..=WIDTHS).map(|k| put(water.lay_sigma(k))).collect();
        Bells {
            weights,
            smooth,
            flow,
            lay,
        }
    }
}

/// The steps of a run that did not go to the GPU yet.
struct Batch<'a> {
    gpu: &'a GpuParticles,
    buffers: &'a Buffers,
    pace: &'a mut [f64; KINDS],
    steps: Vec<Step>,
    /// The estimated time of each kind of work, in seconds.
    seconds: [f64; KINDS],
    /// The next submit empties the sums first.
    clear: bool,
}

/// The kinds of work. The first moves of a run take longer than the later
/// ones, because the particles are far from each other.
const KINDS: usize = 3;
const CELLS: usize = 0;
const PARTICLES: usize = 1;
const FIRST: usize = 2;

impl Batch<'_> {
    /// Adds a step. If the steps before it take the time of one submit, they
    /// go to the GPU first. `None`: the GPU failed.
    fn push(&mut self, step: Step) -> Option<()> {
        let kind = match step.entry {
            Entry::Trace if step.pass.src == 0 => FIRST,
            Entry::Trace => PARTICLES,
            _ => CELLS,
        };
        let seconds = step.work * self.pace[kind];
        let full = self.seconds.iter().sum::<f64>() + seconds > SUBMIT_SECONDS;
        if !self.steps.is_empty() && (full || self.steps.len() == MOST) {
            self.submit(None)?;
        }
        self.seconds[kind] += seconds;
        self.steps.push(step);
        Some(())
    }

    fn cells(&mut self, entry: Entry, pass: Pass, reads: f64) -> Option<()> {
        self.push(Step {
            entry,
            pass,
            groups: Groups::Cells(1),
            work: reads * (self.buffers.side * self.buffers.side) as f64,
        })
    }

    /// Blurs `planes` planes with a bell. `used` is false for a blur that
    /// probably has no groups.
    fn blur(
        &mut self,
        (bell, reach): (u32, u32),
        [src, dst]: [u32; 2],
        (planes, groups): (u32, Groups),
        used: bool,
    ) -> Option<()> {
        let cells = (self.buffers.side * self.buffers.side) as f64;
        let reads = f64::from(planes) * f64::from(2 * reach + 1);
        for entry in [Entry::BlurX, Entry::BlurY] {
            self.push(Step {
                entry,
                pass: Pass {
                    src,
                    dst,
                    bell,
                    reach,
                    ..Pass::default()
                },
                groups,
                work: if used { cells * reads } else { 0.0 },
            })?;
        }
        Some(())
    }

    fn arm(&mut self, entry: Entry, pass: Pass) -> Option<()> {
        self.push(Step {
            entry,
            pass,
            groups: Groups::One,
            work: 0.0,
        })
    }

    /// Runs the steps and waits for them. With `read`, it gives that number
    /// of words of the control and of the maps of the water.
    fn submit(&mut self, read: Option<usize>) -> Option<Vec<u32>> {
        if PAUSED.load(Ordering::SeqCst) {
            return None;
        }
        let (gpu, buffers) = (self.gpu, self.buffers);
        let mut passes = vec![0u8; APART as usize * self.steps.len()];
        for (k, step) in self.steps.iter().enumerate() {
            let at = APART as usize * k;
            passes[at..at + size_of::<Pass>()].copy_from_slice(bytemuck::bytes_of(&step.pass));
        }
        gpu.queue.write_buffer(&buffers.passes, 0, &passes);
        let mut encoder = gpu.device.create_command_encoder(&Default::default());
        if std::mem::take(&mut self.clear) {
            encoder.clear_buffer(&buffers.sum, 0, None);
        }
        let groups = (buffers.side * buffers.side).div_ceil(64) as u32;
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("particles"),
                timestamp_writes: None,
            });
            for (k, step) in self.steps.iter().enumerate() {
                pass.set_pipeline(&gpu.pipelines[step.entry as usize]);
                pass.set_bind_group(0, &buffers.main, &[k as u32 * APART as u32]);
                match step.groups {
                    Groups::Cells(planes) => pass.dispatch_workgroups(groups, 1, planes),
                    Groups::One => {
                        pass.set_bind_group(1, &buffers.arm, &[]);
                        pass.dispatch_workgroups(1, 1, 1);
                    }
                    Groups::Row(row) => pass.dispatch_workgroups_indirect(&buffers.args, 12 * row),
                }
            }
        }
        let control = CONTROL * 4;
        let bytes = read.map(|words| words as u64 * 4);
        if let Some(bytes) = bytes {
            encoder.copy_buffer_to_buffer(&buffers.control, 0, &buffers.read, 0, control);
            if bytes > control {
                let from = u64::from(AREA) * (buffers.side * buffers.side) as u64 * 4;
                let size = bytes - control;
                encoder.copy_buffer_to_buffer(&buffers.maps, from, &buffers.read, control, size);
            }
        }
        let start = Instant::now();
        gpu.queue.submit([encoder.finish()]);
        // 0: not yet, 1: done, 2: the GPU cannot give the buffer.
        let done = Arc::new(AtomicU32::new(0));
        let state = done.clone();
        match bytes {
            Some(bytes) => {
                buffers
                    .read
                    .map_async(wgpu::MapMode::Read, 0..bytes, move |result| {
                        state.store(if result.is_ok() { 1 } else { 2 }, Ordering::Release);
                    });
            }
            None => gpu.queue.on_submitted_work_done(move || {
                state.store(1, Ordering::Release);
            }),
        }
        // A poll that waits holds a lock that the frames of the globe need.
        while done.load(Ordering::Acquire) == 0 {
            if gpu.device.poll(wgpu::PollType::Poll).is_err() || start.elapsed() > LOST {
                return None;
            }
            if done.load(Ordering::Acquire) == 0 {
                std::thread::sleep(LOOK);
            }
        }
        if done.load(Ordering::Acquire) != 1 {
            return None;
        }
        let guess: f64 = self.seconds.iter().sum();
        if guess > 0.0 {
            let ratio = (start.elapsed().as_secs_f64() / guess).clamp(0.25, 4.0);
            for (pace, seconds) in self.pace.iter_mut().zip(self.seconds) {
                *pace *= 1.0 + 0.5 * (ratio - 1.0) * seconds / guess;
            }
        }
        self.steps.clear();
        self.seconds = [0.0; KINDS];
        let Some(bytes) = bytes else {
            return Some(Vec::new());
        };
        let words = {
            let view = buffers.read.get_mapped_range(0..bytes).ok()?;
            bytemuck::pod_collect_to_vec(&view)
        };
        buffers.read.unmap();
        Some(words)
    }
}

impl GpuParticles {
    fn settings(water: &Particles) -> Settings {
        let (side, set) = (water.side(), water.settings());
        Settings {
            side: side as u32,
            cells: (side * side) as u32,
            zero: 0,
            momentum: match set.momentum {
                Momentum::None => 0,
                Momentum::Local => 1,
                Momentum::Shared => 2,
            },
            cell_km: water.cell_km(),
            rain: water.rain(),
            push: set.push,
            confine: water.confine_scale(),
            turn_km: set.turn_km,
            keep_scale: water.keep_scale(),
            width_km: set.width_km,
            least_km: water.least_km(),
            sea_km: water.sea_km(),
            far_edge: water.far_edge(),
            pad: [0; 2],
        }
    }

    /// The runs of `water` on the buffers. `None`: the GPU failed.
    fn runs(&self, water: &Particles, blends: &[f32], state: &mut State) -> Option<WaterMaps> {
        let side = water.side();
        let cells = side * side;
        let starts: Vec<_> = (0..blends.len()).map(|k| water.starts(k)).collect();
        let bells = Bells::new(water, 2 * cells);
        let walkers = starts.iter().map(Vec::len).max().unwrap_or(0).max(1);
        let links = 2 * cells + bells.weights.len();
        let old = state.buffers.as_ref();
        if old.is_none_or(|b| b.side != side || b.walkers < walkers || b.links < links) {
            // The old buffers go first, so that both are not in the memory.
            state.buffers = None;
            state.buffers = Some(self.buffers(side, walkers, links)?);
        }
        let buffers = state.buffers.as_mut()?;
        let holds = buffers.holds.take();
        let queue = &self.queue;
        let write = |buffer: &wgpu::Buffer, word: usize, data: &[u8]| {
            queue.write_buffer(buffer, word as u64 * 4, data);
        };
        write(
            &buffers.settings,
            0,
            bytemuck::bytes_of(&Self::settings(water)),
        );
        write(&buffers.link, 0, bytemuck::cast_slice(water.to()));
        write(&buffers.link, cells, bytemuck::cast_slice(water.rank()));
        write(
            &buffers.link,
            2 * cells,
            bytemuck::cast_slice(&bells.weights),
        );
        let plane = |plane: u32, data: &[f32]| {
            write(
                &buffers.maps,
                plane as usize * cells,
                bytemuck::cast_slice(data),
            );
        };
        plane(LEVEL, water.level());
        plane(LEVEL + 1, water.surface());
        if holds.is_none() || holds != water.maps_id() {
            let none = vec![0.0; cells];
            let noise = water.noise();
            plane(NOISE, if noise.is_empty() { &none } else { noise });
            plane(AREA, water.area());
            plane(AREA + 1, &water.along()[0]);
            plane(AREA + 2, &water.along()[1]);
        }
        let buffers = &*buffers;
        let mut batch = Batch {
            gpu: self,
            buffers,
            pace: &mut state.pace,
            steps: Vec::new(),
            seconds: [0.0; KINDS],
            clear: false,
        };
        let mut words = Vec::new();
        // The widest bell of the run before. Only the times depend on it.
        let mut last = 4;
        for (k, (starts, &blend)) in starts.iter().zip(blends).enumerate() {
            let run = self.run.fetch_add(1, Ordering::Relaxed).wrapping_add(1);
            let list: Vec<u32> = (0..starts.len() as u32).collect();
            let start = |&[x, y, area]: &[f32; 3]| Walker {
                at: [x, y],
                d: [0.0; 2],
                area,
                low: f32::MAX,
                sea: 0.0,
                lost: 0,
                nearest: EDGE,
                idle: 0,
                pad: [0; 2],
            };
            let start: Vec<Walker> = starts.iter().map(start).collect();
            write(&buffers.walker, 0, bytemuck::cast_slice(&start));
            write(
                &buffers.control,
                0,
                bytemuck::cast_slice(&[list.len() as u32, 0, 0]),
            );
            write(
                &buffers.control,
                CONTROL as usize,
                bytemuck::cast_slice(&list),
            );
            batch.clear = true;

            batch.cells(Entry::Surface, Pass::default(), 4.0)?;
            batch.blur(bells.smooth, [ALL, OUT], (1, Groups::Cells(1)), true)?;
            batch.cells(Entry::Prepare, Pass::default(), 30.0)?;
            last = batch.trace(side, list.len(), last)?;
            batch.spread(water, &bells, last)?;
            let pass = Pass {
                count: run,
                width: blend,
                ..Pass::default()
            };
            batch.cells(Entry::Blend, pass, 15.0)?;
            if k + 1 == blends.len() {
                words = batch.submit(Some(CONTROL as usize + 3 * cells))?;
                // After a fault, iOS ignores the later work, and the buffer
                // has the words of an older run.
                if words[DONE] != run {
                    return None;
                }
            } else {
                // The next run writes the particles and the lists.
                batch.submit(None)?;
            }
        }
        let map = |k: usize| {
            let from = CONTROL as usize + k * cells;
            bytemuck::cast_slice(&words[from..from + cells]).to_vec()
        };
        let maps = WaterMaps::new(map(0), [map(1), map(2)]);
        if let Some(buffers) = &mut state.buffers {
            buffers.holds = Some(maps.id());
        }
        Some(maps)
    }
}

impl Batch<'_> {
    /// Moves the particles until all of them stop. Gives the widest bell of
    /// the run before.
    fn trace(&mut self, side: usize, count: usize, last: usize) -> Option<usize> {
        // The most moves of a particle on the CPU.
        let most = 16 * side as u32;
        let (mut moved, mut list, mut count, mut last) = (0, 0, count, last);
        while count > 0 && moved < most {
            // A few particles take as long as many, because they run side by
            // side.
            let work = count.max(2048) as f64;
            let kind = if moved == 0 { FIRST } else { PARTICLES };
            let rest = SUBMIT_SECONDS - self.seconds[CELLS];
            let moves = (rest / (work * self.pace[kind])).max(1.0) as u32;
            let each = moves.clamp(*MOVES.start(), *MOVES.end());
            let steps = (moves / each).clamp(1, 64);
            let first = moved;
            for _ in 0..steps {
                let pass = Pass {
                    k: list,
                    count: each.min(most - moved),
                    // The shader does not read it in a trace.
                    src: first,
                    ..Pass::default()
                };
                if pass.count == 0 {
                    break;
                }
                self.arm(Entry::ArmTrace, pass)?;
                self.push(Step {
                    entry: Entry::Trace,
                    pass,
                    groups: Groups::Row(0),
                    work: work * f64::from(pass.count),
                })?;
                moved += pass.count;
                list = 1 - list;
            }
            let words = self.submit(Some(CONTROL as usize))?;
            count = words[list as usize] as usize;
            if words[DONE] != 0 {
                last = words[LAST] as usize;
            }
        }
        Some(last)
    }

    /// The steps of `Particles::spread`. The result is in `OUT`.
    fn spread(&mut self, water: &Particles, bells: &Bells, last: usize) -> Option<()> {
        self.push(Step {
            entry: Entry::ReadSums,
            pass: Pass::default(),
            groups: Groups::Cells(3),
            work: 6.0 * (self.buffers.side * self.buffers.side) as f64,
        })?;
        self.blur(bells.flow[0], [SUM, OUT], (1, Groups::Cells(1)), true)?;
        let mut width = water.least_km();
        let pass = Pass {
            width,
            ..Pass::default()
        };
        self.cells(Entry::FirstWidth, pass, 15.0)?;
        for k in 1..=WIDTHS {
            let wider = water.wider(width);
            self.arm(Entry::ArmWidth, Pass::default())?;
            let row = Groups::Row(1);
            self.blur(bells.flow[k], [OUT, OUT], (1, row), k <= last)?;
            self.push(Step {
                entry: Entry::NextWidth,
                pass: Pass {
                    width,
                    wider,
                    ..Pass::default()
                },
                groups: row,
                work: 0.0,
            })?;
            width = wider;
        }
        self.cells(Entry::Weigh, Pass::default(), 20.0)?;
        let count = Pass {
            count: WIDTHS as u32 + 1,
            ..Pass::default()
        };
        self.arm(Entry::ArmLay, count)?;
        for k in (0..=WIDTHS).rev() {
            let row = Groups::Row(2 + k as u64);
            let pass = Pass {
                k: k as u32,
                ..Pass::default()
            };
            self.push(Step {
                entry: Entry::Lay,
                pass,
                groups: row,
                work: 0.0,
            })?;
            self.blur(bells.lay[k], [ALL, OUT], (3, row), k <= last)?;
        }
        Some(())
    }
}

impl RunWater for GpuParticles {
    fn run(&self, water: &Particles, blends: &[f32]) -> Option<WaterMaps> {
        // The brush does not use the water of the paths alone.
        if self.failed() || water.settings().water == Water::Own {
            return None;
        }
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        let maps = self.runs(water, blends, &mut state);
        if maps.is_none() && !PAUSED.load(Ordering::SeqCst) {
            tracing::warn!("the GPU did not run the particles, and the CPU runs them");
            self.failed.store(true, Ordering::Relaxed);
            state.buffers = None;
        }
        maps
    }

    fn release(&self) {
        let mut state = self.state.lock().unwrap_or_else(PoisonError::into_inner);
        state.buffers = None;
    }
}
