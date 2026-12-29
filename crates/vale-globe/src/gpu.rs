//! The wgpu side: the heightmaps on the GPU and the paint callbacks of the
//! globe.

use std::collections::VecDeque;
use std::hash::{Hash, Hasher};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock, Weak, mpsc};
use std::time::{Duration, Instant};

use eframe::egui;
use eframe::egui_wgpu::{self, wgpu};

use std::collections::HashMap;

use vale_store::{ImageId, LayerId, RasterId};
use vale_terrain::{
    AbyssalPlan, ChannelMap, ChannelWindow, ErodeStep, FACES, FIELD_WGSL, GpuHeightmap, GpuPyramid,
    GpuTiles, Heightmap, HotspotPlan, MarginPlan, Mode, PlateauPlan, PyramidPipelines, RangePlan,
    Readback, RidgePlan, ScarpPlan, SeamountPlan, StampKind, StampPipelines, StampPlan, TILES_WGSL,
    TexelRect, TrenchPlan, WINDOW_CELLS, WaterWindow, pyramid_layout, tiles_layout,
};

use crate::brushes::{Queue, Worker};
use crate::compile::{self, Compiled, render_pipeline, timed};
pub use crate::compiles::CompileState;
use crate::compiles::{Compiles, ViewSet, Views};
use crate::edge_cache::{
    self, CacheLayouts, CacheOptions, CachePipelines, CacheStats, Change, EdgeCache,
};
use crate::edges::{self, EdgePipelines, Edges};
use crate::extent::{GpuExtent, TABLE_HEIGHT, TABLE_WIDTH};
use crate::flat::{FlatMesh, Placed, Vertex};
use crate::flat_change;
use crate::preview::{BAND_SLOTS, BandUniform, LINE_SLOTS, LineUniform, STOP_VECTORS};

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
    /// The opacity of the layer, from 0 to 1, then 1 when the layer shows
    /// only the lines of its stops, then 1 when `fit` maps the levels.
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
    /// The fit of an imported heightmap, from 0 to 1: the stored levels of
    /// the black point, of sea level, and of the white point.
    pub fit_greys: [f32; 4],
    /// The shown values of the black point, of sea level, and of the white
    /// point, from 0 to 1.
    pub fit: [f32; 4],
    pub bands: [BandUniform; BAND_SLOTS],
    pub lines: [LineUniform; LINE_SLOTS],
    /// The number of the stops with an edge, and the size of a texel of
    /// level 0 in points.
    pub edge_info: [f32; 4],
    /// The stored values of the stops with an edge, from 0 to 1, in order.
    pub edge_stops: [[f32; 4]; STOP_VECTORS],
    /// For each slot of the water of the rivers: the first texel of its
    /// window, the texels along one side of a cell, and its face plus 1, or 0
    /// for a slot that shows the lines.
    pub flow: [[f32; 4]; WATER_SLOTS],
    /// The part of slot 1 in the picture, from 0 to 1, the logarithm of the
    /// discharge where a river starts to show, 1 over the logarithms up to
    /// the full color, and the factor of the width.
    pub flow_look: [f32; 4],
}

/// The number of windows of the water of the rivers on the GPU. A change goes
/// from one to the other.
pub const WATER_SLOTS: usize = 2;

/// The bytes of the water of one window: 4 numbers of 16 bits for each cell.
const WATER_BYTES: usize = WINDOW_CELLS * WINDOW_CELLS * 8;

/// A number from 0 to 65,504 as a float of 16 bits.
fn half(x: f32) -> u16 {
    if x < 6.2e-5 {
        return 0;
    }
    ((x.to_bits() + 0x1000 - (112 << 23)) >> 13) as u16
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
    /// The detail map of the map frames and the view: `levels` levels from
    /// level 0 of a reduced copy at `level` of the whole heightmap, in the
    /// tiles that the frames and the view show. It has no other levels.
    Detail { level: u32, levels: u32 },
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

/// A picture that draws from the tiles of the atlas.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TileLayer {
    Vector(LayerId),
    /// The colors of the rock at the surface.
    Rock,
}

/// The pixels of one tile of a tile layer for a slot of the atlas.
pub struct VTileUpload {
    pub slot: u32,
    /// `tiles::TILE_PX` squared premultiplied RGBA8 pixels.
    pub rgba: Vec<u8>,
}

/// A change of an entry of the page table of a tile layer: the slot of
/// a tile plus 1, or 0 for no tile.
pub struct VTilePage {
    pub layer: TileLayer,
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
    /// One tile layer.
    Tiles(TileLayer),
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

/// The pipelines that the globe and the flat view both need. They compile
/// in a short time.
struct Core {
    /// Puts an offscreen target on the screen.
    composite: wgpu::RenderPipeline,
    /// Writes transparent pixels, in the scissor of its pass.
    clear: wgpu::RenderPipeline,
    /// The passes that read no heightmap: the ground and the graticule, on
    /// the globe and in the flat view, and the edge of the globe.
    plain: [wgpu::RenderPipeline; 5],
    pyramid: PyramidPipelines,
}

/// The pipelines of the views. An array has the pipelines of the globe, and
/// then those of the flat view.
struct Sets {
    core: Compiled<Core>,
    /// The layer passes. They read the band edges from the cache.
    layers: [Compiled<wgpu::RenderPipeline>; 2],
    /// The passes of the lines of the stops. A layer pass draws no lines
    /// until they are ready.
    edges: [Compiled<EdgePipelines>; 2],
    /// The passes that calculate the band edges from the texels. Their
    /// shader is large. Until they are ready, a pass that needs them draws
    /// the ground with no edges.
    exact: [Compiled<Exact>; 2],
    /// The passes that fill the cache of the band edges.
    cache: Compiled<CachePipelines>,
}

/// The passes of a view that calculate the band edges from the texels.
struct Exact {
    layer: wgpu::RenderPipeline,
    heights: wgpu::RenderPipeline,
}

/// The numbers of the sets for the queue of the background compiles. An
/// array has the number of the globe, and then that of the flat view.
const CORE_SET: usize = 0;
const LAYER_SETS: [usize; 2] = [1, 2];
const EDGE_SETS: [usize; 2] = [3, 4];
const EXACT_SETS: [usize; 2] = [5, 6];
const CACHE_SET: usize = 7;

impl Sets {
    /// The sets. No compile starts.
    fn new(layouts: &Layouts, views: &Arc<Views>) -> Sets {
        let core = (layouts.clone(), views.clone());
        let layer = |flat| {
            let (layouts, views) = (layouts.clone(), views.clone());
            let label = if flat {
                "flat shaders"
            } else {
                "globe shaders"
            };
            Compiled::lazy(move || {
                views.compile(ViewSet::Layer(flat), || {
                    timed(label, || layouts.layer(flat))
                })
            })
        };
        let edges = |flat| {
            let layouts = layouts.clone();
            let label = if flat {
                "flat line shaders"
            } else {
                "line shaders"
            };
            Compiled::lazy(move || timed(label, || layouts.edges(flat)))
        };
        let exact = |flat| {
            let layouts = layouts.clone();
            let label = if flat {
                "flat exact edge shaders"
            } else {
                "exact edge shaders"
            };
            Compiled::lazy(move || timed(label, || layouts.exact(flat)))
        };
        let cache = layouts.clone();
        Sets {
            core: Compiled::lazy(move || {
                let (layouts, views) = core;
                views.compile(ViewSet::Core, || timed("core shaders", || layouts.core()))
            }),
            layers: [layer(false), layer(true)],
            edges: [edges(false), edges(true)],
            exact: [exact(false), exact(true)],
            cache: Compiled::lazy(move || {
                timed("edge cache shaders", || {
                    CachePipelines::new(&cache.device, &cache.cache)
                })
            }),
        }
    }

    /// Starts the compiles that a view needs before it draws.
    fn begin(&self, flat: bool) {
        self.core.begin();
        self.layers[usize::from(flat)].begin();
    }

    /// True when the view can draw. It starts the compiles that the view
    /// needs.
    fn ready(&self, flat: bool) -> bool {
        self.begin(flat);
        self.core.get().is_some() && self.layers[usize::from(flat)].get().is_some()
    }

    /// Starts a set before a frame needs it.
    fn prepare(&self, set: usize) {
        if set == CACHE_SET {
            self.cache.prepare();
        }
        for flat in [0, 1] {
            if set == LAYER_SETS[flat] {
                self.layers[flat].prepare();
            } else if set == EDGE_SETS[flat] {
                self.edges[flat].prepare();
            } else if set == EXACT_SETS[flat] {
                self.exact[flat].prepare();
            }
        }
    }

    /// Calls `end` with the number of each set when its compile ends.
    fn on_end(&self, end: impl Fn(usize) + Clone + Send + 'static) {
        let of = |set| {
            let end = end.clone();
            move || end(set)
        };
        self.core.on_end(of(CORE_SET));
        self.cache.on_end(of(CACHE_SET));
        for flat in [0, 1] {
            self.layers[flat].on_end(of(LAYER_SETS[flat]));
            self.edges[flat].on_end(of(EDGE_SETS[flat]));
            self.exact[flat].on_end(of(EXACT_SETS[flat]));
        }
    }
}

/// The background compiles of a renderer.
struct Background {
    sets: Arc<Sets>,
    stamps: StampPipelines,
    compiles: Compiles,
}

impl Worker for Background {
    fn start_set(&mut self, set: usize) {
        self.sets.prepare(set);
    }

    fn compile(&mut self, kind: StampKind) -> Result<(), String> {
        compile::on_worker(|| self.stamps.compile(kind))
    }

    fn failed(&mut self, kind: StampKind, error: String) {
        compile::note_failure(format!("{}: {error}", kind.label()));
    }

    fn wake(&mut self) {
        self.compiles.wake();
    }

    fn checkpoint(&mut self) {
        compile::on_worker(compile::checkpoint);
    }
}

/// Stops the queue when the renderer drops. The thread of the queue holds
/// its own handles of the device, so a compile that runs ends first.
struct StopOnDrop(Option<Arc<Queue>>);

impl Drop for StopOnDrop {
    fn drop(&mut self) {
        if let Some(queue) = &self.0 {
            queue.stop();
        }
    }
}

/// The bind group layouts and the pipeline layouts that the pipelines take.
/// The UI thread makes them, and the workers take copies.
#[derive(Clone)]
struct Layouts {
    device: wgpu::Device,
    /// The modules of `Layouts::shader` and `Layouts::exact_shader`, which
    /// the sets share.
    shader: Arc<OnceLock<wgpu::ShaderModule>>,
    exact_shader: Arc<OnceLock<wgpu::ShaderModule>>,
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
    cache: CacheLayouts,
    /// `with_tiles` with the cache of the band edges.
    with_cache: wgpu::PipelineLayout,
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

/// A triangle over the whole target with transparent pixels.
const CLEAR_WGSL: &str = "
@vertex
fn vs_clear(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32(i32(i & 1u) * 4 - 1), f32(i32(i >> 1u) * 4 - 1), 0.0, 1.0);
}

@fragment
fn fs_clear() -> @location(0) vec4<f32> {
    return vec4<f32>(0.0);
}
";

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
    /// `vtiles.wgsl`, and `extent.wgsl`. It reads the band edges from the
    /// cache.
    fn shader(&self) -> &wgpu::ShaderModule {
        self.shader
            .get_or_init(|| self.shader_of(&edge_cache::field_wgsl()))
    }

