//! The wgpu side: the heightmaps on the GPU and the paint callbacks of the
//! globe.

use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, mpsc};
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};

use std::collections::HashMap;

use vale_store::{ImageId, LayerId, RasterId};
use vale_terrain::{
    AbyssalPlan, ChannelMap, ChannelWindow, ErodeStep, FACES, FIELD_WGSL, GpuHeightmap, GpuPyramid,
    GpuTiles, Heightmap, HotspotPlan, MAX_BANDS, MarginPlan, PlateauPlan, PyramidPipelines,
    RangePlan, Readback, RidgePlan, ScarpPlan, SeamountPlan, StampPipeline, StampPlan, TILES_WGSL,
    TexelRect, TrenchPlan, pyramid_layout, tiles_layout,
};

use crate::compile::{Compiled, render_pipeline};
use crate::edges::{self, EdgePipelines, Edges};
use crate::extent::{GpuExtent, TABLE_HEIGHT, TABLE_WIDTH};
use crate::flat::{FlatMesh, Vertex};
use crate::preview::{BandUniform, LineUniform};

/// The time between two polls of the device while GPU work is in flight.
const POLL_STEP: Duration = Duration::from_micros(250);

/// The most texels that one call sends. 8,192 x 512 texels are 8 MB.
const UPLOAD_TEXELS: usize = 1 << 22;

/// The values that the shader reads. The layout matches `globe.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Uniforms {
    pub rot: [[f32; 4]; 3],
    pub globe: [f32; 4],
    pub params: [f32; 4],
    pub flat: [f32; 4],
    pub screen: [f32; 4],
    pub window: [f32; 4],
    pub rivers: [f32; 4],
    /// The opacity of the layer, from 0 to 1.
    pub layer: [f32; 4],
    /// The opacity of the hillshade, from 0 to 1, 1 for the highlights, the
    /// height of the range of the values over the radius of the world, and
    /// the radius of the world in meters.
    pub shade: [f32; 4],
    /// The direction of the light of the hillshade in east, north, and up,
    /// and the exaggeration of the slopes.
    pub light: [f32; 4],
    /// The shade color of the hillshade.
    pub shadow: [f32; 4],
    /// The color of the ground below the layers.
    pub ground: [f32; 4],
    /// The color of the canvas around the globe.
    pub back: [f32; 4],
    /// The level of the smooth field that the layer shows above sea level,
    /// the coarsest level of its source, the level below sea level, and the
    /// blend depth from 0 to 1 of the range. A depth below 0: no sea.
    pub detail: [f32; 4],
    /// 1 when the passes of the lines of the stops ran for this layer, then
    /// the radius of their search in pixels.
    pub edges: [f32; 4],
    /// The cosine and the sine of the turn of the flat map, and the number
    /// of the blend mode of the layer.
    pub turn: [f32; 4],
    /// The value range of a raster mask, from 0 to 1: the lower limit, the
    /// upper limit, then 1 for each limit that the range has.
    pub range: [f32; 4],
    pub bands: [BandUniform; MAX_BANDS],
    pub lines: [LineUniform; MAX_BANDS + 1],
}

/// A render target that the passes of one callback draw into.
pub type TargetId = u64;

/// The canvas: the passes draw straight into the target of egui.
pub const CANVAS: TargetId = 0;

/// What a pass draws on: the globe, or the mesh of the flat view. A flat
/// view with no mesh yet draws nothing.
#[derive(Clone)]
pub enum View {
    Globe,
    Flat(Option<GpuMesh>),
}

/// The mesh of the flat view on the GPU.
#[derive(Clone)]
pub struct GpuMesh {
    spec: vale_sphere::ProjectionSpec,
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

impl GpuMesh {
    fn new(device: &wgpu::Device, mesh: &FlatMesh) -> GpuMesh {
        use wgpu::util::DeviceExt;
        let buffer = |label, contents, usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        GpuMesh {
            spec: mesh.spec,
            vertices: buffer(
                "flat vertices",
                bytemuck::cast_slice(&mesh.vertices),
                wgpu::BufferUsages::VERTEX,
            ),
            indices: buffer(
                "flat indices",
                bytemuck::cast_slice(&mesh.indices),
                wgpu::BufferUsages::INDEX,
            ),
            count: mesh.indices.len() as u32,
        }
    }
}

/// The layer that a heightmap on the GPU belongs to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum LayerKey {
    /// The heightmap of a globe that draws no list of layers.
    Solo,
    Raster(RasterId),
}

/// One heightmap on the GPU. The GPU takes a change only if it still holds
/// the heightmap with this key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct MapKey {
    pub layer: LayerKey,
    /// The count of the heightmaps that the globe made before this one.
    pub generation: u64,
    pub kind: MapKind,
    /// Texels on one edge of a face of this heightmap.
    pub face_size: u32,
}

/// The kind of a heightmap on the GPU.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum MapKind {
    /// The full heightmap that the brush paints.
    Full,
    /// The reduced copy that the globe draws.
    Copy,
    /// The detail map of the map frames and the view: levels 0 and 1 of a
    /// reduced copy at `level` of the whole heightmap, in the tiles that
    /// the frames and the view show. It has no other levels.
    Detail { level: u32 },
}

/// The copy of an image on the GPU: one level of its pyramid, with the next
/// levels as its mip chain. The GPU takes a tile only if it still holds the
/// copy with this key.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ImageKey {
    pub image: ImageId,
    /// The count of the copies that the globe made before this one.
    pub generation: u64,
    /// The level of the pyramid in the first mip.
    pub level: u32,
    /// The size of that level, in pixels.
    pub width: u32,
    pub height: u32,
    pub mips: u32,
}

impl ImageKey {
    /// The size of a mip of the texture, in pixels.
    pub fn mip_size(&self, mip: u32) -> (u32, u32) {
        ((self.width >> mip).max(1), (self.height >> mip).max(1))
    }

    /// The memory of the texture, in bytes.
    pub fn bytes(&self) -> u64 {
        let mip = |m| {
            let (w, h) = self.mip_size(m);
            u64::from(w) * u64::from(h) * 4
        };
        (0..self.mips).map(mip).sum()
    }
}

/// One tile of premultiplied RGBA8 pixels for a mip of an image copy.
pub struct ImageUpload {
    pub key: ImageKey,
    pub mip: u32,
    /// The first pixel of the tile in the mip.
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The pixels of one tile of a vector layer for a slot of the atlas.
pub struct VTileUpload {
    pub slot: u32,
    /// `tiles::TILE_PX` squared premultiplied RGBA8 pixels.
    pub rgba: Vec<u8>,
}

/// A change of an entry of the page table of a vector layer: the slot of
/// a tile plus 1, or 0 for no tile.
pub struct VTilePage {
    pub layer: LayerId,
    pub index: u32,
    pub value: u32,
}

/// What one pass draws.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Pass {
    /// The plain ground below the layers.
    Ground,
    /// One raster layer.
    Layer(LayerKey),
    /// One image layer.
    Image(ImageId),
    /// One vector layer from its tiles.
    VectorTiles(LayerId),
    /// The graticule above the raster layers.
    Graticule,
    /// The soft edge of the globe. The other passes have a hard edge, so
    /// the edge has the cover of one pass.
    Rim,
    /// The shade outside the extent of a map.
    Extent,
}

/// The uniform buffer of one pass, with its bind group.
struct Slot {
    buffer: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
    /// The number of the channel texture of the bind group, and the
    /// generation of the full heightmap that gives the window texture.
    /// `None`: the texture is empty.
    rivers: (Option<u64>, Option<u64>),
    /// The number of the offscreen target that gives the backdrop, or 0 for
    /// the empty one.
    backdrop: u64,
}

/// The channel map of the rivers of one layer on the GPU.
struct Channels {
    /// The count of the channel textures before this one.
    number: u64,
    size: u32,
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

/// The copy of an image on the GPU.
struct GpuImage {
    texture: wgpu::Texture,
    bind_group: wgpu::BindGroup,
}

/// The pipelines that a project needs before it opens.
struct Core {
    pipeline: wgpu::RenderPipeline,
    flat_pipeline: wgpu::RenderPipeline,
    /// Puts an offscreen target on the screen.
    composite: wgpu::RenderPipeline,
    /// The passes that read no heightmap: the ground and the graticule, on
    /// the globe and in the flat view, and the edge of the globe.
    plain: [wgpu::RenderPipeline; 5],
    edges: EdgePipelines,
    pyramid: PyramidPipelines,
    stamp: StampPipeline,
}

/// The bind group layouts and the pipeline layouts that the pipelines take.
/// The UI thread makes them, and the workers take copies.
#[derive(Clone)]
struct Layouts {
    device: wgpu::Device,
    format: wgpu::TextureFormat,
    globe: wgpu::BindGroupLayout,
    tiles: wgpu::BindGroupLayout,
    levels: wgpu::BindGroupLayout,
    edges: wgpu::BindGroupLayout,
    with_tiles: wgpu::PipelineLayout,
    no_tiles: wgpu::PipelineLayout,
    with_image: wgpu::PipelineLayout,
    with_vtiles: wgpu::PipelineLayout,
    with_extent: wgpu::PipelineLayout,
    composite: wgpu::PipelineLayout,
    vector: wgpu::BindGroupLayout,
    vector_group: wgpu::BindGroupLayout,
}

/// The passes of the masks.
struct Masks {
    /// The value range of a raster mask, on the globe and in the flat view,
    /// into the cover and then into the cover before its offset.
    cover: [wgpu::RenderPipeline; 4],
    /// The layout of the offset passes of a cover.
    offset_layout: wgpu::BindGroupLayout,
    /// The passes of the offset of a cover: along the rows, and then along
    /// the columns into the cover.
    offset: [wgpu::RenderPipeline; 2],
    /// Draws the meshes of egui shapes into the target of a group.
    vector: wgpu::RenderPipeline,
    /// Puts the opaque shapes of a translucent stroke on the target of a
    /// group with the alpha of the stroke.
    vector_group: wgpu::RenderPipeline,
    /// Draws the meshes of the holes of a markers mask into the cover.
    holes: wgpu::RenderPipeline,
}

const VERTEX_ATTRIBUTES: [wgpu::VertexAttribute; 2] =
    wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x3];

/// The layout of a vertex of the mesh of the flat view.
fn vertex_layout() -> wgpu::VertexBufferLayout<'static> {
    wgpu::VertexBufferLayout {
        array_stride: size_of::<Vertex>() as u64,
        step_mode: wgpu::VertexStepMode::Vertex,
        attributes: &VERTEX_ATTRIBUTES,
    }
}

