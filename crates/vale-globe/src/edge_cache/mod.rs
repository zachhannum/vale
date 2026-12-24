//! The cache of the band edges of the view.
//!
//! A pass that finds the band edges from the texels does much work for each
//! pixel. So a compute shader finds them one time for each cell of the
//! levels that the view reads, and the layer pass reads the results. A cell
//! is the ground between 4 texels, and a tile of 64 by 64 cells has one slot
//! of the cache. The tiles that no frame read for the longest time give their
//! slots to new tiles. A layer has one entry for each heightmap, with the
//! table of its tiles, and all entries share the slots.

mod dirty;
mod slots;
mod view;

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, Mutex};

use eframe::egui_wgpu::wgpu;
use wgpu::util::DeviceExt;

use vale_terrain::{FIELD_BASE_WGSL, FIELD_WGSL, TILES_WGSL, TexelRect, level_size, max_level};

use crate::compile::compute_pipeline;
use crate::flat::FlatMesh;
use crate::gpu::{Busy, LayerKey, MapKey, Uniforms};
use crate::preview::STOP_VECTORS;
use slots::Slots;

/// The cells along one side of a tile.
const TILE: u32 = 64;
/// The cells along one side of a block, which the shader makes at one time.
const BLOCK: u32 = 8;
/// The blocks along one side of a tile.
const BLOCKS: u32 = TILE / BLOCK;
/// The blocks of a tile.
const TILE_BLOCKS: u32 = BLOCKS * BLOCKS;
/// The heads of a slot, one for each cell.
const HEADS: u32 = TILE * TILE;
/// The most chunks of a block.
const CHUNKS: u32 = 16;
/// The numbers of a slot: its heads, and the chunks of its blocks.
const SLOT: u32 = HEADS + TILE_BLOCKS * CHUNKS;
/// The records of a chunk.
const CHUNK: u32 = 32;
/// The size of a chunk in vectors of 4 numbers.
const CHUNK_VECTORS: u32 = CHUNK * 2;
/// The bits of an edge value in a record. The other bits of the 16 bits of a
/// place are the part of the change.
const SIDE_BITS: u32 = 10;
/// The edge value 0 in a record. The values go from -1 to 1.
const SIDE_MIDDLE: u32 = (1 << (SIDE_BITS - 1)) - 1;
/// The largest part of the change in a record.
const MOST_PART: u32 = (1 << (16 - SIDE_BITS)) - 1;
/// The workgroups in a row of a dispatch. The limit of a row is 65,535.
const ROW: u32 = 1 << 15;
/// The numbers before the ids of the free chunks.
const CHUNKS_HEADER: u32 = 8;
/// The levels in the table of an entry.
const LEVELS: usize = 16;

const SLOT_BYTES: u64 = SLOT as u64 * 4;
/// The bytes of a chunk, with its place in the list of the free chunks.
const CHUNK_BYTES: u64 = CHUNK_VECTORS as u64 * 16;

/// The chunks for each slot. Rough ground with 30 stops takes about half.
const SLOT_CHUNKS: u64 = 208;
/// The most slots.
const MOST_SLOTS: u32 = 2048;
/// The most memory of the cache, in bytes.
const LIMIT: u64 = if cfg!(any(target_os = "ios", target_os = "android")) {
    128 << 20
} else {
    168 << 20
};

/// The most missing tiles that a frame makes.
const FRAME_TILES: usize = 32;
/// The most blocks that a change makes again in its frame. A larger change
/// shows the edges from the texels until the tiles are complete again.
const CHANGE_BLOCKS: u32 = 1536;
/// The frames with no large change before the missing tiles come back.
const QUIET: u64 = 3;
/// The frames that an entry stays after the last frame that read it.
const UNUSED: u64 = 30;

/// The size of a cache tile in cells, the number of the heads, and the other
/// sizes that both shaders read.
fn sizes() -> String {
    format!(
        "const CACHE_TILE: u32 = {TILE}u;\nconst CACHE_BLOCK: u32 = {BLOCK}u;\n\
         const CACHE_HEADS: u32 = {HEADS}u;\nconst CACHE_CHUNKS: u32 = {CHUNKS}u;\n\
         const CACHE_SLOT: u32 = {SLOT}u;\nconst CACHE_CHUNK: u32 = {CHUNK}u;\n\
         const CACHE_SIDE_BITS: u32 = {SIDE_BITS}u;\n\
         const CACHE_MIDDLE: u32 = {SIDE_MIDDLE}u;\nconst CACHE_PARTS: u32 = {MOST_PART}u;\n\
         const CACHE_ROW: u32 = {ROW}u;\n"
    )
}

/// The field with the band edges from the cache, for a shader in place of
/// `FIELD_WGSL`.
pub(crate) fn field_wgsl() -> String {
    format!(
        "{FIELD_BASE_WGSL}\n{}\n{}",
        sizes(),
        include_str!("cached.wgsl")
    )
}

fn build_wgsl() -> String {
    format!(
        "{TILES_WGSL}\n{FIELD_WGSL}\n{}\n{}",
        sizes(),
        include_str!("build.wgsl")
    )
}

/// The cells along one side of a face of a level.
fn cells(face_size: u32, level: u32) -> u32 {
    level_size(face_size, level) + 1
}

