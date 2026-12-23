//! The stochastic geomorphological transport on the GPU, as wgpu compute
//! shaders. A step gives the same bits as `transport::step` on the CPU.

use crate::transport::{Derived, TransportParams, TransportState, exact};
use wgpu::util::DeviceExt;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    n: u32,
    samples: u32,
    max_steps: u32,
    fence: u32,
    seed: u32,
    key: u32,
    cur: u32,
    next: u32,
    cell_m: f32,
    half_cell: f32,
    inv_cell: f32,
    dt_s: f32,
    gravity: f32,
    tau_per_v2: f32,
    friction_8: f32,
    viscosity_dx2: f32,
    viscosity_center: f32,
    rain: f32,
    evaporation: f32,
    erosion: f32,
    deposition: f32,
    uplift: f32,
    filter: f32,
    keep: f32,
    weight: f32,
    min_depth: f32,
    min_speed: f32,
    min_speed2: f32,
    max_change: f32,
    max_speed: f32,
    max_speed2: f32,
    creep: f32,
    scale: [f32; 2],
    inv_scale: [f32; 2],
    trace_vel: u32,
    pad: [u32; 3],
    k: [f32; 20],
}

const _: () = assert!(std::mem::size_of::<Uniforms>() == 240);

const ENTRIES: [&str; 8] = [
    "prepare_momentum",
    "trace",
    "finish_momentum",
    "prepare_mass",
    "finish_mass",
    "update_z",
    "creep",
    "copy_z",
];

/// A window of the model on the GPU.
pub struct GpuTransport {
    n: usize,
    derived: Derived,
    pipelines: Vec<wgpu::ComputePipeline>,
    uniforms: [wgpu::Buffer; 2],
    bind: [wgpu::BindGroup; 2],
    z: wgpu::Buffer,
    vel: wgpu::Buffer,
    mass: wgpu::Buffer,
    /// The half of `vel` with the velocity of the current time.
    cur: u32,
}