impl Layouts {
    /// The module of `globe.wgsl`, with `edges.wgsl`, `image.wgsl`,
    /// `vtiles.wgsl`, and `extent.wgsl`.
    fn shader(&self) -> wgpu::ShaderModule {
        self.device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("globe"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "{TILES_WGSL}\n{FIELD_WGSL}\n{}\n{}\n{}\n{}\n{}",
                        include_str!("globe.wgsl"),
                        include_str!("edges.wgsl"),
                        include_str!("image.wgsl"),
                        include_str!("vtiles.wgsl"),
                        include_str!("extent.wgsl")
                    )
                    .into(),
                ),
            })
    }

    /// A pipeline of `shader`. `flat`: it draws the mesh of the flat view.
    /// `replace`: it writes its color with no blend.
    #[expect(clippy::too_many_arguments)]
    fn pipeline(
        &self,
        shader: &wgpu::ShaderModule,
        label: &str,
        layout: &wgpu::PipelineLayout,
        vertex: &str,
        fragment: &str,
        flat: bool,
        replace: bool,
    ) -> wgpu::RenderPipeline {
        let buffers = [Some(vertex_layout())];
        let buffers: &[Option<wgpu::VertexBufferLayout<'_>>] = if flat { &buffers } else { &[] };
        render_pipeline(
            &self.device,
            &wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some(vertex),
                    buffers,
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some(fragment),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.format,
                        blend: (!replace).then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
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

    fn core(&self) -> Core {
        let shader = self.shader();
        let (with_tiles, no_tiles) = (&self.with_tiles, &self.no_tiles);
        let pipeline = |label, layout, vertex, fragment, flat| {
            self.pipeline(&shader, label, layout, vertex, fragment, flat, false)
        };
        Core {
            pipeline: pipeline("globe", with_tiles, "vs_main", "fs_main", false),
            flat_pipeline: pipeline("flat", with_tiles, "vs_flat", "fs_flat", true),
            composite: self.composite(),
            plain: [
                pipeline("ground", no_tiles, "vs_main", "fs_ground", false),
                pipeline("graticule", no_tiles, "vs_main", "fs_graticule", false),
                pipeline("flat ground", no_tiles, "vs_flat", "fs_flat_ground", true),
                pipeline(
                    "flat graticule",
                    no_tiles,
                    "vs_flat",
                    "fs_flat_graticule",
                    true,
                ),
                pipeline("rim", no_tiles, "vs_main", "fs_rim", false),
            ],
            edges: EdgePipelines::new(
                &self.device,
                &shader,
                [&self.globe, &self.tiles, &self.levels],
                &self.edges,
                vertex_layout(),
            ),
            pyramid: PyramidPipelines::new(&self.device),
            stamp: StampPipeline::new(&self.device),
        }
    }

    fn composite(&self) -> wgpu::RenderPipeline {
        let shader = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("group"),
                source: wgpu::ShaderSource::Wgsl(include_str!("group.wgsl").into()),
            });
        render_pipeline(
            &self.device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("group"),
                layout: Some(&self.composite),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_group"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_group"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.format,
                        blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState {
                    topology: wgpu::PrimitiveTopology::TriangleStrip,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            },
        )
    }

    /// The layer passes that mix with the backdrop, on the globe and in the
    /// flat view.
    fn blends(&self) -> [wgpu::RenderPipeline; 2] {
        let shader = self.shader();
        let layout = &self.with_tiles;
        [
            self.pipeline(
                &shader,
                "globe blend",
                layout,
                "vs_main",
                "fs_main_blend",
                false,
                true,
            ),
            self.pipeline(
                &shader,
                "flat blend",
                layout,
                "vs_flat",
                "fs_flat_blend",
                true,
                true,
            ),
        ]
    }

    /// The passes of the image layers: on the globe and in the flat view,
    /// each with no blend and with a blend.
    fn images(&self) -> [wgpu::RenderPipeline; 4] {
        let shader = self.shader();
        let layout = &self.with_image;
        let pipeline = |label, vertex, fragment, flat, replace| {
            self.pipeline(&shader, label, layout, vertex, fragment, flat, replace)
        };
        [
            pipeline("image", "vs_main", "fs_image", false, false),
            pipeline("image blend", "vs_main", "fs_image_blend", false, true),
            pipeline("flat image", "vs_flat", "fs_flat_image", true, false),
            pipeline(
                "flat image blend",
                "vs_flat",
                "fs_flat_image_blend",
                true,
                true,
            ),
        ]
    }

    /// The passes of the shade outside an extent: on the globe and in the
    /// flat view.
    fn extents(&self) -> [wgpu::RenderPipeline; 2] {
        let shader = self.shader();
        let layout = &self.with_extent;
        [
            self.pipeline(
                &shader,
                "extent",
                layout,
                "vs_main",
                "fs_extent",
                false,
                false,
            ),
            self.pipeline(
                &shader,
                "flat extent",
                layout,
                "vs_flat",
                "fs_flat_extent",
                true,
                false,
            ),
        ]
    }

    /// The passes of the vector layers from their tiles: on the globe and
    /// in the flat view.
    fn vtiles(&self) -> [wgpu::RenderPipeline; 2] {
        let shader = self.shader();
        let layout = &self.with_vtiles;
        [
            self.pipeline(
                &shader,
                "vtiles",
                layout,
                "vs_main",
                "fs_vtiles",
                false,
                false,
            ),
            self.pipeline(
                &shader,
                "flat vtiles",
                layout,
                "vs_flat",
                "fs_flat_vtiles",
                true,
                false,
            ),
        ]
    }

    fn masks(&self) -> Masks {
        let shader = self.shader();
        let cover = |label, vertex, fragment, flat: bool, format| {
            let buffers = [Some(vertex_layout())];
            let buffers: &[Option<wgpu::VertexBufferLayout<'_>>] =
                if flat { &buffers } else { &[] };
            render_pipeline(
                &self.device,
                &wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&self.with_tiles),
                    vertex: wgpu::VertexState {
                        module: &shader,
                        entry_point: Some(vertex),
                        buffers,
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &shader,
                        entry_point: Some(fragment),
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
        };
        let texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let offset_layout =
            self.device
                .create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some("cover offset"),
                    entries: &[
                        texture(0),
                        texture(1),
                        wgpu::BindGroupLayoutEntry {
                            binding: 2,
                            visibility: wgpu::ShaderStages::FRAGMENT,
                            ty: wgpu::BindingType::Buffer {
                                ty: wgpu::BufferBindingType::Uniform,
                                has_dynamic_offset: false,
                                min_binding_size: None,
                            },
                            count: None,
                        },
                    ],
                });
        let offset_shader = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("cover offset"),
                source: wgpu::ShaderSource::Wgsl(include_str!("cover_offset.wgsl").into()),
            });
        let pipeline_layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("cover offset"),
                bind_group_layouts: &[Some(&offset_layout)],
                immediate_size: 0,
            });
        let offset = |label, fragment, format| {
            render_pipeline(
                &self.device,
                &wgpu::RenderPipelineDescriptor {
                    label: Some(label),
                    layout: Some(&pipeline_layout),
                    vertex: wgpu::VertexState {
                        module: &offset_shader,
                        entry_point: Some("vs_full"),
                        buffers: &[],
                        compilation_options: Default::default(),
                    },
                    fragment: Some(wgpu::FragmentState {
                        module: &offset_shader,
                        entry_point: Some(fragment),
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
        };
        Masks {
            cover: [
                cover("range cover", "vs_main", "fs_range_cover", false, COVER),
                cover(
                    "flat range cover",
                    "vs_flat",
                    "fs_flat_range_cover",
                    true,
                    COVER,
                ),
                cover(
                    "raw range cover",
                    "vs_main",
                    "fs_range_cover",
                    false,
                    COVER_RAW,
                ),
                cover(
                    "raw flat range cover",
                    "vs_flat",
                    "fs_flat_range_cover",
                    true,
                    COVER_RAW,
                ),
            ],
            offset: [
                offset("cover offset rows", "fs_rows", COVER_ROWS),
                offset("cover offset columns", "fs_columns", COVER),
            ],
            offset_layout,
            vector: vector_pipeline(&self.device, self.format, &self.vector),
            vector_group: vector_group_pipeline(&self.device, self.format, &self.vector_group),
            holes: vector_pipeline(&self.device, COVER, &self.vector),
        }
    }
}

/// Sets a flag when it drops, also in a panic.
struct SetOnDrop(Arc<AtomicBool>);

impl Drop for SetOnDrop {
    fn drop(&mut self) {
        self.0.store(true, Ordering::Relaxed);
    }
}

struct Resources {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    /// Workers compile the pipelines. The core starts at once, and each
    /// other set starts when a pass first needs it. A pass whose pipeline
    /// is not ready draws nothing.
    core: Compiled<Core>,
    blends: Compiled<[wgpu::RenderPipeline; 2]>,
    image_pipelines: Compiled<[wgpu::RenderPipeline; 4]>,
    image_layout: wgpu::BindGroupLayout,
    image_sampler: wgpu::Sampler,
    /// The copies of the images that the globe draws.
    images: HashMap<ImageKey, GpuImage>,
    vtile_pipelines: Compiled<[wgpu::RenderPipeline; 2]>,
    vtile_layout: wgpu::BindGroupLayout,
    vtile_sampler: wgpu::Sampler,
    /// The atlas of the tiles of the vector layers, while a layer draws
    /// from tiles.
    vtile_atlas: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// The page table of each vector layer that draws from tiles, with its
    /// bind group.
    vtile_pages: HashMap<LayerId, (wgpu::Texture, wgpu::BindGroup)>,
    extent_pipelines: Compiled<[wgpu::RenderPipeline; 2]>,
    extent_layout: wgpu::BindGroupLayout,
    /// The extent that the globe shows.
    extent: Option<ResidentExtent>,
    /// The passes of a mask: the value range of a raster mask, and the
    /// meshes of egui shapes in the target of a group.
    masks: Compiled<Masks>,
    vector_layout: wgpu::BindGroupLayout,
    vector_group_layout: wgpu::BindGroupLayout,
    /// The target of the opaque shapes of a translucent stroke in a group,
    /// with its size in pixels.
    vector_scratch: Option<([u32; 2], wgpu::TextureView)>,
    composite_layout: wgpu::BindGroupLayout,
    meshes: Vec<GpuMesh>,
    no_backdrop: wgpu::TextureView,
    no_mask: wgpu::TextureView,
    /// The offscreen targets.
    targets: HashMap<TargetId, Offscreen>,
    target_count: u64,
    /// Channel textures with no river, for a pass with no rivers.
    no_channels: wgpu::TextureView,
    no_window: wgpu::TextureView,
    /// The target and the pass of each slot.
    slots: HashMap<(TargetId, Pass), Slot>,
    /// The heightmap that the brush paints.
    full: Option<(MapKey, GpuHeightmap)>,
    /// The reduced copies that the globe draws.
    copies: HashMap<MapKey, GpuTiles>,
    /// The detail maps of the map frames.
    details: HashMap<MapKey, GpuTiles>,
    /// The smooth levels of each heightmap that the globe draws.
    pyramids: HashMap<MapKey, GpuPyramid>,
    /// The smooth levels of a detail map, which reads none. It comes with
    /// the core pipelines.
    no_levels: Option<GpuPyramid>,
    /// The channel map of each visible height layer.
    channels: HashMap<LayerKey, Channels>,
    channel_count: u64,
    /// The textures of the lines of the stops.
    edges: Edges,
    /// The count of the changes of the heightmaps on the GPU and of the
    /// mesh of the flat view.
    version: u64,
    _poller: Poller,
}

const GROUND: usize = 0;
const GRATICULE: usize = 1;
const FLAT: usize = 2;
const RIM: usize = 4;

impl Resources {
    /// Makes the resources and starts the compile of the core pipelines.
    /// The flag `ready` of the link is set when the compile ends.
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, link: &Link) -> Resources {
        let texture = |binding, view_dimension| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension,
                multisampled: false,
            },
            count: None,
        };
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("globe"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                texture(1, wgpu::TextureViewDimension::D2Array),
                texture(2, wgpu::TextureViewDimension::D2),
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: false },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let tiles = tiles_layout(device);
        let levels = pyramid_layout(device);
        let edges = Edges::new(device);
        let with_tiles = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("globe"),
            bind_group_layouts: &[
                Some(&layout),
                Some(&tiles),
                Some(&levels),
                Some(edges.resolve_layout()),
            ],
            immediate_size: 0,
        });
        let no_tiles = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("globe plain"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        // The bindings of `image.wgsl`. The numbers come after those of
        // `tiles.wgsl`, which shares the group.
        let image_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("image"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 11,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let with_image = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("image"),
            bind_group_layouts: &[Some(&layout), Some(&image_layout)],
            immediate_size: 0,
        });
        // The bindings of `vtiles.wgsl`: the atlas and its sampler at the
        // places of those of an image, and the page table.
        let vtile_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("vtiles"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 10,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 11,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 12,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Uint,
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let with_vtiles = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("vtiles"),
            bind_group_layouts: &[Some(&layout), Some(&vtile_layout)],
            immediate_size: 0,
        });
        // The bindings of `extent.wgsl`: the table and the frames.
        let extent_texture = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Float { filterable: false },
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let extent_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("extent"),
            entries: &[extent_texture(10), extent_texture(11)],
        });
        let with_extent = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("extent"),
            bind_group_layouts: &[Some(&layout), Some(&extent_layout)],
            immediate_size: 0,
        });
        let vtile_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("vtiles"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        // The longitude wraps, and the latitude stops at the poles.
        let image_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("image"),
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            ..Default::default()
        });
        let vector_layout = vector_layout(device);
        let vector_group_layout = vector_group_layout(device);
        let group_entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let group_texture = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let composite_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("group"),
            entries: &[
                group_entry(
                    0,
                    wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                group_entry(1, group_texture),
                group_entry(2, group_texture),
            ],
        });
        let composite = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("group"),
            bind_group_layouts: &[Some(&composite_layout)],
            immediate_size: 0,
        });
        let layouts = Layouts {
            device: device.clone(),
            format,
            globe: layout.clone(),
            tiles,
            levels,
            edges: edges.layout().clone(),
            with_tiles,
            no_tiles,
            with_image,
            with_vtiles,
            with_extent,
            composite,
            vector: vector_layout.clone(),
            vector_group: vector_group_layout.clone(),
        };
        link.ready.store(false, Ordering::Relaxed);
        let (core_layouts, ready) = (layouts.clone(), SetOnDrop(link.ready.clone()));
        let core = Compiled::start(move || {
            let _ready = ready;
            core_layouts.core()
        });
        let (blend_layouts, mask_layouts) = (layouts.clone(), layouts.clone());
        let vtile_layouts = layouts.clone();
        let extent_layouts = layouts.clone();
        let empty = |label, layers, dimension| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(dimension),
                ..Default::default()
            })
        };
        Resources {
            format,
            core,
            blends: Compiled::lazy(move || blend_layouts.blends()),
            image_pipelines: Compiled::lazy(move || layouts.images()),
            image_layout,
            image_sampler,
            images: HashMap::new(),
            vtile_pipelines: Compiled::lazy(move || vtile_layouts.vtiles()),
            vtile_layout,
            vtile_sampler,
            vtile_atlas: None,
            vtile_pages: HashMap::new(),
            extent_pipelines: Compiled::lazy(move || extent_layouts.extents()),
            extent_layout,
            extent: None,
            masks: Compiled::lazy(move || mask_layouts.masks()),
            vector_layout,
            vector_group_layout,
            vector_scratch: None,
            composite_layout,
            meshes: Vec::new(),
            no_backdrop: empty_float("no backdrop", device),
            no_mask: empty_float("no mask", device),
            targets: HashMap::new(),
            target_count: 0,
            no_channels: empty(
                "no channels",
                FACES as u32,
                wgpu::TextureViewDimension::D2Array,
            ),
            no_window: empty("no window", 1, wgpu::TextureViewDimension::D2),
            layout,
            slots: HashMap::new(),
            full: None,
            copies: HashMap::new(),
            details: HashMap::new(),
            pyramids: HashMap::new(),
            no_levels: None,
            channels: HashMap::new(),
            channel_count: 0,
            edges,
            version: 0,
            _poller: Poller::new(device.clone(), link.busy.clone()),
        }
    }

    /// Makes the heightmaps on the GPU those of the frame. A heightmap with
    /// another key goes away, and a new one starts with no texels. The core
    /// pipelines are ready.
    fn sync(&mut self, device: &wgpu::Device, frame: &Frame) {
        let core = self.core.get().expect("the caller waits for the core");
        let (pyramid, stamp) = (core.pyramid.clone(), core.stamp.clone());
        self.no_levels
            .get_or_insert_with(|| GpuPyramid::with_pipelines(device, 1, &pyramid));
        let before = (self.copies.len(), self.pyramids.len());
        let mut changed = false;
        if self.full.as_ref().map(|(key, _)| *key) != frame.full {
            changed = true;
            // The old heightmap goes away before the new one takes memory.
            self.full = None;
            self.full = frame.full.map(|key| {
                (
                    key,
                    GpuHeightmap::with_pipeline(device, key.face_size, &stamp),
                )
            });
        }
        self.copies.retain(|key, _| frame.copies.contains(key));
        changed |= self.copies.len() != before.0;
        for key in &frame.copies {
            self.copies.entry(*key).or_insert_with(|| {
                changed = true;
                GpuTiles::new(device, key.face_size, 0)
            });
        }
        let before_details = self.details.len();
        self.details.retain(|key, _| frame.details.contains(key));
        changed |= self.details.len() != before_details;
        for key in &frame.details {
            self.details.entry(*key).or_insert_with(|| {
                changed = true;
                let tile = crate::detail::tile_size(key.face_size);
                GpuTiles::with_levels(device, key.face_size, tile, 0, 2)
            });
        }
        let full = frame.full.filter(|_| frame.smooth_full);
        let smooth = |key: &MapKey| Some(*key) == full || frame.copies.contains(key);
        self.pyramids.retain(|key, _| smooth(key));
        changed |= self.pyramids.len() != before.1;
        for key in full.iter().chain(&frame.copies) {
            self.pyramids.entry(*key).or_insert_with(|| {
                changed = true;
                GpuPyramid::with_pipelines(device, key.face_size, &pyramid)
            });
        }
        if changed {
            self.version += 1;
        }
        self.images.retain(|key, _| frame.images.contains(key));
        for key in &frame.images {
            if !self.images.contains_key(key) {
                let image = self.new_image(device, key);
                self.images.insert(*key, image);
            }
        }
        let live = |pass: &Pass| match pass {
            Pass::Layer(layer) => {
                let full = frame.full.is_some_and(|key| key.layer == *layer);
                let copy = frame.copies.iter().any(|key| key.layer == *layer);
                let lines = frame.line_layers.contains(layer);
                full || copy || lines || frame.details.iter().any(|key| key.layer == *layer)
            }
            Pass::Image(id) => frame.images.iter().any(|key| key.image == *id),
            Pass::VectorTiles(id) => frame.vector_tiles.contains(id),
            Pass::Ground | Pass::Graticule | Pass::Rim => true,
            Pass::Extent => frame.extent.is_some(),
        };
        self.slots.retain(|(_, pass), _| live(pass));
        self.sync_vtiles(device, frame);
        self.edges.retain(|layer| live(&Pass::Layer(*layer)));
        self.channels
            .retain(|layer, _| frame.rivers.contains(layer));
    }

    /// Keeps the atlas while a layer draws from tiles, and a page table with
    /// no tiles for each new layer that does.
    fn sync_vtiles(&mut self, device: &wgpu::Device, frame: &Frame) {
        use crate::tiles::{ATLAS, PAGE_SIZE};
        self.vtile_pages
            .retain(|id, _| frame.vector_tiles.contains(id));
        if frame.vector_tiles.is_empty() {
            self.vtile_atlas = None;
            return;
        }
        let texture = |label, [width, height]: [u32; 2], format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let (_, atlas) = self.vtile_atlas.get_or_insert_with(|| {
            let atlas = texture("vtile atlas", ATLAS, wgpu::TextureFormat::Rgba8Unorm);
            let view = atlas.create_view(&wgpu::TextureViewDescriptor::default());
            (atlas, view)
        });
        for id in &frame.vector_tiles {
            if self.vtile_pages.contains_key(id) {
                continue;
            }
            let pages = texture("vtile pages", PAGE_SIZE, wgpu::TextureFormat::R32Uint);
            let view = pages.create_view(&wgpu::TextureViewDescriptor::default());
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vtiles"),
                layout: &self.vtile_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 10,
                        resource: wgpu::BindingResource::TextureView(atlas),
                    },
                    wgpu::BindGroupEntry {
                        binding: 11,
                        resource: wgpu::BindingResource::Sampler(&self.vtile_sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 12,
                        resource: wgpu::BindingResource::TextureView(&view),
                    },
                ],
            });
            self.vtile_pages.insert(*id, (pages, bind_group));
        }
    }

    /// Writes the tiles and the entries of the page tables that wait.
    fn upload_vtiles(&self, queue: &wgpu::Queue, tiles: Vec<VTileUpload>, pages: Vec<VTilePage>) {
        use crate::tiles::{PAGE_SIZE, SLOT_COLS, TILE_PX};
        if let Some((atlas, _)) = &self.vtile_atlas {
            for tile in tiles {
                let side = TILE_PX as u32;
                queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: atlas,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: tile.slot % SLOT_COLS * side,
                            y: tile.slot / SLOT_COLS * side,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &tile.rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(side * 4),
                        rows_per_image: Some(side),
                    },
                    wgpu::Extent3d {
                        width: side,
                        height: side,
                        depth_or_array_layers: 1,
                    },
                );
            }
        }
        for page in pages {
            let Some((texture, _)) = self.vtile_pages.get(&page.layer) else {
                continue;
            };
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d {
                        x: page.index % PAGE_SIZE[0],
                        y: page.index / PAGE_SIZE[0],
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &page.value.to_le_bytes(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(4),
                    rows_per_image: Some(1),
                },
                wgpu::Extent3d {
                    width: 1,
                    height: 1,
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// Keeps the textures of the extent that the frame shows.
    fn sync_extent(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        extent: Option<&GpuExtent>,
    ) {
        let Some(extent) = extent else {
            self.extent = None;
            return;
        };
        let same_table = (self.extent.as_ref())
            .is_some_and(|resident| Arc::ptr_eq(&resident.source.table, &extent.table));
        let fits =
            (self.extent.as_ref()).is_some_and(|resident| resident.capacity >= extent.frames.len());
        if same_table && fits {
            let resident = self.extent.as_mut().expect("tested above");
            if !Arc::ptr_eq(&resident.source.frames, &extent.frames)
                && resident.source.frames != extent.frames
            {
                write_texels(queue, &resident.frames, FRAME_TEXELS, &extent.frames);
            }
            resident.source = extent.clone();
            return;
        }
        let texture = |label, width, height| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba32Float,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let table = match self.extent.take() {
            Some(resident) if same_table => resident.table,
            _ => {
                let table = texture("extent table", TABLE_WIDTH, TABLE_HEIGHT);
                write_texels(queue, &table, TABLE_WIDTH, &extent.table.texels);
                table
            }
        };
        let rows = (extent.frames.len() as u32)
            .div_ceil(FRAME_TEXELS)
            .max(1)
            .next_power_of_two();
        let frames = texture("extent frames", FRAME_TEXELS, rows);
        write_texels(queue, &frames, FRAME_TEXELS, &extent.frames);
        let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("extent"),
            layout: &self.extent_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&view(&table)),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: wgpu::BindingResource::TextureView(&view(&frames)),
                },
            ],
        });
        self.extent = Some(ResidentExtent {
            source: extent.clone(),
            table,
            frames,
            capacity: (FRAME_TEXELS * rows) as usize,
            bind_group,
        });
    }

    /// A copy of an image with no pixels, which is transparent.
    fn new_image(&self, device: &wgpu::Device, key: &ImageKey) -> GpuImage {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("image"),
            size: wgpu::Extent3d {
                width: key.width,
                height: key.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: key.mips,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("image"),
            layout: &self.image_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 10,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 11,
                    resource: wgpu::BindingResource::Sampler(&self.image_sampler),
                },
            ],
        });
        GpuImage {
            texture,
            bind_group,
        }
    }

    /// Writes the tiles that wait into the copies of the images. A tile
    /// past the edge of its mip loses the pixels outside it.
    fn upload_images(&self, queue: &wgpu::Queue, uploads: Vec<ImageUpload>) {
        for tile in uploads {
            let Some(image) = self.images.get(&tile.key) else {
                continue;
            };
            let (w, h) = tile.key.mip_size(tile.mip);
            if tile.mip >= tile.key.mips || tile.x >= w || tile.y >= h {
                continue;
            }
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &image.texture,
                    mip_level: tile.mip,
                    origin: wgpu::Origin3d {
                        x: tile.x,
                        y: tile.y,
                        z: 0,
                    },
                    aspect: wgpu::TextureAspect::All,
                },
                &tile.rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(tile.width * 4),
                    rows_per_image: Some(tile.height),
                },
                wgpu::Extent3d {
                    width: tile.width.min(w - tile.x),
                    height: tile.height.min(h - tile.y),
                    depth_or_array_layers: 1,
                },
            );
        }
    }

    /// Writes the channel map of the rivers of one layer.
    fn upload_channels(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        layer: LayerKey,
        map: &ChannelMap,
    ) {
        let size = map.size() as u32;
        // The layers after the faces hold the lakes.
        let layers = (FACES + map.lake_layers()) as u32;
        let fits = |c: &Channels| c.size == size && c.texture.depth_or_array_layers() == layers;
        if self.channels.get(&layer).is_none_or(|c| !fits(c)) {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("layer channel map"),
                size: wgpu::Extent3d {
                    width: size,
                    height: size,
                    depth_or_array_layers: layers,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2Array),
                ..Default::default()
            });
            self.channel_count += 1;
            let channels = Channels {
                number: self.channel_count,
                size,
                texture,
                view,
            };
            self.channels.insert(layer, channels);
        }
        let channels = &self.channels[&layer];
        let copy = wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(size * 4),
            rows_per_image: Some(size),
        };
        let extent = |layers: usize| wgpu::Extent3d {
            width: size,
            height: size,
            depth_or_array_layers: layers as u32,
        };
        queue.write_texture(
            channels.texture.as_image_copy(),
            map.bytes(),
            copy,
            extent(FACES),
        );
        let lakes = wgpu::TexelCopyTextureInfo {
            origin: wgpu::Origin3d {
                x: 0,
                y: 0,
                z: FACES as u32,
            },
            ..channels.texture.as_image_copy()
        };
        queue.write_texture(lakes, &map.lake_bytes(), copy, extent(map.lake_layers()));
    }

    /// The memory of the channel maps of the layers with their lakes, in
    /// bytes.
    fn river_bytes(&self) -> u64 {
        let bytes = |c: &Channels| {
            let layers = u64::from(c.texture.depth_or_array_layers());
            u64::from(c.size) * u64::from(c.size) * 4 * layers
        };
        self.channels.values().map(bytes).sum()
    }

    /// The memory of the reduced copies with their smooth levels, in bytes.
    fn copy_bytes(&self) -> u64 {
        let bytes = self.copies.iter().map(|(key, tiles)| {
            let levels = self.pyramids.get(key).map_or(0, GpuPyramid::memory_bytes);
            tiles.memory_bytes() as u64 + levels
        });
        bytes.sum()
    }

    /// Writes the uniforms of one pass into the target `target`. `backdrop`
    /// is the number and the view of the texture that holds the layers below.
    fn write(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        draw: &Draw,
        target: TargetId,
        backdrop: Option<(u64, wgpu::TextureView)>,
    ) {
        let key = (target, draw.pass);
        let number = backdrop.as_ref().map_or(0, |(number, _)| *number);
        // A layer has its channel map. Only the full heightmap has the
        // window of small rivers.
        let layer = match draw.pass {
            Pass::Layer(layer) if draw.rivers => self.channels.get(&layer),
            _ => None,
        };
        let window = match (&self.full, draw.source) {
            (Some((key, _)), Some(source)) if *key == source && layer.is_some() => {
                Some(key.generation)
            }
            _ => None,
        };
        let rivers = (layer.map(|channels| channels.number), window);
        let stale = |slot: &Slot| slot.rivers != rivers || slot.backdrop != number;
        if self.slots.get(&key).is_none_or(stale) {
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("globe uniforms"),
                size: size_of::<Uniforms>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            let channels = layer.map_or(&self.no_channels, |channels| &channels.view);
            let window = match &self.full {
                Some((_, heights)) if window.is_some() => heights.window_view(),
                _ => &self.no_window,
            };
            let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("globe"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(channels),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(window),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: wgpu::BindingResource::TextureView(
                            backdrop
                                .as_ref()
                                .map_or(&self.no_backdrop, |(_, view)| view),
                        ),
                    },
                ],
            });
            let slot = Slot {
                buffer,
                bind_group,
                rivers,
                backdrop: number,
            };
            self.slots.insert(key, slot);
        }
        let slot = &self.slots[&key];
        queue.write_buffer(&slot.buffer, 0, bytemuck::bytes_of(&draw.uniforms));
    }

    /// The groups of the heightmap that a layer pass reads: its tiles and
    /// its smooth levels. `None`: the GPU does not have them.
    fn layer_groups(&self, draw: &Draw) -> Option<(wgpu::BindGroup, wgpu::BindGroup)> {
        let source = draw.source?;
        if let MapKind::Detail { .. } = source.kind {
            let tiles = self.details.get(&source)?.tiles();
            return Some((tiles, self.no_levels.as_ref()?.bind_group().clone()));
        }
        let tiles = match &self.full {
            Some((key, heights)) if source == *key => heights.tiles(),
            _ => self.copies.get(&source)?.tiles(),
        };
        Some((tiles, self.pyramids.get(&source)?.bind_group().clone()))
    }

    /// Encodes the passes of the lines of the stops of a layer pass, for a
    /// render target of `size` pixels. Returns the radius of their search,
    /// or `None` when the pass draws no lines. `lines`: the passes find the
    /// lines, and not only the heights and the cut heights.
    #[allow(clippy::too_many_arguments)]
    fn encode_edges(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        draw: &Draw,
        target: TargetId,
        size: [u32; 2],
        view: &View,
        lines: bool,
    ) -> Option<u32> {
        let Pass::Layer(layer) = draw.pass else {
            return None;
        };
        let radius = edges::radius(edges::max_half(&draw.uniforms.lines)).filter(|_| draw.lines)?;
        let (tiles, levels) = self.layer_groups(draw)?;
        let uniforms = self.slots.get(&(target, draw.pass))?.bind_group.clone();
        let flat = !matches!(view, View::Globe);
        let mesh = match view {
            View::Globe => None,
            View::Flat(Some(mesh)) => Some(edges::Mesh {
                vertices: &mesh.vertices,
                indices: &mesh.indices,
                count: mesh.count,
            }),
            View::Flat(None) => return None,
        };
        let groups = edges::Groups {
            uniforms: &uniforms,
            tiles: &tiles,
            levels: &levels,
            pipelines: &self.core.get()?.edges,
        };
        // The canvas, and on the globe the box around its disk.
        let mut area = draw.clip;
        if !flat {
            let [x, y, r, _] = draw.uniforms.globe;
            area = [
                area[0].max(x - r),
                area[1].max(y - r),
                area[2].min(x + r),
                area[3].min(y + r),
            ];
        }
        let mut hasher = std::collections::hash_map::DefaultHasher::new();
        let key = (
            bytemuck::bytes_of(&draw.uniforms),
            draw.source,
            self.version,
        );
        (key, size, area.map(f32::to_bits), radius, lines).hash(&mut hasher);
        let extent = edges::Extent {
            size,
            area,
            radius,
            inputs: hasher.finish(),
            lines,
        };
        self.edges
            .encode(device, encoder, (target, layer), extent, groups, mesh);
        Some(radius)
    }

    /// Draws one pass on the globe, or on the mesh of the flat view, into the
    /// target `target`. `screen` is the size of the render target in pixels.
    fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        draw: &Draw,
        target: TargetId,
        view: &View,
        screen: [u32; 2],
    ) {
        let flat = !matches!(view, View::Globe);
        let Some(slot) = self.slots.get(&(target, draw.pass)) else {
            return;
        };
        let Some(core) = self.core.get() else {
            return;
        };
        let blend = draw.uniforms.turn[2] >= 1.0;
        let kind = match draw.pass {
            Pass::Ground => Some(GROUND),
            Pass::Graticule => Some(GRATICULE),
            Pass::Rim => Some(RIM),
            Pass::Layer(_) | Pass::Image(_) | Pass::VectorTiles(_) | Pass::Extent => None,
        };
        // The flat view has no edge of a globe.
        if flat && kind == Some(RIM) {
            return;
        }
        let blends = || self.blends.get().map(|[globe, flat]| (globe, flat));
        let pipeline = match kind {
            Some(RIM) => &core.plain[RIM],
            Some(kind) => &core.plain[kind + if flat { FLAT } else { 0 }],
            None if blend && matches!(draw.pass, Pass::Layer(_)) => {
                let Some((globe, flat_blend)) = blends() else {
                    return;
                };
                if flat { flat_blend } else { globe }
            }
            None if flat => &core.flat_pipeline,
            None => &core.pipeline,
        };
        let mut pipeline = pipeline;
        if let Pass::Layer(layer) = draw.pass {
            let Some((tiles, levels)) = self.layer_groups(draw) else {
                return;
            };
            pass.set_bind_group(1, &tiles, &[]);
            pass.set_bind_group(2, &levels, &[]);
            pass.set_bind_group(3, self.edges.group((target, layer)), &[]);
        }
        if let Pass::Image(_) = draw.pass {
            let Some(image) = draw.image.and_then(|key| self.images.get(&key)) else {
                return;
            };
            pass.set_bind_group(1, &image.bind_group, &[]);
            let Some(pipelines) = self.image_pipelines.get() else {
                return;
            };
            pipeline = &pipelines[usize::from(flat) * 2 + usize::from(blend)];
        }
        if let Pass::Extent = draw.pass {
            let Some(extent) = &self.extent else {
                return;
            };
            let Some(pipelines) = self.extent_pipelines.get() else {
                return;
            };
            pass.set_bind_group(1, &extent.bind_group, &[]);
            pipeline = &pipelines[usize::from(flat)];
        }
        if let Pass::VectorTiles(id) = draw.pass {
            let Some((_, group)) = self.vtile_pages.get(&id) else {
                return;
            };
            let Some(pipelines) = self.vtile_pipelines.get() else {
                return;
            };
            pass.set_bind_group(1, group, &[]);
            pipeline = &pipelines[usize::from(flat)];
        }
        pass.set_bind_group(0, &slot.bind_group, &[]);
        pass.set_pipeline(pipeline);
        if !flat {
            pass.draw(0..3, 0..1);
        } else if let View::Flat(Some(mesh)) = view {
            // The shader places the mesh on the whole render target.
            pass.set_viewport(0.0, 0.0, screen[0] as f32, screen[1] as f32, 0.0, 1.0);
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.count, 0, 0..1);
        }
    }
}

