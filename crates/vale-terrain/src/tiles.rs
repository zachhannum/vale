//! The tiles of a heightmap on the GPU: a pool of tiles, and a table from the
//! place of a tile on a face to its place in the pool.
//!
//! A tile that has no entry in the table reads as the base level, and it
//! takes no memory. The pool grows in chunks, and each chunk is one texture.
//! A texture does not move its texels to a larger one, so the pool never
//! holds two copies of a tile.

use std::num::NonZeroU64;
use std::sync::Mutex;

use crate::cube::FACES;
use crate::gpu::{Readback, read_rect};
use crate::heightmap::{TILE_SIZE, TexelRect};

/// The shader source of the table and the pool, for bind group 1. The
/// function `tile_level` reads one texel, and `tile_level_of` reads one texel
/// of a level.
pub const TILES_WGSL: &str = include_str!("tiles.wgsl");

/// The largest number of chunks. The same number as the chunk bindings of
/// `tiles.wgsl`.
const CHUNKS: usize = 8;

/// The number of tiles along one side of a layer of a chunk.
const LAYER_TILES: usize = 8;

/// The number of tiles in one layer.
const LAYER_SLOTS: u32 = (LAYER_TILES * LAYER_TILES) as u32;

const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Uint;

const TABLE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;

/// The values of `Tiles` in `tiles.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    base: u32,
    tile: u32,
    levels: u32,
    pad: u32,
}

/// The place of one tile in the pool.
#[derive(Clone, Copy)]
pub(crate) struct Slot {
    pub chunk: usize,
    pub layer: u32,
    /// The first texel of the tile in the layer.
    pub x: usize,
    pub y: usize,
}

struct Chunk {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
}

pub(crate) struct Pool {
    n: usize,
    tile: usize,
    /// The number of tiles along one side of a face of level 0.
    per_side: usize,
    /// The number of levels in the pool. Level `k` has `max(1, n >> k)`
    /// texels along one side of a face.
    levels: usize,
    /// The pool has a start set after the levels: one more level in the
    /// table, with the size of level 0. It holds the texels of level 0 from
    /// the start of a stroke. A start tile has its own slot, or it shares
    /// the slot of its tile of level 0.
    start: bool,
    /// The number of start tiles with their own slot.
    starts: u32,
    /// The number of tiles of all levels, without the start set.
    level_tiles: u32,
    base: u16,
    /// The slot of each tile plus 1, level by level, face by face, in row
    /// order. 0 is a tile that has no memory. Each face of each level has
    /// the size of a face of level 0.
    table: Vec<u32>,
    table_texture: wgpu::Texture,
    table_view: wgpu::TextureView,
    uniforms: wgpu::Buffer,
    chunks: Vec<Chunk>,
    /// The layers of all chunks for a heightmap with memory in each tile,
    /// and for each start tile if the chunks have room.
    layers: u32,
    /// The first slot that no tile used.
    next: u32,
    /// The slots of the tiles that lost their memory.
    free: Vec<u32>,
    /// The texture of a chunk binding that has no chunk.
    no_chunk: wgpu::TextureView,
    layout: wgpu::BindGroupLayout,
    bind_group: wgpu::BindGroup,
}

/// The number of layers to give a texture that a shader reads as an array of
/// `layers` layers.
///
/// On OpenGL, wgpu takes the kind of a texture from its size. One layer is a
/// plain texture, and a multiple of 6 square layers is a cube map. A shader
/// that reads such a texture as an array gets zeros. One more layer, with no
/// data, makes it an array.
pub fn array_layers(device: &wgpu::Device, layers: u32) -> u32 {
    let gl = device.adapter_info().backend == wgpu::Backend::Gl;
    let other_kind = layers == 1 || layers.is_multiple_of(FACES as u32);
    layers + u32::from(gl && other_kind)
}

fn array_view(texture: &wgpu::Texture) -> wgpu::TextureView {
    texture.create_view(&wgpu::TextureViewDescriptor {
        dimension: Some(wgpu::TextureViewDimension::D2Array),
        ..Default::default()
    })
}