fn storage(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

impl GpuTransport {
    pub fn new(device: &wgpu::Device, state: &TransportState, params: &TransportParams) -> Self {
        let n = state.n;
        let cells = n * n;
        let derived = Derived::new(n, params);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("transport"),
            source: wgpu::ShaderSource::Wgsl(include_str!("transport.wgsl").into()),
        });
        let mut entries = vec![wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }];
        entries.extend((1..8).map(storage));
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("transport"),
            entries: &entries,
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("transport"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipelines = ENTRIES
            .iter()
            .map(|entry| {
                device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                    label: Some(entry),
                    layout: Some(&pipeline_layout),
                    module: &module,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    cache: None,
                })
            })
            .collect();

        let usage = wgpu::BufferUsages::STORAGE
            | wgpu::BufferUsages::COPY_SRC
            | wgpu::BufferUsages::COPY_DST;
        let init = |label: &str, bytes: &[u8]| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents: bytes,
                usage,
            })
        };
        let empty = |label: &str, size: usize| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: size as u64,
                usage,
                mapped_at_creation: false,
            })
        };
        let z = init("transport z", bytemuck::cast_slice(&state.z));
        let mut velocity = state.velocity.clone();
        velocity.extend(std::iter::repeat_n([0.0; 2], cells));
        let vel = init("transport velocity", bytemuck::cast_slice(&velocity));
        let mass = init("transport mass", bytemuck::cast_slice(&state.mass));
        let src = empty("transport source", cells * 8);
        let dec = empty("transport decay", cells * 8);
        let acc = empty("transport sums", cells * 16);
        let rate = empty("transport rate", cells * 8);
        let uniforms = [0, 1].map(|_| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("transport uniforms"),
                size: std::mem::size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        });
        let buffers = [&z, &vel, &src, &dec, &acc, &mass, &rate];
        let bind = [0, 1].map(|k| {
            let mut entries = vec![wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms[k].as_entire_binding(),
            }];
            entries.extend(
                buffers
                    .iter()
                    .enumerate()
                    .map(|(i, b)| wgpu::BindGroupEntry {
                        binding: i as u32 + 1,
                        resource: b.as_entire_binding(),
                    }),
            );
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("transport"),
                layout: &layout,
                entries: &entries,
            })
        });
        Self {
            n,
            derived,
            pipelines,
            uniforms,
            bind,
            z,
            vel,
            mass,
            cur: 0,
        }
    }

    fn uniforms(&self, seed: u32, key: u32, momentum: bool) -> Uniforms {
        let d = &self.derived;
        let cells = (self.n * self.n) as u32;
        let cur = self.cur * cells;
        let next = (1 - self.cur) * cells;
        Uniforms {
            n: d.n,
            samples: d.samples,
            max_steps: d.max_steps,
            fence: 0,
            seed,
            key,
            cur,
            next,
            cell_m: d.cell_m,
            half_cell: d.half_cell,
            inv_cell: d.inv_cell,
            dt_s: d.dt_s,
            gravity: d.gravity,
            tau_per_v2: d.tau_per_v2,
            friction_8: d.friction_8,
            viscosity_dx2: d.viscosity_dx2,
            viscosity_center: d.viscosity_center,
            rain: d.rain,
            evaporation: d.evaporation,
            erosion: d.erosion,
            deposition: d.deposition,
            uplift: d.uplift,
            filter: d.filter,
            keep: d.keep,
            weight: d.weight,
            min_depth: d.min_depth,
            min_speed: d.min_speed,
            min_speed2: d.min_speed2,
            max_change: d.max_change,
            max_speed: d.max_speed,
            max_speed2: d.max_speed2,
            creep: d.creep,
            scale: if momentum {
                d.scale_momentum
            } else {
                d.scale_mass
            },
            inv_scale: if momentum { d.inv_momentum } else { d.inv_mass },
            trace_vel: if momentum { cur } else { next },
            pad: [0; 3],
            k: exact::constants(),
        }
    }

    /// Encodes one step with the samples of `seed` and `step`. Submit the
    /// encoder before the next step, because the step writes its uniforms
    /// through the queue.
    pub fn step(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        seed: u32,
        step: u32,
    ) {
        let momentum = self.uniforms(seed, 2 * step, true);
        let mass = self.uniforms(seed, 2 * step + 1, false);
        queue.write_buffer(&self.uniforms[0], 0, bytemuck::bytes_of(&momentum));
        queue.write_buffer(&self.uniforms[1], 0, bytemuck::bytes_of(&mass));
        let cells = (self.n as u32).div_ceil(8);
        let groups = self.derived.samples.div_ceil(64);
        let samples = if groups <= 65535 {
            (groups, 1)
        } else {
            (65535, groups.div_ceil(65535))
        };
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("transport"),
            timestamp_writes: None,
        });
        let mut run = |entry: usize, bind: usize, size: (u32, u32)| {
            pass.set_pipeline(&self.pipelines[entry]);
            pass.set_bind_group(0, &self.bind[bind], &[]);
            pass.dispatch_workgroups(size.0, size.1, 1);
        };
        run(0, 0, (cells, cells));
        run(1, 0, samples);
        run(2, 0, (cells, cells));
        run(3, 1, (cells, cells));
        run(1, 1, samples);
        run(4, 1, (cells, cells));
        run(5, 1, (cells, cells));
        run(6, 1, (cells, cells));
        run(7, 1, (cells, cells));
        drop(pass);
        self.cur = 1 - self.cur;
    }

    /// Reads the state back. It waits for the GPU.
    pub fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> TransportState {
        let cells = self.n * self.n;
        let read = |buffer: &wgpu::Buffer, offset: usize, size: usize| -> Vec<f32> {
            read_buffer(device, queue, buffer, offset, size)
        };
        let z = read(&self.z, 0, cells * 4);
        let pairs = |v: Vec<f32>| v.chunks(2).map(|c| [c[0], c[1]]).collect();
        let velocity = pairs(read(&self.vel, self.cur as usize * cells * 8, cells * 8));
        let mass = pairs(read(&self.mass, 0, cells * 8));
        TransportState {
            n: self.n,
            z,
            velocity,
            mass,
        }
    }
}

/// Copies `size` bytes of a buffer from `offset` and waits for them.
fn read_buffer<T: bytemuck::Pod>(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    buffer: &wgpu::Buffer,
    offset: usize,
    size: usize,
) -> Vec<T> {
    {
        {
            let staging = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("transport readback"),
                size: size as u64,
                usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let mut encoder = device.create_command_encoder(&Default::default());
            encoder.copy_buffer_to_buffer(buffer, offset as u64, &staging, 0, size as u64);
            queue.submit([encoder.finish()]);
            staging.map_async(wgpu::MapMode::Read, .., |_| {});
            device
                .poll(wgpu::PollType::wait_indefinitely())
                .expect("the GPU finishes the readback");
            let bytes = staging.get_mapped_range(..).expect("the buffer is mapped");
            let out = bytemuck::cast_slice(&bytes).to_vec();
            drop(bytes);
            staging.unmap();
            out
        }
    }
}