/// The width of the texture of the frames of an extent, in texels.
const FRAME_TEXELS: u32 = 256;

/// The textures of an extent on the GPU.
struct ResidentExtent {
    source: GpuExtent,
    table: wgpu::Texture,
    frames: wgpu::Texture,
    /// The number of texels of `frames`.
    capacity: usize,
    bind_group: wgpu::BindGroup,
}

/// Writes RGBA float texels into the rows of a texture of `width` texels,
/// from its first texel.
fn write_texels(queue: &wgpu::Queue, texture: &wgpu::Texture, width: u32, texels: &[[f32; 4]]) {
    for (row, chunk) in texels.chunks(width as usize).enumerate() {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: 0,
                    y: row as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(chunk),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(chunk.len() as u32 * 16),
                rows_per_image: None,
            },
            wgpu::Extent3d {
                width: chunk.len() as u32,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
    }
}

/// The view of the cover of the target `id`.
fn target_cover(targets: &HashMap<TargetId, Offscreen>, id: TargetId) -> Option<wgpu::TextureView> {
    let target = targets.get(&id)?;
    target.cover.as_ref().map(|(_, view)| view.clone())
}

/// The format of the cover of a raster mask.
const COVER: wgpu::TextureFormat = wgpu::TextureFormat::R8Unorm;
/// The format of the cover of a raster mask before its offset: the cover,
/// and the part of the pixel on the ground.
const COVER_RAW: wgpu::TextureFormat = wgpu::TextureFormat::Rg8Unorm;
/// The format of the pass of the offset along the rows.
const COVER_ROWS: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
/// The largest offset of a cover, in pixels. Each offset pass reads twice
/// as many pixels for each pixel.
const MAX_COVER_OFFSET: f32 = 128.0;
/// The number of the mask of a target that has the cover of a raster mask.
const COVER_MASK: u64 = u64::MAX;