/// The part of the change at the edges for a level, as `edge_strength` of
/// `field.wgsl`.
fn strength(texel_points: f32, level: u32) -> f32 {
    let t = (texel_points * (1u32 << level) as f32 - 1.0).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A tile of a level: 4 bits for the level, 4 for the face, and 12 for each
/// place on the face.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
struct Tile(u32);

impl Tile {
    fn new(level: u32, face: u32, x: u32, y: u32) -> Tile {
        Tile(level << 28 | face << 24 | y << 12 | x)
    }

    fn level(self) -> u32 {
        self.0 >> 28
    }

    fn face(self) -> u32 {
        self.0 >> 24 & 15
    }

    fn x(self) -> u32 {
        self.0 & 4095
    }

    fn y(self) -> u32 {
        self.0 >> 12 & 4095
    }

    /// The first cell of a block.
    fn cell(self, block: u32) -> [u32; 2] {
        [
            self.x() * TILE + block % BLOCKS * BLOCK,
            self.y() * TILE + block / BLOCKS * BLOCK,
        ]
    }

    /// The blocks that a rectangle of cells touches, one bit for each.
    fn blocks(self, cells: Rect) -> u64 {
        let origin = [self.x() * TILE, self.y() * TILE];
        let low = [0, 1].map(|i| cells.low[i].saturating_sub(origin[i]) / BLOCK);
        let high = [0, 1].map(|i| {
            let last = cells.high[i].min(origin[i] + TILE);
            last.saturating_sub(origin[i]).div_ceil(BLOCK)
        });
        let mut bits = 0;
        for y in low[1]..high[1] {
            for x in low[0]..high[0] {
                bits |= 1 << (y * BLOCKS + x);
            }
        }
        bits
    }
}

/// A rectangle of cells, from `low` to before `high`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Rect {
    low: [u32; 2],
    high: [u32; 2],
}

/// The part of a pass that says which cells it reads.
pub(crate) struct Look<'a> {
    pub uniforms: &'a Uniforms,
    pub face_size: u32,
    /// The pixels that the pass and its line passes draw.
    pub clip: [f32; 4],
}

impl Look<'_> {
    fn hash(&self, mesh: Option<&FlatMesh>) -> u64 {
        let u = self.uniforms;
        let mut hasher = DefaultHasher::new();
        let floats: [&[f32]; 7] = [
            u.rot.as_flattened(),
            &u.globe,
            &u.flat,
            &u.detail,
            &u.turn,
            &u.edge_info,
            &self.clip,
        ];
        for part in floats {
            part.iter().for_each(|v| v.to_bits().hash(&mut hasher));
        }
        let mesh = mesh.map(|mesh| std::ptr::from_ref(mesh) as usize);
        (mesh, self.face_size).hash(&mut hasher);
        hasher.finish()
    }
}

/// A change of the texels of a heightmap.
pub(crate) enum Change {
    /// Each texel.
    All,
    /// Texels of level 0 of a face, and of each level above it.
    Texels(u32, TexelRect),
    /// Texels of one level of a face.
    Level(u32, u32, TexelRect),
}

/// How the edge cache works, for the tests.
#[derive(Clone, Copy, Debug, Default)]
pub struct CacheOptions {
    /// The most memory in bytes.
    pub limit: Option<u64>,
    /// The frames do not wait for the cache, as on the screen. An offscreen
    /// render waits if this is false.
    pub live: bool,
    /// The most missing tiles that a frame makes.
    pub frame_tiles: Option<usize>,
    /// No pass reads the cache.
    pub off: bool,
}

/// The state of the edge cache, for the tests.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct CacheStats {
    pub slots: u32,
    /// The tiles in the slots.
    pub tiles: u32,
    pub bytes: u64,
    /// The chunks of records, and those with no records.
    pub chunks: u32,
    pub free_chunks: i32,
    /// The tiles and the blocks of tiles that the cache made.
    pub made_tiles: u64,
    pub made_blocks: u64,
    /// The tiles that went out to make room for new tiles.
    pub evicted: u64,
    /// The blocks that found no chunks, and the cells with only a part of
    /// their stops.
    pub failed: u32,
    pub cut: u32,
    /// The tiles of the last pass, and those that were not ready.
    pub wanted: u32,
    pub missing: u32,
    /// The passes that read the cache, and those that did not.
    pub cached: u64,
    pub exact: u64,
}

/// The layouts of the groups of the cache.
#[derive(Clone)]
pub(crate) struct CacheLayouts {
    /// The levels, and the cache for the layer pass.
    pub levels: wgpu::BindGroupLayout,
    jobs: wgpu::BindGroupLayout,
    store: wgpu::BindGroupLayout,
    build: wgpu::PipelineLayout,
}

impl CacheLayouts {
    /// `tiles` and `levels` are the layouts of the groups 1 and 2 of the
    /// layer pass.
    pub fn new(
        device: &wgpu::Device,
        tiles: &wgpu::BindGroupLayout,
        levels: &wgpu::BindGroupLayout,
    ) -> CacheLayouts {
        let storage = |binding, visibility, read_only| wgpu::BindGroupLayoutEntry {
            binding,
            visibility,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        };
        let layout = |label, entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some(label),
                entries,
            })
        };
        let (draw, compute) = (wgpu::ShaderStages::FRAGMENT, wgpu::ShaderStages::COMPUTE);
        let jobs = layout(
            "band edge jobs",
            &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: compute,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage(1, compute, true),
            ],
        );
        let store = layout(
            "band edge store",
            &[0, 1, 2].map(|binding| storage(binding, compute, false)),
        );
        let pyramid = wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: draw,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension: wgpu::TextureViewDimension::D2Array,
                multisampled: false,
            },
            count: None,
        };
        let build = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("band edge cache"),
            bind_group_layouts: &[Some(&jobs), Some(tiles), Some(levels), Some(&store)],
            immediate_size: 0,
        });
        CacheLayouts {
            levels: layout(
                "levels and band edges",
                &[
                    pyramid,
                    storage(1, draw, true),
                    storage(2, draw, true),
                    storage(3, draw, true),
                ],
            ),
            jobs,
            store,
            build,
        }
    }

    /// The group 2 of a layer pass. `buffers` are the table of the tiles, the
    /// heads, and the pool.
    fn group(
        &self,
        device: &wgpu::Device,
        levels: &wgpu::TextureView,
        buffers: [&wgpu::Buffer; 3],
    ) -> wgpu::BindGroup {
        let resources = [
            wgpu::BindingResource::TextureView(levels),
            buffers[0].as_entire_binding(),
            buffers[1].as_entire_binding(),
            buffers[2].as_entire_binding(),
        ];
        let mut binding = 0..;
        let entries = resources.map(|resource| wgpu::BindGroupEntry {
            binding: binding.next().expect("the range has no end"),
            resource,
        });
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("levels and band edges"),
            layout: &self.levels,
            entries: &entries,
        })
    }
}

