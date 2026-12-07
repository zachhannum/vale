//! The wgpu device of the model, and the helpers that make its buffers and
//! bind groups.

use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A device and its queue for the compute shaders of the model.
#[derive(Clone)]
pub struct Gpu {
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub info: Arc<wgpu::AdapterInfo>,
    /// Whether the device writes timestamps at the bounds of a pass.
    pub timestamps: bool,
    /// The first error of the device, or the reason that it was lost.
    error: Arc<Mutex<Option<String>>>,
}

/// The most storage buffers of a shader that the device asks for. The
/// kernels `prepare` and `air_wind` of the SD model read 8.
pub(crate) const MAX_STORAGE_BUFFERS: u32 = 8;

/// The longest wait for the GPU in a readback.
const READ_TIMEOUT: Duration = Duration::from_secs(60);

impl Gpu {
    /// A device of its own, with no window. `software`: a CPU adapter is
    /// allowed. `None` if the system has no adapter that fits.
    pub fn new(software: bool) -> Option<Gpu> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let request = |force_fallback_adapter| {
            pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                force_fallback_adapter,
                compatible_surface: None,
                ..Default::default()
            }))
            .ok()
        };
        let adapter = request(false).or_else(|| software.then(|| request(true)).flatten())?;
        let info = adapter.get_info();
        if !software && info.device_type == wgpu::DeviceType::Cpu {
            return None;
        }
        let limits = adapter.limits();
        if limits.max_storage_buffers_per_shader_stage < MAX_STORAGE_BUFFERS
            || limits.max_compute_workgroup_storage_size < 16384
            || limits.max_compute_invocations_per_workgroup < 256
        {
            return None;
        }
        let timestamps = adapter.features().contains(wgpu::Features::TIMESTAMP_QUERY);
        let (device, queue) = pollster::block_on(
            adapter.request_device(&wgpu::DeviceDescriptor {
                label: Some("isotherm model"),
                required_features: if timestamps {
                    wgpu::Features::TIMESTAMP_QUERY
                } else {
                    wgpu::Features::empty()
                },
                required_limits: wgpu::Limits {
                    max_storage_buffer_binding_size: limits.max_storage_buffer_binding_size,
                    max_storage_buffers_per_shader_stage: limits
                        .max_storage_buffers_per_shader_stage
                        .min(MAX_STORAGE_BUFFERS),
                    max_buffer_size: limits.max_buffer_size,
                    ..wgpu::Limits::default()
                },
                ..Default::default()
            }),
        )
        .ok()?;
        let error: Arc<Mutex<Option<String>>> = Arc::default();
        let keep = |error: &Arc<Mutex<Option<String>>>, text: String| {
            eprintln!("isotherm GPU: {text}");
            let mut slot = error
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner);
            slot.get_or_insert(text);
        };
        let first = error.clone();
        device.on_uncaptured_error(Arc::new(move |e: wgpu::Error| keep(&first, e.to_string())));
        let lost = error.clone();
        device.set_device_lost_callback(move |reason, message| {
            keep(&lost, format!("The GPU was lost ({reason:?}). {message}"));
        });
        Some(Gpu {
            device,
            queue,
            info: Arc::new(info),
            timestamps,
            error,
        })
    }

    /// The first error of the device, or the reason that it was lost.
    pub fn error(&self) -> Option<String> {
        self.error
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
    }

    /// A storage buffer with `bytes`, at least 16 bytes long.
    pub(crate) fn storage(&self, label: &str, bytes: &[u8]) -> wgpu::Buffer {
        self.buffer(
            label,
            bytes,
            wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
        )
    }

    /// A uniform buffer with `bytes`.
    pub(crate) fn uniform(&self, label: &str, bytes: &[u8]) -> wgpu::Buffer {
        self.buffer(
            label,
            bytes,
            wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        )
    }

    pub(crate) fn buffer(
        &self,
        label: &str,
        bytes: &[u8],
        usage: wgpu::BufferUsages,
    ) -> wgpu::Buffer {
        let size = (bytes.len().max(16) as u64).next_multiple_of(4);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size,
            usage,
            mapped_at_creation: false,
        });
        if !bytes.is_empty() {
            self.queue.write_buffer(&buffer, 0, bytes);
        }
        buffer
    }

    /// A storage buffer of `size` zero bytes.
    pub(crate) fn zeros(&self, label: &str, size: u64) -> wgpu::Buffer {
        self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some(label),
            size: size.max(16).next_multiple_of(4),
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_DST
                | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        })
    }

    /// The compute pipeline of entry point `entry` of `source`, with the
    /// layout that the entry point uses.
    pub(crate) fn pipeline(&self, label: &str, source: &str, entry: &str) -> wgpu::ComputePipeline {
        let module = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(source.into()),
            });
        self.device
            .create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(label),
                layout: None,
                module: &module,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            })
    }

    /// A bind group of `pipeline` with the buffers of `entries`, by
    /// binding.
    pub(crate) fn group(
        &self,
        pipeline: &wgpu::ComputePipeline,
        entries: &[(u32, &wgpu::Buffer)],
    ) -> wgpu::BindGroup {
        let entries: Vec<wgpu::BindGroupEntry> = entries
            .iter()
            .map(|&(binding, buffer)| wgpu::BindGroupEntry {
                binding,
                resource: buffer.as_entire_binding(),
            })
            .collect();
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &entries,
        })
    }

    /// The bytes of the first `size` bytes of each buffer. Blocks until the
    /// GPU is done. `Err` if the device has an error, or if the readback
    /// fails or takes longer than a minute.
    pub fn read(&self, buffers: &[(&wgpu::Buffer, u64)]) -> Result<Vec<Vec<u8>>, String> {
        if let Some(error) = self.error() {
            return Err(error);
        }
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let staging: Vec<wgpu::Buffer> = buffers
            .iter()
            .map(|&(buffer, size)| {
                let size = size.max(4).next_multiple_of(4);
                let staging = self.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("isotherm readback"),
                    size,
                    usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                });
                encoder.copy_buffer_to_buffer(buffer, 0, &staging, 0, size);
                staging
            })
            .collect();
        self.queue.submit([encoder.finish()]);
        let (send, receive) = std::sync::mpsc::channel();
        for s in &staging {
            let send = send.clone();
            s.map_async(wgpu::MapMode::Read, .., move |result| {
                let _ = send.send(result.map_err(|e| e.to_string()));
            });
        }
        drop(send);
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: None,
                timeout: Some(READ_TIMEOUT),
            })
            .map_err(|e| format!("The GPU did not finish: {e}"))?;
        for result in receive.iter() {
            result.map_err(|e| format!("The GPU readback failed: {e}"))?;
        }
        if let Some(error) = self.error() {
            return Err(error);
        }
        Ok(staging
            .iter()
            .zip(buffers)
            .map(|(s, &(_, size))| {
                let bytes =
                    s.get_mapped_range(..).expect("the buffer is mapped")[..size as usize].to_vec();
                s.unmap();
                bytes
            })
            .collect())
    }

    /// The f32 values of the first `count` floats of a buffer. Panics if
    /// the readback fails. For tests.
    pub fn read_f32(&self, buffer: &wgpu::Buffer, count: usize) -> Vec<f32> {
        f32s(
            &self
                .read(&[(buffer, (count * 4) as u64)])
                .expect("the GPU reads back")[0],
        )
    }
}

/// The f32 values of little-endian bytes.
pub(crate) fn f32s(bytes: &[u8]) -> Vec<f32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| f32::from_le_bytes(*b))
        .collect()
}

/// The u32 values of little-endian bytes.
pub(crate) fn u32s(bytes: &[u8]) -> Vec<u32> {
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|b| u32::from_le_bytes(*b))
        .collect()
}