/// The layout of the group of the vector pipeline.
fn vector_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vector"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::VERTEX,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    })
}

/// The layout of the group of the pass that puts the opaque shapes of a
/// translucent stroke on a target.
fn vector_group_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("vector group"),
        entries: &[
            wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            wgpu::BindGroupLayoutEntry {
                binding: 1,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
        ],
    })
}

/// The blend of egui: the colors are multiplied by their alpha.
const EGUI_BLEND: wgpu::BlendState = wgpu::BlendState {
    color: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::One,
        dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
        operation: wgpu::BlendOperation::Add,
    },
    alpha: wgpu::BlendComponent {
        src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
        dst_factor: wgpu::BlendFactor::One,
        operation: wgpu::BlendOperation::Add,
    },
};

/// A pass of the vector shapes on `view`.
fn vector_pass<'a>(
    encoder: &'a mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
        label: Some("vector"),
        color_attachments: &[Some(wgpu::RenderPassColorAttachment {
            view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load,
                store: wgpu::StoreOp::Store,
            },
        })],
        ..Default::default()
    })
}

/// The pipeline that puts the opaque shapes of a translucent stroke on a
/// target of `format`, with the alpha of the stroke.
fn vector_group_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("vector group"),
        source: wgpu::ShaderSource::Wgsl(include_str!("vector_group.wgsl").into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("vector group"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let descriptor = wgpu::RenderPipelineDescriptor {
        label: Some("vector group"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_group"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_group"),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(EGUI_BLEND),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    };
    render_pipeline(device, &descriptor)
}

/// The pipeline that draws the meshes of egui shapes into a target of
/// `format`, as egui draws them.
fn vector_pipeline(
    device: &wgpu::Device,
    format: wgpu::TextureFormat,
    layout: &wgpu::BindGroupLayout,
) -> wgpu::RenderPipeline {
    let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("vector"),
        source: wgpu::ShaderSource::Wgsl(include_str!("vector.wgsl").into()),
    });
    let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("vector"),
        bind_group_layouts: &[Some(layout)],
        immediate_size: 0,
    });
    let descriptor = wgpu::RenderPipelineDescriptor {
        label: Some("vector"),
        layout: Some(&pipeline_layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_vector"),
            buffers: &[Some(wgpu::VertexBufferLayout {
                array_stride: size_of::<egui::epaint::Vertex>() as u64,
                step_mode: wgpu::VertexStepMode::Vertex,
                attributes: &wgpu::vertex_attr_array![0 => Float32x2, 1 => Float32x2, 2 => Uint32],
            })],
            compilation_options: Default::default(),
        },
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some(if format.is_srgb() {
                "fs_vector_linear"
            } else {
                "fs_vector_gamma"
            }),
            targets: &[Some(wgpu::ColorTargetState {
                format,
                blend: Some(EGUI_BLEND),
                write_mask: wgpu::ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: wgpu::PrimitiveState::default(),
        depth_stencil: None,
        multisample: wgpu::MultisampleState::default(),
        multiview_mask: None,
        cache: None,
    };
    render_pipeline(device, &descriptor)
}

/// A texture of 1 by 1 pixels for a binding that a pass does not read.
fn empty_float(label: &str, device: &wgpu::Device) -> wgpu::TextureView {
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: 1,
            height: 1,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    texture.create_view(&wgpu::TextureViewDescriptor::default())
}

/// The coverage of a shape for each pixel of a target, from 0 to 255.
pub struct Mask {
    /// A number for the pixels. A group that has the mask of this number on
    /// the GPU does not send it again.
    pub id: u64,
    pub size: [u32; 2],
    pub alpha: Vec<u8>,
}

/// Passes that draw into a target of their own, and then put it on the
/// screen. A pass can mix its colors with the passes before it, because the
/// target holds them.
pub struct Group {
    pub target: TargetId,
    /// The left, the top, the width, and the height of the target on the
    /// screen, in pixels. `None`: the whole screen.
    pub place: Option<[u32; 4]>,
    /// The mesh of the flat view, or `None` for the globe.
    pub mesh: Option<Arc<FlatMesh>>,
    /// A shape that cuts the pixels. The mask has the size of the target.
    pub mask: Option<Arc<Mask>>,
    pub draws: Vec<Draw>,
    /// The shapes of a vector layer, after the passes.
    pub vector: Option<VectorShapes>,
    /// The pass of a raster layer whose value range cuts the pixels, with
    /// the range in its uniforms. It takes the place of `mask`.
    pub cover: Option<Draw>,
    /// The distance in pixels that the cover grows by. A negative offset
    /// shrinks it.
    pub cover_offset: f32,
    /// The holes of a markers mask: opaque meshes that the cover leaves
    /// out. With holes, the group has a cover of 1 outside them.
    pub holes: Option<VectorShapes>,
    /// The squares of the pixels of a page on the screen: the left and the top
    /// of the page and the side of a square, in pixels of the screen. Each
    /// square shows the target at its middle. A side of 0 shows each pixel of
    /// the target.
    pub pixel_grid: [f32; 3],
    /// A one-time copy of the target. A captured group does not paint on the
    /// screen.
    pub capture: Option<Arc<Capture>>,
}

/// The meshes of egui shapes in draw order, each with its clip rectangle in
/// points and its alpha. A mesh with an alpha below 1 holds the opaque
/// shapes of a translucent stroke, and it draws as one group with that
/// alpha, so the overlaps of the shapes get the alpha only once.
pub struct VectorShapes {
    pub pixels_per_point: f32,
    pub meshes: Vec<(egui::Rect, egui::Mesh, f32)>,
}

/// Premultiplied pixels copied from a group target, row by row. The capture
/// of a group with the cover of a raster mask holds the cover, one byte for
/// each pixel.
pub struct Captured {
    pub size: [u32; 2],
    pub rgba: Vec<u8>,
}

/// A one-time request for the pixels of a group target.
pub struct Capture {
    started: AtomicBool,
    sender: Mutex<Option<mpsc::Sender<Result<Captured, String>>>>,
}

impl Capture {
    pub fn new() -> (Arc<Capture>, mpsc::Receiver<Result<Captured, String>>) {
        let (sender, receiver) = mpsc::channel();
        let capture = Capture {
            started: AtomicBool::new(false),
            sender: Mutex::new(Some(sender)),
        };
        (Arc::new(capture), receiver)
    }
}

struct CaptureReadback {
    buffer: Arc<wgpu::Buffer>,
    sender: Option<mpsc::Sender<Result<Captured, String>>>,
    token: Token,
    row: u32,
    size: [u32; 2],
    format: wgpu::TextureFormat,
    /// The bytes of one pixel.
    pixel: u32,
}

impl CaptureReadback {
    fn start(self) {
        let mapped = self.buffer.clone();
        let CaptureReadback {
            buffer,
            sender,
            token,
            row,
            size,
            format,
            pixel,
        } = self;
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            let result = result.map_err(|error| format!("GPU readback failed: {error:?}"));
            let result = result.map(|()| {
                let bytes = mapped
                    .slice(..)
                    .get_mapped_range()
                    .expect("capture is mapped");
                let mut rgba = unpad_rows(&bytes, row, size, pixel);
                drop(bytes);
                mapped.unmap();
                if pixel == 4
                    && matches!(
                        format,
                        wgpu::TextureFormat::Bgra8Unorm | wgpu::TextureFormat::Bgra8UnormSrgb
                    )
                {
                    for pixel in rgba.as_chunks_mut::<4>().0 {
                        pixel.swap(0, 2);
                    }
                }
                Captured { size, rgba }
            });
            if let Some(sender) = sender {
                let _ = sender.send(result);
            }
            drop(token);
        });
    }
}

/// The pixels of a readback of `size` pixels with `pixel` bytes each,
/// without the padding at the end of each row of `row` bytes.
fn unpad_rows(bytes: &[u8], row: u32, size: [u32; 2], pixel: u32) -> Vec<u8> {
    let width = (size[0] * pixel) as usize;
    let mut out = Vec::with_capacity(width * size[1] as usize);
    for source in bytes.chunks(row as usize).take(size[1] as usize) {
        out.extend_from_slice(&source[..width]);
    }
    out
}

/// The longest time that the target of a group stays after the last frame
/// that drew it.
const TARGET_LIFE: Duration = Duration::from_secs(2);

/// The textures and the groups of the offset passes of a cover.
struct CoverOffset {
    /// The cover before its offset.
    raw: wgpu::TextureView,
    /// The nearest pixel of the region in each row.
    rows: wgpu::TextureView,
    uniforms: wgpu::Buffer,
    groups: [wgpu::BindGroup; 2],
}

impl CoverOffset {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, size: [u32; 2]) -> Self {
        let texture = |label, format| {
            device
                .create_texture(&wgpu::TextureDescriptor {
                    label: Some(label),
                    size: wgpu::Extent3d {
                        width: size[0],
                        height: size[1],
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format,
                    usage: wgpu::TextureUsages::TEXTURE_BINDING
                        | wgpu::TextureUsages::RENDER_ATTACHMENT,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let raw = texture("raw cover", COVER_RAW);
        let rows = texture("cover rows", COVER_ROWS);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("cover offset"),
            size: 32,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = |source: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("cover offset"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(source),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(&raw),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniforms.as_entire_binding(),
                    },
                ],
            })
        };
        let groups = [group(&raw), group(&rows)];
        CoverOffset {
            raw,
            rows,
            uniforms,
            groups,
        }
    }
}

/// The target of a group, and the layers below the pass that is drawn.
struct Offscreen {
    number: u64,
    size: [u32; 2],
    format: wgpu::TextureFormat,
    layers: wgpu::Texture,
    layers_view: wgpu::TextureView,
    below: wgpu::Texture,
    below_view: wgpu::TextureView,
    place: wgpu::Buffer,
    /// The number of the mask on the GPU, and its view.
    mask: Option<(u64, wgpu::TextureView)>,
    /// The cover of a raster mask, which the GPU draws.
    cover: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// The textures of the offset of the cover, made at the first offset.
    cover_offset: Option<CoverOffset>,
    bind: Option<wgpu::BindGroup>,
    used: Instant,
}

impl Resources {
    /// The mesh of a projection on the GPU, or `None`.
    fn mesh_of(&self, spec: vale_sphere::ProjectionSpec) -> Option<&GpuMesh> {
        self.meshes.iter().find(|m| m.spec == spec)
    }

    /// Puts the mesh on the GPU if it is not there.
    fn ensure_mesh(&mut self, device: &wgpu::Device, mesh: &FlatMesh) {
        if self.mesh_of(mesh.spec).is_some() {
            return;
        }
        // A frame and the canvas show a few projections at one time.
        if self.meshes.len() >= MESHES {
            self.meshes.remove(0);
        }
        self.meshes.push(GpuMesh::new(device, mesh));
        self.version += 1;
    }