    /// `shader` that calculates the band edges from the texels.
    fn exact_shader(&self) -> &wgpu::ShaderModule {
        self.exact_shader.get_or_init(|| self.shader_of(FIELD_WGSL))
    }

    /// `shader` with another source of the field.
    fn shader_of(&self, field: &str) -> wgpu::ShaderModule {
        self.device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("globe"),
                source: wgpu::ShaderSource::Wgsl(
                    format!(
                        "{TILES_WGSL}\n{field}\n{}\n{}\n{}\n{}\n{}",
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
        let no_tiles = &self.no_tiles;
        let pipeline = |label, layout, vertex, fragment, flat| {
            self.pipeline(shader, label, layout, vertex, fragment, flat, false)
        };
        Core {
            composite: self.composite(),
            clear: self.clear(),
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
            pyramid: PyramidPipelines::new(&self.device, render_pipeline),
        }
    }

    /// The pipeline of the raster layers.
    fn layer(&self, flat: bool) -> wgpu::RenderPipeline {
        let (label, vertex, fragment) = if flat {
            ("flat", "vs_flat", "fs_flat")
        } else {
            ("globe", "vs_main", "fs_main")
        };
        let (shader, layout) = (self.shader(), &self.with_cache);
        self.pipeline(shader, label, layout, vertex, fragment, flat, false)
    }

    fn exact(&self, flat: bool) -> Exact {
        let (label, vertex, fragment) = if flat {
            ("exact flat", "vs_flat", "fs_flat")
        } else {
            ("exact globe", "vs_main", "fs_main")
        };
        let (shader, layout) = (self.exact_shader(), &self.with_tiles);
        let layouts = [&self.globe, &self.tiles, &self.levels];
        Exact {
            layer: self.pipeline(shader, label, layout, vertex, fragment, flat, false),
            heights: edges::heights(&self.device, shader, layouts, vertex_layout(), flat),
        }
    }

    fn edges(&self, flat: bool) -> EdgePipelines {
        EdgePipelines::new(
            &self.device,
            self.shader(),
            [&self.globe, &self.tiles, &self.cache.levels],
            &self.edges,
            vertex_layout(),
            flat,
        )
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

    fn clear(&self) -> wgpu::RenderPipeline {
        let shader = self
            .device
            .create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("group clear"),
                source: wgpu::ShaderSource::Wgsl(CLEAR_WGSL.into()),
            });
        let layout = self
            .device
            .create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("group clear"),
                bind_group_layouts: &[],
                immediate_size: 0,
            });
        render_pipeline(
            &self.device,
            &wgpu::RenderPipelineDescriptor {
                label: Some("group clear"),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_clear"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some("fs_clear"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: self.format,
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

    /// The layer passes that mix with the backdrop, on the globe and in the
    /// flat view.
    fn blends(
        &self,
        shader: &wgpu::ShaderModule,
        layout: &wgpu::PipelineLayout,
    ) -> [wgpu::RenderPipeline; 2] {
        let pipeline = |label, vertex, fragment, flat| {
            self.pipeline(shader, label, layout, vertex, fragment, flat, true)
        };
        [
            pipeline("globe blend", "vs_main", "fs_main_blend", false),
            pipeline("flat blend", "vs_flat", "fs_flat_blend", true),
        ]
    }

    /// The passes of the image layers: on the globe and in the flat view,
    /// each with no blend and with a blend.
    fn images(&self) -> [wgpu::RenderPipeline; 4] {
        let shader = self.shader();
        let layout = &self.with_image;
        let pipeline = |label, vertex, fragment, flat, replace| {
            self.pipeline(shader, label, layout, vertex, fragment, flat, replace)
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
                shader,
                "extent",
                layout,
                "vs_main",
                "fs_extent",
                false,
                false,
            ),
            self.pipeline(
                shader,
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
                shader,
                "vtiles",
                layout,
                "vs_main",
                "fs_vtiles",
                false,
                false,
            ),
            self.pipeline(
                shader,
                "flat vtiles",
                layout,
                "vs_flat",
                "fs_flat_vtiles",
                true,
                false,
            ),
        ]
    }

    /// The passes of the value range of a raster mask, as in `Masks`.
    fn covers(
        &self,
        shader: &wgpu::ShaderModule,
        layout: &wgpu::PipelineLayout,
    ) -> [wgpu::RenderPipeline; 4] {
        let cover = |label, vertex, fragment, flat: bool, format| {
            let buffers = [Some(vertex_layout())];
            let buffers: &[Option<wgpu::VertexBufferLayout<'_>>] =
                if flat { &buffers } else { &[] };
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
        [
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
        ]
    }

    fn masks(&self) -> Masks {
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
            cover: self.covers(self.shader(), &self.with_cache),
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

struct Resources {
    format: wgpu::TextureFormat,
    layout: wgpu::BindGroupLayout,
    /// The pipelines of the views. A view draws nothing until the core and
    /// its layer pipeline are ready. Workers compile the pipelines.
    sets: Arc<Sets>,
    /// The views that draw in the frame `drawn_frame`, the globe and then
    /// the flat view. `prepare` finds them one time, so that all passes of a
    /// frame draw or none does.
    drawn: [Option<bool>; 2],
    drawn_frame: Weak<Frame>,
    stamps: StampPipelines,
    _queue: StopOnDrop,
    /// These pipelines start to compile when a pass first needs them. The
    /// pass draws nothing until they are ready.
    blends: Compiled<[wgpu::RenderPipeline; 2]>,
    /// `blends` and the cover passes of `Masks` that calculate the band
    /// edges from the texels.
    exact_blends: Compiled<[wgpu::RenderPipeline; 2]>,
    exact_covers: Compiled<[wgpu::RenderPipeline; 4]>,
    edge_cache: EdgeCache,
    /// The frame of the last callback.
    frame: Option<Arc<Frame>>,
    image_pipelines: Compiled<[wgpu::RenderPipeline; 4]>,
    image_layout: wgpu::BindGroupLayout,
    image_sampler: wgpu::Sampler,
    /// The copies of the images that the globe draws.
    images: HashMap<ImageKey, GpuImage>,
    vtile_pipelines: Compiled<[wgpu::RenderPipeline; 2]>,
    vtile_layout: wgpu::BindGroupLayout,
    vtile_sampler: wgpu::Sampler,
    /// The atlas of the tiles, while the frame has a tile layer.
    vtile_atlas: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// The page table of each tile layer, with its bind group.
    vtile_pages: HashMap<TileLayer, (wgpu::Texture, wgpu::BindGroup)>,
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
    /// The water of the rivers, one window for each slot.
    water: wgpu::Buffer,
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
    /// The recent changes of the data, each with its number, for the
    /// targets that keep a picture. A target keeps the number of the last
    /// change that its picture shows.
    damage: VecDeque<(u64, Damage)>,
    /// The number of the last change.
    damage_seq: u64,
    /// The number of the last change that left the log.
    damage_trimmed: u64,
    kept_stats: KeptStats,
    _poller: Poller,
}

/// A change of the data that the pictures show.
#[derive(Clone, Copy, Debug)]
enum Damage {
    /// A change that can touch each picture.
    All,
    /// A change of the atlas or of a page table.
    Tiles,
    /// A change of each texel of a heightmap.
    Map(MapKey),
    /// A change of texels of level 0 of one face of a heightmap.
    Texels(MapKey, u32, TexelRect),
}

/// The most changes in the log. A target with an older picture draws the
/// whole picture again.
const DAMAGE_LOG: usize = 4096;

/// The picture that the target of a group keeps.
#[derive(Clone, Copy)]
struct Kept {
    /// The hash of the passes, their uniforms, and the size of the target.
    key: u64,
    /// The number of the last change that the picture shows.
    seq: u64,
}

/// What a group with a cache draws in a frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Redraw {
    None,
    /// The pixels from the left and the top to the right and the bottom.
    Rect([u32; 4]),
    Whole,
}

// The counts of `KeptStats` over all renderers, the passes of the groups
// that did not draw because a pipeline or its data was missing, and the
// copies of a group to the screen that did not draw.
static KEPT_FULL: AtomicU64 = AtomicU64::new(0);
static KEPT_PARTIAL: AtomicU64 = AtomicU64::new(0);
static KEPT_SKIPPED: AtomicU64 = AtomicU64::new(0);
static GROUP_MISSES: AtomicU64 = AtomicU64::new(0);
static COMPOSITE_MISSES: AtomicU64 = AtomicU64::new(0);

/// The frames of the kept pictures that drew the whole picture, a part, and
/// nothing, the passes of the groups that did not draw, and the copies of a
/// group to the screen that did not draw.
pub fn kept_counts() -> [u64; 5] {
    [
        &KEPT_FULL,
        &KEPT_PARTIAL,
        &KEPT_SKIPPED,
        &GROUP_MISSES,
        &COMPOSITE_MISSES,
    ]
    .map(|c| c.load(Ordering::Relaxed))
}

/// The counts of the frames of the groups with a cache, for the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct KeptStats {
    /// The frames that drew the whole picture.
    pub full: u64,
    /// The frames that drew a part of the picture.
    pub partial: u64,
    /// The frames that drew nothing and put the kept picture on the screen.
    pub skipped: u64,
    /// The pixels that the last frame with a draw drew again: the left, the
    /// top, the right, and the bottom.
    pub last_rect: Option<[u32; 4]>,
}

const GROUND: usize = 0;
const GRATICULE: usize = 1;
const FLAT: usize = 2;
const RIM: usize = 4;

impl Resources {
    /// Makes the resources, and starts the compiles that the view on the
    /// screen needs. The other compiles come after them in the background.
    fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        link: &Link,
        flat: bool,
    ) -> Resources {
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
                // A buffer, because the layer pass has the most textures that
                // a device must offer.
                wgpu::BindGroupLayoutEntry {
                    binding: 4,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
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
        let cache = CacheLayouts::new(device, &tiles, &levels);
        let with_cache = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("globe with band edges"),
            bind_group_layouts: &[
                Some(&layout),
                Some(&tiles),
                Some(&cache.levels),
                Some(edges.resolve_layout()),
            ],
            immediate_size: 0,
        });
        let edge_cache = EdgeCache::new(device, cache.clone());
        let layouts = Layouts {
            device: device.clone(),
            shader: Arc::default(),
            exact_shader: Arc::default(),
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
            cache,
            with_cache,
        };
        let stamps = StampPipelines::new(device, render_pipeline);
        let views = Views::new(flat);
        let sets = Arc::new(Sets::new(&layouts, &views));
        let queue = link.attach(device, views, &sets, &stamps, flat);
        sets.begin(flat);
        let (blend_layouts, mask_layouts) = (layouts.clone(), layouts.clone());
        let (exact_blend, exact_cover) = (layouts.clone(), layouts.clone());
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
            sets,
            drawn: [None; 2],
            drawn_frame: Weak::new(),
            stamps,
            _queue: StopOnDrop(queue),
            blends: Compiled::lazy(move || {
                blend_layouts.blends(blend_layouts.shader(), &blend_layouts.with_cache)
            }),
            exact_blends: Compiled::lazy(move || {
                exact_blend.blends(exact_blend.exact_shader(), &exact_blend.with_tiles)
            }),
            exact_covers: Compiled::lazy(move || {
                exact_cover.covers(exact_cover.exact_shader(), &exact_cover.with_tiles)
            }),
            edge_cache,
            frame: None,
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
            water: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("river water"),
                size: (WATER_SLOTS * WATER_BYTES) as u64,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }),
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
            damage: VecDeque::new(),
            damage_seq: 0,
            damage_trimmed: 0,
            kept_stats: KeptStats::default(),
            _poller: Poller::new(device.clone(), link.busy.clone()),
        }
    }

    /// Makes the heightmaps on the GPU those of the frame. A heightmap with
    /// another key goes away, and a new one starts with no texels. The core
    /// pipelines are ready.
    fn sync(&mut self, device: &wgpu::Device, frame: &Frame) {
        let core = self.sets.core.get();
        let pyramid = core.expect("the caller waits for the core").pyramid.clone();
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
                    GpuHeightmap::with_pipelines(device, key.face_size, &self.stamps),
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
                let levels = match key.kind {
                    MapKind::Detail { levels, .. } => levels,
                    _ => 2,
                };
                GpuTiles::with_levels(device, key.face_size, tile, 0, levels)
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
        let images = self.images.len();
        self.images.retain(|key, _| frame.images.contains(key));
        changed |= self.images.len() != images;
        for key in &frame.images {
            if !self.images.contains_key(key) {
                changed = true;
                let image = self.new_image(device, key);
                self.images.insert(*key, image);
            }
        }
        let pyramids = self.pyramids.iter().map(|(key, p)| (Some(*key), p.view()));
        let none = self.no_levels.iter().map(|p| (None, p.view()));
        self.edge_cache.set_levels(device, pyramids.chain(none));
        if changed {
            self.version += 1;
            self.damage(Damage::All);
        }
        let live = |pass: &Pass| match pass {
            Pass::Layer(layer) => {
                let full = frame.full.is_some_and(|key| key.layer == *layer);
                let copy = frame.copies.iter().any(|key| key.layer == *layer);
                let lines = frame.line_layers.contains(layer);
                full || copy || lines || frame.details.iter().any(|key| key.layer == *layer)
            }
            Pass::Image(id) => frame.images.iter().any(|key| key.image == *id),
            Pass::Tiles(id) => frame.tile_layers.contains(id),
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
            .retain(|id, _| frame.tile_layers.contains(id));
        if frame.tile_layers.is_empty() {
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
        for id in &frame.tile_layers {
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
        self.damage(Damage::All);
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

    /// Writes the water of the rivers into a slot.
    fn upload_water(&mut self, queue: &wgpu::Queue, slot: usize, water: &WaterWindow) {
        self.damage(Damage::All);
        assert_eq!(water.window().cells, WINDOW_CELLS, "the window size");
        let cells = water.cells().iter();
        let data: Vec<[u16; 4]> = cells
            .map(|&[one, wide, widest]| [half(one), half(wide), half(widest), 0])
            .collect();
        let offset = (slot * WATER_BYTES) as u64;
        queue.write_buffer(&self.water, offset, bytemuck::cast_slice(&data));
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
                    wgpu::BindGroupEntry {
                        binding: 4,
                        resource: self.water.as_entire_binding(),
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

    /// What the pass `draw` reads its band edges from, if it can.
    fn layer_edges(&self, draw: &Draw, flat: bool, edges: edge_cache::Edges) -> LayerEdges {
        let levels = self.layer_groups(draw).map(|(_, levels)| levels);
        let plain = |ready| {
            let source = (draw.source).filter(|map| !matches!(map.kind, MapKind::Detail { .. }));
            LayerEdges {
                group: self.edge_cache.plain(source),
                exact: false,
                stamp: 0,
                ready,
            }
        };
        match edges {
            edge_cache::Edges::Cached {
                group,
                stamp,
                complete,
            } => LayerEdges {
                group: Some(group),
                exact: false,
                stamp,
                ready: complete,
            },
            edge_cache::Edges::Later => plain(false),
            edge_cache::Edges::Exact if draw.uniforms.edge_info[0] < 1.0 => plain(true),
            edge_cache::Edges::Exact => {
                let exact = &self.sets.exact[usize::from(flat)];
                match exact.get() {
                    Some(_) => LayerEdges {
                        group: levels,
                        exact: true,
                        stamp: 0,
                        ready: true,
                    },
                    None => plain(exact.done()),
                }
            }
        }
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
    /// or `None` when the pass draws no lines or their pipelines are not
    /// ready. `lines`: the passes find the lines, and not only the heights
    /// and the cut heights.
    #[allow(clippy::too_many_arguments)]
    fn encode_edges(
        &mut self,
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        draw: &Draw,
        target: TargetId,
        size: [u32; 2],
        view: &View,
        source: &LayerEdges,
        lines: bool,
    ) -> Option<u32> {
        let Pass::Layer(layer) = draw.pass else {
            return None;
        };
        let radius = edges::radius(edges::max_half(&draw.uniforms.lines)).filter(|_| draw.lines)?;
        let (tiles, _) = self.layer_groups(draw)?;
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
        let pipelines = self.sets.edges[usize::from(flat)].get()?;
        let heights = match source.exact {
            true => &self.sets.exact[usize::from(flat)].get()?.heights,
            false => &pipelines.heights,
        };
        let groups = edges::Groups {
            uniforms: &uniforms,
            tiles: &tiles,
            levels: source.group.as_ref()?,
            pipelines,
            heights,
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
        let source = (source.exact, source.ready, source.stamp);
        (key, size, area.map(f32::to_bits), radius, lines, source).hash(&mut hasher);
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
    /// `edges` is for a layer pass. Returns false when the pass draws nothing
    /// because the GPU does not have its pipeline or its data yet.
    fn draw(
        &self,
        pass: &mut wgpu::RenderPass<'_>,
        draw: &Draw,
        target: TargetId,
        view: &View,
        screen: [u32; 2],
        edges: Option<&LayerEdges>,
    ) -> bool {
        let flat = !matches!(view, View::Globe);
        let Some(slot) = self.slots.get(&(target, draw.pass)) else {
            return false;
        };
        let layer = self.sets.layers[usize::from(flat)].get();
        let (Some(core), Some(layer)) = (self.sets.core.get(), layer) else {
            return false;
        };
        let blend = draw.uniforms.turn[2] >= 1.0;
        let kind = match draw.pass {
            Pass::Ground => Some(GROUND),
            Pass::Graticule => Some(GRATICULE),
            Pass::Rim => Some(RIM),
            Pass::Layer(_) | Pass::Image(_) | Pass::Tiles(_) | Pass::Extent => None,
        };
        // The flat view has no edge of a globe.
        if flat && kind == Some(RIM) {
            return true;
        }
        let mut pipeline = match kind {
            Some(RIM) => &core.plain[RIM],
            Some(kind) => &core.plain[kind + if flat { FLAT } else { 0 }],
            None => layer,
        };
        if let Pass::Layer(key) = draw.pass {
            let source = edges.and_then(|e| Some((e.exact, e.group.as_ref()?)));
            let (Some((tiles, _)), Some((exact, group))) = (self.layer_groups(draw), source) else {
                return false;
            };
            pass.set_bind_group(1, &tiles, &[]);
            pass.set_bind_group(2, group, &[]);
            pass.set_bind_group(3, self.edges.group((target, key)), &[]);
            let view = usize::from(flat);
            let found = match (blend, exact) {
                (false, false) => Some(layer),
                (false, true) => self.sets.exact[view].get().map(|exact| &exact.layer),
                (true, false) => self.blends.get().map(|blends| &blends[view]),
                (true, true) => self.exact_blends.get().map(|blends| &blends[view]),
            };
            let Some(found) = found else {
                return false;
            };
            pipeline = found;
        }
        if let Pass::Image(_) = draw.pass {
            let Some(image) = draw.image.and_then(|key| self.images.get(&key)) else {
                return false;
            };
            pass.set_bind_group(1, &image.bind_group, &[]);
            let Some(pipelines) = self.image_pipelines.get() else {
                return false;
            };
            pipeline = &pipelines[usize::from(flat) * 2 + usize::from(blend)];
        }
        if let Pass::Extent = draw.pass {
            let Some(extent) = &self.extent else {
                return false;
            };
            let Some(pipelines) = self.extent_pipelines.get() else {
                return false;
            };
            pass.set_bind_group(1, &extent.bind_group, &[]);
            pipeline = &pipelines[usize::from(flat)];
        }
        if let Pass::Tiles(id) = draw.pass {
            let Some((_, group)) = self.vtile_pages.get(&id) else {
                return false;
            };
            let Some(pipelines) = self.vtile_pipelines.get() else {
                return false;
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
        } else {
            return false;
        }
        true
    }
}

/// What a layer pass reads its band edges from.
struct LayerEdges {
    /// The group 2 of the pass. `None`: the GPU does not have it.
    group: Option<wgpu::BindGroup>,
    /// The pass calculates the edges from the texels.
    exact: bool,
    /// It changes when a missing tile of the cache arrives.
    stamp: u64,
    /// `false`: the edges of some places are missing until a later frame.
    ready: bool,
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
    device: &wgpu::Device,
    encoder: &'a mut wgpu::CommandEncoder,
    view: &wgpu::TextureView,
    load: wgpu::LoadOp<wgpu::Color>,
) -> wgpu::RenderPass<'a> {
    let time = vale_gpu_time::pass(device, "vector");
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
        timestamp_writes: time.as_ref().map(|t| t.render()),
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
    /// The opacity of the target on the screen, from 0 to 1.
    pub opacity: f32,
    /// A one-time copy of the target. A captured group does not paint on the
    /// screen.
    pub capture: Option<Arc<Capture>>,
    /// The target keeps its picture between frames. A frame draws again only
    /// the pixels that a change of the data covers, or the whole picture
    /// after a change of the passes or of the size. A group with a mask,
    /// vector shapes, a cover, holes, or a capture draws the whole picture
    /// in each frame.
    /// The passes also read the band edges from their cache. A cover reads
    /// them if the pass of its raster did.
    pub cache: bool,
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

/// The longest time that the target of a group with a cache stays after the
/// last frame that used it.
const KEPT_LIFE: Duration = Duration::from_secs(120);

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
    /// The layers below a pass that blends. Only a group with such a pass
    /// has it.
    below: Option<(wgpu::Texture, wgpu::TextureView)>,
    /// The picture that the target keeps, for a group with a cache.
    kept: Option<Kept>,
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
    /// True when the passes of the view draw in `frame`.
    fn view_drawn(&mut self, frame: &Arc<Frame>, flat: bool) -> bool {
        if !std::ptr::eq(self.drawn_frame.as_ptr(), Arc::as_ptr(frame)) {
            self.drawn = [None; 2];
            self.drawn_frame = Arc::downgrade(frame);
        }
        let sets = &self.sets;
        let draws = || !frame.link.compiles.held_by_test() && sets.ready(flat);
        *self.drawn[usize::from(flat)].get_or_insert_with(draws)
    }

    /// Waits for the pipelines of a group with a capture, which gets no
    /// second frame. False: a compile failed.
    fn wait_for_capture(&self, group: &Group) -> bool {
        let flat = group.mesh.is_some();
        self.sets.begin(flat);
        if group
            .draws
            .iter()
            .chain(&group.cover)
            .any(|draw| draw.lines)
        {
            self.sets.edges[usize::from(flat)].wait();
        }
        let bands = |draw: &&Draw| draw.uniforms.edge_info[0] >= 1.0;
        if group.draws.iter().chain(&group.cover).any(|d| bands(&d)) {
            self.sets.exact[usize::from(flat)].wait();
        }
        let blend = |draw: &&Draw| draw.uniforms.turn[2] >= 1.0;
        if group.draws.iter().any(|d| blend(&d) && bands(&d)) {
            self.exact_blends.wait();
        }
        if group.cover.iter().any(|d| bands(&d)) {
            self.exact_covers.wait();
        }
        let layer = self.sets.layers[usize::from(flat)].wait();
        self.sets.core.wait().is_some() && layer.is_some()
    }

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
        self.damage(Damage::All);
    }

    /// The view of a pass that draws `flat`.
    fn view_of(&self, flat: Option<&FlatMesh>) -> View {
        match flat {
            None => View::Globe,
            Some(mesh) => View::Flat(self.mesh_of(mesh.spec).cloned()),
        }
    }

    /// Keeps a target of `size` pixels for the group `id`. `below`: the
    /// group has a pass that blends.
    fn ensure_offscreen(
        &mut self,
        device: &wgpu::Device,
        id: TargetId,
        size: [u32; 2],
        below: bool,
    ) {
        let now = Instant::now();
        // A target that keeps a picture waits longer, because the app draws
        // no frame while nothing changes.
        self.targets.retain(|key, t| {
            let life = if t.kept.is_some() {
                KEPT_LIFE
            } else {
                TARGET_LIFE
            };
            *key == id || now.duration_since(t.used) < life
        });
        if let Some(target) = self.targets.get_mut(&id)
            && target.size == size
            && target.format == self.format
            && target.below.is_some() == below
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
        let layers = texture("group layers");
        let below = below.then(|| {
            let texture = texture("group below");
            let view = texture.create_view(&Default::default());
            (texture, view)
        });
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
            layers,
            below,
            kept: None,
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

    /// Makes the cache of the band edges ready for a layer pass.
    fn cache_edges(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        draw: &Draw,
        mesh: Option<&FlatMesh>,
    ) -> edge_cache::Edges {
        let (Pass::Layer(layer), Some(map)) = (draw.pass, draw.source) else {
            return edge_cache::Edges::Exact;
        };
        let Some((tiles, levels)) = self.layer_groups(draw) else {
            return edge_cache::Edges::Exact;
        };
        let pyramid = match map.kind {
            MapKind::Detail { .. } => self.no_levels.as_ref(),
            _ => self.pyramids.get(&map),
        };
        let Some(pyramid) = pyramid else {
            return edge_cache::Edges::Exact;
        };
        // A layer with no edges does not start the compile.
        let edges = draw.uniforms.edge_info[0] >= 1.0;
        let pipelines = if edges { self.sets.cache.get() } else { None };
        // Until the cache has the tiles, a view reads the texels only if the
        // large shader for them is ready.
        let exact = self.sets.exact[usize::from(mesh.is_some())].done();
        if edges && !exact && !self.sets.cache.done() {
            return edge_cache::Edges::Later;
        }
        let look = edge_look(draw, map);
        let source = edge_cache::Source {
            tiles: &tiles,
            levels: &levels,
            view: pyramid.view(),
        };
        let wait = compile::waits() && !self.edge_cache.options.live;
        self.edge_cache.prepare(
            device,
            queue,
            pipelines,
            layer,
            map,
            &look,
            mesh,
            &source,
            &self._poller.busy,
            wait,
            exact,
        )
    }

    /// What the cover of a raster mask reads its band edges from. If the
    /// layer pass of the raster read the cache before in this frame, the
    /// cover reads it too, so that it has the coast of the colors.
    fn cover_edges(&self, cover: &Draw, mesh: Option<&FlatMesh>, live: bool) -> LayerEdges {
        let shared = match (cover.pass, cover.source) {
            (Pass::Layer(layer), Some(map)) if live => {
                (self.edge_cache).shared(layer, map, &edge_look(cover, map), mesh)
            }
            _ => None,
        };
        let edges = shared.unwrap_or(edge_cache::Edges::Exact);
        self.layer_edges(cover, mesh.is_some(), edges)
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
        let blends = group.draws.iter().any(|draw| draw.uniforms.turn[2] >= 1.0);
        self.ensure_offscreen(device, group.target, size, blends);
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
            group.opacity,
        ];
        queue.write_buffer(&target.place, 0, bytemuck::bytes_of(&place));
        let draws: Vec<Draw> = (group.draws.iter())
            .map(|draw| {
                let mut draw = *draw;
                draw.uniforms.screen = [size[0] as f32, size[1] as f32, 0.0, 0.0];
                draw
            })
            .collect();
        let kept = group.cache
            && group.mask.is_none()
            && group.vector.is_none()
            && group.cover.is_none()
            && group.holes.is_none()
            && group.capture.is_none();
        // A picture with no lines, because their pipelines are not ready, has
        // another key than the picture with the lines.
        let no_lines = kept
            && draws.iter().any(|draw| draw.lines)
            && self.sets.edges[usize::from(group.mesh.is_some())]
                .get()
                .is_none();
        let edges: Vec<LayerEdges> = (draws.iter())
            .map(|draw| {
                let edges = match kept {
                    true => self.cache_edges(device, queue, draw, group.mesh.as_deref()),
                    false => edge_cache::Edges::Exact,
                };
                self.layer_edges(draw, group.mesh.is_some(), edges)
            })
            .collect();
        let target = &self.targets[&group.target];
        // A picture with missing edges does not stay.
        let layer = |draw: &Draw| matches!(draw.pass, Pass::Layer(_));
        let complete = (draws.iter().zip(&edges)).all(|(draw, edges)| edges.ready || !layer(draw));
        self.edge_cache.pending |= !complete;
        let key = kept.then(|| kept_key(group, &draws, &edges, size, self.format, no_lines));
        let redraw = match key {
            Some(key) => self.redraw(target.kept, key, &draws, group.mesh.as_deref(), size),
            None => Redraw::Whole,
        };
        let part = match redraw {
            Redraw::None => {
                self.kept_stats.skipped += 1;
                KEPT_SKIPPED.fetch_add(1, Ordering::Relaxed);
                return None;
            }
            Redraw::Rect(rect) => {
                self.kept_stats.partial += 1;
                KEPT_PARTIAL.fetch_add(1, Ordering::Relaxed);
                self.kept_stats.last_rect = Some(rect);
                Some(rect)
            }
            Redraw::Whole => {
                if kept {
                    self.kept_stats.full += 1;
                    KEPT_FULL.fetch_add(1, Ordering::Relaxed);
                    self.kept_stats.last_rect = Some([0, 0, size[0], size[1]]);
                }
                None
            }
        };
        let layers = target.layers_view.clone();
        let backdrop = (target.below.as_ref()).map(|(_, view)| (target.number, view.clone()));
        let copy = (target.layers.clone(), target.below.clone());
        let cover_texture = target.cover.as_ref().map(|(texture, _)| texture.clone());
        let format = target.format;
        // The pixels that the passes draw: the rectangle of a part, or all.
        let [x0, y0, x1, y1] = part.unwrap_or([0, 0, size[0], size[1]]);
        let scissor = |pass: &mut wgpu::RenderPass<'_>| {
            if part.is_some() {
                pass.set_scissor_rect(x0, y0, x1 - x0, y1 - y0);
            }
        };
        // A group with no pass leaves an empty target. The clear of a load
        // op takes no scissor, so a part is cleared by a pass.
        let mut drew_all = true;
        let load = match part {
            Some(_) => wgpu::LoadOp::Load,
            None => wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
        };
        let time = vale_gpu_time::pass(device, "group clear");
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
            timestamp_writes: time.as_ref().map(|t| t.render()),
            ..Default::default()
        });
        if part.is_some() {
            let core = self.sets.core.get();
            let core = core.expect("the caller waits for the core");
            scissor(&mut pass);
            pass.set_pipeline(&core.clear);
            pass.draw(0..3, 0..1);
        }
        drop(pass);
        let load = wgpu::LoadOp::Load;
        // A masked group draws nothing until the passes of the masks are
        // ready.
        let masked = group.vector.is_some() || group.cover.is_some() || group.holes.is_some();
        if masked && self.masks.get().is_none() {
            return None;
        }
        let view_name = if group.mesh.is_some() {
            "flat"
        } else {
            "globe"
        };
        for (mut draw, edges) in draws.into_iter().zip(edges) {
            let blend = draw.uniforms.turn[2] >= 1.0;
            let below = || backdrop.clone().filter(|_| blend);
            // A write to the queue lands before the passes of the frame, so
            // the passes of the lines and the layer pass read the second
            // write, with the radius.
            self.write(device, queue, &draw, group.target, below());
            let radius = self.encode_edges(
                device,
                encoder,
                &draw,
                group.target,
                size,
                &view,
                &edges,
                true,
            );
            if let Some(radius) = radius {
                draw.uniforms.edges = [1.0, radius as f32, 0.0, 0.0];
                self.write(device, queue, &draw, group.target, below());
            }
            if let (true, Some((below, _))) = (blend, &copy.1) {
                let origin = wgpu::Origin3d { x: x0, y: y0, z: 0 };
                let at = |texture| wgpu::TexelCopyTextureInfo {
                    texture,
                    mip_level: 0,
                    origin,
                    aspect: wgpu::TextureAspect::All,
                };
                let extent = wgpu::Extent3d {
                    width: x1 - x0,
                    height: y1 - y0,
                    depth_or_array_layers: 1,
                };
                encoder.copy_texture_to_texture(at(&copy.0), at(below), extent);
            }
            let name = match (kept, part) {
                (false, _) => "group".to_owned(),
                (true, None) => format!("{view_name} {}", draw_name(&draw)),
                (true, Some(_)) => format!("{view_name} {} part", draw_name(&draw)),
            };
            let time = vale_gpu_time::pass(device, &name);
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
                timestamp_writes: time.as_ref().map(|t| t.render()),
                ..Default::default()
            });
            scissor(&mut pass);
            let drew = self.draw(&mut pass, &draw, group.target, &view, size, Some(&edges));
            if !drew {
                GROUP_MISSES.fetch_add(1, Ordering::Relaxed);
            }
            drew_all &= drew;
        }
        if let Some(target) = self.targets.get_mut(&group.target) {
            // A pass that did not draw, for example while its pipeline
            // compiles, makes the next frame draw the whole picture.
            target.kept = key.filter(|_| drew_all && complete).map(|key| Kept {
                key,
                seq: self.damage_seq,
            });
        }
        if let Some(shapes) = &group.vector {
            self.draw_vector(device, encoder, &layers, size, shapes, false);
        }
        if let Some(holes) = &group.holes {
            let cover = target_cover(&self.targets, group.target);
            if let Some(cover) = cover {
                // The cover is 1 outside the holes.
                drop(vector_pass(
                    device,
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
            // A map frame has the exact edges.
            let edges = self.cover_edges(cover, group.mesh.as_deref(), group.cache);
            self.render_cover(
                device,
                queue,
                encoder,
                cover,
                &edges,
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
            let extent = wgpu::Extent3d {
                width: size[0],
                height: size[1],
                depth_or_array_layers: 1,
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
                let mut pass = vector_pass(device, encoder, layers, wgpu::LoadOp::Load);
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
            let mut pass = vector_pass(device, encoder, scratch, clear);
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
            let mut pass = vector_pass(device, encoder, layers, wgpu::LoadOp::Load);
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
        edges: &LayerEdges,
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
        if let Some(radius) =
            self.encode_edges(device, encoder, &draw, target, size, view, edges, false)
        {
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
        self.draw_cover(
            device,
            encoder,
            &draw,
            edges,
            target,
            size,
            view,
            into,
            raw.is_some(),
        );
        let (Some(_), Some(o)) = (
            &raw,
            self.targets
                .get(&target)
                .and_then(|t| t.cover_offset.as_ref()),
        ) else {
            return;
        };
        for (i, into) in [&o.rows, &out].into_iter().enumerate() {
            let time = vale_gpu_time::pass(device, "cover offset");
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
                timestamp_writes: time.as_ref().map(|t| t.render()),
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
        device: &wgpu::Device,
        encoder: &mut wgpu::CommandEncoder,
        draw: &Draw,
        edges: &LayerEdges,
        target: TargetId,
        size: [u32; 2],
        view: &View,
        out: &wgpu::TextureView,
        raw: bool,
    ) {
        let raw = usize::from(raw);
        let time = vale_gpu_time::pass(device, "range cover");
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
            timestamp_writes: time.as_ref().map(|t| t.render()),
            ..Default::default()
        });
        let Pass::Layer(layer) = draw.pass else {
            return;
        };
        let Some(masks) = self.masks.get() else {
            return;
        };
        let (Some((tiles, _)), Some(levels)) = (self.layer_groups(draw), &edges.group) else {
            return;
        };
        let covers = match edges.exact {
            true => self.exact_covers.get(),
            false => Some(&masks.cover),
        };
        let Some(covers) = covers else {
            return;
        };
        let Some(slot) = self.slots.get(&(target, draw.pass)) else {
            return;
        };
        pass.set_bind_group(0, &slot.bind_group, &[]);
        pass.set_bind_group(1, &tiles, &[]);
        pass.set_bind_group(2, levels, &[]);
        pass.set_bind_group(3, self.edges.group((target, layer)), &[]);
        match view {
            View::Globe => {
                pass.set_pipeline(&covers[2 * raw]);
                pass.draw(0..3, 0..1);
            }
            View::Flat(Some(mesh)) => {
                pass.set_pipeline(&covers[2 * raw + 1]);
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
            COMPOSITE_MISSES.fetch_add(1, Ordering::Relaxed);
            return;
        };
        let Some(core) = self.sets.core.get() else {
            COMPOSITE_MISSES.fetch_add(1, Ordering::Relaxed);
            return;
        };
        pass.set_viewport(0.0, 0.0, screen[0] as f32, screen[1] as f32, 0.0, 1.0);
        pass.set_pipeline(&core.composite);
        pass.set_bind_group(0, bind, &[]);
        pass.draw(0..4, 0..1);
    }

    /// Adds a change of the data to the log.
    fn damage(&mut self, damage: Damage) {
        self.damage_seq += 1;
        self.damage.push_back((self.damage_seq, damage));
        if self.damage.len() > DAMAGE_LOG
            && let Some((seq, _)) = self.damage.pop_front()
        {
            self.damage_trimmed = seq;
        }
    }

    /// What a group with a cache draws: nothing, the pixels of the changes
    /// since its picture, or the whole picture. `mesh` is the mesh of the
    /// flat view, or `None` for the globe. `kept` is its picture,
    /// `key` the key of its passes in this frame, and `size` the size of
    /// its target.
    fn redraw(
        &self,
        kept: Option<Kept>,
        key: u64,
        draws: &[Draw],
        mesh: Option<&FlatMesh>,
        size: [u32; 2],
    ) -> Redraw {
        let Some(kept) = kept.filter(|kept| kept.key == key) else {
            return Redraw::Whole;
        };
        if kept.seq < self.damage_trimmed {
            return Redraw::Whole;
        }
        let mut out: Option<[u32; 4]> = None;
        let mut add = |rect: [u32; 4]| {
            if rect[0] < rect[2] && rect[1] < rect[3] {
                out = Some(out.map_or(rect, |o| {
                    [
                        o[0].min(rect[0]),
                        o[1].min(rect[1]),
                        o[2].max(rect[2]),
                        o[3].max(rect[3]),
                    ]
                }));
            }
        };
        // The changed texels of each face of each source, for the flat view.
        let mut changed: Vec<(MapKey, u32, TexelRect)> = Vec::new();
        let news = self
            .damage
            .iter()
            .rev()
            .take_while(|(seq, _)| *seq > kept.seq);
        for (_, damage) in news {
            let map = match damage {
                Damage::All => return Redraw::Whole,
                Damage::Tiles => {
                    if draws.iter().any(|draw| matches!(draw.pass, Pass::Tiles(_))) {
                        return Redraw::Whole;
                    }
                    continue;
                }
                Damage::Map(map) | Damage::Texels(map, ..) => *map,
            };
            for draw in draws.iter().filter(|draw| draw.source == Some(map)) {
                let Damage::Texels(_, face, texels) = *damage else {
                    return Redraw::Whole;
                };
                if mesh.is_some() {
                    match changed.iter_mut().find(|c| (c.0, c.1) == (map, face)) {
                        Some((_, _, all)) => *all = all.union(texels),
                        None => changed.push((map, face, texels)),
                    }
                    continue;
                }
                let Some(rect) = damage_rect(draw, face, texels, size) else {
                    return Redraw::Whole;
                };
                add(rect);
            }
        }
        if let Some(mesh) = mesh {
            for (map, face, texels) in changed {
                for draw in draws.iter().filter(|draw| draw.source == Some(map)) {
                    add(flat_damage_rect(draw, mesh, face, texels, size));
                }
            }
        }
        out.map_or(Redraw::None, Redraw::Rect)
    }
}

/// The key of the picture of a group with a cache: its passes with their
/// uniforms and the source of their band edges, its place and mesh, and the
/// size and the format of its target. `draws` have the size of the target in
/// their uniforms. `no_lines`: the passes draw without their lines.
fn kept_key(
    group: &Group,
    draws: &[Draw],
    edges: &[LayerEdges],
    size: [u32; 2],
    format: wgpu::TextureFormat,
    no_lines: bool,
) -> u64 {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    for edges in edges {
        edges.exact.hash(&mut hasher);
    }
    for draw in draws {
        let flags = (draw.pass, draw.source, draw.image, draw.rivers, draw.lines);
        (flags, draw.clip.map(f32::to_bits)).hash(&mut hasher);
        bytemuck::bytes_of(&draw.uniforms).hash(&mut hasher);
    }
    let mesh = group.mesh.as_ref().map(|mesh| format!("{:?}", mesh.spec));
    (group.place, mesh, size, format, no_lines).hash(&mut hasher);
    hasher.finish()
}

/// The pixels that a change of texels of level 0 of one face of the source
/// of a layer pass on the globe can change, from the left and the top to
/// the right and the bottom, on a target of `size` pixels. The rectangle
/// can be empty. `None`: the whole picture.
///
/// The margin covers the B-spline of the level that the pass reads, with
/// the blend to the next level, and the search of the lines of the stops.
fn damage_rect(draw: &Draw, face: u32, texels: TexelRect, size: [u32; 2]) -> Option<[u32; 4]> {
    let u = &draw.uniforms;
    let n = f64::from(
        draw.source
            .map_or(u.params[0] as u32, |key| key.face_size)
            .max(1),
    );
    let [gx, gy, r, _] = u.globe.map(f64::from);
    let rot = u.rot.map(|row| [row[0], row[1], row[2]].map(f64::from));
    // The place of a point of the face, in texels of level 0, in the view:
    // x to the right, y up, and z toward the eye.
    let view = |x: f64, y: f64| {
        let flat = |t: f64| vale_terrain::unwarp((2.0 * t / n - 1.0).clamp(-1.9, 1.9));
        let d = vale_terrain::face_dir(face as usize, flat(x), flat(y));
        rot.map(|row| row[0] * d[0] + row[1] * d[1] + row[2] * d[2])
    };
    // Points on the edge of a rectangle of texels.
    const STEPS: usize = 64;
    let edge = |x0: f64, y0: f64, x1: f64, y1: f64| {
        (0..STEPS).flat_map(move |i| {
            let t = i as f64 / STEPS as f64;
            [
                (x0 + (x1 - x0) * t, y0),
                (x1, y0 + (y1 - y0) * t),
                (x1 - (x1 - x0) * t, y1),
                (x0, y1 - (y1 - y0) * t),
            ]
        })
    };
    let disk = [gx - r - 2.0, gy - r - 2.0, gx + r + 2.0, gy + r + 2.0];
    let clamp = |b: [f64; 4]| {
        let x0 = b[0].max(f64::from(draw.clip[0])).max(0.0);
        let y0 = b[1].max(f64::from(draw.clip[1])).max(0.0);
        let x1 = b[2].min(f64::from(draw.clip[2])).min(f64::from(size[0]));
        let y1 = b[3].min(f64::from(draw.clip[3])).min(f64::from(size[1]));
        let pixel = |v: f64, floor: bool| {
            let v = if floor { v.floor() } else { v.ceil() };
            v.max(0.0) as u32
        };
        [
            pixel(x0, true),
            pixel(y0, true),
            pixel(x1, false),
            pixel(y1, false),
        ]
    };
    let (x0, y0) = (texels.x0 as f64, texels.y0 as f64);
    let (x1, y1) = (texels.x1 as f64, texels.y1 as f64);
    // Near the limb, the pixels are long and the levels are coarse.
    const LIMB: f64 = 0.2;
    let near = edge(x0, y0, x1, y1).map(|(x, y)| view(x, y)[2]);
    let z = near.fold(f64::INFINITY, f64::min);
    if z < LIMB {
        return Some(clamp(disk));
    }
    // The coarsest level that a pixel there reads, as in `shown` and
    // `hillshade` of `globe.wgsl`, and the next level of a blend.
    let pixel = 1.0 / (r * z);
    let fine = (pixel * n / std::f64::consts::FRAC_PI_2).log2();
    let level = (fine.max(f64::from(u.detail[0])).max(f64::from(u.detail[2])))
        .ceil()
        .clamp(0.0, 30.0)
        + 1.0;
    // Each pixel reads up to 8 by 8 texels of its level around its place.
    let margin = 5.0 * level.exp2();
    let (x0, y0, x1, y1) = (x0 - margin, y0 - margin, x1 + margin, y1 + margin);
    let side = (x1 - x0).max(y1 - y0);
    if side > n {
        return Some(clamp(disk));
    }
    let mut b = [
        f64::INFINITY,
        f64::INFINITY,
        f64::NEG_INFINITY,
        f64::NEG_INFINITY,
    ];
    let mut z = 1.0_f64;
    for (x, y) in edge(x0, y0, x1, y1) {
        let v = view(x, y);
        if v[2] < LIMB {
            return Some(clamp(disk));
        }
        z = z.min(v[2]);
        let p = [gx + v[0] * r, gy - v[1] * r];
        b = [
            b[0].min(p[0]),
            b[1].min(p[1]),
            b[2].max(p[0]),
            b[3].max(p[1]),
        ];
    }
    // The edge of the rectangle bends away from the line between two of
    // the points by at most about this distance in pixels.
    let step = side / n * std::f64::consts::FRAC_PI_2 / STEPS as f64;
    let bend = r * step * step / (8.0 * z * z);
    // The lines of the stops, and the pixels of the soft edges and of the
    // rounding.
    let pad = f64::from(line_reach(draw)) + bend.ceil() + 4.0;
    Some(clamp([b[0] - pad, b[1] - pad, b[2] + pad, b[3] + pad]))
}

/// `damage_rect` for a layer pass on the mesh of the flat view.
fn flat_damage_rect(
    draw: &Draw,
    mesh: &FlatMesh,
    face: u32,
    texels: TexelRect,
    size: [u32; 2],
) -> [u32; 4] {
    let u = &draw.uniforms;
    let n = (draw.source).map_or(u.params[0] as u32, |key| key.face_size);
    let clip = draw.clip.map(f64::from);
    let (w, h) = (f64::from(size[0]), f64::from(size[1]));
    let clip = [
        clip[0].max(0.0),
        clip[1].max(0.0),
        clip[2].min(w),
        clip[3].min(h),
    ];
    // A pixel past the clip can hold the nearest place of a line.
    let pad = f64::from(line_reach(draw)) + 4.0;
    let look = flat_change::Look {
        map: Placed::new(u),
        clip: [clip[0] - pad, clip[1] - pad, clip[2] + pad, clip[3] + pad],
        face_size: f64::from(n.max(1)),
        level: f64::from(u.detail[0].max(u.detail[2])),
    };
    let b = flat_change::pixels(mesh, &look, face as usize, texels);
    if b[0] > b[2] {
        return [0; 4];
    }
    [
        (b[0] - pad).max(clip[0]).floor() as u32,
        (b[1] - pad).max(clip[1]).floor() as u32,
        (b[2] + pad).min(clip[2]).ceil() as u32,
        (b[3] + pad).min(clip[3]).ceil() as u32,
    ]
}

/// The pixels around a pixel that the search of the lines of the stops reads,
/// with a block of its passes.
fn line_reach(draw: &Draw) -> u32 {
    (draw.lines)
        .then(|| edges::radius(edges::max_half(&draw.uniforms.lines)))
        .flatten()
        .map_or(0, |radius| radius + 8)
}

/// The most meshes of projections on the GPU.
const MESHES: usize = 8;

/// The plan of a line of an ocean ridge, range, hotspot track, or trench
/// stroke.
#[derive(Clone)]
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
#[derive(Clone)]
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
#[derive(Clone)]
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
    /// Writes the water of the rivers into a slot, for the picture.
    Water(usize, Arc<WaterWindow>),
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
            Op::Water(..) => "water",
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

    pub(crate) fn token(self: &Arc<Busy>) -> Token {
        *self.count.lock().expect("no panic holds the lock") += 1;
        self.wake.notify_all();
        Token(self.clone())
    }
}

/// One result that the GPU has not given yet. A callback of wgpu holds it.
pub(crate) struct Token(Arc<Busy>);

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
    /// A copy of each change of the full heightmap, while a recording runs.
    record: Arc<Mutex<Option<Vec<Op>>>>,
    /// The tiles of the image copies that wait for the GPU.
    images: Arc<Mutex<Vec<ImageUpload>>>,
    /// The tiles of the vector layers and the changes of their page tables
    /// that wait for the GPU.
    vtiles: Arc<Mutex<(Vec<VTileUpload>, Vec<VTilePage>)>>,
    events: mpsc::Sender<Event>,
    pub busy: Arc<Busy>,
    compiles: Compiles,
    /// The pipelines of the renderer, for `captures_ready`.
    sets: Arc<Mutex<Weak<Sets>>>,
    /// The memory of the reduced copies on the GPU, with the epoch of the
    /// frame that the GPU prepared last.
    copy_bytes: Arc<Mutex<(u64, u64, u64)>>,
    /// The cache of the band edges needs one more frame.
    edges: Arc<AtomicBool>,
    /// True after a command buffer with a readback did not run on the GPU.
    failed: Arc<AtomicBool>,
    /// The last number of a submit with a readback.
    submits: Arc<AtomicU64>,
    /// A test sets it, and the next submit with a readback does not copy
    /// its number.
    fail_next: Arc<AtomicBool>,
}

impl Link {
    pub fn new() -> (Link, mpsc::Receiver<Event>) {
        let (events, receiver) = mpsc::channel();
        let link = Link {
            ops: Arc::default(),
            record: Arc::default(),
            images: Arc::default(),
            vtiles: Arc::default(),
            events,
            busy: Arc::default(),
            compiles: Compiles::default(),
            sets: Arc::default(),
            copy_bytes: Arc::default(),
            edges: Arc::default(),
            failed: Arc::default(),
            submits: Arc::default(),
            fail_next: Arc::default(),
        };
        (link, receiver)
    }

    /// True after a command buffer failed on the GPU. After a failure, iOS
    /// ignores each later command buffer, and a readback gives texels that
    /// the GPU did not write.
    pub fn gpu_failed(&self) -> bool {
        self.failed.load(Ordering::SeqCst)
    }

    fn edges_pending(&self, pending: bool) {
        self.edges.store(pending, Ordering::Relaxed);
    }

    /// True if the last frame did not have all band edges that it needs, or
    /// if it can give memory free. The next frame continues the work.
    pub fn take_edges_pending(&self) -> bool {
        self.edges.swap(false, Ordering::Relaxed)
    }

    /// Makes the next command buffer with a readback act as if it failed on
    /// the GPU.
    pub fn fail_gpu_for_test(&self) {
        self.fail_next.store(true, Ordering::SeqCst);
    }

    /// True when the next frame of the globe takes the changes from the
    /// queue. Before the core pipelines are ready, the changes stay in it.
    pub fn takes_changes(&self) -> bool {
        if self.compiles.held_by_test() {
            return false;
        }
        let sets = self.sets.lock().expect("no panic holds the lock").upgrade();
        sets.is_none_or(|sets| sets.core.get().is_some())
    }

    /// The state of the shaders that the view of the last frame needs: the
    /// globe, or the flat view and the pages.
    pub fn view_state(&self) -> CompileState {
        self.compiles.view_state()
    }

    /// The state of the shaders of a brush mode. The wait starts at the
    /// first request of the mode.
    pub fn brush_state(&self, mode: Mode) -> CompileState {
        self.compiles.brush_state(mode)
    }

    /// Compiles the shaders of a brush mode next, if they are not ready.
    pub fn request_brush(&self, mode: Mode) {
        self.compiles.request(mode);
    }

    /// Sets a function that asks for a new frame. It runs on a worker thread
    /// after a compile that a frame can wait for.
    pub fn set_wake(&self, wake: Box<dyn Fn() + Send + Sync>) {
        self.compiles.set_wake(wake);
    }

    /// Sets the state of the view. If the state is not `Ready`, the view
    /// draws nothing, and no capture is ready.
    pub fn set_view_state_for_test(&self, state: Option<CompileState>) {
        self.compiles.set_view_for_test(state);
    }

    pub fn set_brush_state_for_test(&self, state: Option<CompileState>) {
        self.compiles.set_brush_for_test(state);
    }

    /// True when a group with a capture and a flat mesh does not wait for a
    /// compile. It starts the compiles that such a group needs. Ask it
    /// before you make a capture, because `prepare` runs a capture one time
    /// and waits for its shaders.
    pub fn captures_ready(&self) -> bool {
        if self.compiles.held_by_test() {
            return false;
        }
        if compile::waits() {
            return true;
        }
        let sets = self.sets.lock().expect("no panic holds the lock").upgrade();
        sets.is_none_or(|sets| {
            sets.begin(true);
            sets.edges[1].begin();
            sets.exact[1].begin();
            let ready = [
                sets.core.done(),
                sets.layers[1].done(),
                sets.edges[1].done(),
            ];
            ready.iter().all(|done| *done) && sets.exact[1].done()
        })
    }

    /// Takes the pipelines of a new renderer, and starts the queue of the
    /// compiles that come after those of the view `flat`. `None`: each frame
    /// waits for its pipelines, so there is no queue.
    fn attach(
        &self,
        device: &wgpu::Device,
        views: Arc<Views>,
        sets: &Arc<Sets>,
        stamps: &StampPipelines,
        flat: bool,
    ) -> Option<Arc<Queue>> {
        *self.sets.lock().expect("no panic holds the lock") = Arc::downgrade(sets);
        if compile::waits() {
            self.compiles.attach(views, None);
            return None;
        }
        let [shown, other] = [usize::from(flat), usize::from(!flat)];
        // A compile of OpenGL holds the context, and the frames wait for it.
        let only_requests = device.adapter_info().backend == wgpu::Backend::Gl;
        let later = [
            CACHE_SET,
            EDGE_SETS[shown],
            LAYER_SETS[other],
            EXACT_SETS[shown],
            EDGE_SETS[other],
            EXACT_SETS[other],
        ];
        let later = if only_requests { &[][..] } else { &later[..] };
        let first = [CORE_SET, LAYER_SETS[shown]];
        let queue = Arc::new(Queue::new(&first, later, only_requests));
        self.compiles.attach(views, Some(queue.clone()));
        let (ends, compiles) = (queue.clone(), self.compiles.clone());
        sets.on_end(move |set| {
            ends.set_ended(set);
            compiles.wake();
        });
        let mut worker = Background {
            sets: sets.clone(),
            stamps: stamps.clone(),
            compiles: self.compiles.clone(),
        };
        let run = queue.clone();
        std::thread::Builder::new()
            .name("vale-brushes".to_string())
            .spawn(move || run.run(&mut worker))
            .expect("the system can start a thread");
        Some(queue)
    }

    /// Starts a recording of the changes of the full heightmap. It drops
    /// the changes of the last recording.
    pub fn start_recording(&self) {
        *self.record.lock().expect("no panic holds the lock") = Some(Vec::new());
    }

    /// Ends the recording, and returns its changes in the order of the queue.
    pub fn take_recording(&self) -> Vec<Op> {
        let record = self.record.lock().expect("no panic holds the lock").take();
        record.unwrap_or_default()
    }

    pub fn push(&self, map: MapKey, op: Op) {
        if map.kind == MapKind::Full {
            let mut record = self.record.lock().expect("no panic holds the lock");
            if let Some(record) = record.as_mut() {
                record.push(op.clone());
            }
        }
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
    /// The layers that draw from tiles.
    pub tile_layers: Vec<TileLayer>,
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
}

/// The texels of the readbacks of one submit, which wait for the check of
/// the submit.
#[derive(Default)]
struct Gate {
    /// True if the command buffer ran, once the check is mapped.
    valid: Option<bool>,
    waiting: Vec<Event>,
}

impl Gate {
    fn pass(&mut self, event: Event, events: &mpsc::Sender<Event>) {
        match self.valid {
            Some(true) => drop(events.send(event)),
            Some(false) => {}
            None => self.waiting.push(event),
        }
    }

    fn open(&mut self, valid: bool, events: &mpsc::Sender<Event>) {
        self.valid = Some(valid);
        for event in self.waiting.drain(..) {
            if valid {
                let _ = events.send(event);
            }
        }
    }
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
        let Some(mut encoder) = self.encoder.take() else {
            return;
        };
        let check = (!self.readbacks.is_empty()).then(|| self.check(&mut encoder));
        tracing::info_span!("gpu.submit").in_scope(|| self.queue.submit([encoder.finish()]));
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
                drop(token);
            });
        }
        let Some(check) = check else {
            return;
        };
        let gate = Arc::new(Mutex::new(Gate::default()));
        for (stroke, face, rect, readback) in self.readbacks.drain(..) {
            let (events, token) = (self.link.events.clone(), self.link.busy.token());
            let gate = gate.clone();
            readback.map(move |data| {
                let event = Event::Texels {
                    stroke,
                    face,
                    rect,
                    data,
                };
                gate.lock()
                    .expect("no panic holds the lock")
                    .pass(event, &events);
                drop(token);
            });
        }
        let (events, token) = (self.link.events.clone(), self.link.busy.token());
        let failed = self.link.failed.clone();
        let (buffer, number) = check;
        let mapped = buffer.clone();
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            let arrived = result.is_ok()
                && mapped
                    .get_mapped_range(..)
                    .is_ok_and(|bytes| bytes[..] == number.to_le_bytes());
            if !arrived {
                failed.store(true, Ordering::SeqCst);
            }
            let valid = arrived && !failed.load(Ordering::SeqCst);
            gate.lock()
                .expect("no panic holds the lock")
                .open(valid, &events);
            drop(token);
        });
    }

    /// Copies a new number to a mapped buffer at the end of `encoder`, and
    /// gives the buffer and the number. Metal can count a failed command
    /// buffer as done, and its readbacks then give bytes that the GPU did
    /// not write. The number arrives only if the command buffer ran.
    fn check(&self, encoder: &mut wgpu::CommandEncoder) -> (wgpu::Buffer, u64) {
        use wgpu::util::DeviceExt;
        let number = self.link.submits.fetch_add(1, Ordering::SeqCst) + 1;
        let source = self
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("readback number"),
                contents: &number.to_le_bytes(),
                usage: wgpu::BufferUsages::COPY_SRC,
            });
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("readback check"),
            size: 8,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        if !self.link.fail_next.swap(false, Ordering::SeqCst) {
            encoder.copy_buffer_to_buffer(&source, 0, &buffer, 0, 8);
        }
        (buffer, number)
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
            } => {
                // The pass reads the ground that the writes give. A write
                // runs before the commands of the next submit, so the
                // commands before it go first, and a submit holds one plan.
                self.submit();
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
            Op::LayerChannels(_)
            | Op::Water(..)
            | Op::UploadLevel { .. }
            | Op::ReleaseTile { .. } => {}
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

/// Gives each change of the data that `op` makes on the heightmap `map`.
fn op_damage(map: MapKey, op: &Op, mut damage: impl FnMut(Damage)) {
    let mut rects = |rects: &[Option<TexelRect>; FACES]| {
        for (face, rect) in rects.iter().enumerate() {
            if let Some(rect) = rect {
                damage(Damage::Texels(map, face as u32, *rect));
            }
        }
    };
    match op {
        Op::Reset(_) | Op::ReleaseTile { .. } | Op::Channels(_) | Op::Window(_) => {
            damage(Damage::Map(map))
        }
        Op::Upload { face, rect, .. } => damage(Damage::Texels(map, *face, *rect)),
        Op::UploadLevel {
            level, face, rect, ..
        } => {
            let scale = |v: usize| v << level;
            let rect = TexelRect {
                x0: scale(rect.x0),
                y0: scale(rect.y0),
                x1: scale(rect.x1),
                y1: scale(rect.y1),
            };
            damage(Damage::Texels(map, *face, rect));
        }
        Op::Stamp { plan, .. } => rects(&plan.rects),
        Op::Sea { plan, .. } => rects(plan.rects()),
        Op::Erode { step, .. } => rects(&step.rects()),
        Op::Line { plan, ground, .. } => {
            rects(plan.rects());
            for (face, rect, _) in ground {
                damage(Damage::Texels(map, *face, *rect));
            }
        }
        // The uploads give the change of the rivers of a layer.
        Op::LayerChannels(_) | Op::Water(..) | Op::Readback { .. } | Op::BeginStroke => {}
    }
}

/// The part of a layer pass that says which band edges it reads.
fn edge_look(draw: &Draw, map: MapKey) -> edge_cache::Look<'_> {
    // The passes of the lines read pixels past the clip.
    let reach = line_reach(draw) as f32;
    let [x0, y0, x1, y1] = draw.clip;
    edge_cache::Look {
        uniforms: &draw.uniforms,
        face_size: map.face_size,
        clip: [x0 - reach, y0 - reach, x1 + reach, y1 + reach],
    }
}

/// Gives each change of texels that `op` makes, for the cache of the band
/// edges.
fn op_edges(map: MapKey, op: &Op, mut change: impl FnMut(Change)) {
    match op {
        Op::Reset(_) => change(Change::All),
        Op::Channels(_) | Op::Window(_) => {}
        Op::UploadLevel {
            level, face, rect, ..
        } => change(Change::Level(*level, *face, *rect)),
        Op::ReleaseTile {
            level,
            face,
            column,
            row,
        } => {
            let tile = crate::detail::tile_size(map.face_size);
            let rect = TexelRect {
                x0: column * tile,
                y0: row * tile,
                x1: (column + 1) * tile,
                y1: (row + 1) * tile,
            };
            change(Change::Level(*level, *face, rect));
        }
        _ => op_damage(map, op, |damage| {
            if let Damage::Texels(_, face, rect) = damage {
                change(Change::Texels(face, rect));
            }
        }),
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
    if !images.is_empty() {
        res.damage(Damage::All);
    }
    res.upload_images(queue, images);
    let (tiles, pages) = std::mem::take(&mut *link.vtiles.lock().expect("no panic holds the lock"));
    if !tiles.is_empty() || !pages.is_empty() {
        res.damage(Damage::Tiles);
    }
    res.upload_vtiles(queue, tiles, pages);
    let mut ops = std::mem::take(&mut *link.ops.lock().expect("no panic holds the lock"));
    if !ops.is_empty() {
        res.version += 1;
    }
    for (map, op) in &ops {
        op_damage(*map, op, |damage| res.damage(damage));
        op_edges(*map, op, |change| res.edge_cache.change(*map, &change));
    }
    // The rivers of the layers are for the picture only, so their
    // order in the queue has no effect.
    ops.retain(|(map, op)| match op {
        Op::LayerChannels(channels) => {
            if frame.rivers.contains(&map.layer) {
                res.upload_channels(device, queue, map.layer, channels);
            }
            false
        }
        Op::Water(slot, water) => {
            res.upload_water(queue, *slot, water);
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

impl GlobeCallback {
    /// The job draws on the mesh of a flat view, and not on the globe.
    fn flat(&self) -> bool {
        match &self.job {
            Job::Draw(_) => self.frame.flat.is_some(),
            Job::Group(group) => group.mesh.is_some(),
        }
    }

    /// The name of the draw in a performance trace.
    pub fn name(&self) -> String {
        let view = if self.frame.flat.is_some() {
            "flat"
        } else {
            "globe"
        };
        match &self.job {
            Job::Draw(draw) => format!("{view} {}", draw_name(draw)),
            Job::Group(group) => {
                let mut name = format!("{view} group of {} passes", group.draws.len());
                for (on, part) in [
                    (group.mask.is_some(), "mask"),
                    (group.cover.is_some(), "cover"),
                    (group.vector.is_some(), "vector"),
                    (group.holes.is_some(), "holes"),
                    (group.capture.is_some(), "capture"),
                ] {
                    if on {
                        name.push_str(", ");
                        name.push_str(part);
                    }
                }
                name
            }
        }
    }
}

/// The name of a pass in a performance trace: its kind, and the work of a
/// layer pass.
fn draw_name(draw: &Draw) -> String {
    match draw.pass {
        Pass::Ground => "ground".into(),
        Pass::Layer(layer) => {
            let id = match layer {
                LayerKey::Solo => "solo".to_owned(),
                LayerKey::Raster(raster) => format!("r{}", raster.0),
            };
            let source = match draw.source.map(|key| (key.kind, key.face_size)) {
                Some((MapKind::Full, size)) => format!("full {size}"),
                Some((MapKind::Copy, size)) => format!("copy {size}"),
                Some((MapKind::Detail { .. }, size)) => format!("detail {size}"),
                None => "no source".into(),
            };
            let u = &draw.uniforms;
            let mut name = format!("layer {id} ({source}");
            for (on, part) in [
                (u.shade[0] > 0.0, "hillshade"),
                (u.detail[3] >= 0.0, "sea"),
                (draw.rivers, "rivers"),
                (draw.lines, "lines"),
                (u.layer[0] < 1.0, "opacity"),
                (u.turn[2] >= 1.0, "blend"),
            ] {
                if on {
                    name.push_str(", ");
                    name.push_str(part);
                }
            }
            name.push(')');
            name
        }
        Pass::Image(image) => format!("image i{}", image.0),
        Pass::Tiles(TileLayer::Vector(layer)) => format!("vector tiles l{}", layer.0),
        Pass::Tiles(TileLayer::Rock) => "rock".to_owned(),
        Pass::Graticule => "graticule".into(),
        Pass::Rim => "rim".into(),
        Pass::Extent => "extent".into(),
    }
}

impl egui_wgpu::CallbackTrait for GlobeCallback {
    fn timing_name(&self) -> std::borrow::Cow<'static, str> {
        self.name().into()
    }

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
        let flat = self.flat();
        if stale {
            resources.insert(Resources::new(device, frame.format, &frame.link, flat));
        }
        let res: &mut Resources = resources.get_mut().expect("inserted above");
        let ready = match &self.job {
            Job::Group(group) if group.capture.is_some() => res.wait_for_capture(group),
            _ => {
                frame.link.compiles.show(flat);
                res.view_drawn(&self.frame, flat)
            }
        };
        // The changes wait in the queue until the core pipelines are ready.
        // They do not need the layer pipeline of the view.
        if res.sets.core.get().is_none() {
            return Vec::new();
        }
        if (res.frame.as_ref()).is_none_or(|last| !Arc::ptr_eq(last, &self.frame)) {
            res.frame = Some(self.frame.clone());
            let live = |map: &MapKey| {
                let maps = frame.full.iter().chain(&frame.copies).chain(&frame.details);
                maps.into_iter().any(|key| key == map)
            };
            res.edge_cache.begin_frame(live);
            frame.link.edges_pending(res.edge_cache.pending);
        }
        run_ops(device, queue, res, frame);
        if !ready {
            return Vec::new();
        }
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
                let edges = res.layer_edges(&draw, flat, edge_cache::Edges::Exact);
                if let Some(radius) = res.encode_edges(
                    device,
                    egui_encoder,
                    &draw,
                    CANVAS,
                    size,
                    &view,
                    &edges,
                    true,
                ) {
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
                frame.link.edges_pending(res.edge_cache.pending);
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
        let drawn = res.drawn[usize::from(self.flat())] == Some(true);
        match &self.job {
            Job::Draw(_) if !drawn => {}
            Job::Group(group) if !drawn && group.capture.is_none() => {
                COMPOSITE_MISSES.fetch_add(1, Ordering::Relaxed);
            }
            Job::Draw(draw) => {
                let view = res.view_of(self.frame.flat.as_deref());
                let edges = res.layer_edges(draw, self.flat(), edge_cache::Edges::Exact);
                res.draw(
                    render_pass,
                    draw,
                    CANVAS,
                    &view,
                    info.screen_size_px,
                    Some(&edges),
                );
            }
            Job::Group(group) if group.capture.is_none() => {
                res.composite(render_pass, group.target, info.screen_size_px)
            }
            Job::Group(_) => {}
        }
    }
}

/// Starts the compile of the pipelines of a view on worker threads, before
/// its first frame needs them. `flat`: the first frame shows the flat view
/// or a page, and not the globe.
pub fn start(render_state: &egui_wgpu::RenderState, link: &Link, flat: bool) {
    let format = render_state.target_format;
    let mut renderer = render_state.renderer.write();
    let resources = &mut renderer.callback_resources;
    if resources
        .get::<Resources>()
        .is_none_or(|r| r.format != format)
    {
        let res = Resources::new(&render_state.device, format, link, flat);
        // An offscreen render waits here, so that no compile outlives it.
        let _ = res.sets.ready(flat);
        resources.insert(res);
    }
}

/// The count of the runs of the passes of the lines of the stops.
pub fn line_runs(render_state: &egui_wgpu::RenderState) -> u64 {
    let renderer = render_state.renderer.read();
    let res = renderer.callback_resources.get::<Resources>();
    res.map_or(0, |res| res.edges.runs())
}

/// The counts of the frames of the groups that keep their picture.
pub fn kept_stats(render_state: &egui_wgpu::RenderState) -> KeptStats {
    let renderer = render_state.renderer.read();
    let res = renderer.callback_resources.get::<Resources>();
    res.map_or_else(KeptStats::default, |res| res.kept_stats)
}

/// The memory of the tile layers on the GPU, in bytes: the atlas and the page
/// tables.
pub fn tile_bytes(render_state: &egui_wgpu::RenderState) -> u64 {
    let renderer = render_state.renderer.read();
    let Some(res) = renderer.callback_resources.get::<Resources>() else {
        return 0;
    };
    let size = |[width, height]: [u32; 2]| u64::from(width) * u64::from(height) * 4;
    let atlas = res
        .vtile_atlas
        .as_ref()
        .map_or(0, |_| size(crate::tiles::ATLAS));
    atlas + res.vtile_pages.len() as u64 * size(crate::tiles::PAGE_SIZE)
}

/// The state of the cache of the band edges.
pub fn cache_stats(render_state: &egui_wgpu::RenderState) -> CacheStats {
    let renderer = render_state.renderer.read();
    let res = renderer.callback_resources.get::<Resources>();
    res.map_or_else(CacheStats::default, |res| res.edge_cache.stats)
}

/// Sets how the cache of the band edges works, and empties it.
pub fn set_cache_options(render_state: &egui_wgpu::RenderState, options: CacheOptions) {
    let mut renderer = render_state.renderer.write();
    if let Some(res) = renderer.callback_resources.get_mut::<Resources>() {
        res.edge_cache.options = options;
        res.edge_cache.clear();
    }
    drop(renderer);
    drop_kept(render_state);
}

/// Drops the pictures that the groups keep, so the next frame of each group
/// draws its whole picture.
pub fn drop_kept(render_state: &egui_wgpu::RenderState) {
    let mut renderer = render_state.renderer.write();
    if let Some(res) = renderer.callback_resources.get_mut::<Resources>() {
        for target in res.targets.values_mut() {
            target.kept = None;
        }
    }
}

/// The texels of rectangles of the full heightmap on the GPU, each row by
/// row. It waits for the GPU. `None`: the GPU holds no full heightmap, or
/// the read failed.
pub fn read_full(
    render_state: &egui_wgpu::RenderState,
    rects: &[(usize, TexelRect)],
) -> Option<Vec<Vec<u16>>> {
    let renderer = render_state.renderer.read();
    let res = renderer.callback_resources.get::<Resources>()?;
    let (_, heights) = res.full.as_ref()?;
    let (device, queue) = (&render_state.device, &render_state.queue);
    let mut enc = device.create_command_encoder(&Default::default());
    let reads: Vec<_> = rects
        .iter()
        .map(|&(face, rect)| heights.read_rect(device, &mut enc, face as u32, rect))
        .collect();
    let index = queue.submit([enc.finish()]);
    let (sender, receiver) = mpsc::channel();
    for (i, read) in reads.into_iter().enumerate() {
        let sender = sender.clone();
        read.map(move |levels| drop(sender.send((i, levels))));
    }
    drop(sender);
    device
        .poll(wgpu::PollType::Wait {
            submission_index: Some(index),
            timeout: None,
        })
        .ok()?;
    let mut out: Vec<_> = receiver.into_iter().collect();
    out.sort_unstable_by_key(|(i, _)| *i);
    let complete = out.len() == rects.len();
    complete.then(|| out.into_iter().map(|(_, levels)| levels).collect())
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
mod compile_tests;

#[cfg(test)]
mod tests {
    use super::*;

    /// A layer pass on a globe at (400, 300) with a radius of 250 pixels,
    /// with face 0 toward the eye, on a target of 800 by 600 pixels.
    fn facing_draw() -> Draw {
        let mut uniforms: Uniforms = bytemuck::Zeroable::zeroed();
        uniforms.rot = [
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 1.0, 0.0],
            [1.0, 0.0, 0.0, 0.0],
        ];
        uniforms.globe = [400.0, 300.0, 250.0, 0.0];
        uniforms.params[0] = 1024.0;
        uniforms.detail[3] = -1.0;
        Draw {
            pass: Pass::Layer(LayerKey::Solo),
            source: Some(MapKey {
                layer: LayerKey::Solo,
                generation: 0,
                kind: MapKind::Full,
                face_size: 1024,
            }),
            image: None,
            rivers: false,
            lines: false,
            clip: [0.0, 0.0, 800.0, 600.0],
            uniforms,
        }
    }

    const MIDDLE: TexelRect = TexelRect {
        x0: 500,
        y0: 500,
        x1: 524,
        y1: 524,
    };

    #[test]
    fn the_rectangle_of_a_change_covers_its_pixels_with_a_margin() {
        let draw = facing_draw();
        let [x0, y0, x1, y1] = damage_rect(&draw, 0, MIDDLE, [800, 600]).unwrap();
        // The 24 texels are about 9 pixels wide in the middle of the disk.
        assert!(x0 < 400 - 4 - 10 && x1 > 400 + 4 + 10, "{x0} {x1}");
        assert!(y0 < 300 - 4 - 10 && y1 > 300 + 4 + 10, "{y0} {y1}");
        assert!(x1 - x0 < 100 && y1 - y0 < 100, "{x0} {y0} {x1} {y1}");
        // A coarser level of the smoothing reads more texels around each
        // pixel.
        let mut smooth = draw;
        smooth.uniforms.detail[0] = 5.0;
        let wide = damage_rect(&smooth, 0, MIDDLE, [800, 600]).unwrap();
        assert!(wide[0] < x0 && wide[2] > x1, "{wide:?}");
        // The lines of the stops search farther.
        let mut lines = draw;
        lines.lines = true;
        lines.uniforms.lines[0][0][3] = 3.0;
        let radius = edges::radius(3.0).unwrap() + 8;
        let lined = damage_rect(&lines, 0, MIDDLE, [800, 600]).unwrap();
        assert_eq!(lined, [x0 - radius, y0 - radius, x1 + radius, y1 + radius]);
    }

    #[test]
    fn a_change_near_the_limb_or_on_the_far_side_redraws_the_disk() {
        let draw = facing_draw();
        let disk = [148, 48, 652, 552];
        // Face 1 is on the far side, and face 2 is on the limb.
        assert_eq!(damage_rect(&draw, 1, MIDDLE, [800, 600]), Some(disk));
        assert_eq!(damage_rect(&draw, 2, MIDDLE, [800, 600]), Some(disk));
    }

    #[test]
    fn the_rectangle_of_a_change_stays_on_the_target_and_in_the_clip() {
        let mut draw = facing_draw();
        draw.uniforms.globe = [10.0, 300.0, 250.0, 0.0];
        draw.clip = [0.0, 100.0, 800.0, 500.0];
        let rect = damage_rect(&draw, 1, MIDDLE, [800, 600]).unwrap();
        assert_eq!(rect, [0, 100, 262, 500]);
        let rect = damage_rect(&draw, 0, MIDDLE, [800, 600]).unwrap();
        assert!(rect[0] == 0 && rect[2] > 10 && rect[2] < 60, "{rect:?}");
    }

    #[test]
    fn the_name_of_a_layer_pass_lists_its_work() {
        let mut uniforms: Uniforms = bytemuck::Zeroable::zeroed();
        uniforms.shade[0] = 0.5;
        uniforms.detail[3] = -1.0;
        uniforms.layer[0] = 1.0;
        let draw = Draw {
            pass: Pass::Layer(LayerKey::Raster(RasterId(3))),
            source: Some(MapKey {
                layer: LayerKey::Raster(RasterId(3)),
                generation: 0,
                kind: MapKind::Copy,
                face_size: 1024,
            }),
            image: None,
            rivers: true,
            lines: false,
            clip: [0.0; 4],
            uniforms,
        };
        assert_eq!(draw_name(&draw), "layer r3 (copy 1024, hillshade, rivers)");
        let ground = Draw {
            pass: Pass::Ground,
            ..draw
        };
        assert_eq!(draw_name(&ground), "ground");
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