/// A texture that a shader reads as an array of `size[2]` layers.
fn texture(
    device: &wgpu::Device,
    label: &str,
    format: wgpu::TextureFormat,
    size: [u32; 3],
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some(label),
        size: wgpu::Extent3d {
            width: size[0],
            height: size[1],
            depth_or_array_layers: array_layers(device, size[2]),
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        view_formats: &[],
    })
}

/// The number of texels along one side of a face of a level, for a face of
/// `n` texels at level 0. The same size as in `field.wgsl`.
fn level_size(n: usize, level: usize) -> usize {
    (n >> level).max(1)
}

/// The place of a tile in the table: level by level, face by face, in row
/// order. Each face of each level has `per_side` by `per_side` entries.
fn table_index(per_side: usize, level: usize, face: usize, tx: usize, ty: usize) -> usize {
    ((level * FACES + face) * per_side + ty) * per_side + tx
}

/// The first layer of a chunk, in the count of the layers of all chunks.
fn first_layer(chunk: usize) -> u32 {
    match chunk {
        0 => 0,
        _ => 1 << (chunk - 1),
    }
}

/// The layout of the bind group of the table and the pool, for bind group 1
/// of a shader that starts with `TILES_WGSL`. Each `GpuHeightmap` and each
/// `GpuTiles` makes its bind group for this layout. Thus a pipeline with this
/// layout draws from each of them.
pub fn tiles_layout(device: &wgpu::Device) -> wgpu::BindGroupLayout {
    let texture_entry = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Uint,
            view_dimension: wgpu::TextureViewDimension::D2Array,
            multisampled: false,
        },
        count: None,
    };
    let mut entries = vec![wgpu::BindGroupLayoutEntry {
        binding: 0,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: NonZeroU64::new(size_of::<Uniforms>() as u64),
        },
        count: None,
    }];
    entries.extend((1..=1 + CHUNKS as u32).map(texture_entry));
    device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("tiles"),
        entries: &entries,
    })
}

impl Pool {
    /// A pool of `levels` levels with no memory in each tile. Each texel
    /// reads as `base`.
    pub fn new(device: &wgpu::Device, n: usize, tile: usize, base: u16, levels: usize) -> Pool {
        Pool::with_layout(device, n, tile, base, levels, false, tiles_layout(device))
    }