    /// The view of a pass that draws `flat`.
    fn view_of(&self, flat: Option<&FlatMesh>) -> View {
        match flat {
            None => View::Globe,
            Some(mesh) => View::Flat(self.mesh_of(mesh.spec).cloned()),
        }
    }

    fn ensure_offscreen(&mut self, device: &wgpu::Device, id: TargetId, size: [u32; 2]) {
        let now = Instant::now();
        self.targets
            .retain(|key, t| *key == id || now.duration_since(t.used) < TARGET_LIFE);
        if let Some(target) = self.targets.get_mut(&id)
            && target.size == size
            && target.format == self.format
        {
            target.used = now;
            return;
        }
        let texture = |label| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size[0],
                    height: size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let (layers, below) = (texture("group layers"), texture("group below"));
        self.target_count += 1;
        let place = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("group place"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let target = Offscreen {
            number: self.target_count,
            size,
            format: self.format,
            layers_view: layers.create_view(&Default::default()),
            below_view: below.create_view(&Default::default()),
            layers,
            below,
            place,
            mask: None,
            cover: None,
            cover_offset: None,
            bind: None,
            used: now,
        };
        self.targets.insert(id, target);
    }

    /// Makes the mask of a target the mask `mask`, the cover of the target
    /// with `cover`, or none.
    fn set_mask(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        id: TargetId,
        mask: Option<&Mask>,
        cover: bool,
    ) {
        let Some(target) = self.targets.get_mut(&id) else {
            return;
        };
        let have = target.mask.as_ref().map(|(number, _)| *number);
        let want = if cover {
            Some(COVER_MASK)
        } else {
            mask.map(|m| m.id)
        };
        if have == want && target.bind.is_some() {
            return;
        }
        target.cover = cover.then(|| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("group cover"),
                size: wgpu::Extent3d {
                    width: target.size[0],
                    height: target.size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: COVER,
                usage: wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC,
                view_formats: &[],
            });
            let view = texture.create_view(&Default::default());
            (texture, view)
        });
        let mask = mask.filter(|_| !cover);
        target.mask = mask.map(|mask| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some("group mask"),
                size: wgpu::Extent3d {
                    width: mask.size[0],
                    height: mask.size[1],
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::R8Unorm,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                texture.as_image_copy(),
                &mask.alpha,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(mask.size[0]),
                    rows_per_image: Some(mask.size[1]),
                },
                texture.size(),
            );
            (mask.id, texture.create_view(&Default::default()))
        });
        if let Some((_, view)) = &target.cover {
            target.mask = Some((COVER_MASK, view.clone()));
        }
        let mask_view = target.mask.as_ref().map_or(&self.no_mask, |(_, v)| v);
        target.bind = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("group"),
            layout: &self.composite_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: target.place.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&target.layers_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(mask_view),
                },
            ],
        }));
    }

    /// Draws the passes of a group into its target.
    fn render_group(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        screen: [u32; 2],
        group: &Group,
    ) -> Option<CaptureReadback> {
        let rect = group.place.unwrap_or([0, 0, screen[0], screen[1]]);
        let size = [rect[2].max(1), rect[3].max(1)];
        let view = match &group.mesh {
            Some(mesh) => {
                self.ensure_mesh(device, mesh);
                self.view_of(Some(mesh))
            }
            None => View::Globe,
        };
        self.ensure_offscreen(device, group.target, size);
        let cover = group.cover.is_some() || group.holes.is_some();
        self.set_mask(device, queue, group.target, group.mask.as_deref(), cover);
        let target = &self.targets[&group.target];
        let place = [
            rect[0] as f32,
            rect[1] as f32,
            (rect[0] + size[0]) as f32,
            (rect[1] + size[1]) as f32,
            screen[0] as f32,
            screen[1] as f32,
            if target.mask.is_some() { 1.0 } else { 0.0 },
            0.0,
            group.pixel_grid[0],
            group.pixel_grid[1],
            group.pixel_grid[2],
            0.0,
        ];
        queue.write_buffer(&target.place, 0, bytemuck::bytes_of(&place));
        let (layers, below) = (target.layers_view.clone(), target.below_view.clone());
        let backdrop = (target.number, below);
        let extent = wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: 1,
        };
        let copy = (target.layers.clone(), target.below.clone());
        let cover_texture = target.cover.as_ref().map(|(texture, _)| texture.clone());
        let format = target.format;
        let mut load = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
        // A group with no pass leaves an empty target.
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("group"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &layers,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        }));
        load = wgpu::LoadOp::Load;
        // A masked group draws nothing until the passes of the masks are
        // ready.
        let masked = group.vector.is_some() || group.cover.is_some() || group.holes.is_some();
        if masked && self.masks.get().is_none() {
            return None;
        }
        for draw in &group.draws {
            let mut draw = *draw;
            draw.uniforms.screen = [size[0] as f32, size[1] as f32, 0.0, 0.0];
            let blend = draw.uniforms.turn[2] >= 1.0;
            let below = || blend.then(|| backdrop.clone());
            // A write to the queue lands before the passes of the frame, so
            // the passes of the lines and the layer pass read the second
            // write, with the radius.
            self.write(device, queue, &draw, group.target, below());
            let radius = self.encode_edges(device, encoder, &draw, group.target, size, &view, true);
            if let Some(radius) = radius {
                draw.uniforms.edges = [1.0, radius as f32, 0.0, 0.0];
                self.write(device, queue, &draw, group.target, below());
            }
            if blend {
                encoder.copy_texture_to_texture(
                    copy.0.as_image_copy(),
                    copy.1.as_image_copy(),
                    extent,
                );
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("group"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &layers,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            self.draw(&mut pass, &draw, group.target, &view, size);
        }
        if let Some(shapes) = &group.vector {
            self.draw_vector(device, encoder, &layers, size, shapes, false);
        }
        if let Some(holes) = &group.holes {
            let cover = target_cover(&self.targets, group.target);
            if let Some(cover) = cover {
                // The cover is 1 outside the holes.
                drop(vector_pass(
                    encoder,
                    &cover,
                    wgpu::LoadOp::Clear(wgpu::Color::WHITE),
                ));
                self.draw_vector(device, encoder, &cover, size, holes, true);
            }
        }
        if let Some(cover) = &group.cover {
            let offset = group
                .cover_offset
                .clamp(-MAX_COVER_OFFSET, MAX_COVER_OFFSET);
            self.render_cover(
                device,
                queue,
                encoder,
                cover,
                offset,
                group.target,
                size,
                &view,
            );
        }
        let mut readback = None;
        if let Some(capture) = &group.capture
            && !capture.started.swap(true, Ordering::Relaxed)
        {
            // A group with a cover gives the cover.
            let (source, pixel) = match &cover_texture {
                Some(texture) => (texture, 1),
                None => (&copy.0, 4),
            };
            let row = (size[0] * pixel).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
            let buffer = Arc::new(device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("group capture"),
                size: u64::from(row * size[1]),
                usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
                mapped_at_creation: false,
            }));
            encoder.copy_texture_to_buffer(
                source.as_image_copy(),
                wgpu::TexelCopyBufferInfo {
                    buffer: &buffer,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(row),
                        rows_per_image: Some(size[1]),
                    },
                },
                extent,
            );
            readback = Some(CaptureReadback {
                buffer,
                sender: capture
                    .sender
                    .lock()
                    .expect("no panic holds the lock")
                    .take(),
                token: self._poller.busy.token(),
                row,
                size,
                format,
                pixel,
            });
        }
        readback
    }

    /// Draws the meshes of `shapes` on `layers`, a target of `size` pixels,
    /// in their order. A mesh with an alpha below 1 goes to a target of its
    /// own first, and then to `layers` with that alpha. With `holes`,
    /// `layers` is the cover of the group, and the opaque meshes take their
    /// alpha off it.
    fn draw_vector(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        layers: &wgpu::TextureView,
        size: [u32; 2],
        shapes: &VectorShapes,
        holes: bool,
    ) {
        use wgpu::util::DeviceExt;
        let Some(masks) = self.masks.get() else {
            return;
        };
        let vector = if holes { &masks.holes } else { &masks.vector };
        let (vector, vector_group) = (vector.clone(), masks.vector_group.clone());
        let ppp = shapes.pixels_per_point;
        let (mut vertices, mut indices) = (Vec::new(), Vec::new());
        // The first index, the count of indices, the scissor, and the alpha
        // of each mesh.
        let mut runs = Vec::new();
        for (clip, mesh, alpha) in &shapes.meshes {
            let px = |v: f32, side: u32| (v * ppp).round().clamp(0.0, side as f32) as u32;
            let (x0, y0) = (px(clip.min.x, size[0]), px(clip.min.y, size[1]));
            let (x1, y1) = (px(clip.max.x, size[0]), px(clip.max.y, size[1]));
            if x1 <= x0 || y1 <= y0 || mesh.indices.is_empty() || *alpha <= 0.0 {
                continue;
            }
            let base = vertices.len() as u32;
            let first = indices.len() as u32;
            vertices.extend_from_slice(&mesh.vertices);
            indices.extend(mesh.indices.iter().map(|i| i + base));
            let scissor = [x0, y0, x1 - x0, y1 - y0];
            runs.push((first, mesh.indices.len() as u32, scissor, *alpha));
        }
        if runs.is_empty() {
            return;
        }
        let buffer = |label, contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let vertex_buffer = buffer(
            "vector vertices",
            bytemuck::cast_slice(&vertices),
            wgpu::BufferUsages::VERTEX,
        );
        let index_buffer = buffer(
            "vector indices",
            bytemuck::cast_slice(&indices),
            wgpu::BufferUsages::INDEX,
        );
        let locals = [size[0] as f32 / ppp, size[1] as f32 / ppp, 0.0, 0.0];
        let locals = buffer(
            "vector locals",
            bytemuck::bytes_of(&locals),
            wgpu::BufferUsages::UNIFORM,
        );
        let bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("vector"),
            layout: &self.vector_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: locals.as_entire_binding(),
            }],
        });
        if runs.iter().any(|r| r.3 < 1.0) {
            self.ensure_vector_scratch(device, size);
        }
        let scratch = self.vector_scratch.as_ref().map(|(_, view)| view.clone());
        let mut i = 0;
        while i < runs.len() {
            let (first, count, [x, y, w, h], alpha) = runs[i];
            if alpha >= 1.0 {
                // The run of opaque meshes up to the next group.
                let mut pass = vector_pass(encoder, layers, wgpu::LoadOp::Load);
                pass.set_pipeline(&vector);
                pass.set_bind_group(0, &bind, &[]);
                pass.set_vertex_buffer(0, vertex_buffer.slice(..));
                pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
                while let Some(&(first, count, [x, y, w, h], alpha)) = runs.get(i)
                    && alpha >= 1.0
                {
                    pass.set_scissor_rect(x, y, w, h);
                    pass.draw_indexed(first..first + count, 0, 0..1);
                    i += 1;
                }
                continue;
            }
            i += 1;
            let Some(scratch) = &scratch else {
                continue;
            };
            let clear = wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT);
            let mut pass = vector_pass(encoder, scratch, clear);
            pass.set_pipeline(&vector);
            pass.set_bind_group(0, &bind, &[]);
            pass.set_vertex_buffer(0, vertex_buffer.slice(..));
            pass.set_index_buffer(index_buffer.slice(..), wgpu::IndexFormat::Uint32);
            pass.set_scissor_rect(x, y, w, h);
            pass.draw_indexed(first..first + count, 0, 0..1);
            drop(pass);
            let params = buffer(
                "vector group",
                bytemuck::bytes_of(&[alpha, 0.0, 0.0, 0.0]),
                wgpu::BufferUsages::UNIFORM,
            );
            let group_bind = device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("vector group"),
                layout: &self.vector_group_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: params.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(scratch),
                    },
                ],
            });
            let mut pass = vector_pass(encoder, layers, wgpu::LoadOp::Load);
            pass.set_pipeline(&vector_group);
            pass.set_bind_group(0, &group_bind, &[]);
            pass.set_scissor_rect(x, y, w, h);
            pass.draw(0..3, 0..1);
        }
    }

    /// Makes the target of the opaque shapes of a translucent stroke in a
    /// group exactly `size` pixels large.
    fn ensure_vector_scratch(&mut self, device: &wgpu::Device, size: [u32; 2]) {
        if self
            .vector_scratch
            .as_ref()
            .is_some_and(|(s, _)| *s == size)
        {
            return;
        }
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("vector group"),
            size: wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: self.format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        self.vector_scratch = Some((size, view));
    }

    /// Draws the cover of the value range of a raster mask into the cover
    /// of a target of `size` pixels, from the heights of the layer pass
    /// `cover`, grown by `offset` pixels.
    #[allow(clippy::too_many_arguments)]
    fn render_cover(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        cover: &Draw,
        offset: f32,
        target: TargetId,
        size: [u32; 2],
        view: &View,
    ) {
        let mut draw = *cover;
        draw.uniforms.screen = [size[0] as f32, size[1] as f32, 0.0, 0.0];
        self.write(device, queue, &draw, target, None);
        // The layer pass of a layer with lines draws its band edges from the
        // cut heights.
        if let Some(radius) = self.encode_edges(device, encoder, &draw, target, size, view, false) {
            draw.uniforms.edges = [1.0, radius as f32, 0.0, 0.0];
            self.write(device, queue, &draw, target, None);
        }
        let Some(out) = self
            .targets
            .get(&target)
            .and_then(|t| t.cover.as_ref())
            .map(|(_, v)| v.clone())
        else {
            return;
        };
        let Some(masks) = self.masks.get() else {
            return;
        };
        // An offset draws the cover into a texture of its own, and its passes
        // draw the cover from it.
        let raw = (offset != 0.0).then(|| {
            let t = self.targets.get_mut(&target)?;
            let size = t.size;
            let o = (t.cover_offset)
                .get_or_insert_with(|| CoverOffset::new(device, &masks.offset_layout, size));
            let reach = offset.abs().ceil() + 1.0;
            let [left, top, right, bottom] = draw.clip.map(f32::to_bits);
            let reach = (reach as i32).cast_unsigned();
            let uniforms = [offset.to_bits(), reach, 0, 0, left, top, right, bottom];
            queue.write_buffer(&o.uniforms, 0, bytemuck::cast_slice(&uniforms));
            Some(o.raw.clone())
        });
        let raw = raw.flatten();
        let into = raw.as_ref().unwrap_or(&out);
        self.draw_cover(encoder, &draw, target, size, view, into, raw.is_some());
        let (Some(_), Some(o)) = (
            &raw,
            self.targets
                .get(&target)
                .and_then(|t| t.cover_offset.as_ref()),
        ) else {
            return;
        };
        for (i, into) in [&o.rows, &out].into_iter().enumerate() {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("cover offset"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: into,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_viewport(0.0, 0.0, size[0] as f32, size[1] as f32, 0.0, 1.0);
            pass.set_pipeline(&masks.offset[i]);
            pass.set_bind_group(0, &o.groups[i], &[]);
            pass.draw(0..3, 0..1);
        }
    }

    /// Draws the value range of the raster pass `draw` into `out`: into the
    /// cover, or with `raw` into the cover before its offset.
    #[allow(clippy::too_many_arguments)]
    fn draw_cover(
        &self,
        encoder: &mut wgpu::CommandEncoder,
        draw: &Draw,
        target: TargetId,
        size: [u32; 2],
        view: &View,
        out: &wgpu::TextureView,
        raw: bool,
    ) {
        let raw = usize::from(raw);
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some("range cover"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: out,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            ..Default::default()
        });
        let Pass::Layer(layer) = draw.pass else {
            return;
        };
        let Some(masks) = self.masks.get() else {
            return;
        };
        let Some((tiles, levels)) = self.layer_groups(draw) else {
            return;
        };
        let Some(slot) = self.slots.get(&(target, draw.pass)) else {
            return;
        };
        pass.set_bind_group(0, &slot.bind_group, &[]);
        pass.set_bind_group(1, &tiles, &[]);
        pass.set_bind_group(2, &levels, &[]);
        pass.set_bind_group(3, self.edges.group((target, layer)), &[]);
        match view {
            View::Globe => {
                pass.set_pipeline(&masks.cover[2 * raw]);
                pass.draw(0..3, 0..1);
            }
            View::Flat(Some(mesh)) => {
                pass.set_pipeline(&masks.cover[2 * raw + 1]);
                pass.set_viewport(0.0, 0.0, size[0] as f32, size[1] as f32, 0.0, 1.0);
                pass.set_vertex_buffer(0, mesh.vertices.slice(..));
                pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..mesh.count, 0, 0..1);
            }
            View::Flat(None) => {}
        }
    }

    /// Puts the target of a group on the screen.
    fn composite(&self, pass: &mut wgpu::RenderPass<'_>, id: TargetId, screen: [u32; 2]) {
        let Some(bind) = self.targets.get(&id).and_then(|t| t.bind.as_ref()) else {
            return;
        };
        let Some(core) = self.core.get() else {
            return;
        };
        pass.set_viewport(0.0, 0.0, screen[0] as f32, screen[1] as f32, 0.0, 1.0);
        pass.set_pipeline(&core.composite);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..4, 0..1);
    }
}

