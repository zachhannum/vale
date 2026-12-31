//! The pipelines of the passes of `GpuHeightmap`, one for each `StampKind`.

use std::num::NonZeroU64;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{Arc, OnceLock};

use crate::gpu::{
    FORMAT, LINE_BYTES, MARGIN_FIELD_BYTES, NODE_FORMAT, PASS_BYTES, VOLCANO_SLOT_BYTES,
};
use crate::stamp_kind::StampKind;
use crate::tiles::{TILES_WGSL, tiles_layout};

const STAMP_WGSL: &str = concat!(
    include_str!("stamp/types.wgsl"),
    include_str!("stamp/rivers.wgsl"),
    include_str!("stamp/noise.wgsl"),
    include_str!("stamp/ridge_common.wgsl"),
    include_str!("stamp/seafloor.wgsl"),
    include_str!("stamp/ridge.wgsl"),
    include_str!("stamp/range.wgsl"),
    include_str!("stamp/trench.wgsl"),
    include_str!("stamp/volcano.wgsl"),
    include_str!("stamp/plateau.wgsl"),
    include_str!("stamp/land.wgsl"),
    include_str!("stamp/main.wgsl"),
);

/// The source of the shader module of all kinds.
fn source() -> String {
    format!("{TILES_WGSL}\n{STAMP_WGSL}")
}

/// Makes a render pipeline from a descriptor. The caller can add a pipeline
/// cache or measure the time.
pub type MakePipeline =
    fn(&wgpu::Device, &wgpu::RenderPipelineDescriptor<'_>) -> wgpu::RenderPipeline;

/// The pipelines of `GpuHeightmap` and the bind group layouts that they
/// share. One set serves each heightmap of a device. Each pipeline compiles
/// on its own, at the first call of `compile` for its kind. Clones share the
/// pipelines.
#[derive(Clone)]
pub struct StampPipelines(Arc<Shared>);

struct Shared {
    device: wgpu::Device,
    make: MakePipeline,
    layout: wgpu::BindGroupLayout,
    tiles_layout: wgpu::BindGroupLayout,
    nodes_layout: wgpu::BindGroupLayout,
    pipeline_layout: wgpu::PipelineLayout,
    /// The layout of the kinds that read the nodes of a smooth stamp.
    nodes_pipeline_layout: wgpu::PipelineLayout,
    shader: OnceLock<Result<wgpu::ShaderModule, String>>,
    /// The pipeline of each kind, or the text of its error.
    pipelines: [OnceLock<Result<wgpu::RenderPipeline, String>>; StampKind::ALL.len()],
}

impl StampPipelines {
    /// Makes the layouts. It compiles nothing.
    pub fn new(device: &wgpu::Device, make: MakePipeline) -> StampPipelines {
        let layout = stamp_layout(device);
        let tiles_layout = tiles_layout(device);
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("stamp"),
            bind_group_layouts: &[Some(&layout), Some(&tiles_layout)],
            immediate_size: 0,
        });
        let nodes_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("smooth nodes"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Uint,
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let nodes_pipeline_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("stamp smooth"),
                bind_group_layouts: &[Some(&layout), Some(&tiles_layout), Some(&nodes_layout)],
                immediate_size: 0,
            });
        StampPipelines(Arc::new(Shared {
            device: device.clone(),
            make,
            layout,
            tiles_layout,
            nodes_layout,
            pipeline_layout,
            nodes_pipeline_layout,
            shader: OnceLock::new(),
            pipelines: [const { OnceLock::new() }; StampKind::ALL.len()],
        }))
    }

    /// Makes the pipeline of a kind if it does not exist. If another thread
    /// compiles that kind, the call waits for it. A kind that failed gives
    /// the same error again and does not compile again.
    pub fn compile(&self, kind: StampKind) -> Result<(), String> {
        self.pipeline(kind)
            .as_ref()
            .map(|_| ())
            .map_err(Clone::clone)
    }

    /// Whether the pipeline of a kind exists. It never waits.
    pub fn ready(&self, kind: StampKind) -> bool {
        matches!(self.0.pipelines[kind as usize].get(), Some(Ok(_)))
    }

    /// The error of a kind that did not compile. It never waits.
    pub fn failed(&self, kind: StampKind) -> Option<String> {
        self.0.pipelines[kind as usize]
            .get()?
            .as_ref()
            .err()
            .cloned()
    }

    /// The pipeline of a kind. It compiles the kind if needed, and it panics
    /// if the kind does not compile.
    pub(crate) fn get(&self, kind: StampKind) -> &wgpu::RenderPipeline {
        match self.pipeline(kind) {
            Ok(pipeline) => pipeline,
            Err(error) => panic!("the pipeline \"{}\" failed: {error}", kind.label()),
        }
    }

    pub(crate) fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.0.layout
    }

    pub(crate) fn tiles_layout(&self) -> &wgpu::BindGroupLayout {
        &self.0.tiles_layout
    }

    pub(crate) fn nodes_layout(&self) -> &wgpu::BindGroupLayout {
        &self.0.nodes_layout
    }

    fn pipeline(&self, kind: StampKind) -> &Result<wgpu::RenderPipeline, String> {
        let shared = &*self.0;
        shared.pipelines[kind as usize].get_or_init(|| {
            let shader = shared.shader.get_or_init(|| {
                caught(|| {
                    shared
                        .device
                        .create_shader_module(wgpu::ShaderModuleDescriptor {
                            label: Some("stamp"),
                            source: wgpu::ShaderSource::Wgsl(source().into()),
                        })
                })
            });
            let shader = shader.as_ref().map_err(Clone::clone)?;
            caught(|| shared.make_pipeline(shader, kind))
        })
    }
}