    /// The same as `new`, with a bind group for `layout`, which is a
    /// `tiles_layout`. With `start`, the pool has a start set.
    pub fn with_layout(
        device: &wgpu::Device,
        n: usize,
        tile: usize,
        base: u16,
        levels: usize,
        start: bool,
        layout: wgpu::BindGroupLayout,
    ) -> Pool {
        assert!(levels >= 1, "a pool has one level at least");
        let per_side = n.div_ceil(tile);
        let tiles: u32 = (0..levels)
            .map(|level| {
                let side = level_size(n, level).div_ceil(tile);
                (FACES * side * side) as u32
            })
            .sum();
        assert!(
            tiles.div_ceil(LAYER_SLOTS) <= first_layer(CHUNKS),
            "the pool holds {tiles} tiles at most"
        );
        let start_tiles = if start {
            FACES * per_side * per_side
        } else {
            0
        };
        let layers = (tiles + start_tiles as u32)
            .div_ceil(LAYER_SLOTS)
            .min(first_layer(CHUNKS));
        let table_levels = levels + usize::from(start);
        let table_texture = texture(
            device,
            "tile table",
            TABLE_FORMAT,
            [
                per_side as u32,
                per_side as u32,
                (table_levels * FACES) as u32,
            ],
            wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        );
        let table_view = array_view(&table_texture);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("tiles"),
            size: size_of::<Uniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: true,
        });
        let values = Uniforms {
            base: u32::from(base),
            tile: tile as u32,
            levels: levels as u32,
            pad: 0,
        };
        uniforms
            .get_mapped_range_mut(..)
            .expect("the buffer is mapped")
            .copy_from_slice(bytemuck::bytes_of(&values));
        uniforms.unmap();
        let no_chunk = array_view(&texture(
            device,
            "no tile chunk",
            FORMAT,
            [1, 1, 1],
            wgpu::TextureUsages::TEXTURE_BINDING,
        ));

        let bind_group = bind(device, &layout, &uniforms, &table_view, &[], &no_chunk);

        Pool {
            n,
            tile,
            per_side,
            levels,
            start,
            starts: 0,
            level_tiles: tiles,
            base,
            table: vec![0; table_levels * FACES * per_side * per_side],
            table_texture,
            table_view,
            uniforms,
            chunks: Vec::new(),
            layers,
            next: 0,
            free: Vec::new(),
            no_chunk,
            layout,
            bind_group,
        }
    }

    pub fn layout(&self) -> &wgpu::BindGroupLayout {
        &self.layout
    }

    /// The table and the chunks. A new chunk makes a new bind group.
    pub fn bind_group(&self) -> &wgpu::BindGroup {
        &self.bind_group
    }

    pub fn base(&self) -> u16 {
        self.base
    }

    pub fn allocated_tiles(&self) -> usize {
        (self.next as usize) - self.free.len()
    }

    /// The memory of the table and the chunks, in bytes, without the layers
    /// that `array_layers` adds.
    pub fn memory_bytes(&self) -> usize {
        let layer = LAYER_TILES * self.tile;
        let layers: u32 = (0..self.chunks.len()).map(|c| self.chunk_layers(c)).sum();
        self.table.len() * size_of::<u32>() + layers as usize * layer * layer * size_of::<u16>()
    }

    pub fn chunk(&self, slot: Slot) -> &wgpu::Texture {
        &self.chunks[slot.chunk].texture
    }

    /// Each chunk has as many layers as all chunks before it. Thus the pool
    /// has at most two times the memory of its tiles, plus one layer.
    fn chunk_layers(&self, chunk: usize) -> u32 {
        let first = first_layer(chunk);
        first.max(1).min(self.layers - first)
    }

    fn place(&self, slot: u32) -> Slot {
        let (layer, at) = (slot / LAYER_SLOTS, (slot % LAYER_SLOTS) as usize);
        let chunk = match layer {
            0 => 0,
            _ => layer.ilog2() as usize + 1,
        };
        Slot {
            chunk,
            layer: layer - first_layer(chunk),
            x: at % LAYER_TILES * self.tile,
            y: at / LAYER_TILES * self.tile,
        }
    }

    /// The level of the start set in the table. A start tile has the
    /// texels of its tile of level 0.
    pub fn start_level(&self) -> usize {
        debug_assert!(self.start, "the pool has a start set");
        self.levels
    }

    /// The number of texels along one side of a face of a level. The start
    /// set has the size of level 0.
    fn side(&self, level: usize) -> usize {
        if level == self.levels {
            self.n
        } else {
            level_size(self.n, level)
        }
    }

    /// The texels of one tile of a level, clipped to the face.
    pub fn tile_rect(&self, level: usize, tx: usize, ty: usize) -> TexelRect {
        let n = self.side(level);
        TexelRect {
            x0: tx * self.tile,
            y0: ty * self.tile,
            x1: ((tx + 1) * self.tile).min(n),
            y1: ((ty + 1) * self.tile).min(n),
        }
    }

    /// Each tile of a level that has texels in `rect`: its column, its row,
    /// and the texels of `rect` in it.
    pub fn tiles_in(&self, level: usize, rect: TexelRect) -> Vec<(usize, usize, TexelRect)> {
        let mut tiles = Vec::new();
        for ty in rect.y0 / self.tile..rect.y1.div_ceil(self.tile) {
            for tx in rect.x0 / self.tile..rect.x1.div_ceil(self.tile) {
                let tile = self.tile_rect(level, tx, ty);
                let part = TexelRect {
                    x0: rect.x0.max(tile.x0),
                    y0: rect.y0.max(tile.y0),
                    x1: rect.x1.min(tile.x1),
                    y1: rect.y1.min(tile.y1),
                };
                tiles.push((tx, ty, part));
            }
        }
        tiles
    }

    /// Is `part` the full tile?
    pub fn is_full(&self, level: usize, tx: usize, ty: usize, part: TexelRect) -> bool {
        part == self.tile_rect(level, tx, ty)
    }

    /// The layer of the table texture for a face of a level.
    fn table_layer(face: usize, level: usize) -> usize {
        level * FACES + face
    }

    fn index(&self, level: usize, face: usize, tx: usize, ty: usize) -> usize {
        table_index(self.per_side, level, face, tx, ty)
    }

    /// The slot of a tile, or `None` if the tile has no memory.
    pub fn slot(&self, level: usize, face: usize, tx: usize, ty: usize) -> Option<Slot> {
        match self.table[self.index(level, face, tx, ty)] {
            0 => None,
            slot => Some(self.place(slot - 1)),
        }
    }

    /// The first texel of a slot that holds a texel of its tile.
    pub fn texels(&self, slot: Slot, x: usize, y: usize) -> wgpu::TexelCopyTextureInfo<'_> {
        wgpu::TexelCopyTextureInfo {
            texture: self.chunk(slot),
            mip_level: 0,
            origin: wgpu::Origin3d {
                x: (slot.x + x % self.tile) as u32,
                y: (slot.y + y % self.tile) as u32,
                z: slot.layer,
            },
            aspect: wgpu::TextureAspect::All,
        }
    }

    fn write_entry(&self, queue: &wgpu::Queue, layer: usize, tx: usize, ty: usize, entry: u32) {
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.table_texture,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: tx as u32,
                    y: ty as u32,
                    z: layer as u32,
                },
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::bytes_of(&entry),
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

    /// The slot of a tile. A tile that has no memory gets a slot. With
    /// `fill`, its texels get the base level.
    ///
    /// The table and the fill go to the GPU at the next submit, before the
    /// commands of each encoder in that submit. A command from before this
    /// call then reads the base level from the slot, as it did from the
    /// table. Without `fill`, the caller writes each texel of the tile in the
    /// same way.
    #[allow(clippy::too_many_arguments)]
    pub fn ensure(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        level: usize,
        face: usize,
        tx: usize,
        ty: usize,
        fill: bool,
    ) -> Slot {
        if let Some(slot) = self.slot(level, face, tx, ty) {
            return slot;
        }
        let number = self.free.pop().unwrap_or_else(|| {
            self.next += 1;
            self.next - 1
        });
        self.fill_slot(device, queue, number, fill);
        self.map(queue, level, face, tx, ty, number)
    }

    /// The slot of a start tile, as `ensure` gives it with no fill. Returns
    /// `None` and changes nothing if the pool has no room for it. Each tile
    /// of the levels keeps room for its slot.
    pub fn try_ensure_start(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        face: usize,
        tx: usize,
        ty: usize,
    ) -> Option<Slot> {
        let level = self.start_level();
        if let Some(slot) = self.slot(level, face, tx, ty) {
            return Some(slot);
        }
        if self.level_tiles + self.starts >= self.layers * LAYER_SLOTS {
            return None;
        }
        self.starts += 1;
        Some(self.ensure(device, queue, level, face, tx, ty, false))
    }

    /// Gives a start tile the slot of its tile of level 0. The tile of level
    /// 0 has memory.
    pub fn share_start(&mut self, queue: &wgpu::Queue, face: usize, tx: usize, ty: usize) {
        let number = self.table[self.index(0, face, tx, ty)];
        assert_ne!(number, 0, "the tile of level 0 has memory");
        let level = self.start_level();
        self.map(queue, level, face, tx, ty, number - 1);
    }

    /// Takes a start tile away. It frees its slot, or it stops sharing the
    /// slot of its tile of level 0. The change runs at the next submit, as
    /// that of `ensure` does.
    pub fn release_start(&mut self, queue: &wgpu::Queue, face: usize, tx: usize, ty: usize) {
        let level = self.start_level();
        let index = self.index(level, face, tx, ty);
        let entry = self.table[index];
        if entry != 0 && entry == self.table[self.index(0, face, tx, ty)] {
            self.unmap(queue, level, face, tx, ty);
        } else {
            self.release(queue, level, face, tx, ty);
        }
    }

    /// Gives a slot its chunk, and with `fill` the base level in each texel.
    fn fill_slot(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, number: u32, fill: bool) {
        let slot = self.place(number);
        if slot.chunk == self.chunks.len() {
            let side = (LAYER_TILES * self.tile) as u32;
            let texture = texture(
                device,
                "tile chunk",
                FORMAT,
                [side, side, self.chunk_layers(slot.chunk)],
                wgpu::TextureUsages::TEXTURE_BINDING
                    | wgpu::TextureUsages::COPY_DST
                    | wgpu::TextureUsages::COPY_SRC,
            );
            let view = array_view(&texture);
            self.chunks.push(Chunk { texture, view });
            self.bind(device);
        }
        if fill {
            let side = self.tile as u32;
            queue.write_texture(
                self.texels(slot, 0, 0),
                bytemuck::cast_slice(&vec![self.base; self.tile * self.tile]),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(side * 2),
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

    /// Puts slot `number` in the table for a tile.
    fn map(
        &mut self,
        queue: &wgpu::Queue,
        level: usize,
        face: usize,
        tx: usize,
        ty: usize,
        number: u32,
    ) -> Slot {
        let slot = self.place(number);
        let index = self.index(level, face, tx, ty);
        self.table[index] = number + 1;
        let place = (slot.x / self.tile) as u32
            | ((slot.y / self.tile) as u32) << 8
            | slot.layer << 16
            | (slot.chunk as u32) << 24;
        let layer = Pool::table_layer(face, level);
        self.write_entry(queue, layer, tx, ty, place + 1);
        slot
    }

    /// Takes the memory from a tile. The tile then reads as the base level.
    /// The change runs at the next submit, as that of `ensure` does.
    pub fn release(
        &mut self,
        queue: &wgpu::Queue,
        level: usize,
        face: usize,
        tx: usize,
        ty: usize,
    ) {
        let index = self.index(level, face, tx, ty);
        let entry = self.table[index];
        if entry == 0 {
            return;
        }
        // A start tile that shares the slot stops sharing it.
        if self.start && level == 0 {
            let start = self.index(self.levels, face, tx, ty);
            if self.table[start] == entry {
                self.unmap(queue, self.levels, face, tx, ty);
            }
        }
        if self.start && level == self.levels {
            self.starts -= 1;
        }
        self.unmap(queue, level, face, tx, ty);
        self.free.push(entry - 1);
    }

    /// Takes a tile out of the table, and keeps its slot in use.
    fn unmap(&mut self, queue: &wgpu::Queue, level: usize, face: usize, tx: usize, ty: usize) {
        let index = self.index(level, face, tx, ty);
        if std::mem::take(&mut self.table[index]) != 0 {
            self.write_entry(queue, Pool::table_layer(face, level), tx, ty, 0);
        }
    }

    /// Sets the base level and takes the memory from each tile and each
    /// chunk. The change runs at the next submit, as that of `ensure` does.
    pub fn clear(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, level: u16) {
        self.base = level;
        let uniforms = Uniforms {
            base: u32::from(level),
            tile: self.tile as u32,
            levels: self.levels as u32,
            pad: 0,
        };
        queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        self.table.fill(0);
        let side = self.per_side as u32;
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &self.table_texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            bytemuck::cast_slice(&self.table),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(side * 4),
                rows_per_image: Some(side),
            },
            wgpu::Extent3d {
                depth_or_array_layers: (self.table.len() / (self.per_side * self.per_side)) as u32,
                ..self.table_texture.size()
            },
        );
        self.next = 0;
        self.starts = 0;
        self.free.clear();
        if !self.chunks.is_empty() {
            self.chunks.clear();
            self.bind(device);
        }
    }

    /// Writes the texels of a rectangle of a level, row by row. A tile gets
    /// memory when it gets a level other than the base level. A tile that
    /// gets the base level in each texel loses its memory. The change runs
    /// at the next submit, as that of `ensure` does.
    pub fn upload(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        level: usize,
        face: usize,
        rect: TexelRect,
        data: &[u16],
    ) {
        let width = rect.x1 - rect.x0;
        let mut levels = Vec::new();
        for (tx, ty, part) in self.tiles_in(level, rect) {
            levels.clear();
            for y in part.y0..part.y1 {
                let row = (y - rect.y0) * width;
                levels.extend_from_slice(&data[row + part.x0 - rect.x0..row + part.x1 - rect.x0]);
            }
            let full = self.is_full(level, tx, ty, part);
            if levels.iter().all(|value| *value == self.base) {
                if full {
                    self.release(queue, level, face, tx, ty);
                    continue;
                }
                if self.slot(level, face, tx, ty).is_none() {
                    continue;
                }
            }
            let slot = self.ensure(device, queue, level, face, tx, ty, !full);
            let size = wgpu::Extent3d {
                width: (part.x1 - part.x0) as u32,
                height: (part.y1 - part.y0) as u32,
                depth_or_array_layers: 1,
            };
            queue.write_texture(
                self.texels(slot, part.x0, part.y0),
                bytemuck::cast_slice(&levels),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size.width * 2),
                    rows_per_image: Some(size.height),
                },
                size,
            );
        }
    }

    fn bind(&mut self, device: &wgpu::Device) {
        let views: Vec<_> = self.chunks.iter().map(|chunk| &chunk.view).collect();
        self.bind_group = bind(
            device,
            &self.layout,
            &self.uniforms,
            &self.table_view,
            &views,
            &self.no_chunk,
        );
    }
}