/// The most meshes of projections on the GPU.
const MESHES: usize = 8;

/// The plan of a line of an ocean ridge, range, hotspot track, or trench
/// stroke.
pub enum LineOp {
    Ridge(Box<RidgePlan>),
    Range(Box<RangePlan>),
    Hotspot(Box<HotspotPlan>),
    Trench(Box<TrenchPlan>),
}

impl LineOp {
    /// The rectangles of the plan, one for each face.
    pub fn rects(&self) -> &[Option<TexelRect>; FACES] {
        match self {
            LineOp::Ridge(plan) => &plan.rects,
            LineOp::Range(plan) => &plan.rects,
            LineOp::Hotspot(plan) => &plan.rects,
            LineOp::Trench(plan) => &plan.rects,
        }
    }
}

/// The plan of one stamp of a seamounts, abyssal hills, margin, plateau,
/// or scarp stroke.
pub enum SeaOp {
    Seamounts(Box<SeamountPlan>),
    Abyssal(Box<AbyssalPlan>),
    Margin(Box<MarginPlan>),
    Plateau(Box<PlateauPlan>),
    Scarp(Box<ScarpPlan>),
}

impl SeaOp {
    /// The rectangles of the plan, one for each face.
    pub fn rects(&self) -> &[Option<TexelRect>; FACES] {
        match self {
            SeaOp::Seamounts(plan) => &plan.rects,
            SeaOp::Abyssal(plan) => &plan.rects,
            SeaOp::Margin(plan) => &plan.rects,
            SeaOp::Plateau(plan) => &plan.rects,
            SeaOp::Scarp(plan) => &plan.rects,
        }
    }
}

/// One change of the GPU heightmap. The changes run in the order of the queue.
pub enum Op {
    /// Sets all texels to one level.
    Reset(u16),
    /// Writes texels of the CPU heightmap.
    Upload {
        face: u32,
        rect: TexelRect,
        data: Vec<u16>,
    },
    /// One stamp of a stroke. `time` is the frame that read its pen sample.
    Stamp {
        plan: Box<StampPlan>,
        stroke: u64,
        time: Instant,
    },
    /// One stamp of a seamounts, abyssal hills, margin, plateau, or scarp
    /// stroke. `time` is the frame that read its pen sample.
    Sea {
        plan: SeaOp,
        stroke: u64,
        time: Instant,
    },
    /// One step of an erode stroke.
    Erode { stroke: u64, step: Arc<ErodeStep> },
    /// The ocean ridge or the range of the new points of a stroke. `ground`
    /// has the texels from before the stroke for each rectangle of the plan.
    /// `time` is the frame that read the last pen sample.
    Line {
        plan: LineOp,
        ground: Vec<(u32, TexelRect, Vec<u16>)>,
        stroke: u64,
        time: Instant,
        batch: LineBatch,
    },
    /// Reads texels back for the CPU heightmap.
    Readback {
        stroke: u64,
        face: u32,
        rect: TexelRect,
    },
    /// Writes texels of one level of a detail map.
    UploadLevel {
        level: u32,
        face: u32,
        rect: TexelRect,
        data: Vec<u16>,
    },
    /// Takes the memory from one tile of a level of a detail map.
    ReleaseTile {
        level: u32,
        face: u32,
        column: usize,
        row: usize,
    },
    /// Starts a stroke of the paint mode.
    BeginStroke,
    /// Writes the channel map of the rivers of a layer, for the picture.
    LayerChannels(Arc<ChannelMap>),
    /// Writes the channel map of the rivers.
    Channels(Arc<ChannelMap>),
    /// Writes the window of small rivers. `None`: the brush follows the
    /// channel map only.
    Window(Option<Arc<ChannelWindow>>),
}

impl Op {
    /// The name of the kind of the operation, for the trace.
    fn kind(&self) -> &'static str {
        match self {
            Op::Reset(_) => "reset",
            Op::Upload { .. } => "upload",
            Op::Stamp { .. } => "stamp",
            Op::Sea { plan, .. } => match plan {
                SeaOp::Seamounts(_) => "sea seamounts",
                SeaOp::Abyssal(_) => "sea abyssal",
                SeaOp::Margin(_) => "sea margin",
                SeaOp::Plateau(_) => "sea plateau",
                SeaOp::Scarp(_) => "sea scarp",
            },
            Op::Erode { .. } => "erode",
            Op::Line { plan, .. } => match plan {
                LineOp::Ridge(_) => "line ridge",
                LineOp::Range(_) => "line range",
                LineOp::Hotspot(_) => "line hotspot",
                LineOp::Trench(_) => "line trench",
            },
            Op::Readback { .. } => "readback",
            Op::UploadLevel { .. } => "upload_level",
            Op::ReleaseTile { .. } => "release_tile",
            Op::BeginStroke => "begin_stroke",
            Op::LayerChannels(_) => "layer_channels",
            Op::Channels(_) => "channels",
            Op::Window(_) => "window",
        }
    }
}

/// A result of the GPU work. The UI reads the results at the next frame.
pub enum Event {
    /// The GPU work for the stamps of one pen sample is done.
    Done {
        stroke: u64,
        sample: Instant,
        done: Instant,
    },
    /// The number of passes that the stamps of one frame made.
    Passes { stroke: u64, passes: u32 },
    Texels {
        stroke: u64,
        face: u32,
        rect: TexelRect,
        data: Vec<u16>,
    },
}

/// The count of the results that the GPU has not given yet.
#[derive(Default)]
pub struct Busy {
    count: Mutex<usize>,
    wake: Condvar,
}

impl Busy {
    pub fn any(&self) -> bool {
        *self.count.lock().expect("no panic holds the lock") > 0
    }

    fn token(self: &Arc<Busy>) -> Token {
        *self.count.lock().expect("no panic holds the lock") += 1;
        self.wake.notify_all();
        Token(self.clone())
    }
}

/// One result that the GPU has not given yet. A callback of wgpu holds it.
struct Token(Arc<Busy>);

/// The weight of a new measure in the moving means of `LineFlow`.
const LINE_MEAN_WEIGHT: f64 = 0.125;

/// The count of the line plans that went to the GPU and that the GPU
/// finished, and the GPU time of one texel of a line plan.
#[derive(Default)]
pub struct LineFlow {
    state: Mutex<LineState>,
}

#[derive(Default)]
struct LineState {
    sent: u64,
    done: u64,
    /// The time when the GPU finished the last plan.
    last: Option<Instant>,
    /// The moving means of the measured GPU times in seconds and of their
    /// texels.
    seconds: f64,
    texels: f64,
}

impl LineFlow {
    fn state(&self) -> std::sync::MutexGuard<'_, LineState> {
        self.state.lock().expect("no panic holds the lock")
    }

    /// The number of plans that `Link::line_batch` gave.
    pub fn sent(&self) -> u64 {
        self.state().sent
    }

    /// The number of plans that the GPU finished or that the queue dropped.
    /// The GPU finishes the plans in the order of `sent`.
    pub fn done(&self) -> u64 {
        self.state().done
    }

    /// The GPU time of one texel of a line plan in seconds, or `None`
    /// before the first measure.
    pub fn texel_time(&self) -> Option<f64> {
        let state = self.state();
        (state.texels > 0.0).then(|| state.seconds / state.texels)
    }

    /// Adds a measure of `seconds` of GPU time for `texels` texels.
    pub fn measure(&self, texels: usize, seconds: f64) {
        let state = &mut *self.state();
        let texels = texels as f64;
        if state.texels > 0.0 {
            let keep = 1.0 - LINE_MEAN_WEIGHT;
            state.seconds = keep * state.seconds + LINE_MEAN_WEIGHT * seconds;
            state.texels = keep * state.texels + LINE_MEAN_WEIGHT * texels;
        } else {
            (state.seconds, state.texels) = (seconds, texels);
        }
    }
}

/// One line plan from `Link::line_batch` until the GPU finishes it. A drop
/// counts the plan as done.
pub struct LineBatch {
    flow: Arc<LineFlow>,
    texels: usize,
}

impl LineBatch {
    /// The GPU finished the plan at `done`. With `follows`, the submit of
    /// the plan came right after the submit of the last plan, so the GPU
    /// worked on this plan from the end of the last one or from `submitted`.
    fn finish(self, submitted: Instant, done: Instant, follows: bool) {
        let start = self.flow.state().last.replace(done);
        if follows {
            let start = start.map_or(submitted, |last| last.max(submitted));
            let seconds = done.saturating_duration_since(start).as_secs_f64();
            self.flow.measure(self.texels, seconds);
        }
    }
}

impl Drop for LineBatch {
    fn drop(&mut self) {
        self.flow.state().done += 1;
    }
}

impl Drop for Token {
    fn drop(&mut self) {
        *self.0.count.lock().expect("no panic holds the lock") -= 1;
    }
}