/// The compute pipelines that fill the cache.
#[derive(Clone)]
pub(crate) struct CachePipelines {
    free: wgpu::ComputePipeline,
    open: wgpu::ComputePipeline,
    build: wgpu::ComputePipeline,
    close: wgpu::ComputePipeline,
}

impl CachePipelines {
    pub fn new(device: &wgpu::Device, layouts: &CacheLayouts) -> CachePipelines {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("band edge cache"),
            source: wgpu::ShaderSource::Wgsl(build_wgsl().into()),
        });
        let pipeline = |entry| {
            let descriptor = wgpu::ComputePipelineDescriptor {
                label: Some("band edge cache"),
                layout: Some(&layouts.build),
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                cache: None,
            };
            compute_pipeline(device, &descriptor)
        };
        CachePipelines {
            free: pipeline("cs_free"),
            open: pipeline("cs_open"),
            build: pipeline("cs_build"),
            close: pipeline("cs_close"),
        }
    }
}

/// The heightmap of a pass on the GPU, for the shader of the cache.
pub(crate) struct Source<'a> {
    pub tiles: &'a wgpu::BindGroup,
    pub levels: &'a wgpu::BindGroup,
    /// The texture of `levels`.
    pub view: &'a wgpu::TextureView,
}

/// What a pass reads its band edges from.
pub(crate) enum Edges {
    /// From the texels.
    Exact,
    /// From nothing: the shaders that fill the cache are not ready.
    Later,
    /// From the cache, with the group 2 of the pass.
    Cached {
        group: wgpu::BindGroup,
        /// It changes when a missing tile arrives.
        stamp: u64,
        /// The cache has each tile of the pass.
        complete: bool,
    },
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Build {
    stops: [[f32; 4]; STOP_VECTORS],
    info: [u32; 4],
    serial: [u32; 4],
}

/// The buffers that the entries share.
struct Store {
    slots: Slots,
    chunks: u32,
    heads: wgpu::Buffer,
    pool: wgpu::Buffer,
    free: wgpu::Buffer,
    group: wgpu::BindGroup,
}

impl Store {
    fn new(device: &wgpu::Device, layouts: &CacheLayouts, slots: u32, chunks: u32) -> Store {
        let buffer = |label, size| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let heads = buffer("band edge heads", u64::from(slots) * SLOT_BYTES);
        let pool = buffer("band edge pool", u64::from(chunks) * CHUNK_BYTES);
        let free = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("band edge free chunks"),
            contents: bytemuck::cast_slice(&free_list(chunks)),
            usage: wgpu::BufferUsages::STORAGE
                | wgpu::BufferUsages::COPY_SRC
                | wgpu::BufferUsages::COPY_DST,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("band edge store"),
            layout: &layouts.store,
            entries: &[(0, &heads), (1, &pool), (2, &free)].map(|(binding, buffer)| {
                wgpu::BindGroupEntry {
                    binding,
                    resource: buffer.as_entire_binding(),
                }
            }),
        });
        Store {
            slots: Slots::new(slots),
            chunks,
            heads,
            pool,
            free,
            group,
        }
    }

    fn bytes(&self) -> u64 {
        self.heads.size() + self.pool.size() + self.free.size()
    }
}

/// The header and the ids of a list with each chunk free.
fn free_list(chunks: u32) -> Vec<u32> {
    let mut list = vec![0; CHUNKS_HEADER as usize];
    list[0] = chunks;
    list.extend((1..=chunks).rev());
    list
}

/// The tiles of a view, each with the square of its distance from the middle.
type Tiles = Arc<Vec<(Tile, f32)>>;

/// One layer that reads one heightmap.
struct Entry {
    id: u32,
    /// The stops with an edge and their number.
    stops: [[f32; 4]; STOP_VECTORS],
    count: u32,
    /// The slot of each tile plus 1, after the places of the levels.
    pages: Vec<u32>,
    pages_buffer: wgpu::Buffer,
    /// The changed places of `pages`.
    stale: Vec<u32>,
    /// The group 2 of the layer pass, with the store and the texture that it
    /// is for.
    group: Option<(u64, wgpu::TextureView, wgpu::BindGroup)>,
    /// The levels with a tile in the cache, one bit for each.
    levels: u32,
    /// The changed blocks of the tiles in the cache.
    dirty: HashMap<Tile, u64>,
    /// The last frame that read the entry.
    seen: u64,
    /// The pass reads the texels until each tile is ready.
    exact: bool,
    /// The last frame with a change of the stops or a large change.
    changed: u64,
    /// The tiles of the last view.
    view: Option<(u64, Tiles)>,
    stamp: u64,
}

impl Entry {
    fn new(device: &wgpu::Device, id: u32, face_size: u32) -> Entry {
        let mut pages = vec![0; LEVELS];
        for level in 0..=max_level(face_size).min(LEVELS as u32 - 1) {
            pages[level as usize] = pages.len() as u32;
            let side = (cells(face_size, level) - 1) / TILE + 1;
            pages.resize(pages.len() + (6 * side * side) as usize, 0);
        }
        let pages_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("band edge tiles"),
            contents: bytemuck::cast_slice(&pages),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        Entry {
            id,
            stops: [[0.0; 4]; STOP_VECTORS],
            count: 0,
            pages,
            pages_buffer,
            stale: Vec::new(),
            group: None,
            levels: 0,
            dirty: HashMap::new(),
            seen: 0,
            exact: true,
            changed: 0,
            view: None,
            stamp: 0,
        }
    }