fn bind(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniforms: &wgpu::Buffer,
    table: &wgpu::TextureView,
    chunks: &[&wgpu::TextureView],
    no_chunk: &wgpu::TextureView,
) -> wgpu::BindGroup {
    let mut entries = vec![
        wgpu::BindGroupEntry {
            binding: 0,
            resource: uniforms.as_entire_binding(),
        },
        wgpu::BindGroupEntry {
            binding: 1,
            resource: wgpu::BindingResource::TextureView(table),
        },
    ];
    for chunk in 0..CHUNKS {
        entries.push(wgpu::BindGroupEntry {
            binding: 2 + chunk as u32,
            resource: wgpu::BindingResource::TextureView(chunks.get(chunk).unwrap_or(&no_chunk)),
        });
    }
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("tiles"),
        layout,
        entries: &entries,
    })
}

/// The tiles of a heightmap in a pool of textures, for a shader that reads
/// them. It has no brush.
pub struct GpuTiles {
    device: wgpu::Device,
    face_size: u32,
    pool: Mutex<Pool>,
    tiles_layout: wgpu::BindGroupLayout,
}

impl GpuTiles {
    /// Makes a map with `face_size` by `face_size` texels on each face, all
    /// at `base`. No tile has memory.
    pub fn new(device: &wgpu::Device, face_size: u32, base: u16) -> GpuTiles {
        GpuTiles::with_tile_size(device, face_size, TILE_SIZE, base)
    }