/// A thread that polls the device while results are in flight. wgpu runs a
/// callback only during a submit or a poll, so without the thread a result
/// arrives one frame late.
struct Poller {
    quit: Arc<AtomicBool>,
    busy: Arc<Busy>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Poller {
    fn new(device: wgpu::Device, busy: Arc<Busy>) -> Poller {
        let quit = Arc::new(AtomicBool::new(false));
        let (thread_quit, thread_busy) = (quit.clone(), busy.clone());
        let run = move || {
            let (quit, busy) = (thread_quit, thread_busy);
            loop {
                {
                    let mut count = busy.count.lock().expect("no panic holds the lock");
                    while *count == 0 && !quit.load(Ordering::Relaxed) {
                        count = busy.wake.wait(count).expect("no panic holds the lock");
                    }
                }
                if quit.load(Ordering::Relaxed) {
                    return;
                }
                // A poll that does not wait holds no lock that a submit needs.
                let _ = device.poll(wgpu::PollType::Poll);
                std::thread::sleep(POLL_STEP);
            }
        };
        let thread = std::thread::Builder::new()
            .name("vale-gpu-poll".to_string())
            .spawn(run)
            .expect("the system can start a thread");
        Poller {
            quit,
            busy,
            thread: Some(thread),
        }
    }
}

impl Drop for Poller {
    fn drop(&mut self) {
        {
            let _count = self.busy.count.lock().expect("no panic holds the lock");
            self.quit.store(true, Ordering::Relaxed);
            self.busy.wake.notify_all();
        }
        // The thread holds the device, so it ends before the renderer does.
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The path from the UI to the paint callback and back.
#[derive(Clone)]
pub struct Link {
    /// The changes that wait for the GPU, each with the tag of its
    /// heightmap. egui can run a frame and not paint it, so the queue keeps
    /// them until `prepare` runs.
    ops: Arc<Mutex<Vec<(MapKey, Op)>>>,
    /// The tiles of the image copies that wait for the GPU.
    images: Arc<Mutex<Vec<ImageUpload>>>,
    /// The tiles of the vector layers and the changes of their page tables
    /// that wait for the GPU.
    vtiles: Arc<Mutex<(Vec<VTileUpload>, Vec<VTilePage>)>>,
    events: mpsc::Sender<Event>,
    pub busy: Arc<Busy>,
    pub lines: Arc<LineFlow>,
    /// True when the core pipelines of the globe are ready, or when their
    /// compile failed.
    ready: Arc<AtomicBool>,
    /// The memory of the reduced copies on the GPU, with the epoch of the
    /// frame that the GPU prepared last.
    copy_bytes: Arc<Mutex<(u64, u64, u64)>>,
}

impl Link {
    pub fn new() -> (Link, mpsc::Receiver<Event>) {
        let (events, receiver) = mpsc::channel();
        let link = Link {
            ops: Arc::default(),
            images: Arc::default(),
            vtiles: Arc::default(),
            events,
            busy: Arc::default(),
            lines: Arc::default(),
            ready: Arc::default(),
            copy_bytes: Arc::default(),
        };
        (link, receiver)
    }

    /// True when the core pipelines of the globe are ready.
    pub fn ready(&self) -> bool {
        self.ready.load(Ordering::Relaxed)
    }

    /// Counts a line plan of `texels` texels for `Op::Line`.
    pub fn line_batch(&self, texels: usize) -> LineBatch {
        self.lines.state().sent += 1;
        LineBatch {
            flow: self.lines.clone(),
            texels,
        }
    }

    pub fn push(&self, map: MapKey, op: Op) {
        let mut ops = self.ops.lock().expect("no panic holds the lock");
        ops.push((map, op));
    }

    pub fn push_image(&self, upload: ImageUpload) {
        let mut images = self.images.lock().expect("no panic holds the lock");
        images.push(upload);
    }

    /// Sends the pixels of a tile of a vector layer to a slot of the atlas.
    pub fn push_vtile(&self, upload: VTileUpload) {
        let mut vtiles = self.vtiles.lock().expect("no panic holds the lock");
        vtiles.0.push(upload);
    }

    /// Sends a change of the page table of a vector layer.
    pub fn push_vpage(&self, page: VTilePage) {
        let mut vtiles = self.vtiles.lock().expect("no panic holds the lock");
        vtiles.1.push(page);
    }

    /// The number of tiles of image copies that wait for the GPU.
    pub fn image_queue(&self) -> usize {
        self.images.lock().expect("no panic holds the lock").len()
    }

    /// The epoch of the last frame that the GPU prepared, and the memory of
    /// the reduced copies and of the channel maps of the layers on the GPU
    /// after it, in bytes.
    pub fn copy_bytes(&self) -> (u64, u64, u64) {
        *self.copy_bytes.lock().expect("no panic holds the lock")
    }
}

/// The changes of the CPU heightmap that went to the queue.
pub struct Changes {
    /// The whole heightmap changed. `rects` has the texels that are not at
    /// the base level.
    pub reset: bool,
    pub rects: Vec<(usize, TexelRect)>,
}

/// The changed texels of a CPU heightmap that wait for one heightmap on the
/// GPU.
pub struct Uploads {
    /// The strips of each face, in the order of the changes. A strip is in
    /// the texels of the heightmap on the GPU. `true`: the strip follows a
    /// reset, so a strip with the base level only needs no upload.
    strips: VecDeque<(usize, TexelRect, bool)>,
    /// The heightmap on the GPU gets its base level in each texel before
    /// the next strip.
    reset: bool,
    /// The most texels that one call of `Globe::queue_changes` sends, in
    /// texels of the CPU heightmaps.
    pub budget: usize,
}

impl Default for Uploads {
    fn default() -> Uploads {
        Uploads {
            strips: VecDeque::new(),
            reset: false,
            budget: UPLOAD_TEXELS,
        }
    }
}

impl Uploads {
    pub fn is_empty(&self) -> bool {
        self.strips.is_empty() && !self.reset
    }

    pub fn clear(&mut self) {
        self.strips.clear();
        self.reset = false;
    }

    /// Starts again for a heightmap on the GPU that needs each texel. The
    /// strips before the call are stale.
    pub fn restart(&mut self) {
        self.strips.clear();
        self.reset = true;
    }

    /// Adds a rectangle of the heightmap on the GPU. `factor` is the number
    /// of texels of the CPU heightmap along one side of a texel of the
    /// rectangle. `fresh`: the rectangle follows a reset.
    pub fn add(&mut self, face: usize, rect: TexelRect, factor: usize, budget: usize, fresh: bool) {
        let cut = strips(rect, (budget / (factor * factor)).max(1));
        self.strips.extend(cut.map(|strip| (face, strip, fresh)));
    }

    /// Moves strips to the queue of the GPU. A strip gets its texels when
    /// the call sends it, so it has each change up to that time. `room` is
    /// the count of texels of the CPU heightmap that the call can send.
    /// `first`: the call sends one strip at least. Returns the count that
    /// the call sent.
    pub fn send(
        &mut self,
        map: &Heightmap,
        key: MapKey,
        link: &Link,
        room: usize,
        first: bool,
    ) -> usize {
        let factor = map.face_size().div_ceil(key.face_size as usize).max(1);
        let factor = factor.next_power_of_two();
        if std::mem::take(&mut self.reset) {
            link.push(key, Op::Reset(map.base()));
        }
        let mut sent = 0;
        while let Some(&(face, rect, fresh)) = self.strips.front() {
            if fresh && map.reduced_is_base(face, rect, factor) {
                self.strips.pop_front();
                continue;
            }
            let cost = texels(rect) * factor * factor;
            if (sent > 0 || !first) && sent + cost > room {
                break;
            }
            self.strips.pop_front();
            sent += cost;
            let mut data = Vec::with_capacity(texels(rect));
            map.read_reduced(face, rect, factor, &mut data);
            let face = face as u32;
            link.push(key, Op::Upload { face, rect, data });
        }
        sent
    }
}

fn texels(rect: TexelRect) -> usize {
    (rect.x1 - rect.x0) * (rect.y1 - rect.y0)
}

/// Cuts a rectangle into strips of its full width. A strip has `texels`
/// texels at most, and one row at least.
fn strips(rect: TexelRect, texels: usize) -> impl Iterator<Item = TexelRect> {
    let rows = (texels / (rect.x1 - rect.x0).max(1)).max(1);
    (rect.y0..rect.y1).step_by(rows).map(move |y0| TexelRect {
        y0,
        y1: (y0 + rows).min(rect.y1),
        ..rect
    })
}

/// Takes the changes of a CPU heightmap.
pub fn take_changes(map: &mut Heightmap) -> Changes {
    let reset = map.take_reset();
    let rects = if reset {
        map.allocated_rects().collect()
    } else {
        map.take_dirty_parts()
    };
    Changes { reset, rects }
}

/// The heightmaps on the GPU in one frame, and the path to the UI.
pub struct Frame {
    pub format: wgpu::TextureFormat,
    pub link: Link,
    /// The heightmap that the brush paints.
    pub full: Option<MapKey>,
    /// The reduced copies that the globe draws.
    pub copies: Vec<MapKey>,
    /// The detail maps of the map frames.
    pub details: Vec<MapKey>,
    /// The globe draws a layer from `full`, so it needs its smooth levels.
    pub smooth_full: bool,
    /// The layers that have a channel map of their rivers.
    pub rivers: Vec<LayerKey>,
    /// The copies of the images that the globe draws.
    pub images: Vec<ImageKey>,
    /// The vector layers that draw from tiles.
    pub vector_tiles: Vec<LayerId>,
    /// The extent of a map that the globe shows.
    pub extent: Option<GpuExtent>,
    /// `Some`: the canvas shows the flat view with this mesh.
    pub flat: Option<Arc<FlatMesh>>,
    /// The count of the sets of reduced copies before this one.
    pub epoch: u64,
    /// The layers of passes that draw only the lines of the stops, from the
    /// map of another layer.
    pub line_layers: Vec<LayerKey>,
}

/// One pass of a frame.
#[derive(Clone, Copy)]
pub struct Draw {
    pub pass: Pass,
    /// The heightmap that a layer pass reads.
    pub source: Option<MapKey>,
    /// The copy that an image pass reads.
    pub image: Option<ImageKey>,
    /// The pass draws the rivers of its layer.
    pub rivers: bool,
    /// The layer pass draws the lines of its stops.
    pub lines: bool,
    /// The canvas in pixels: the left, the top, the right, and the bottom.
    pub clip: [f32; 4],
    pub uniforms: Uniforms,
}

/// The work of one callback.
pub enum Job {
    /// Draws one pass on the screen.
    Draw(Box<Draw>),
    /// Draws the passes into a target of their own, and puts it on the
    /// screen.
    Group(Box<Group>),
}

/// One callback of a frame of the globe. egui calls it inside its own
/// render pass. The callbacks of a frame draw in the order of the layers,
/// between the shapes of egui.
pub struct GlobeCallback {
    pub frame: Arc<Frame>,
    pub job: Job,
}

/// The commands of one `prepare` call that wait for a submit.
struct Batch<'a> {
    device: &'a wgpu::Device,
    queue: &'a wgpu::Queue,
    /// The heightmap that the brush paints.
    heights: Option<&'a GpuHeightmap>,
    full: Option<MapKey>,
    copies: &'a HashMap<MapKey, GpuTiles>,
    details: &'a HashMap<MapKey, GpuTiles>,
    pyramids: &'a HashMap<MapKey, GpuPyramid>,
    link: &'a Link,
    encoder: Option<wgpu::CommandEncoder>,
    /// The stroke and the sample time of each stamp in the encoder.
    stamps: Vec<(u64, Instant)>,
    readbacks: Vec<(u64, u32, TexelRect, Readback)>,
    /// The number of stamp passes of each stroke.
    passes: Vec<(u64, u32)>,
    /// The line plan in the encoder, and true if the submit before it held
    /// a line plan.
    line: Option<(LineBatch, bool)>,
    /// The last submit held a line plan.
    after_line: bool,
}

impl Batch<'_> {
    fn encoder(&mut self) -> &mut wgpu::CommandEncoder {
        self.encoder.get_or_insert_with(|| {
            self.device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("heightmap"),
                })
        })
    }

    /// Submits the commands and asks for their results.
    fn submit(&mut self) {
        let Some(encoder) = self.encoder.take() else {
            return;
        };
        tracing::info_span!("gpu.submit").in_scope(|| self.queue.submit([encoder.finish()]));
        let line = self.line.take();
        self.after_line = line.is_some();
        let mut stamps = std::mem::take(&mut self.stamps);
        if let Some(heights) = self.heights.filter(|_| !stamps.is_empty()) {
            heights.begin_batch();
            // The stamps of one pen sample give one delay.
            stamps.dedup();
            let (events, token) = (self.link.events.clone(), self.link.busy.token());
            let submitted = Instant::now();
            self.queue.on_submitted_work_done(move || {
                let done = Instant::now();
                let gpu_ms = (done - submitted).as_secs_f64() * 1000.0;
                tracing::info!(gpu_ms, "gpu.done");
                for (stroke, sample) in stamps {
                    let _ = events.send(Event::Done {
                        stroke,
                        sample,
                        done,
                    });
                }
                if let Some((line, follows)) = line {
                    line.finish(submitted, done, follows);
                }
                drop(token);
            });
        }
        for (stroke, face, rect, readback) in self.readbacks.drain(..) {
            let (events, token) = (self.link.events.clone(), self.link.busy.token());
            readback.map(move |data| {
                let _ = events.send(Event::Texels {
                    stroke,
                    face,
                    rect,
                    data,
                });
                drop(token);
            });
        }
    }

    fn count_passes(&mut self, stroke: u64, passes: u32) {
        match self.passes.iter_mut().find(|(id, _)| *id == stroke) {
            Some((_, count)) => *count += passes,
            None => self.passes.push((stroke, passes)),
        }
    }

    /// Adds stamps that follow one another in the queue, in groups. `samples`
    /// has the stroke and the sample time of each stamp.
    fn stamp_run(&mut self, plans: &[StampPlan], samples: &[(u64, Instant)]) {
        let (Some(heights), queue) = (self.heights, self.queue) else {
            return;
        };
        let mut at = 0;
        let mut full = false;
        while at < plans.len() {
            let group = heights.stamp_group(queue, self.encoder(), &plans[at..]);
            if group == 0 {
                // An empty batch takes one stamp at least.
                if full {
                    return;
                }
                full = true;
                self.submit();
                heights.begin_batch();
                continue;
            }
            full = false;
            let end = at + group;
            let touched = |face: &usize| plans[at..end].iter().any(|p| p.rects[*face].is_some());
            let passes = (0..FACES).filter(touched).count() as u32;
            for plan in &plans[at..end] {
                self.mark_full(&plan.rects);
            }
            self.count_passes(samples[at].0, passes);
            self.stamps.extend(&samples[at..end]);
            at = end;
        }
    }

    /// Marks texels of the full heightmap as changed in its smooth levels.
    fn mark_full(&self, rects: &[Option<TexelRect>; FACES]) {
        let Some(levels) = self.full.and_then(|key| self.pyramids.get(&key)) else {
            return;
        };
        for (face, rect) in rects.iter().enumerate() {
            if let Some(rect) = rect {
                levels.mark(face as u32, *rect);
            }
        }
    }

    /// Changes the smooth levels of a heightmap for a reset or an upload.
    fn levels_follow(&mut self, key: MapKey, op: &Op) {
        let pyramids = self.pyramids;
        let Some(levels) = pyramids.get(&key) else {
            return;
        };
        match op {
            Op::Reset(level) => {
                let level = *level;
                levels.clear(self.encoder(), level);
            }
            Op::Upload { face, rect, .. } => levels.mark(*face, *rect),
            _ => {}
        }
    }

    /// Runs one change of the reduced copy with this key.
    fn run_copy(&mut self, key: MapKey, op: Op) {
        let Some(tiles) = self.copies.get(&key) else {
            return;
        };
        self.levels_follow(key, &op);
        match op {
            Op::Reset(level) => tiles.clear(self.queue, level),
            Op::Upload { face, rect, data } => tiles.upload(self.queue, face, rect, &data),
            _ => {}
        }
    }

    /// Runs one change of the detail map with this key.
    fn run_detail(&mut self, key: MapKey, op: Op) {
        let Some(tiles) = self.details.get(&key) else {
            return;
        };
        match op {
            Op::Reset(level) => tiles.clear(self.queue, level),
            Op::UploadLevel {
                level,
                face,
                rect,
                data,
            } => tiles.upload_level(self.queue, level, face, rect, &data),
            Op::ReleaseTile {
                level,
                face,
                column,
                row,
            } => tiles.release_tile(self.queue, level, face, column, row),
            _ => {}
        }
    }

    /// Makes the dirty parts of the smooth levels of each heightmap.
    fn update_levels(&mut self) {
        let pyramids = self.pyramids;
        for (key, levels) in pyramids {
            let tiles = match self.heights {
                Some(heights) if Some(*key) == self.full => heights.tiles(),
                _ => match self.copies.get(key) {
                    Some(tiles) => tiles.tiles(),
                    None => continue,
                },
            };
            levels.update(self.encoder(), &tiles);
        }
    }

    /// Runs one change of the heightmap that the brush paints.
    fn run(&mut self, op: Op) {
        let Some(heights) = self.heights else {
            return;
        };
        let _span = tracing::info_span!("gpu.op", kind = op.kind()).entered();
        if let Some(key) = self.full {
            self.levels_follow(key, &op);
        }
        match op {
            Op::Reset(level) => {
                // The change runs before the commands of the next submit, so
                // the commands before it go first.
                self.submit();
                heights.clear(self.queue, level);
            }
            Op::Upload { face, rect, data } => {
                // The write runs before the commands of the next submit, so
                // the commands before it go first.
                self.submit();
                heights.upload(self.queue, face, rect, &data);
            }
            Op::Stamp { plan, stroke, time } => self.stamp_run(&[*plan], &[(stroke, time)]),
            Op::Erode { stroke, step } => {
                // The drops of the step go to the GPU at the next submit,
                // before the commands in the encoder. So the commands before
                // the step go first, and a submit holds one step.
                self.submit();
                let queue = self.queue;
                heights.begin_batch();
                let added = heights.erode(queue, self.encoder(), &step);
                debug_assert!(added, "an empty batch takes one step");
                self.mark_full(&step.rects());
                let passes = step.rects().iter().flatten().count() as u32;
                self.count_passes(stroke, passes);
            }
            Op::Line {
                plan,
                ground,
                stroke,
                time,
                batch,
            } => {
                // The pass reads the ground that the writes give. A write
                // runs before the commands of the next submit, so the
                // commands before it go first, and a submit holds one plan.
                // The queue runs the writes and the submits in order, so
                // the plans before it can still be on the GPU.
                self.submit();
                self.line = Some((batch, self.after_line));
                let queue = self.queue;
                for (face, rect, data) in &ground {
                    heights.upload(queue, *face, *rect, data);
                }
                heights.begin_batch();
                let added = match &plan {
                    LineOp::Ridge(plan) => heights.ridge(queue, self.encoder(), plan),
                    LineOp::Range(plan) => heights.range(queue, self.encoder(), plan),
                    LineOp::Hotspot(plan) => heights.hotspot(queue, self.encoder(), plan),
                    LineOp::Trench(plan) => heights.trench(queue, self.encoder(), plan),
                };
                debug_assert!(added, "an empty batch takes one plan");
                let rects = plan.rects();
                self.mark_full(rects);
                let passes = rects.iter().flatten().count() as u32;
                self.count_passes(stroke, passes);
                self.stamps.push((stroke, time));
                // The submit holds only the plan, so its time measures the
                // plan.
                self.submit();
            }
            Op::Sea { plan, stroke, time } => {
                let queue = self.queue;
                let add = |enc: &mut wgpu::CommandEncoder| match &plan {
                    SeaOp::Seamounts(plan) => heights.seamounts(queue, enc, plan),
                    SeaOp::Abyssal(plan) => heights.abyssal(queue, enc, plan),
                    SeaOp::Margin(plan) => heights.margin(queue, enc, plan),
                    SeaOp::Plateau(plan) => heights.plateau(queue, enc, plan),
                    SeaOp::Scarp(plan) => heights.scarp(queue, enc, plan),
                };
                if !add(self.encoder()) {
                    self.submit();
                    heights.begin_batch();
                    let added = add(self.encoder());
                    debug_assert!(added, "an empty batch takes one plan");
                }
                self.mark_full(plan.rects());
                let passes = plan.rects().iter().flatten().count() as u32;
                self.count_passes(stroke, passes);
                self.stamps.push((stroke, time));
            }
            Op::Readback { stroke, face, rect } => {
                let device = self.device;
                let readback = heights.read_rect(device, self.encoder(), face, rect);
                self.readbacks.push((stroke, face, rect, readback));
            }
            Op::LayerChannels(_) | Op::UploadLevel { .. } | Op::ReleaseTile { .. } => {}
            Op::BeginStroke => {
                // The change runs at the next submit, so the stamps of the
                // last stroke go first.
                self.submit();
                heights.begin_stroke(self.queue);
            }
            Op::Channels(map) => {
                // The stamps before the write follow the rivers before it.
                self.submit();
                heights.upload_channels(self.queue, &map);
            }
            Op::Window(window) => {
                // A stamp in the encoder after this call follows the new
                // window, so the stamps before it go first.
                self.submit();
                heights.upload_window(self.queue, window.as_deref());
            }
        }
    }
}