    /// Puts the slot of a tile in the table, or 0 for no slot.
    fn set_page(&mut self, face_size: u32, tile: Tile, page: u32) {
        let side = (cells(face_size, tile.level()) - 1) / TILE + 1;
        let place =
            self.pages[tile.level() as usize] + (tile.face() * side + tile.y()) * side + tile.x();
        if self.pages[place as usize] != page {
            self.pages[place as usize] = page;
            self.stale.push(place);
        }
    }

    /// The group 2 of the layer pass. `number` is the number of the store.
    fn group(
        &mut self,
        device: &wgpu::Device,
        layouts: &CacheLayouts,
        store: &Store,
        number: u64,
        levels: &wgpu::TextureView,
    ) -> wgpu::BindGroup {
        if let Some((old, view, group)) = &self.group
            && *old == number
            && view == levels
        {
            return group.clone();
        }
        let buffers = [&self.pages_buffer, &store.heads, &store.pool];
        let group = layouts.group(device, levels, buffers);
        self.group = Some((number, levels.clone(), group.clone()));
        group
    }

    fn write_pages(&mut self, queue: &wgpu::Queue) {
        /// Two places this near to each other go in one write.
        const NEAR: u32 = 256;
        self.stale.sort_unstable();
        self.stale.dedup();
        let mut stale = self.stale.drain(..).peekable();
        while let Some(first) = stale.next() {
            let mut last = first;
            while let Some(next) = stale.next_if(|next| next - last < NEAR) {
                last = next;
            }
            let part = &self.pages[first as usize..=last as usize];
            let at = u64::from(first) * 4;
            queue.write_buffer(&self.pages_buffer, at, bytemuck::cast_slice(part));
        }
    }

    /// Marks the blocks that a change changes. `slots` has the tiles of the
    /// cache.
    fn mark(&mut self, slots: &Slots, face_size: u32, change: &Change) {
        let (face, rect, levels) = match change {
            Change::All => return,
            Change::Texels(face, rect) => (*face, *rect, 0..=max_level(face_size)),
            Change::Level(level, face, rect) => (*face, *rect, *level..=*level),
        };
        let direct = matches!(change, Change::Level(..));
        for level in levels.filter(|level| self.levels >> level & 1 == 1) {
            let rect = if direct {
                rect
            } else {
                dirty::at_level(rect, level)
            };
            dirty::cells_of(face_size, level, face as usize, rect, |face, cells| {
                let low = cells.low.map(|v| v / TILE);
                let high = cells.high.map(|v| v.div_ceil(TILE));
                let mut add = |tile: Tile| {
                    let bits = tile.blocks(cells);
                    if bits != 0 {
                        *self.dirty.entry(tile).or_default() |= bits;
                    }
                };
                let count = (high[0] - low[0]) as usize * (high[1] - low[1]) as usize;
                if count <= slots.used() {
                    for y in low[1]..high[1] {
                        for x in low[0]..high[0] {
                            let tile = Tile::new(level, face as u32, x, y);
                            if slots.get((self.id, tile)).is_some() {
                                add(tile);
                            }
                        }
                    }
                } else {
                    let here = |tile: &Tile| {
                        (tile.level(), tile.face()) == (level, face as u32)
                            && (low[0]..high[0]).contains(&tile.x())
                            && (low[1]..high[1]).contains(&tile.y())
                    };
                    let own = slots.keys().filter(|(id, _)| *id == self.id);
                    own.map(|(_, tile)| tile).filter(here).for_each(&mut add);
                }
            });
        }
    }
}

/// The counts that the GPU gives back.
#[derive(Clone, Copy, Debug)]
struct Report {
    free: i32,
    failed: u32,
    cut: u32,
    /// The commands of the report ran.
    valid: bool,
}

pub(crate) struct EdgeCache {
    layouts: CacheLayouts,
    /// The group 2 of the layer passes with no edges, with the texture that
    /// it is for, for each heightmap with levels, and `None` for the others.
    plain: HashMap<Option<MapKey>, (wgpu::TextureView, wgpu::BindGroup)>,
    /// A buffer of zeros: no tile is in the cache.
    empty: wgpu::Buffer,
    /// The device has the limits that the shaders need.
    able: bool,
    pub options: CacheOptions,
    store: Option<Store>,
    /// The count of the stores.
    stores: u64,
    entries: HashMap<(LayerKey, MapKey), Entry>,
    last_id: u32,
    frame: u64,
    /// The missing tiles that the frame can still make.
    budget: usize,
    /// The changed blocks that the frame can still make.
    change_budget: u32,
    /// The blocks to give the chunks back from, by slot.
    free: BTreeMap<u32, u64>,
    /// The report of the last commands, and `true` while it is on its way.
    report: Arc<Mutex<(Option<Report>, bool)>>,
    /// Commands ran after the last report.
    report_due: bool,
    serial: u32,
    failed: u32,
    /// The number of the tiles that the pool did not hold.
    too_big: Option<usize>,
    /// The frame needs one more frame after it.
    pub pending: bool,
    pub stats: CacheStats,
}