    /// The same as `new`, with `tile` by `tile` texels in a tile.
    pub fn with_tile_size(
        device: &wgpu::Device,
        face_size: u32,
        tile: usize,
        base: u16,
    ) -> GpuTiles {
        GpuTiles::with_levels(device, face_size, tile, base, 1)
    }

    /// The same as `with_tile_size`, with `levels` levels of the pyramid in
    /// the tiles. Level `k` has `max(1, face_size >> k)` texels along one
    /// side of a face, and each level has its own part of the table. In
    /// `field.wgsl`, a level below `levels` comes from the tiles, and a
    /// higher level comes from the pyramid.
    pub fn with_levels(
        device: &wgpu::Device,
        face_size: u32,
        tile: usize,
        base: u16,
        levels: u32,
    ) -> GpuTiles {
        let pool = Pool::new(device, face_size as usize, tile, base, levels as usize);
        GpuTiles {
            device: device.clone(),
            face_size,
            tiles_layout: pool.layout().clone(),
            pool: Mutex::new(pool),
        }
    }

    pub fn face_size(&self) -> u32 {
        self.face_size
    }

    /// The number of levels in the tiles.
    pub fn levels(&self) -> u32 {
        self.pool().levels as u32
    }

    /// The number of texels along one side of a tile.
    pub fn tile_size(&self) -> usize {
        self.pool().tile
    }