impl Shared {
    fn make_pipeline(&self, shader: &wgpu::ShaderModule, kind: StampKind) -> wgpu::RenderPipeline {
        let layout = match kind {
            StampKind::Smooth | StampKind::SmoothMean | StampKind::SmoothBlur => {
                &self.nodes_pipeline_layout
            }
            _ => &self.pipeline_layout,
        };
        let format = match kind {
            StampKind::SmoothFine
            | StampKind::SmoothBlock
            | StampKind::SmoothMean
            | StampKind::SmoothBlur => NODE_FORMAT,
            _ => FORMAT,
        };
        (self.make)(
            &self.device,
            &wgpu::RenderPipelineDescriptor {
                label: Some(kind.label()),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(kind.entry_point()),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            },
        )
    }
}

/// The result of `f`, or the text of its panic. The default error handler of
/// wgpu panics at a bad shader or a bad pipeline.
fn caught<T>(f: impl FnOnce() -> T) -> Result<T, String> {
    catch_unwind(AssertUnwindSafe(f)).map_err(|panic| {
        if let Some(text) = panic.downcast_ref::<String>() {
            text.clone()
        } else if let Some(text) = panic.downcast_ref::<&str>() {
            (*text).to_owned()
        } else {
            "the pipeline did not compile".to_owned()
        }
    })
}