impl EdgeCache {
    pub fn new(device: &wgpu::Device, layouts: CacheLayouts) -> EdgeCache {
        let limits = device.limits();
        EdgeCache {
            layouts,
            plain: HashMap::new(),
            empty: device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("no band edges"),
                size: LEVELS as u64 * 4,
                usage: wgpu::BufferUsages::STORAGE,
                mapped_at_creation: false,
            }),
            able: limits.max_compute_workgroups_per_dimension >= ROW
                && limits.max_compute_invocations_per_workgroup >= 64
                && limits.max_storage_buffers_per_shader_stage >= 4,
            options: CacheOptions::default(),
            store: None,
            stores: 0,
            entries: HashMap::new(),
            last_id: 0,
            frame: 0,
            budget: 0,
            change_budget: 0,
            free: BTreeMap::new(),
            report: Arc::default(),
            report_due: false,
            serial: 0,
            failed: 0,
            too_big: None,
            pending: false,
            stats: CacheStats::default(),
        }
    }

    /// Makes the groups of the layer passes with no edges, for the levels of
    /// the heightmaps on the GPU.
    pub fn set_levels<'a>(
        &mut self,
        device: &wgpu::Device,
        levels: impl Iterator<Item = (Option<MapKey>, &'a wgpu::TextureView)>,
    ) {
        let mut old = std::mem::take(&mut self.plain);
        for (map, view) in levels {
            let group = match old.remove(&map) {
                Some((had, group)) if had == *view => group,
                _ => self.layouts.group(device, view, [&self.empty; 3]),
            };
            self.plain.insert(map, (view.clone(), group));
        }
    }

    /// The group 2 of a layer pass with no edges.
    pub fn plain(&self, map: Option<MapKey>) -> Option<wgpu::BindGroup> {
        self.plain.get(&map).map(|(_, group)| group.clone())
    }

    /// Starts a frame. `live` is false for the entries whose heightmap is
    /// gone. The memory goes away when no frame reads the cache.
    pub fn begin_frame(&mut self, live: impl Fn(&MapKey) -> bool) {
        self.frame += 1;
        self.budget = self.options.frame_tiles.unwrap_or(FRAME_TILES);
        self.change_budget = CHANGE_BLOCKS;
        self.pending = false;
        let frame = self.frame;
        let old: Vec<_> = (self.entries.iter())
            .filter(|((_, map), entry)| !live(map) || entry.seen + UNUSED < frame)
            .map(|(key, _)| *key)
            .collect();
        for key in old {
            self.drop_entry(key);
        }
        // The unused entries go away also if nothing else asks for frames.
        self.pending = self.entries.values().any(|entry| entry.seen + 1 < frame);
    }

    /// Drops all tiles, so that the next frames make them again.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.drop_store();
    }

    fn drop_store(&mut self) {
        self.store = None;
        for entry in self.entries.values_mut() {
            entry.group = None;
        }
        self.stats.slots = 0;
        self.stats.tiles = 0;
        self.stats.bytes = 0;
        self.stats.chunks = 0;
        self.stats.free_chunks = 0;
        self.free.clear();
        self.too_big = None;
        self.failed = 0;
        self.report = Arc::default();
        self.report_due = false;
    }

    fn drop_entry(&mut self, key: (LayerKey, MapKey)) {
        self.drop_tiles(key);
        self.entries.remove(&key);
        if self.entries.is_empty() {
            self.drop_store();
        }
    }

    /// Takes all tiles of an entry out of the cache.
    fn drop_tiles(&mut self, key: (LayerKey, MapKey)) {
        let Some((entry, store)) = self.entries.get(&key).zip(self.store.as_ref()) else {
            return;
        };
        let id = entry.id;
        let tiles: Vec<Tile> = (store.slots.keys())
            .filter(|(entry, _)| *entry == id)
            .map(|(_, tile)| tile)
            .collect();
        for tile in tiles {
            self.drop_tile(key, tile);
        }
        if let Some(entry) = self.entries.get_mut(&key) {
            entry.dirty.clear();
            entry.levels = 0;
        }
    }

    fn drop_tile(&mut self, key: (LayerKey, MapKey), tile: Tile) {
        let Some((entry, store)) = self.entries.get_mut(&key).zip(self.store.as_mut()) else {
            return;
        };
        if let Some(slot) = store.slots.remove((entry.id, tile)) {
            entry.set_page(key.1.face_size, tile, 0);
            entry.dirty.remove(&tile);
            self.free.insert(slot, u64::MAX);
        }
    }

    /// Follows a change of the heightmap `map`.
    pub fn change(&mut self, map: MapKey, change: &Change) {
        let keys: Vec<_> = self
            .entries
            .keys()
            .filter(|key| key.1 == map)
            .copied()
            .collect();
        for key in keys {
            if let Change::All = change {
                self.drop_tiles(key);
                if let Some(entry) = self.entries.get_mut(&key) {
                    entry.exact = true;
                    entry.changed = self.frame;
                }
            } else if let Some((entry, store)) = self.entries.get_mut(&key).zip(self.store.as_ref())
            {
                entry.mark(&store.slots, map.face_size, change);
            }
        }
    }

    fn limit(&self) -> u64 {
        self.options.limit.unwrap_or(LIMIT)
    }

    /// The slots and the chunks of a new store for a view of `points` square
    /// points that reads `wanted` tiles, or `None` if the store is large
    /// enough.
    fn size(&self, device: &wgpu::Device, points: f64, wanted: usize) -> Option<(u32, u32)> {
        let limits = device.limits();
        let binding = limits
            .max_storage_buffer_binding_size
            .min(limits.max_buffer_size);
        // A view reads up to one texel for each point at its finest level,
        // and the next level. The other slots keep the tiles near the view.
        let view = ((points * 2.5 / f64::from(TILE * TILE)) as u64).max(64);
        let slots = (view.max(wanted as u64 * 3 / 2)).next_multiple_of(64);
        let most = (self.limit() / 3 / SLOT_BYTES)
            .min(binding / SLOT_BYTES)
            .min(u64::from(MOST_SLOTS))
            .max(1);
        if let Some(store) = &self.store {
            let old = store.slots.count() as u64;
            if old >= view.max(wanted as u64).min(most) {
                return None;
            }
        }
        let slots = slots.min(most);
        let rest = self.limit().saturating_sub(slots * SLOT_BYTES) / (CHUNK_BYTES + 4);
        let chunks = (slots * SLOT_CHUNKS)
            .min(rest)
            .min(binding / CHUNK_BYTES)
            .max(16);
        Some((slots as u32, chunks as u32))
    }

    /// Makes the tiles of a pass ready, and gives what the pass reads its
    /// band edges from. `wait`: the pass gets all tiles. `exact`: the pass
    /// can read the texels until its tiles are ready.
    #[expect(clippy::too_many_arguments)]
    pub fn prepare(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: Option<&CachePipelines>,
        layer: LayerKey,
        map: MapKey,
        look: &Look<'_>,
        mesh: Option<&FlatMesh>,
        source: &Source<'_>,
        busy: &Arc<Busy>,
        wait: bool,
        exact: bool,
    ) -> Edges {
        let key = (layer, map);
        let out = match pipelines {
            Some(pipelines) if self.able && !self.options.off => {
                let mut out = Edges::Exact;
                // A pass that waits can find the pool full, and it then makes
                // the tiles again.
                for _ in 0..3 {
                    let made = self.frame_tiles(
                        device, queue, pipelines, key, look, mesh, source, busy, wait, exact,
                    );
                    out = made.0;
                    if !wait || !made.1 {
                        break;
                    }
                }
                out
            }
            _ => Edges::Exact,
        };
        match out {
            Edges::Exact | Edges::Later => self.stats.exact += 1,
            Edges::Cached { complete, .. } => {
                self.stats.cached += 1;
                self.pending |= !complete;
            }
        }
        out
    }

    /// The cache of a pass that `prepare` ran for in this frame, for another
    /// pass with the same stops and the same view. `None` if that pass read
    /// the texels.
    pub fn shared(
        &self,
        layer: LayerKey,
        map: MapKey,
        look: &Look<'_>,
        mesh: Option<&FlatMesh>,
    ) -> Option<Edges> {
        let entry = self.entries.get(&(layer, map))?;
        let u = look.uniforms;
        let same = entry.seen == self.frame
            && !entry.exact
            && entry.count == u.edge_info[0] as u32
            && entry.stops == u.edge_stops
            && entry.view.as_ref()?.0 == look.hash(mesh);
        let (store, _, group) = entry.group.as_ref()?;
        (same && !self.options.off && *store == self.stores).then(|| Edges::Cached {
            group: group.clone(),
            stamp: entry.stamp,
            complete: true,
        })
    }

    /// Returns also true if the pool was full.
    #[expect(clippy::too_many_arguments)]
    fn frame_tiles(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &CachePipelines,
        key: (LayerKey, MapKey),
        look: &Look<'_>,
        mesh: Option<&FlatMesh>,
        source: &Source<'_>,
        busy: &Arc<Busy>,
        wait: bool,
        exact: bool,
    ) -> (Edges, bool) {
        let u = look.uniforms;
        let count = u.edge_info[0] as u32;
        if count == 0 {
            if self.entries.contains_key(&key) {
                self.drop_entry(key);
            }
            return (Edges::Exact, false);
        }
        let frame = self.frame;
        self.read_report();

        // The entry, with the stops and the tiles of the view.
        let last_id = &mut self.last_id;
        let entry = self.entries.entry(key).or_insert_with(|| {
            *last_id += 1;
            Entry::new(device, *last_id, look.face_size)
        });
        entry.seen = frame;
        let hash = look.hash(mesh);
        let tiles = match &entry.view {
            Some((old, tiles)) if *old == hash => tiles.clone(),
            _ => {
                let tiles = Arc::new(view::wanted(look, mesh));
                entry.view = Some((hash, tiles.clone()));
                tiles
            }
        };
        let new_stops = entry.count != count || entry.stops != u.edge_stops;
        if new_stops {
            // The first tiles of a new entry do not wait.
            entry.changed = if entry.count == 0 { 0 } else { frame };
            entry.count = count;
            entry.stops = u.edge_stops;
            entry.exact = true;
        }
        if new_stops {
            self.too_big = None;
            self.drop_tiles(key);
        }
        let wanted: usize = (self.entries.values())
            .filter(|entry| entry.seen + 1 >= frame)
            .filter_map(|entry| Some(entry.view.as_ref()?.1.len()))
            .sum();
        self.stats.wanted = tiles.len() as u32;

        // The memory.
        let size = [look.clip[2] - look.clip[0], look.clip[3] - look.clip[1]].map(f64::from);
        let points = size[0].max(0.0) * size[1].max(0.0) / f64::from(u.globe[3]).max(0.1).powi(2);
        if let Some((slots, chunks)) = self.size(device, points, wanted) {
            self.renew(device, slots, chunks);
        }
        let Some(store) = &self.store else {
            return (Edges::Exact, false);
        };
        if self.too_big.is_some_and(|big| wanted < big * 3 / 4) {
            self.too_big = None;
        }
        if wanted > store.slots.count() || self.too_big.is_some() {
            self.stats.missing = tiles.len() as u32;
            if let Some(entry) = self.entries.get_mut(&key) {
                entry.exact = true;
            }
            return (Edges::Exact, false);
        }

        let jobs = self.jobs(key, &tiles, wait);
        let ran = !jobs.is_empty() || !self.free.is_empty();
        if ran {
            self.run(device, queue, pipelines, key, source, &jobs);
        }
        let mut full = false;
        if self.report_due {
            self.ask_report(device, queue, busy);
            if wait {
                let _ = device.poll(wgpu::PollType::wait_indefinitely());
                full = self.read_report();
            }
        }
        for entry in self.entries.values_mut() {
            entry.write_pages(queue);
        }
        let (Some(entry), Some(store)) = (self.entries.get_mut(&key), &self.store) else {
            return (Edges::Exact, full);
        };
        if (entry.exact && (exact || wait)) || full {
            return (Edges::Exact, full);
        }
        let group = entry.group(device, &self.layouts, store, self.stores, source.view);
        let edges = Edges::Cached {
            group,
            stamp: entry.stamp,
            complete: self.stats.missing == 0,
        };
        (edges, false)
    }

    /// Finds the blocks to make in this frame, and puts their tiles in slots.
    fn jobs(
        &mut self,
        key: (LayerKey, MapKey),
        tiles: &[(Tile, f32)],
        wait: bool,
    ) -> Vec<[u32; 4]> {
        let frame = self.frame;
        let face_size = key.1.face_size;
        let (Some(entry), Some(store)) = (self.entries.get_mut(&key), self.store.as_mut()) else {
            return Vec::new();
        };
        let mut missing: Vec<(Tile, f32)> = Vec::new();
        for (tile, distance) in tiles {
            if store.slots.see((entry.id, *tile), frame).is_none() {
                missing.push((*tile, *distance));
            }
        }
        // The changed blocks of the tiles that the view reads. The other
        // changed tiles go away.
        let shown: HashSet<Tile> = match entry.dirty.is_empty() {
            true => HashSet::new(),
            false => tiles.iter().map(|(tile, _)| *tile).collect(),
        };
        let mut dirty: Vec<(Tile, u64)> = entry.dirty.drain().collect();
        dirty.sort_unstable();
        let seen = |tile: &Tile| shown.contains(tile);
        let blocks: u32 = (dirty.iter().filter(|(tile, _)| seen(tile)))
            .map(|(_, blocks)| blocks.count_ones())
            .sum();
        let large = !wait && blocks > self.change_budget;
        let mut jobs = Vec::new();
        let mut gone = Vec::new();
        for (tile, blocks) in dirty {
            match store.slots.get((entry.id, tile)) {
                Some(slot) if !large && seen(&tile) => {
                    push_jobs(&mut jobs, slot, tile, blocks);
                    *self.free.entry(slot).or_default() |= blocks;
                }
                _ => gone.push(tile),
            }
        }
        self.stats.made_blocks += jobs.len() as u64;
        self.change_budget = self.change_budget.saturating_sub(blocks);
        if large {
            entry.exact = true;
            entry.changed = frame;
            missing.extend(tiles.iter().filter(|(tile, _)| gone.contains(tile)));
        }
        let quiet = !entry.exact || entry.changed == 0 || frame >= entry.changed + QUIET;
        for tile in gone {
            self.drop_tile(key, tile);
        }

        // The missing tiles, nearest to the middle first.
        let (Some(entry), Some(store)) = (self.entries.get_mut(&key), self.store.as_mut()) else {
            return jobs;
        };
        missing.sort_unstable_by(|a, b| a.1.total_cmp(&b.1).then(a.0.cmp(&b.0)));
        let most = match (wait, quiet) {
            (true, _) => missing.len(),
            (false, true) => self.budget.min(missing.len()),
            (false, false) => 0,
        };
        let mut out = Vec::new();
        let mut made = 0;
        for (tile, _) in &missing[..most] {
            let Some((slot, old)) = store.slots.put((entry.id, *tile), frame) else {
                break;
            };
            out.extend(old);
            entry.set_page(face_size, *tile, slot + 1);
            entry.levels |= 1 << tile.level();
            push_jobs(&mut jobs, slot, *tile, u64::MAX);
            self.free.insert(slot, u64::MAX);
            made += 1;
            entry.stamp += 1;
        }
        self.stats.made_tiles += made as u64;
        self.stats.tiles = store.slots.used() as u32;
        self.budget -= if wait { 0 } else { made };
        self.stats.evicted += out.len() as u64;
        let missing = missing.len() - made;
        self.stats.missing = missing as u32;
        if missing == 0 {
            entry.exact = false;
        } else {
            self.pending = true;
        }
        for (id, tile) in out {
            self.forget(id, tile);
        }
        jobs
    }

    /// Takes a tile that lost its slot out of the table of its entry.
    fn forget(&mut self, id: u32, tile: Tile) {
        if let Some((key, entry)) = self.entries.iter_mut().find(|(_, entry)| entry.id == id) {
            entry.set_page(key.1.face_size, tile, 0);
            entry.dirty.remove(&tile);
        }
    }

    /// Makes an empty store.
    fn renew(&mut self, device: &wgpu::Device, slots: u32, chunks: u32) {
        self.drop_all();
        // The old store goes away before the new one takes memory.
        self.drop_store();
        self.stores += 1;
        let store = Store::new(device, &self.layouts, slots, chunks);
        self.stats.slots = slots;
        self.stats.chunks = chunks;
        self.stats.bytes = store.bytes();
        self.store = Some(store);
    }

    /// Takes the tiles of all entries out of the cache.
    fn drop_all(&mut self) {
        let keys: Vec<_> = self.entries.keys().copied().collect();
        for key in keys {
            self.drop_tiles(key);
            if let Some(entry) = self.entries.get_mut(&key) {
                entry.exact = true;
                entry.changed = 0;
            }
        }
    }

    /// Runs the shaders on the blocks of `free` and of `jobs`.
    fn run(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        pipelines: &CachePipelines,
        key: (LayerKey, MapKey),
        source: &Source<'_>,
        jobs: &[[u32; 4]],
    ) {
        let (Some(entry), Some(store)) = (self.entries.get(&key), self.store.as_ref()) else {
            return;
        };
        let mut all: Vec<[u32; 4]> = Vec::new();
        for (slot, blocks) in std::mem::take(&mut self.free) {
            let own = (0..TILE_BLOCKS).filter(|block| blocks >> block & 1 == 1);
            all.extend(own.map(|block| [slot * TILE_BLOCKS + block, 0, 0, 0]));
        }
        let free = all.len() as u32;
        all.extend(jobs);
        self.serial += 1;
        let build = Build {
            stops: entry.stops,
            info: [entry.count, key.1.face_size, free, jobs.len() as u32],
            serial: [self.serial, 0, 0, 0],
        };
        let buffer = |label, contents: &[u8], usage| {
            device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let build = buffer(
            "band edge build",
            bytemuck::bytes_of(&build),
            wgpu::BufferUsages::UNIFORM,
        );
        let list = buffer(
            "band edge jobs",
            bytemuck::cast_slice(&all),
            wgpu::BufferUsages::STORAGE,
        );
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("band edge jobs"),
            layout: &self.layouts.jobs,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: build.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: list.as_entire_binding(),
                },
            ],
        });
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("band edge cache"),
        });
        {
            let time = vale_gpu_time::pass(device, "band edge cache");
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("band edge cache"),
                timestamp_writes: time.as_ref().map(|t| t.compute()),
            });
            pass.set_bind_group(0, &group, &[]);
            pass.set_bind_group(1, source.tiles, &[]);
            pass.set_bind_group(2, source.levels, &[]);
            pass.set_bind_group(3, &store.group, &[]);
            for (pipeline, count) in [
                (&pipelines.free, free),
                (&pipelines.open, 1),
                (&pipelines.build, jobs.len() as u32),
                (&pipelines.close, 1),
            ] {
                if count > 0 {
                    pass.set_pipeline(pipeline);
                    pass.dispatch_workgroups(count.min(ROW), count.div_ceil(ROW), 1);
                }
            }
        }
        queue.submit([encoder.finish()]);
        self.report_due = true;
    }

    /// Copies the counts of the store to the CPU, if no copy is on its way.
    fn ask_report(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, busy: &Arc<Busy>) {
        let Some(store) = &self.store else {
            return;
        };
        {
            let mut report = self.report.lock().expect("no panic holds the lock");
            if report.1 {
                self.pending = true;
                return;
            }
            report.1 = true;
        }
        self.report_due = false;
        let size = u64::from(CHUNKS_HEADER) * 4;
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("band edge report"),
            size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&store.free, 0, &buffer, 0, size);
        queue.submit([encoder.finish()]);
        let (out, serial, token) = (self.report.clone(), self.serial, busy.token());
        let mapped = buffer.clone();
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            let mut words = [0u32; CHUNKS_HEADER as usize];
            if result.is_ok()
                && let Ok(bytes) = mapped.get_mapped_range(..)
            {
                bytemuck::cast_slice_mut(&mut words).copy_from_slice(&bytes);
            }
            let report = Report {
                free: words[0].cast_signed(),
                failed: words[2],
                cut: words[3],
                valid: words[4] == serial,
            };
            *out.lock().expect("no panic holds the lock") = (Some(report), false);
            drop(token);
        });
    }

    /// Follows the counts that the GPU gave back. Returns true if blocks found
    /// no chunks.
    fn read_report(&mut self) -> bool {
        let report = self
            .report
            .lock()
            .expect("no panic holds the lock")
            .0
            .take();
        let (Some(report), Some(store)) = (report, self.store.as_mut()) else {
            return false;
        };
        self.stats.free_chunks = report.free;
        self.stats.cut = report.cut;
        self.stats.failed = report.failed;
        if report.failed > self.failed || !report.valid {
            // The blocks with no chunks show no edges, so all tiles are made
            // again, without the tiles that the view does not read.
            let read = (self.entries.values())
                .filter(|entry| entry.seen + 1 >= self.frame)
                .filter_map(|entry| Some(entry.view.as_ref()?.1.len()))
                .sum::<usize>();
            let alone = store.slots.used() <= read + read / 16;
            self.failed = report.failed;
            self.too_big = (alone && report.valid).then_some(read);
            self.drop_all();
            if !report.valid {
                // The GPU lost the commands, so its lists are not known.
                self.drop_store();
            }
            return true;
        }
        if report.free < (store.chunks / 8).cast_signed() {
            let count = store.slots.used() / 8 + 1;
            let old = store.slots.oldest(count, self.frame.saturating_sub(1));
            for (id, tile) in old {
                let key = self
                    .entries
                    .iter()
                    .find(|(_, e)| e.id == id)
                    .map(|(key, _)| *key);
                if let Some(key) = key {
                    self.drop_tile(key, tile);
                    self.stats.evicted += 1;
                }
            }
        }
        false
    }
}