    /// The texels of one tile of a level, clipped to the face of that level.
    pub fn tile_rect(&self, level: u32, tx: usize, ty: usize) -> TexelRect {
        self.pool().tile_rect(level as usize, tx, ty)
    }

    fn pool(&self) -> std::sync::MutexGuard<'_, Pool> {
        self.pool.lock().expect("no thread stops with the lock")
    }

    /// The layout of the bind group that `tiles` returns. A pipeline with the
    /// layout of `tiles_layout` also takes that bind group.
    pub fn tiles_layout(&self) -> &wgpu::BindGroupLayout {
        &self.tiles_layout
    }

    /// The table and the pool of the tiles, for bind group 1 of a shader
    /// that starts with `TILES_WGSL`. A change of the tiles can make a new
    /// bind group, so get it for each pass.
    pub fn tiles(&self) -> wgpu::BindGroup {
        self.pool().bind_group().clone()
    }

    /// The number of tiles that hold memory.
    pub fn allocated_tiles(&self) -> usize {
        self.pool().allocated_tiles()
    }

    /// The memory of the textures, in bytes: the table and the pool of the
    /// tiles.
    pub fn memory_bytes(&self) -> usize {
        self.pool().memory_bytes()
    }

    /// Sets all texels to `base`, and takes the memory from each tile. The
    /// change runs at the next submit, before the commands of each encoder in
    /// that submit.
    pub fn clear(&self, queue: &wgpu::Queue, base: u16) {
        self.pool().clear(&self.device, queue, base);
    }

    /// Writes the texels of a rectangle, row by row. The write runs at the
    /// next submit, before the commands of each encoder in that submit.
    ///
    /// A tile gets memory when it gets a level other than the base level. A
    /// tile that gets the base level in each texel loses its memory.
    pub fn upload(&self, queue: &wgpu::Queue, face: u32, rect: TexelRect, data: &[u16]) {
        self.upload_level(queue, 0, face, rect, data);
    }

    /// The same as `upload`, for a rectangle of a level. `rect` is in the
    /// texels of that level.
    pub fn upload_level(
        &self,
        queue: &wgpu::Queue,
        level: u32,
        face: u32,
        rect: TexelRect,
        data: &[u16],
    ) {
        self.pool().upload(
            &self.device,
            queue,
            level as usize,
            face as usize,
            rect,
            data,
        );
    }

    /// Takes the memory from one tile of a level. The tile then reads as the
    /// base level. The change runs at the next submit, as that of `upload`
    /// does.
    pub fn release_tile(&self, queue: &wgpu::Queue, level: u32, face: u32, tx: usize, ty: usize) {
        self.pool()
            .release(queue, level as usize, face as usize, tx, ty);
    }

    /// Adds a copy of a rectangle to `enc`, for a read on the CPU.
    pub fn read_rect(
        &self,
        device: &wgpu::Device,
        enc: &mut wgpu::CommandEncoder,
        face: u32,
        rect: TexelRect,
    ) -> Readback {
        read_rect(&self.pool(), device, enc, face, rect)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_level_has_its_own_part_of_the_table() {
        let per_side = 4;
        let face = per_side * per_side;
        assert_eq!(table_index(per_side, 0, 0, 0, 0), 0);
        assert_eq!(table_index(per_side, 0, 5, 3, 3), FACES * face - 1);
        assert_eq!(table_index(per_side, 1, 0, 0, 0), FACES * face);
        assert_eq!(
            table_index(per_side, 1, 2, 1, 3),
            (FACES + 2) * face + 3 * per_side + 1
        );
        assert_eq!(Pool::table_layer(2, 1), FACES + 2);
    }

    #[test]
    fn a_level_has_the_face_size_of_the_pyramid() {
        assert_eq!(level_size(64, 0), 64);
        assert_eq!(level_size(64, 1), 32);
        assert_eq!(level_size(45, 1), 22);
        assert_eq!(level_size(1, 3), 1);
    }
}