/// Runs the changes that wait in the queue, on the heightmaps of the frame.
/// The first callback of a frame finds the changes, and each other one finds
/// an empty queue.
#[tracing::instrument(name = "gpu.run_ops", skip_all)]
fn run_ops(device: &wgpu::Device, queue: &wgpu::Queue, res: &mut Resources, frame: &Frame) {
    res.sync(device, frame);
    res.sync_extent(device, queue, frame.extent.as_ref());
    let link = &frame.link;
    let images = std::mem::take(&mut *link.images.lock().expect("no panic holds the lock"));
    res.upload_images(queue, images);
    let (tiles, pages) = std::mem::take(&mut *link.vtiles.lock().expect("no panic holds the lock"));
    res.upload_vtiles(queue, tiles, pages);
    let mut ops = std::mem::take(&mut *link.ops.lock().expect("no panic holds the lock"));
    if !ops.is_empty() {
        res.version += 1;
    }
    // The channel maps of the layers are for the picture only, so their
    // order in the queue has no effect.
    ops.retain(|(map, op)| match op {
        Op::LayerChannels(channels) => {
            if frame.rivers.contains(&map.layer) {
                res.upload_channels(device, queue, map.layer, channels);
            }
            false
        }
        _ => true,
    });
    let mut batch = Batch {
        device,
        queue,
        heights: res.full.as_ref().map(|(_, heights)| heights),
        full: frame.full,
        copies: &res.copies,
        details: &res.details,
        pyramids: &res.pyramids,
        link,
        encoder: None,
        stamps: Vec::new(),
        readbacks: Vec::new(),
        passes: Vec::new(),
        line: None,
        after_line: false,
    };
    // The stamps that follow one another in the queue.
    let (mut plans, mut samples) = (Vec::new(), Vec::new());
    for (map, op) in ops {
        match map.kind {
            MapKind::Full => {}
            MapKind::Copy => {
                batch.run_copy(map, op);
                continue;
            }
            MapKind::Detail { .. } => {
                batch.run_detail(map, op);
                continue;
            }
        }
        // A change of a heightmap that the app replaced.
        if Some(map) != batch.full {
            continue;
        }
        match op {
            Op::Stamp { plan, stroke, time } => {
                plans.push(*plan);
                samples.push((stroke, time));
            }
            op => {
                batch.stamp_run(&plans, &samples);
                plans.clear();
                samples.clear();
                batch.run(op);
            }
        }
    }
    batch.stamp_run(&plans, &samples);
    batch.update_levels();
    // This submit is before the submit of egui, so the frame shows the new
    // levels.
    batch.submit();
    for (stroke, passes) in batch.passes {
        let _ = link.events.send(Event::Passes { stroke, passes });
    }
    let bytes = (frame.epoch, res.copy_bytes(), res.river_bytes());
    *link.copy_bytes.lock().expect("no panic holds the lock") = bytes;
}

impl egui_wgpu::CallbackTrait for GlobeCallback {
    #[tracing::instrument(name = "gpu.prepare", skip_all)]
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &egui_wgpu::ScreenDescriptor,
        egui_encoder: &mut wgpu::CommandEncoder,
        resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let frame = &*self.frame;
        let stale = resources
            .get::<Resources>()
            .is_none_or(|r| r.format != frame.format);
        if stale {
            resources.insert(Resources::new(device, frame.format, &frame.link));
        }
        let res: &mut Resources = resources.get_mut().expect("inserted above");
        // The changes wait in the queue until the core pipelines are ready.
        if res.core.get().is_none() {
            return Vec::new();
        }
        run_ops(device, queue, res, frame);
        if let Some(mesh) = &frame.flat {
            res.ensure_mesh(device, mesh);
        }
        let view = res.view_of(frame.flat.as_deref());
        let size = screen_descriptor.size_in_pixels;
        match &self.job {
            Job::Draw(draw) => {
                let mut draw = **draw;
                draw.uniforms.screen = [size[0] as f32, size[1] as f32, 0.0, 0.0];
                // A write to the queue lands before each pass of the frame,
                // so the passes of the lines and the layer pass all read the
                // second write, with the radius.
                res.write(device, queue, &draw, CANVAS, None);
                if let Some(radius) =
                    res.encode_edges(device, egui_encoder, &draw, CANVAS, size, &view, true)
                {
                    draw.uniforms.edges = [1.0, radius as f32, 0.0, 0.0];
                    res.write(device, queue, &draw, CANVAS, None);
                }
            }
            Job::Group(group) if group.capture.is_some() => {
                let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("group capture"),
                });
                if let Some(readback) = res.render_group(device, queue, &mut encoder, size, group) {
                    queue.submit([encoder.finish()]);
                    readback.start();
                }
            }
            Job::Group(group) => {
                let _ = res.render_group(device, queue, egui_encoder, size, group);
            }
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: eframe::egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        resources: &egui_wgpu::CallbackResources,
    ) {
        let Some(res) = resources.get::<Resources>() else {
            return;
        };
        match &self.job {
            Job::Draw(draw) => {
                let view = res.view_of(self.frame.flat.as_deref());
                res.draw(render_pass, draw, CANVAS, &view, info.screen_size_px);
            }
            Job::Group(group) if group.capture.is_none() => {
                res.composite(render_pass, group.target, info.screen_size_px)
            }
            Job::Group(_) => {}
        }
    }
}

/// Starts the compile of the core pipelines of the globe on a worker
/// thread, before the first frame of a globe needs them.
pub fn start(render_state: &egui_wgpu::RenderState, link: &Link) {
    let format = render_state.target_format;
    let mut renderer = render_state.renderer.write();
    let resources = &mut renderer.callback_resources;
    if resources
        .get::<Resources>()
        .is_none_or(|r| r.format != format)
    {
        let res = Resources::new(&render_state.device, format, link);
        // An offscreen render waits here, so that no compile outlives it.
        let _ = res.core.get();
        resources.insert(res);
    }
}

/// The count of the runs of the passes of the lines of the stops.
pub fn line_runs(render_state: &egui_wgpu::RenderState) -> u64 {
    let renderer = render_state.renderer.read();
    let res = renderer.callback_resources.get::<Resources>();
    res.map_or(0, |res| res.edges.runs())
}

/// The nearest places of the lines of the stops of each layer, from the
/// last frame that drew them: the size of the render target and a payload
/// for each pixel, row by row. It waits for the GPU.
pub fn nearest_places(
    render_state: &egui_wgpu::RenderState,
) -> Vec<(LayerKey, [u32; 2], Vec<u32>)> {
    let renderer = render_state.renderer.read();
    let Some(res) = renderer.callback_resources.get::<Resources>() else {
        return Vec::new();
    };
    let (device, queue) = (&render_state.device, &render_state.queue);
    res.edges.read_nearest(device, queue)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_line_batch_counts_as_done_when_it_finishes_or_drops() {
        let (link, _events) = Link::new();
        let (a, b) = (link.line_batch(100), link.line_batch(100));
        assert_eq!((link.lines.sent(), link.lines.done()), (2, 0));
        let t = Instant::now();
        a.finish(t, t + Duration::from_millis(3), false);
        assert_eq!(link.lines.done(), 1);
        drop(b);
        assert_eq!((link.lines.sent(), link.lines.done()), (2, 2));
    }

    #[test]
    fn a_line_batch_that_follows_another_measures_from_its_end() {
        let (link, _events) = Link::new();
        let t = Instant::now();
        let ms = |ms: u64| t + Duration::from_millis(ms);
        // The first plan of a frame waits for the drawing of the last
        // frame, so it gives no measure.
        link.line_batch(1000).finish(t, ms(40), false);
        assert_eq!(link.lines.texel_time(), None);
        // The next plan went to the queue at 1 ms, behind the first one.
        link.line_batch(1000).finish(ms(1), ms(44), true);
        let time = link.lines.texel_time().unwrap();
        assert!((time - 4e-6).abs() < 1e-9, "{time}");
        // A plan that went to an idle GPU measures from its submit.
        link.line_batch(2000).finish(ms(100), ms(102), true);
        let mean = (0.875 * 4e-3 + 0.125 * 2e-3) / (0.875 * 1000.0 + 0.125 * 2000.0);
        let time = link.lines.texel_time().unwrap();
        assert!((time - mean).abs() < 1e-12, "{time} and {mean}");
    }

    #[test]
    fn the_changes_of_restored_tiles_are_the_tiles() {
        let mut map = Heightmap::new(1024, 100);
        take_changes(&mut map);
        let tile = vec![7; 256 * 256];
        map.load_tile(0, 0, 0, &tile);
        map.load_tile(0, 3, 3, &tile);
        let changes = take_changes(&mut map);
        assert!(!changes.reset);
        let rect = |x0, y0| TexelRect {
            x0,
            y0,
            x1: x0 + 256,
            y1: y0 + 256,
        };
        assert_eq!(changes.rects, [(0, rect(0, 0)), (0, rect(768, 768))]);
    }

    #[test]
    fn a_readback_of_a_picture_224_pixels_wide_loses_the_row_padding() {
        let (size, pixel): ([u32; 2], u32) = ([224, 3], 4);
        let row = (size[0] * pixel).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        assert_eq!(row, 1024);
        let mut bytes = vec![0xee; (row * size[1]) as usize];
        for y in 0..size[1] {
            for x in 0..size[0] * pixel {
                bytes[(y * row + x) as usize] = (y * 7 + x % 5) as u8;
            }
        }
        let rgba = unpad_rows(&bytes, row, size, pixel);
        assert_eq!(rgba.len(), 224 * 3 * 4);
        assert!(!rgba.contains(&0xee));
        assert_eq!(rgba[896], 7);
    }

    /// The strips cover the rectangle from the top, with no gap and no
    /// overlap. Returns the number of strips.
    fn check(rect: TexelRect, budget: usize) -> usize {
        let mut y = rect.y0;
        let mut count = 0;
        for strip in strips(rect, budget) {
            assert_eq!((strip.x0, strip.x1), (rect.x0, rect.x1));
            assert_eq!(strip.y0, y);
            assert!(strip.y1 > strip.y0 && strip.y1 <= rect.y1);
            let rows = strip.y1 - strip.y0;
            assert!(texels(strip) <= budget || rows == 1, "{strip:?}");
            y = strip.y1;
            count += 1;
        }
        assert_eq!(y, rect.y1);
        count
    }

    #[test]
    fn strips_cover_a_rectangle_within_the_budget() {
        let rect = |x0, y0, x1, y1| TexelRect { x0, y0, x1, y1 };
        assert_eq!(check(rect(0, 0, 8192, 8192), UPLOAD_TEXELS), 16);
        assert_eq!(check(rect(0, 0, 256, 256), UPLOAD_TEXELS), 1);
        // The last strip is shorter than the others.
        assert_eq!(check(rect(3, 5, 103, 75), 1000), 7);
        assert_eq!(check(rect(3, 5, 103, 75), 999), 8);
        // A row that is wider than the budget is one strip.
        assert_eq!(check(rect(10, 20, 110, 27), 64), 7);
        assert_eq!(check(rect(0, 0, 1, 1), 1), 1);
    }
}