/// Adds the blocks of a tile to the work of the shader.
fn push_jobs(jobs: &mut Vec<[u32; 4]>, slot: u32, tile: Tile, blocks: u64) {
    for block in (0..TILE_BLOCKS).filter(|block| blocks >> block & 1 == 1) {
        let [x, y] = tile.cell(block);
        let level = tile.level() | tile.face() << 8;
        jobs.push([slot * TILE_BLOCKS + block, level, x, y]);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tile_gives_the_blocks_of_a_rectangle() {
        let tile = Tile::new(3, 5, 2, 1);
        assert_eq!(
            (tile.level(), tile.face(), tile.x(), tile.y()),
            (3, 5, 2, 1)
        );
        assert_eq!(tile.cell(10), [2 * TILE + 16, TILE + 8]);
        let rect = |low, high| Rect { low, high };
        assert_eq!(tile.blocks(rect([0, 0], [1000, 1000])), u64::MAX);
        assert_eq!(tile.blocks(rect([0, 0], [128, 1000])), 0);
        assert_eq!(tile.blocks(rect([136, 64], [145, 72])), 0b110);
        assert_eq!(tile.blocks(rect([191, 127], [192, 128])), 1 << 63);
    }

    #[test]
    fn the_table_of_an_entry_has_a_place_for_each_tile() {
        for face_size in [64, 512, 8192] {
            for level in 0..=max_level(face_size) {
                let last = (cells(face_size, level) - 1) / TILE;
                assert!(last <= level_size(face_size, level) / TILE);
            }
        }
    }

    #[test]
    fn the_free_list_has_each_chunk_one_time() {
        let list = free_list(5);
        assert_eq!(list[0], 5);
        assert_eq!(list[CHUNKS_HEADER as usize..], [5, 4, 3, 2, 1]);
    }

    #[test]
    fn a_level_has_edges_where_a_texel_is_larger_than_a_point() {
        assert_eq!(strength(0.25, 2), 0.0);
        assert_eq!(strength(0.25, 3), 1.0);
        assert!((0.4..0.6).contains(&strength(1.5, 0)));
    }
}