/// The layout of the bind group of a pass.
fn stamp_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let uniform_size = NonZeroU64::new(PASS_BYTES);
    let ridge_size = NonZeroU64::new(LINE_BYTES);
    let texture_entry = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Uint,
            view_dimension,
            multisampled: false,
        },
        count: None,
    };
    let storage_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("stamp"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: uniform_size,
                },
                count: None,
            },
            texture_entry(1, wgpu::TextureViewDimension::D2Array),
            texture_entry(2, wgpu::TextureViewDimension::D2),
            texture_entry(3, wgpu::TextureViewDimension::D2Array),
            texture_entry(5, wgpu::TextureViewDimension::D2Array),
            texture_entry(6, wgpu::TextureViewDimension::D2),
            wgpu::BindGroupLayoutEntry {
                binding: 7,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: ridge_size,
                },
                count: None,
            },
            storage_entry(8),
            storage_entry(9),
            storage_entry(10),
            storage_entry(11),
            storage_entry(12),
            storage_entry(13),
            wgpu::BindGroupLayoutEntry {
                binding: 14,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(u64::from(VOLCANO_SLOT_BYTES)),
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 15,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: NonZeroU64::new(u64::from(MARGIN_FIELD_BYTES)),
                },
                count: None,
            },
        ],
    })
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;
    use std::sync::Barrier;
    use std::sync::atomic::{AtomicU32, Ordering};
    use std::thread;

    use wgpu::naga;

    use super::*;

    /// Functions that only the listed kinds may contain.
    const MARKERS: &[(&str, &[StampKind])] = &[
        ("lowered", &[StampKind::Carve]),
        ("lines_at", &[StampKind::Carve, StampKind::Coastline]),
        ("inlet_cut", &[StampKind::Coastline]),
        ("land_level", &[StampKind::Land]),
        ("coast_level", &[StampKind::Coastline]),
        ("coast_step", &[StampKind::Coastline]),
        ("coast_profile", &[StampKind::Coastline]),
        ("shore_at", &[StampKind::Coastline]),
        ("drop_at", &[StampKind::Erode]),
        ("channel_drop", &[StampKind::Erode]),
        ("weather", &[StampKind::Weather]),
        ("warp_level", &[StampKind::Warp]),
        ("push_level", &[StampKind::Push]),
        ("river_at", &[StampKind::Ridge]),
        ("fill_at", &[StampKind::Deposit]),
        ("fractal", &[StampKind::Noise, StampKind::Uplift]),
        ("smooth_change", &[StampKind::Smooth]),
        ("tile_block_sum", &[StampKind::SmoothBlock]),
        (
            "node",
            &[
                StampKind::Smooth,
                StampKind::SmoothMean,
                StampKind::SmoothBlur,
            ],
        ),
        ("terrace_change", &[StampKind::Terrace]),
        ("shape_change", &[StampKind::Shape]),
        (
            "level_before",
            &[
                StampKind::SmoothFine,
                StampKind::SmoothBlock,
                StampKind::Shape,
            ],
        ),
        ("ridge_level", &[StampKind::OceanRidge]),
        ("ridge_noise", &[StampKind::OceanRidge]),
        ("range_level", &[StampKind::Range]),
        ("seamounts_level", &[StampKind::Seamounts]),
        (
            "volcano_edifice",
            &[StampKind::Seamounts, StampKind::Hotspot],
        ),
        ("abyssal_level", &[StampKind::Abyssal]),
        ("margin_level", &[StampKind::Margin]),
        ("hotspot_level", &[StampKind::Hotspot]),
        ("plateau_level", &[StampKind::Plateau]),
        ("trench_level", &[StampKind::Trench]),
        ("scarp_level", &[StampKind::Scarp]),
        (
            "ridge_hills",
            &[StampKind::OceanRidge, StampKind::Abyssal, StampKind::Trench],
        ),
        (
            "ridge_place",
            &[
                StampKind::OceanRidge,
                StampKind::Range,
                StampKind::Abyssal,
                StampKind::Hotspot,
                StampKind::Trench,
                StampKind::Scarp,
            ],
        ),
    ];

    fn validator() -> naga::valid::Validator {
        naga::valid::Validator::new(
            naga::valid::ValidationFlags::all(),
            naga::valid::Capabilities::all(),
        )
    }

    /// Each pipeline holds only the code of its kind. The steps are those of
    /// wgpu, which prunes the module for each stage of a pipeline.
    #[test]
    fn each_kind_holds_only_its_own_code() {
        let source = source();
        let module = naga::front::wgsl::parse_str(&source)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
        let info = validator()
            .validate(&module)
            .unwrap_or_else(|e| panic!("{}", e.emit_to_string(&source)));
        assert_eq!(module.entry_points.len(), 1 + StampKind::ALL.len());
        let functions = |stage, entry| -> HashSet<String> {
            let (pruned, _) = naga::back::pipeline_constants::process_overrides(
                &module,
                &info,
                Some((stage, entry)),
                &Default::default(),
            )
            .expect("the module has no overrides");
            assert_eq!(pruned.entry_points.len(), 1, "{entry}");
            let functions = pruned.functions.iter();
            functions.filter_map(|(_, f)| f.name.clone()).collect()
        };
        let vertex = functions(naga::ShaderStage::Vertex, "vs_main");
        let kinds = StampKind::ALL.map(|kind| {
            let mut all = functions(naga::ShaderStage::Fragment, kind.entry_point());
            all.extend(vertex.iter().cloned());
            (kind, all)
        });
        for (name, owners) in MARKERS {
            for (kind, functions) in &kinds {
                assert_eq!(
                    functions.contains(*name),
                    owners.contains(kind),
                    "{name} in {kind:?}"
                );
            }
        }
    }

    #[test]
    fn caught_gives_the_text_of_a_panic() {
        assert_eq!(caught(|| 1), Ok(1));
        assert_eq!(
            caught::<()>(|| panic!("bad shader")),
            Err("bad shader".into())
        );
        let name = "fs_raise";
        assert_eq!(
            caught::<()>(|| panic!("bad {name}")),
            Err("bad fs_raise".into())
        );
    }

    #[test]
    fn a_kind_compiles_one_time_and_waits_for_its_thread() {
        static CALLS: AtomicU32 = AtomicU32::new(0);
        // Both kinds must be in `make` at the same time to pass it.
        static BOTH: Barrier = Barrier::new(2);
        let (device, _queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
        let pipelines = StampPipelines::new(&device, |device, desc| {
            CALLS.fetch_add(1, Ordering::Relaxed);
            BOTH.wait();
            device.create_render_pipeline(desc)
        });
        assert!(!StampKind::ALL.iter().any(|&kind| pipelines.ready(kind)));
        thread::scope(|scope| {
            for kind in [StampKind::Raise, StampKind::Lower, StampKind::Raise] {
                let pipelines = pipelines.clone();
                scope.spawn(move || {
                    assert_eq!(pipelines.compile(kind), Ok(()));
                    assert!(pipelines.ready(kind));
                });
            }
        });
        assert_eq!(CALLS.load(Ordering::Relaxed), 2);
        assert!(!pipelines.ready(StampKind::Smooth));
        assert_eq!(pipelines.failed(StampKind::Smooth), None);
    }

    #[test]
    fn a_kind_that_failed_keeps_its_error() {
        static CALLS: AtomicU32 = AtomicU32::new(0);
        let (device, _queue) = wgpu::Device::noop(&wgpu::DeviceDescriptor::default());
        let pipelines = StampPipelines::new(&device, |device, desc| {
            CALLS.fetch_add(1, Ordering::Relaxed);
            let mut desc = desc.clone();
            if desc.label == Some(StampKind::Raise.label()) {
                desc.vertex.entry_point = Some("missing");
            }
            device.create_render_pipeline(&desc)
        });
        let error = pipelines.compile(StampKind::Raise).unwrap_err();
        assert!(error.contains("missing"), "{error}");
        assert_eq!(pipelines.compile(StampKind::Raise), Err(error.clone()));
        assert_eq!(CALLS.load(Ordering::Relaxed), 1);
        assert_eq!(pipelines.failed(StampKind::Raise), Some(error));
        assert!(!pipelines.ready(StampKind::Raise));
        assert_eq!(pipelines.compile(StampKind::Lower), Ok(()));
    }
}
