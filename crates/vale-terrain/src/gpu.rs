//! The heightmap in wgpu textures, and the brush as a shader.
//!
//! `Heightmap::stamp` is the reference. `GpuHeightmap::stamp` gives the same
//! levels to within the rounding of 32-bit numbers. `Heightmap::erode` is the
//! reference of `GpuHeightmap::erode` in the same way.
//!
//! The textures hold only the tiles that have a level other than the base
//! level. `tiles.rs` has the pool of the tiles.

use std::collections::HashMap;
use std::f64::consts::{FRAC_PI_2, FRAC_PI_4};
use std::num::NonZeroU64;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::abyssal::AbyssalPlan;
use crate::channel::{CURVE_FLOATS, ChannelBuffers, ChannelLines, ChannelShape, WINDOW_BIN_CELLS};
use crate::cube::{Elevation, FACES, face_dir, unwarp};
use crate::erode::{ErodeGrid, ErodeStep};
use crate::flow::{ChannelMap, ChannelWindow, CoarseHeights, WINDOW_CELLS, Window};
use crate::heightmap::{
    Blur, Inlet, InletKind, Limits, Mode, ShoreField, ShoreTile, Stamp, StampPlan, TILE_SIZE,
    TexelRect, UpliftShape, grain_axis, inlet_curves, inlet_ring, irregularity_of, mode_octaves,
    noise_relief, openness, uplift_side,
};
use crate::hotspot::HotspotPlan;
use crate::land::{LAND_FIELD_FLOATS, LandPlan};
use crate::line::{LINE_SEGMENTS, LinePlan, REACH};
use crate::margin::{FIELD_CELLS, FIELD_FLOATS, MARGIN_CELLS, MarginPlan};
use crate::plateau::{PLATEAU_DRAW_TEXELS, PLATEAU_FLOATS, PlateauPlan};
use crate::range::RangePlan;
use crate::ridge::{GUIDE_EXCLUDED, GUIDE_SAMPLES, MAX_RIDGE_GUIDES, RIDGE_HILL_LENGTH, RidgePlan};
use crate::scarp::{LINE_RADIUS, ScarpPlan};
use crate::seamount::{
    BIN_FLOATS, MOAT_HEADER, MOAT_SIDE, PLAN_VOLCANOES, SeamountPlan, VOLCANO_FLOATS,
};
use crate::stamp_kind::StampKind;
use crate::stamp_pipelines::StampPipelines;
use crate::tiles::Pool;
use crate::trench::{FarSide, TrenchMargin, TrenchPlan, arc_front_km};

/// The number of face passes in one batch. One group of stamps takes one pass
/// for each face that it touches.
pub const STAMP_SLOTS: u32 = 256;

/// The largest number of stamps in one group.
pub const GROUP_STAMPS: usize = 32;

/// The number of ocean ridge plans in one batch.
pub const RIDGE_SLOTS: u32 = 8;

/// The number of seamount plans in one batch.
pub const SEAMOUNT_SLOTS: u32 = 8;

/// The bytes of the values of one pass, and of one line plan.
pub(crate) const PASS_BYTES: u64 = size_of::<Uniforms>() as u64;
pub(crate) const LINE_BYTES: u64 = size_of::<RidgeUniforms>() as u64;

/// The most cells along one side of the window of an erode step.
const DROP_CELLS: usize = if MARGIN_CELLS > WINDOW_CELLS {
    MARGIN_CELLS
} else {
    WINDOW_CELLS
};

/// The bytes of the distance field of a margin pass or of a land pass.
pub(crate) const MARGIN_FIELD_BYTES: u32 = {
    let margin = FIELD_CELLS * FIELD_CELLS * FIELD_FLOATS;
    let most = if margin > LAND_FIELD_FLOATS {
        margin
    } else {
        LAND_FIELD_FLOATS
    };
    (most * 4) as u32
};

/// The bytes of one seamount plan: its volcanoes, its moat patch, and its
/// bins.
const SEAMOUNT_BYTES: u32 =
    ((PLAN_VOLCANOES * VOLCANO_FLOATS + MOAT_HEADER + MOAT_SIDE * MOAT_SIDE + BIN_FLOATS) * 4)
        as u32;

/// The size of a slot of the volcano buffer: a seamounts plan or a plateau
/// plan.
pub(crate) const VOLCANO_SLOT_BYTES: u32 = if SEAMOUNT_BYTES > (PLATEAU_FLOATS * 4) as u32 {
    SEAMOUNT_BYTES
} else {
    (PLATEAU_FLOATS * 4) as u32
};

/// A group stops before the stamp that makes its rectangle on a face larger
/// than this number of times the largest stamp rectangle on that face. Each
/// texel of the group rectangle costs one read, one write, and one rectangle
/// test for each stamp. A straight run of `GROUP_STAMPS` stamps at 0.12 of the
/// radius apart covers 3 times one stamp rectangle, and a diagonal run covers
/// 5.5 times.
const UNION_LIMIT: usize = 8;

pub(crate) const FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R16Uint;
/// The format of the nodes of a smooth stamp: the bits of a 32-bit float. Each
/// GPU can draw to it.
pub(crate) const NODE_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
/// The most nodes of a smooth stamp along one side, with those that only the
/// filter on the nodes reads.
pub(crate) const MAX_NODES: u32 = 128;
/// The format of the drop textures: the drop and the rise of a cell.
const DROP_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Uint;

const CHANNEL_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba8Uint;

/// The row size of a texture copy to a buffer is a multiple of this number,
/// in bytes.
pub(crate) const ROW_ALIGN: usize = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT as usize;

/// The values of one stamp on one face. The layout matches `stamp/types.wgsl`.
///
/// The brush can be a few texels wide on a face of 8192 texels. A 32-bit
/// cosine cannot hold such a small angle. Thus the values that need 64 bits
/// are made here, and the shader works with small differences.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct FaceStamp {
    /// The brush center on this face in texels: the whole part and the rest.
    /// The center can be past the face edge.
    center: [i32; 2],
    center_rest: [f32; 2],
    /// The flat face coordinates of the brush center, and the cosine of the
    /// angle of each one.
    flat: [f32; 2],
    cos_center: [f32; 2],
    /// The texels that the stamp can change: x0, y0, x1, y1. The other values
    /// are valid only if the stamp has a rectangle on this face.
    rect: [i32; 4],
    radius: f32,
    hardness: f32,
    flow: f32,
    strength: f32,
    level: f32,
    talus: f32,
    scale: f32,
    seed: u32,
    /// The motion of the push mode.
    motion: [f32; 3],
    /// 0 for the soft noise of the noise mode, 1 for the ridged noise, and 2
    /// for the inverted ridged noise.
    ridged: u32,
    /// The relief setting of the noise mode, and the levels above 0 m where
    /// the noise has its full effect.
    relief: f32,
    relief_span: f32,
    /// The number of octaves of the noise mode.
    octaves: u32,
    /// The largest drop of the noise mode.
    lower: f32,
    /// The axis of the grain of the noise mode, and the grain. Both are zero
    /// for a stamp without grain.
    grain_axis: [f32; 3],
    grain: f32,
    /// The inlets of the coastline mode: 0 for none, 1 for rias, and 2 for
    /// fjords, then the width, the depth, and the reach.
    inlet: u32,
    inlet_width: f32,
    inlet_depth: f32,
    inlet_reach: f32,
    /// The `inlet_ring` of the channel lines and of the window lines.
    inlet_rings: [u32; 2],
    /// The level of 0 m for the relief of the noise mode. It can be out of
    /// the range.
    relief_base: f32,
    /// The irregularity of the uplift mode, from 0 to 1.
    irregularity: f32,
    /// The numbers of the shape of the uplift mode, as in `UpliftForm`.
    /// `uplift_flat` is 1 for a flat brush that has a side.
    uplift_long: f32,
    uplift_bend: f32,
    uplift_edge: f32,
    uplift_rise: f32,
    uplift_flat: f32,
    uplift_floor: f32,
    uplift_piece: f32,
    uplift_depth: f32,
    uplift_open: f32,
    uplift_plain: u32,
    /// Whether the shape is flat, with a side or not.
    uplift_level: u32,
    pad: u32,
}

impl FaceStamp {
    fn new(
        size: u32,
        face: usize,
        rect: TexelRect,
        plan: &StampPlan,
        scales: [(f64, f64); 2],
    ) -> FaceStamp {
        let stamp = &plan.stamp;
        let texel = FRAC_PI_2 / f64::from(size);
        let form = stamp.shape.form();
        let relief = match stamp.mode {
            Mode::Uplift => form.relief,
            _ => 1.0,
        };
        let side = match stamp.mode {
            Mode::Uplift => uplift_side(stamp),
            _ => grain_axis(stamp),
        };
        let rings = scales.map(|(largest, bin)| inlet_ring(stamp, largest, bin, texel) as u32);
        let axis = face / 2;
        let sign = if face.is_multiple_of(2) { 1.0 } else { -1.0 };
        let depth = stamp.center[axis] * sign;
        let flat = [
            stamp.center[(axis + 1) % 3] / depth,
            stamp.center[(axis + 2) % 3] / depth,
        ];
        let angle = flat.map(f64::atan);
        let texel = angle.map(|t| (t / FRAC_PI_4 + 1.0) * 0.5 * f64::from(size));
        FaceStamp {
            center: texel.map(|t| t.floor() as i32),
            center_rest: texel.map(|t| (t - t.floor()) as f32),
            flat: flat.map(|a| a as f32),
            cos_center: angle.map(|t| t.cos() as f32),
            rect: [rect.x0, rect.y0, rect.x1, rect.y1].map(|t| t as i32),
            radius: stamp.radius as f32,
            hardness: stamp.hardness.clamp(0.0, 0.999) as f32,
            flow: stamp.flow as f32,
            strength: stamp.strength as f32,
            level: f32::from(stamp.level),
            talus: stamp.talus as f32,
            scale: stamp.scale as f32,
            seed: stamp.seed,
            motion: stamp.motion.map(|m| m as f32),
            ridged: u32::from(stamp.ridged) * (1 + u32::from(stamp.invert)),
            relief: (relief * stamp.relief.clamp(0.0, 1.0)) as f32,
            relief_span: noise_relief(plan.elevation).1 as f32,
            octaves: mode_octaves(stamp.mode, stamp.scale, size as usize),
            lower: stamp.lower as f32,
            grain_axis: side.map_or([0.0; 3], |a| a.map(|c| c as f32)),
            grain: if stamp.mode != Mode::Uplift && side.is_some() {
                stamp.grain as f32
            } else {
                0.0
            },
            inlet: match stamp.inlet.kind {
                InletKind::None => 0,
                InletKind::Ria => 1,
                InletKind::Fjord => 2,
            },
            inlet_width: stamp.inlet.width as f32,
            inlet_depth: stamp.inlet.depth as f32,
            inlet_reach: stamp.inlet.reach as f32,
            inlet_rings: rings,
            relief_base: noise_relief(plan.elevation).0 as f32,
            irregularity: irregularity_of(stamp.irregularity) as f32,
            uplift_long: form.long as f32,
            uplift_bend: form.bend as f32,
            uplift_edge: form.edge as f32,
            uplift_rise: form.rise as f32,
            uplift_flat: f32::from(u8::from(form.flat && side.is_some())),
            uplift_floor: form.floor as f32,
            uplift_piece: form.piece as f32,
            uplift_depth: form.depth as f32,
            uplift_open: openness(stamp) as f32,
            uplift_plain: u32::from(stamp.shape == UpliftShape::Round && stamp.irregularity <= 0.0),
            uplift_level: u32::from(form.flat),
            pad: 0,
        }
    }
}

/// The stamps of one group on one face. The layout matches `stamp/types.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    face: u32,
    /// The distance between two nodes of the filter of a smooth stamp, in
    /// texels.
    smooth_step: u32,
    reach: i32,
    size: i32,
    count: u32,
    /// The level of the sea.
    sea: u32,
    /// The number of texels along one side of a face of the channel map.
    channel_size: u32,
    /// 1 if the carve mode, the ridge mode, or the deposit mode has a
    /// window, and 0 if not. In an erode pass, 1 if the cells of the step are the cells of a window.
    window_on: u32,
    /// The first texel, the face, and the cell size of the window.
    window_origin: [i32; 2],
    window_face: u32,
    window_cell: u32,
    /// The texel of the face at the first texel of the render target.
    origin: [i32; 2],
    /// The number of cells of an erode pass along one side of a face.
    cells: u32,
    /// The limits of the stamps of the group or of the erode pass. The low
    /// 16 bits are the floor, and the high 16 bits are the ceiling.
    limits: u32,
    /// The texels of the drop texture that hold the drops of an erode pass:
    /// x0, y0, x1, y1. The drop of each other cell is 0.
    drop_rect: [i32; 4],
    /// The number of bins along one side of a face of the channel lines, of
    /// the window lines, and of the lines of an erode step. 0 is no lines.
    lines_side: u32,
    window_bins: u32,
    erode_side: u32,
    /// The angle of one texel step, in radians.
    texel: f32,
    /// The width of a channel at its reference area, that area, and the
    /// width of a floodplain, as in `ChannelShape`.
    channel: [f32; 4],
    /// The lowest and the highest elevation of the heightmap in meters, for
    /// the margin, plateau, hotspot, and trench passes. A trench pass gets
    /// the lowest level of land and the highest level of the sea after the
    /// stroke in the other two, and the other passes get 0.
    elevation: [f32; 4],
    /// The first curve and the first index number of the straightened
    /// lines in the buffers of the channel lines, then the same in the
    /// buffers of the window lines.
    straight: [u32; 4],
    /// The place of the table of the inlet curves of the bins of the pass in
    /// the buffer of the window index, for the channel lines and for the
    /// window lines, and then of the `shore_table`. `NO_TABLE` is no table.
    inlet_tables: [u32; 4],
    /// The first node of the filter that a smooth stamp reads, then the taps
    /// of the filter on the nodes.
    smooth_nodes: [i32; 2],
    smooth_taps: i32,
    /// The variance of the filter on the nodes, in squared steps.
    smooth_variance: f32,
    /// The largest distance of the shore field of a coastline pass, in
    /// radians. The other three are 0.
    shore: [f32; 4],
    stamps: [FaceStamp; GROUP_STAMPS],
}

fn elevation_values(elevation: Elevation) -> [f32; 4] {
    [elevation.min as f32, elevation.max as f32, 0.0, 0.0]
}

fn channel_values(shape: ChannelShape) -> [f32; 4] {
    [shape.width, shape.reference, shape.floodplain, 0.0].map(|v| v as f32)
}

/// New storage buffers that hold channel lines.
fn lines_buffers(device: &wgpu::Device, data: &ChannelBuffers) -> [wgpu::Buffer; 2] {
    use wgpu::util::DeviceExt;
    let buffer = |label, contents: &[u8]| {
        device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        })
    };
    [
        buffer("channel curves", bytemuck::cast_slice(&data.curves)),
        buffer("channel index", bytemuck::cast_slice(&data.index)),
    ]
}

/// The bind group of the stamp pipeline, and the buffers of the channel
/// lines in it.
struct Bind {
    group: wgpu::BindGroup,
    /// The same group with the shore field in place of the margin field, once
    /// a coastline pass needs it.
    shore_group: Option<wgpu::BindGroup>,
    /// The curves and the index of the channel lines, of the window lines,
    /// and of the lines of the last erode step. A step on a window has its
    /// drops in place of that last index.
    lines: [[wgpu::Buffer; 2]; 3],
    /// The `bin_side` of each of those lines.
    sides: [u32; 3],
    /// The largest drained area and the bin angle of each of those lines.
    scales: [(f64, f64); 3],
    /// The first curve and the first index number of the straightened
    /// lines after each of those lines.
    straight: [[u32; 2]; 3],
}

/// The resources of the stamp bind group that do not change.
struct BindParts {
    layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    ridge_uniforms: wgpu::Buffer,
    volcanoes: wgpu::Buffer,
    margin_field: wgpu::Buffer,
    /// The views of the bindings in `VIEWS`.
    views: [wgpu::TextureView; 5],
}

/// The bindings of the textures of the stamp bind group.
const VIEWS: [u32; 5] = [1, 2, 3, 5, 6];

impl BindParts {
    /// The bind group of a pass. `shore` takes the place of the margin field.
    fn group(
        &self,
        device: &wgpu::Device,
        lines: &[[wgpu::Buffer; 2]; 3],
        shore: Option<&wgpu::Buffer>,
    ) -> wgpu::BindGroup {
        fn buffer(binding: u32, buffer: &wgpu::Buffer, size: usize) -> wgpu::BindGroupEntry<'_> {
            wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                    buffer,
                    offset: 0,
                    size: NonZeroU64::new(size as u64),
                }),
            }
        }
        let mut entries = vec![
            buffer(0, &self.uniforms, size_of::<Uniforms>()),
            buffer(7, &self.ridge_uniforms, size_of::<RidgeUniforms>()),
            buffer(14, &self.volcanoes, VOLCANO_SLOT_BYTES as usize),
            match shore {
                Some(shore) => buffer(15, shore, shore.size() as usize),
                None => buffer(15, &self.margin_field, MARGIN_FIELD_BYTES as usize),
            },
        ];
        for (binding, view) in VIEWS.into_iter().zip(&self.views) {
            entries.push(wgpu::BindGroupEntry {
                binding,
                resource: wgpu::BindingResource::TextureView(view),
            });
        }
        for (i, buffers) in lines.iter().flatten().enumerate() {
            entries.push(wgpu::BindGroupEntry {
                binding: i as u32 + 8,
                resource: buffers.as_entire_binding(),
            });
        }
        device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("stamp"),
            layout: &self.layout,
            entries: &entries,
        })
    }
}

/// The settings and the segments of one ocean ridge plan. The layout matches
/// `stamp/types.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct RidgeUniforms {
    radius: f32,
    /// The mean length of a crest segment.
    segment: f32,
    /// The texel step at the center of a face, and the sine of the reach.
    texel: f32,
    sin_reach: f32,
    crest: f32,
    world_km: f32,
    spread: f32,
    offset: f32,
    seed: u32,
    count: u32,
    group: i32,
    level: f32,
    /// The length of the line: the number of a multiple of `segment`, and
    /// the distance from that multiple.
    length: [f32; 2],
    /// The other numbers of `RidgeShape`, in its order from `round`.
    round: f32,
    top: f32,
    foot: f32,
    mean: f32,
    magma: f32,
    spacing: f32,
    hill_height: f32,
    hill_scale: f32,
    hill_mean: f32,
    half_texel: f32,
    turn_cell: f32,
    blend: f32,
    valley: f32,
    high: f32,
    valley_part: f32,
    flat_floor: f32,
    band_km: f32,
    segment_depth: f32,
    /// The numbers of a range pass: the height, the ridge spacing, the
    /// piece length, and the tilt of a crest. An abyssal hills pass has its
    /// hardness as the height, the start of `LinePlan::tail` as the spacing,
    /// and `LinePlan::joint` or -1 as the piece length. A margin pass has the depth of the floor as
    /// the spacing, the depth and the width of the shelf as `crest` and
    /// `segment`, the texel width in kilometers as `spacing`, and the field
    /// and the stamp in the first two segments. A trench pass has the
    /// depth of the axis in meters as the height, π/4 times the flexural
    /// parameter in kilometers as the spacing, the margin as the piece
    /// length (0 for accretionary, 1 for eroding), the side of the incoming
    /// plate as the tilt (1 on the right, -1 on the left). With an arc, it
    /// has the distance from the axis to the volcanic front as `crest`, and
    /// 1 as `spread` with a back-arc basin, and 1 as `offset` when the far
    /// side of the basin is a continent. Its numbers of the abyssal
    /// hills, from `spacing` to `half_texel` and from `fit`, are those of
    /// the back-arc basin. A scarp pass has its hardness as
    /// the height, the number of steps as the spacing, the number of slide
    /// scars along one brush radius as the piece length, the width as
    /// `crest`, and the drop as `level`. Its `radius` is the radius of the
    /// line, its `segment` is the brush radius, and its slot of the
    /// volcanoes holds the levels of the sides of each segment. A hotspot
    /// pass has the age of a non-age-progressive chain as the height, or -1.
    range_height: f32,
    range_spacing: f32,
    range_piece: f32,
    range_tilt: f32,
    /// The fit factor of the abyssal hills, the scale of the height of the
    /// faults, the height unit of the texture, and the length of `segment`
    /// in kilometers. The shader gets the distance along the line in
    /// kilometers from it with fewer rounding steps.
    fit: f32,
    lift: f32,
    texture_height: f32,
    segment_km: f32,
    /// The number of guides of an ocean ridge, and the number of seeded
    /// transform faults that they make plain offsets.
    guide_count: u32,
    excluded_count: u32,
    /// The Length and Warp settings of the abyssal hills of an ocean ridge
    /// or an abyssal hills pass: one over the length, and the warp.
    hill_short: f32,
    hill_warp: f32,
    /// The uniformity of a range pass.
    range_even: f32,
    unused: [f32; 3],
    segments: [[f32; 16]; LINE_SEGMENTS],
    /// The guides, in the order of their boundaries.
    guides: [GuideUniforms; MAX_RIDGE_GUIDES],
    /// The seeded transform faults that are plain offsets.
    excluded: [i32; GUIDE_EXCLUDED],
}

// The segments start at the offset of the array of `stamp/types.wgsl`: 48 numbers
// of 4 bytes, a multiple of 16.
const _: () = assert!(std::mem::offset_of!(RidgeUniforms, segments) == 48 * 4);

/// One guide of an ocean ridge. The layout matches `RidgeGuide` in
/// `stamp/types.wgsl`.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct GuideUniforms {
    /// The boundary of the guide.
    j: i32,
    /// The place of the boundary at the crest, from `j` segment lengths.
    rest: f32,
    /// The result of `RidgePlan::group_part` for the group of the guide.
    part: f32,
    unused: f32,
    /// The moves of the left side, then those of the right side.
    samples: [f32; 2 * GUIDE_SAMPLES],
}

fn packed(limits: Limits) -> u32 {
    u32::from(limits.floor) | u32::from(limits.ceiling) << 16
}

fn area(rect: TexelRect) -> usize {
    (rect.x1 - rect.x0) * (rect.y1 - rect.y0)
}

/// The rectangle of each face that a group covers, and the area of the
/// largest stamp rectangle on that face.
#[derive(Clone, Copy, Default)]
struct Cover {
    rects: [Option<TexelRect>; FACES],
    largest: [usize; FACES],
}

impl Cover {
    fn with(mut self, plan: &StampPlan) -> Cover {
        for (face, rect) in plan.rects.iter().enumerate() {
            let Some(rect) = *rect else { continue };
            self.rects[face] = Some(self.rects[face].map_or(rect, |all| all.union(rect)));
            self.largest[face] = self.largest[face].max(area(rect));
        }
        self
    }

    fn passes(&self) -> u32 {
        self.rects.iter().flatten().count() as u32
    }

    fn is_wide(&self) -> bool {
        let mut rects = self.rects.iter().zip(self.largest);
        rects.any(|(rect, largest)| rect.is_some_and(|rect| area(rect) > UNION_LIMIT * largest))
    }
}

/// The render target of a pass. A pass cannot read the texture that it
/// writes, so it writes here, and a copy moves the texels to the tiles.
struct Scratch {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: [usize; 2],
}

/// The nodes of a smooth stamp: the fine means of the ground, the means, and
/// the filtered means.
struct Nodes {
    /// The number of fine nodes along one side.
    fine: u32,
    views: [wgpu::TextureView; 3],
    groups: [wgpu::BindGroup; 3],
}

impl Nodes {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout, fine: u32) -> Nodes {
        let views = [
            ("smooth fine means", fine),
            ("smooth means", MAX_NODES),
            ("smooth levels", MAX_NODES),
        ]
        .map(|(label, side)| {
            let texture = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: side,
                    height: side,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: NODE_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            texture.create_view(&wgpu::TextureViewDescriptor::default())
        });
        let groups = [0, 1, 2].map(|i| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("smooth nodes"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&views[i]),
                }],
            })
        });
        Nodes {
            fine,
            views,
            groups,
        }
    }

    fn memory_bytes(&self) -> usize {
        (self.fine.pow(2) + 2 * MAX_NODES.pow(2)) as usize * size_of::<u32>()
    }
}

/// The largest number of faces that one brush circle touches.
const BRUSH_FACES: usize = 3;

struct State {
    pool: Pool,
    /// The face, the column, and the row of each tile in the start set of
    /// the pool.
    starts: Vec<(usize, usize, usize)>,
    /// One tile, for a copy from a slot to a start slot. The two slots can
    /// be on one layer of a chunk.
    staging: Option<wgpu::Texture>,
    /// A warp stamp draws each face that it touches to its own target. Each
    /// other pass uses the first target.
    scratch: [Option<Scratch>; BRUSH_FACES],
    nodes: Option<Nodes>,
}

/// The number of 32-bit numbers after the window lines in the buffer of the
/// window index, for the tables of the inlet curves of the passes of a
/// batch.
const INLET_TABLE_WORDS: usize = 1 << 21;

/// The part of those numbers that only the shore tables use.
const SHORE_TABLE_WORDS: usize = 1 << 16;

/// The most stamps in a group of coastline stamps with inlets.
const INLET_GROUP_STAMPS: usize = 8;

/// The place of no table of inlet curves. A pass with no table reads the
/// bins of the `inlet_ring` around each texel.
const NO_TABLE: u32 = u32::MAX;

/// The most numbers of the lists of inlet curves that `Inlets` keeps.
const INLET_CACHE_WORDS: usize = 1 << 23;

/// The river lines that the inlets of the coastline mode read on the CPU,
/// to make the list of the curves of each bin, and those lists.
#[derive(Default)]
struct Inlets {
    channels: Option<Arc<ChannelMap>>,
    /// The window, its lines, and its straightened lines.
    window: Option<(Window, ChannelLines, ChannelLines)>,
    /// The inlets and the reference area of the lists.
    key: Option<(Inlet, f64)>,
    /// The `inlet_curves` of each bin, by the set of lines (0 for the
    /// channel lines, 1 for the window lines) and the bin.
    lists: HashMap<(usize, usize), Vec<u32>>,
    /// The numbers in `lists`.
    words: usize,
    /// The numbers of the tables of the batch.
    used: usize,
}

/// The least and the largest number of tiles in the buffer of the shore field.
const SHORE_TILES: [usize; 2] = [16, 256];

/// The place of a tile with no shore in a `shore_table`.
const NO_SHORE: u32 = u32::MAX;

/// The tiles of the shore field of the coastline mode on the GPU. They are in
/// a buffer and not in a texture, for the reason in `write_window_drops`.
#[derive(Default)]
struct Shores {
    buffer: Option<wgpu::Buffer>,
    /// The tile in each slot of the buffer, and whether a pass of the batch
    /// reads it. The next free slot is the oldest one after `next`.
    slots: Vec<(Option<Arc<ShoreTile>>, bool)>,
    next: usize,
}

/// The tiles of a heightmap in a pool of textures, and the brush pipelines.
pub struct GpuHeightmap {
    device: wgpu::Device,
    face_size: u32,
    tile: usize,
    state: Mutex<State>,
    tiles_layout: wgpu::BindGroupLayout,
    /// The rivers that the carve mode and the ridge mode follow, as the
    /// bytes of a `ChannelMap`.
    channels: wgpu::Texture,
    channels_view: wgpu::TextureView,
    /// The small rivers that those modes follow on a part of the sphere,
    /// as the bytes of a `ChannelWindow`.
    window_channels: wgpu::Texture,
    window_view: wgpu::TextureView,
    /// The place of the window, or `None` with no window.
    window: Mutex<Option<Window>>,
    /// The levels that the deposit mode fills the ground to, on the cells of
    /// `CoarseHeights`.
    fills: wgpu::Texture,
    /// The same levels on the cells of the window.
    window_fills: wgpu::Texture,
    /// The drops of an erode step on the cells of `CoarseHeights`. Each face
    /// has one more cell at each side, from the faces that are there.
    drops: wgpu::Texture,
    pipelines: StampPipelines,
    bind_parts: BindParts,
    bind: Mutex<Bind>,
    /// One slot of `slot_size` bytes for each pass of a batch.
    uniforms: wgpu::Buffer,
    slot_size: u32,
    used_slots: AtomicU32,
    /// The passes leave out all their tiles.
    skip_draws: AtomicBool,
    /// One slot of `ridge_slot_size` bytes for each ridge plan of a batch.
    ridge_uniforms: wgpu::Buffer,
    ridge_slot_size: u32,
    used_ridge_slots: AtomicU32,
    /// One slot of `volcano_slot_size` bytes for each seamount plan of a
    /// batch.
    volcanoes: wgpu::Buffer,
    volcano_slot_size: u32,
    used_seamount_slots: AtomicU32,
    /// The distance field of the margin and land passes, the id of the field that it
    /// holds, and the number of these passes of the batch.
    margin_field: wgpu::Buffer,
    margin_field_id: AtomicU64,
    used_margin_passes: AtomicU32,
    inlets: Mutex<Inlets>,
    shores: Mutex<Shores>,
    /// The place after the window lines in the buffer of the window index.
    table_base: AtomicU32,
}

fn extent(rect: TexelRect) -> wgpu::Extent3d {
    wgpu::Extent3d {
        width: (rect.x1 - rect.x0) as u32,
        height: (rect.y1 - rect.y0) as u32,
        depth_or_array_layers: 1,
    }
}

fn texels(texture: &wgpu::Texture, x: usize, y: usize, z: u32) -> wgpu::TexelCopyTextureInfo<'_> {
    wgpu::TexelCopyTextureInfo {
        texture,
        mip_level: 0,
        origin: wgpu::Origin3d {
            x: x as u32,
            y: y as u32,
            z,
        },
        aspect: wgpu::TextureAspect::All,
    }
}

/// Whether two coastline stamps read one shore. `tiles` holds the tiles of
/// the group of `b`.
fn same_shore(
    a: Option<&ShoreField>,
    b: Option<&ShoreField>,
    tiles: &HashMap<usize, Arc<ShoreTile>>,
) -> bool {
    match (a, b) {
        (Some(a), Some(b)) => {
            a.limit == b.limit
                && a.profile == b.profile
                && (a.tiles.iter())
                    .all(|(k, tile)| tiles.get(k).is_none_or(|t| Arc::ptr_eq(t, tile)))
        }
        _ => a.is_none() && b.is_none(),
    }
}

/// The name of the passes of a kind in the GPU times.
fn pass_name(kind: StampKind) -> &'static str {
    match kind {
        StampKind::Erode => "erode",
        StampKind::OceanRidge => "ridge",
        StampKind::Range => "range",
        StampKind::Seamounts => "seamounts",
        StampKind::Abyssal => "abyssal",
        StampKind::Margin => "margin",
        StampKind::Hotspot => "hotspot",
        StampKind::Plateau => "plateau",
        StampKind::Trench => "trench",
        StampKind::Scarp => "scarp",
        _ => "stamp",
    }
}

impl GpuHeightmap {
    /// Makes a heightmap with `face_size` by `face_size` texels on each
    /// face, all at level 0. No tile has memory. The channel map has no
    /// rivers.
    pub fn new(device: &wgpu::Device, face_size: u32) -> GpuHeightmap {
        GpuHeightmap::with_tile_size(device, face_size, TILE_SIZE)
    }

    /// The same as `new`, with pipelines that other heightmaps can share. A
    /// pass compiles the pipeline of its kind if it does not exist, and it
    /// panics if that kind does not compile.
    pub fn with_pipelines(
        device: &wgpu::Device,
        face_size: u32,
        pipelines: &StampPipelines,
    ) -> GpuHeightmap {
        GpuHeightmap::build(device, face_size, TILE_SIZE, pipelines)
    }

    /// The same as `new`, with `tile` by `tile` texels in a tile.
    pub fn with_tile_size(device: &wgpu::Device, face_size: u32, tile: usize) -> GpuHeightmap {
        let pipelines = StampPipelines::new(device, |d, desc| d.create_render_pipeline(desc));
        GpuHeightmap::build(device, face_size, tile, &pipelines)
    }

    fn build(
        device: &wgpu::Device,
        face_size: u32,
        tile: usize,
        pipelines: &StampPipelines,
    ) -> GpuHeightmap {
        let pool = Pool::with_layout(
            device,
            face_size as usize,
            tile,
            0,
            1,
            true,
            pipelines.tiles_layout().clone(),
        );
        let tiles_layout = pool.layout().clone();
        // A new texture holds zeros, and a river size of 0 is no river.
        let channel_size = ChannelMap::size_for(face_size as usize) as u32;
        let channels = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("channel map"),
            size: wgpu::Extent3d {
                width: channel_size,
                height: channel_size,
                depth_or_array_layers: FACES as u32,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: CHANNEL_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let channels_view = channels.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });

        let window_size = 2 * WINDOW_CELLS as u32;
        let window_channels = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("channel window"),
            size: wgpu::Extent3d {
                width: window_size,
                height: window_size,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: CHANNEL_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let window_view = window_channels.create_view(&wgpu::TextureViewDescriptor::default());

        let cell_texture = |label, size: usize, layers: usize, format| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: size as u32,
                    height: size as u32,
                    depth_or_array_layers: layers as u32,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let cells = CoarseHeights::size_for(face_size as usize);
        let drops = cell_texture("erode drops", cells + 2, FACES, DROP_FORMAT);
        let drops_view = drops.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        // A new texture holds zeros, and a fill level of 0 is no fill.
        let fills = cell_texture("fill levels", cells, FACES, FORMAT);
        let fills_view = fills.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let window_fills = cell_texture("window fill levels", WINDOW_CELLS, 1, FORMAT);
        let window_fills_view = window_fills.create_view(&wgpu::TextureViewDescriptor::default());

        let uniform_size = size_of::<Uniforms>() as u32;
        let slot_size =
            uniform_size.next_multiple_of(device.limits().min_uniform_buffer_offset_alignment);
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("stamp uniforms"),
            size: u64::from(slot_size * STAMP_SLOTS),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let ridge_size = size_of::<RidgeUniforms>() as u32;
        let ridge_slot_size =
            ridge_size.next_multiple_of(device.limits().min_uniform_buffer_offset_alignment);
        let ridge_uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("ridge uniforms"),
            size: u64::from(ridge_slot_size * RIDGE_SLOTS),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let volcano_slot_size = VOLCANO_SLOT_BYTES
            .next_multiple_of(device.limits().min_storage_buffer_offset_alignment);
        let volcanoes = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("seamount volcanoes"),
            size: u64::from(volcano_slot_size * SEAMOUNT_SLOTS),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let margin_field = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("margin field"),
            size: u64::from(MARGIN_FIELD_BYTES),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_parts = BindParts {
            layout: pipelines.layout().clone(),
            uniforms,
            ridge_uniforms,
            volcanoes,
            margin_field,
            views: [
                channels_view.clone(),
                window_view.clone(),
                drops_view,
                fills_view,
                window_fills_view,
            ],
        };
        let empty = ChannelLines::empty().to_gpu();
        let lines = std::array::from_fn(|slot| {
            if slot == 1 {
                let mut index = empty.index.clone();
                index.resize(index.len() + INLET_TABLE_WORDS, 0);
                let curves = empty.curves.clone();
                lines_buffers(device, &ChannelBuffers { curves, index })
            } else {
                lines_buffers(device, &empty)
            }
        });
        let bind = Bind {
            group: bind_parts.group(device, &lines, None),
            shore_group: None,
            lines,
            sides: [0; 3],
            scales: [(0.0, 0.0); 3],
            straight: [[0; 2]; 3],
        };

        GpuHeightmap {
            device: device.clone(),
            face_size,
            tile,
            state: Mutex::new(State {
                pool,
                starts: Vec::new(),
                staging: None,
                scratch: [const { None }; BRUSH_FACES],
                nodes: None,
            }),
            tiles_layout,
            channels,
            channels_view,
            window_channels,
            window_view,
            window: Mutex::new(None),
            fills,
            window_fills,
            drops,
            pipelines: pipelines.clone(),
            uniforms: bind_parts.uniforms.clone(),
            ridge_uniforms: bind_parts.ridge_uniforms.clone(),
            volcanoes: bind_parts.volcanoes.clone(),
            margin_field: bind_parts.margin_field.clone(),
            margin_field_id: AtomicU64::new(0),
            used_margin_passes: AtomicU32::new(0),
            bind_parts,
            bind: Mutex::new(bind),
            slot_size,
            used_slots: AtomicU32::new(0),
            skip_draws: AtomicBool::new(false),
            ridge_slot_size,
            used_ridge_slots: AtomicU32::new(0),
            volcano_slot_size,
            used_seamount_slots: AtomicU32::new(0),
            inlets: Mutex::new(Inlets::default()),
            shores: Mutex::new(Shores::default()),
            table_base: AtomicU32::new(empty.index.len() as u32),
        }
    }

    pub fn face_size(&self) -> u32 {
        self.face_size
    }

    fn state(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().expect("no thread stops with the lock")
    }

    fn bind(&self) -> std::sync::MutexGuard<'_, Bind> {
        self.bind.lock().expect("no thread stops with the lock")
    }

    /// Writes channel lines to the buffers of slot `slot`: 0 for the channel
    /// map, 1 for the window, and 2 for an erode step. With `None`, the slot
    /// has no lines. The straightened lines go after the lines, in the same
    /// buffers. The write runs at the next submit. Larger lines get new
    /// buffers and a new bind group.
    fn write_lines(
        &self,
        queue: &wgpu::Queue,
        slot: usize,
        lines: Option<&ChannelLines>,
        straight: Option<&ChannelLines>,
    ) {
        let bind = &mut *self.bind();
        let Some(lines) = lines else {
            bind.sides[slot] = 0;
            bind.scales[slot] = (0.0, 0.0);
            return;
        };
        let mut data = lines.to_gpu();
        bind.straight[slot] = [
            (data.curves.len() / CURVE_FLOATS) as u32,
            data.index.len() as u32,
        ];
        if let Some(straight) = straight {
            let more = straight.to_gpu();
            data.curves.extend(more.curves);
            data.index.extend(more.index);
        }
        bind.sides[slot] = lines.bin_side() as u32;
        bind.scales[slot] = (lines.largest_area(), lines.bin_angle());
        // The buffer of the window index has room for the inlet tables.
        let tables = if slot == 1 { INLET_TABLE_WORDS } else { 0 };
        if slot == 1 {
            self.table_base
                .store(data.index.len() as u32, Ordering::Relaxed);
        }
        let [curves, index] = &bind.lines[slot];
        let fits = curves.size() >= (data.curves.len() * 4) as u64
            && index.size() >= ((data.index.len() + tables) * 4) as u64;
        if fits {
            queue.write_buffer(curves, 0, bytemuck::cast_slice(&data.curves));
            queue.write_buffer(index, 0, bytemuck::cast_slice(&data.index));
        } else {
            data.index.resize(data.index.len() + tables, 0);
            bind.lines[slot] = lines_buffers(&self.device, &data);
            bind.group = self.bind_parts.group(&self.device, &bind.lines, None);
            bind.shore_group = None;
        }
    }

    /// Writes the changes of the cells of a window to the index buffer of the
    /// erode lines, because a step on a window has no lines. The write runs
    /// at the next submit.
    ///
    /// The changes are not in a texture. On an iPhone with an A20 Pro, the
    /// first read of a texture after a write to a part of it can give wrong
    /// blocks of texels.
    fn write_window_drops(&self, queue: &wgpu::Queue, changes: &[u32]) {
        let bind = &mut *self.bind();
        let bytes = size_of_val(changes) as u64;
        if bind.lines[2][1].size() < bytes {
            // A stroke changes more cells from step to step.
            let size = (2 * bytes).min((DROP_CELLS * DROP_CELLS * 4) as u64);
            bind.lines[2][1] = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("erode window drops"),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            bind.group = self.bind_parts.group(&self.device, &bind.lines, None);
            bind.shore_group = None;
        }
        queue.write_buffer(&bind.lines[2][1], 0, bytemuck::cast_slice(changes));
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
        self.state().pool.bind_group().clone()
    }

    /// The number of tiles that hold memory, with the tiles of the levels
    /// from the start of a paint stroke.
    pub fn allocated_tiles(&self) -> usize {
        self.state().pool.allocated_tiles()
    }

    /// The memory of the heightmap textures, in bytes: the table, the pool
    /// of the tiles, the render target of the brush, and the nodes of the
    /// smooth mode.
    pub fn memory_bytes(&self) -> usize {
        let state = self.state();
        let scratch = state.scratch.iter().flatten();
        let scratch: usize = scratch.map(|s| s.size[0] * s.size[1]).sum();
        let staging = state.staging.as_ref().map_or(0, |_| self.tile * self.tile);
        let nodes = state.nodes.as_ref().map_or(0, Nodes::memory_bytes);
        state.pool.memory_bytes() + (scratch + staging) * size_of::<u16>() + nodes
    }

    /// The six faces of the channel map as an array of 2D layers. Each texel
    /// holds the 4 bytes of a `ChannelMap` texel. A face has
    /// `ChannelMap::size_for` texels along one side.
    pub fn channels_view(&self) -> &wgpu::TextureView {
        &self.channels_view
    }

    /// Writes the channel map, its lines, and its fill levels. The write runs at the next submit, before the
    /// commands of each encoder in that submit. The size of the map comes
    /// from `ChannelMap::size_for`.
    pub fn upload_channels(&self, queue: &wgpu::Queue, map: &Arc<ChannelMap>) {
        {
            let inlets = &mut *self.inlets();
            inlets.channels = Some(map.clone());
            inlets.lists.clear();
            inlets.words = 0;
        }
        let size = self.channels.size();
        assert_eq!(map.size() as u32, size.width, "the channel map size");
        queue.write_texture(
            texels(&self.channels, 0, 0, 0),
            map.bytes(),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width * 4),
                rows_per_image: Some(size.height),
            },
            size,
        );
        self.write_lines(queue, 0, Some(map.lines()), Some(map.straight_lines()));
        let size = self.fills.size();
        queue.write_texture(
            texels(&self.fills, 0, 0, 0),
            bytemuck::cast_slice(map.fills()),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width * 2),
                rows_per_image: Some(size.height),
            },
            size,
        );
    }

    /// The channel texels of the window, with `2 * WINDOW_CELLS` texels along
    /// one side. Each texel holds the 4 bytes of a `ChannelWindow` texel.
    pub fn window_view(&self) -> &wgpu::TextureView {
        &self.window_view
    }

    /// Sets the window that the carve mode, the ridge mode, and the deposit
    /// mode follow, or no window with `None`.
    /// The window has `WINDOW_CELLS` cells along one side. The stamps that go
    /// to an encoder after this call use the new window, and the texels go to
    /// the GPU at the next submit. Thus submit each encoder that holds stamps
    /// before this call.
    pub fn upload_window(&self, queue: &wgpu::Queue, window: Option<&ChannelWindow>) {
        if let Some(channels) = window {
            let window = channels.window();
            assert_eq!(window.cells, WINDOW_CELLS, "the window size");
            assert_eq!(window.face_size as u32, self.face_size, "the face size");
            let size = self.window_channels.size();
            queue.write_texture(
                texels(&self.window_channels, 0, 0, 0),
                channels.bytes(),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size.width * 4),
                    rows_per_image: Some(size.height),
                },
                size,
            );
            self.write_lines(
                queue,
                1,
                Some(channels.lines()),
                Some(channels.straight_lines()),
            );
            let size = self.window_fills.size();
            queue.write_texture(
                texels(&self.window_fills, 0, 0, 0),
                bytemuck::cast_slice(channels.fills()),
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(size.width * 2),
                    rows_per_image: Some(size.height),
                },
                size,
            );
        }
        {
            let inlets = &mut *self.inlets();
            inlets.window = window.map(|channels| {
                let lines = channels.lines().clone();
                (channels.window(), lines, channels.straight_lines().clone())
            });
            inlets.lists.clear();
            inlets.words = 0;
        }
        let window = window.map(ChannelWindow::window);
        *self.window.lock().expect("no thread stops with the lock") = window;
    }

    fn inlets(&self) -> std::sync::MutexGuard<'_, Inlets> {
        self.inlets.lock().expect("no thread stops with the lock")
    }

    /// The tables of the inlet curves of the bins that the texels of `rect`
    /// of `face` read in a coastline pass, for the channel lines and for the
    /// window lines. A table has the first bin and the number of bins along
    /// each axis, the start of the list of each bin and the end of the last
    /// list, and then the lists. The bins have one more bin at each side,
    /// because a shader can find the next bin at an edge.
    fn inlet_tables(&self, stamp: &Stamp, face: usize, rect: TexelRect) -> [Option<Vec<u32>>; 2] {
        let mut tables = [None, None];
        if stamp.mode != Mode::Coastline || stamp.inlet.kind == InletKind::None {
            return tables;
        }
        let inlets = &mut *self.inlets();
        let key = Some((stamp.inlet, stamp.channel.reference));
        if inlets.key != key || inlets.words > INLET_CACHE_WORDS {
            inlets.key = key;
            inlets.lists.clear();
            inlets.words = 0;
        }
        let n = self.face_size as usize;
        let texel = FRAC_PI_2 / n as f64;
        let straight = stamp.inlet.kind == InletKind::Fjord;
        let Inlets {
            channels,
            window,
            lists,
            words,
            ..
        } = inlets;
        // The bins along each axis that the texels of the rectangle are in.
        let face_bins = channels.as_deref().and_then(|channels| {
            let lines = if straight {
                channels.straight_lines()
            } else {
                channels.lines()
            };
            let side = lines.bin_side();
            (side > 0).then(|| {
                let bin = |t: usize| t * side / n;
                let range = (
                    bin(rect.x0),
                    bin(rect.y0),
                    bin(rect.x1 - 1),
                    bin(rect.y1 - 1),
                );
                (0usize, lines, side, range, face * side * side)
            })
        });
        let window_bins = window.as_ref().and_then(|(window, lines, straight_lines)| {
            let lines = if straight { straight_lines } else { lines };
            let side = lines.bin_side();
            let bin = |c: f64| (0.5 * (c + 0.5) / WINDOW_BIN_CELLS as f64).floor();
            let mut low = (f64::INFINITY, f64::INFINITY);
            let mut high = (f64::NEG_INFINITY, f64::NEG_INFINITY);
            let mut add = |(u, v): (f64, f64)| {
                low = (low.0.min(bin(u)), low.1.min(bin(v)));
                high = (high.0.max(bin(u)), high.1.max(bin(v)));
            };
            if window.face == face {
                // The place in the window is linear in the texel.
                for (x, y) in [(rect.x0, rect.y0), (rect.x1 - 1, rect.y1 - 1)] {
                    add(window.channel_of_texel(x as i64, y as i64));
                }
            } else {
                let flat = |t: usize| unwarp((t as f64 + 0.5) / n as f64 * 2.0 - 1.0);
                for y in rect.y0..rect.y1 {
                    for x in rect.x0..rect.x1 {
                        if let Some(at) = window.channel_of_dir(face_dir(face, flat(x), flat(y))) {
                            add(at);
                        }
                    }
                }
            }
            let last = side as f64 - 1.0;
            let clamp = |c: f64| c.clamp(0.0, last.max(0.0)) as usize;
            let inside = low.0 <= last && low.1 <= last && high.0 >= 0.0 && high.1 >= 0.0;
            let range = (clamp(low.0), clamp(low.1), clamp(high.0), clamp(high.1));
            (side > 0 && low.0 <= high.0 && inside).then_some((1usize, lines, side, range, 0))
        });
        for (set, lines, side, (x0, y0, x1, y1), first) in
            [face_bins, window_bins].into_iter().flatten()
        {
            let (x0, y0) = (x0.saturating_sub(1), y0.saturating_sub(1));
            let (x1, y1) = ((x1 + 1).min(side - 1), (y1 + 1).min(side - 1));
            let (w, h) = (x1 - x0 + 1, y1 - y0 + 1);
            let mut table = vec![x0 as u32, y0 as u32, w as u32, h as u32];
            let mut items = Vec::new();
            for y in y0..=y1 {
                for x in x0..=x1 {
                    table.push(items.len() as u32);
                    let bin = first + y * side + x;
                    let list = lists.entry((set, bin)).or_insert_with(|| {
                        let list = inlet_curves(stamp, lines, bin, texel);
                        *words += list.len();
                        list
                    });
                    items.extend_from_slice(list);
                }
            }
            table.push(items.len() as u32);
            table.extend(items);
            tables[set] = Some(table);
        }
        tables
    }

    fn shores(&self) -> std::sync::MutexGuard<'_, Shores> {
        self.shores.lock().expect("no thread stops with the lock")
    }

    /// Puts tiles of a shore field into the buffer, each at the next submit.
    /// Returns the slot of each tile, or `None` if the passes of the batch
    /// use too many slots.
    fn keep_shores(
        &self,
        queue: &wgpu::Queue,
        tiles: &HashMap<usize, Arc<ShoreTile>>,
    ) -> Option<HashMap<usize, u32>> {
        let shores = &mut *self.shores();
        let has = |slots: &[(Option<Arc<ShoreTile>>, bool)], tile: &Arc<ShoreTile>| {
            (slots.iter()).position(|(t, _)| t.as_ref().is_some_and(|t| Arc::ptr_eq(t, tile)))
        };
        let new = (tiles.values())
            .filter(|tile| has(&shores.slots, tile).is_none())
            .count();
        let kept = |slots: &[(Option<Arc<ShoreTile>>, bool)]| {
            let of_group = |t: &Arc<ShoreTile>| tiles.values().any(|tile| Arc::ptr_eq(t, tile));
            (slots.iter())
                .filter(|(t, used)| *used || t.as_ref().is_some_and(of_group))
                .count()
        };
        let bytes = (self.tile * self.tile * size_of::<[u16; 4]>()) as u64;
        if shores.buffer.is_none() || kept(&shores.slots) + new > shores.slots.len() {
            let limits = self.device.limits();
            let binding = limits.max_storage_buffer_binding_size;
            let most = (binding.min(limits.max_buffer_size) / bytes) as usize;
            let most = most.min(SHORE_TILES[1]);
            // The passes before keep the old buffer, so all slots are free.
            let want = (2 * shores.slots.len())
                .max(tiles.len())
                .max(SHORE_TILES[0])
                .min(most);
            if tiles.len() > want || want <= shores.slots.len() {
                return None;
            }
            // The layout of the group has the size of the margin field.
            let size = (want as u64 * bytes).max(u64::from(MARGIN_FIELD_BYTES));
            shores.buffer = Some(self.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("shore field"),
                size,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            }));
            shores.slots = vec![(None, false); want];
            shores.next = 0;
            self.bind().shore_group = None;
        }
        let buffer = shores.buffer.clone()?;
        // The tiles that are there keep their slots.
        let mut places = HashMap::new();
        for (&index, tile) in tiles {
            if let Some(slot) = has(&shores.slots, tile) {
                shores.slots[slot].1 = true;
                places.insert(index, slot as u32);
            }
        }
        for (&index, tile) in tiles {
            if places.contains_key(&index) {
                continue;
            }
            while shores.slots[shores.next].1 {
                shores.next = (shores.next + 1) % shores.slots.len();
            }
            let slot = shores.next;
            shores.slots[slot] = (Some(tile.clone()), true);
            let bytes_at = slot as u64 * bytes;
            queue.write_buffer(&buffer, bytes_at, bytemuck::cast_slice(&tile.texels));
            places.insert(index, slot as u32);
        }
        Some(places)
    }

    /// The table of the slots of the shore tiles of a pass: the first tile
    /// and the number of tiles along each axis, the side of a tile, the
    /// `ProfileTable`, and then the slot of each tile, row by row.
    fn shore_table(
        field: &ShoreField,
        slots: &HashMap<usize, u32>,
        face: usize,
        rect: TexelRect,
    ) -> Vec<u32> {
        let t = field.tile;
        let (x0, y0) = (rect.x0 / t, rect.y0 / t);
        let (x1, y1) = (rect.x1.div_ceil(t), rect.y1.div_ceil(t));
        let mut table = [x0, y0, x1 - x0, y1 - y0, t].map(|v| v as u32).to_vec();
        table.extend(field.profile.widths.map(f32::to_bits));
        table.extend(field.profile.heights.iter().flatten().map(|h| h.to_bits()));
        for y in y0..y1 {
            for x in x0..x1 {
                let index = (face * field.per_side + y) * field.per_side + x;
                table.push(slots.get(&index).copied().unwrap_or(NO_SHORE));
            }
        }
        table
    }

    /// Writes inlet tables to the room of the batch in the buffer of the
    /// window index. Returns the place of each table. A table with no room
    /// has no place, and its pass reads the ring of bins. The shore table is
    /// the last one, and `stamp_group` keeps its room.
    fn write_inlet_tables(&self, queue: &wgpu::Queue, tables: &[Option<Vec<u32>>; 3]) -> [u32; 4] {
        let mut places = [NO_TABLE; 4];
        let index = self.bind().lines[1][1].clone();
        let base = self.table_base.load(Ordering::Relaxed) as usize;
        let used = &mut self.inlets().used;
        for (i, (place, table)) in places.iter_mut().zip(tables).enumerate() {
            let Some(table) = table else { continue };
            let room = if i < 2 { SHORE_TABLE_WORDS } else { 0 };
            if *used + table.len() > INLET_TABLE_WORDS - room {
                continue;
            }
            let at = base + *used;
            queue.write_buffer(&index, (at * 4) as u64, bytemuck::cast_slice(table));
            *used += table.len();
            *place = at as u32;
        }
        places
    }

    /// Sets all texels to `level`, and takes the memory from each tile. The
    /// change runs at the next submit, before the commands of each encoder in
    /// that submit. Thus submit each encoder that holds stamps before this
    /// call.
    pub fn clear(&self, queue: &wgpu::Queue, level: u16) {
        let mut state = self.state();
        state.pool.clear(&self.device, queue, level);
        state.starts.clear();
        state.scratch = [const { None }; BRUSH_FACES];
    }

    /// Writes the texels of a rectangle, row by row. The write runs at the
    /// next submit, before the commands of each encoder in that submit. Thus
    /// submit each encoder that holds stamps before this call.
    ///
    /// A tile gets memory when it gets a level other than the base level. A
    /// tile that gets the base level in each texel loses its memory.
    pub fn upload(&self, queue: &wgpu::Queue, face: u32, rect: TexelRect, data: &[u16]) {
        let pool = &mut self.state().pool;
        pool.upload(&self.device, queue, 0, face as usize, rect, data);
    }

    /// Starts a stroke of the paint mode. A paint stamp reads the levels
    /// from the start of the stroke, so this call takes away the levels of
    /// the last stroke. The change runs at the next submit, so submit each
    /// encoder that holds stamps before this call.
    ///
    /// The levels from the start of a stroke take memory in the pool. If the
    /// pool has no room for a tile, the tile has no such levels, and each
    /// paint stamp on it acts as a stroke.
    pub fn begin_stroke(&self, queue: &wgpu::Queue) {
        let state = &mut *self.state();
        for (face, tx, ty) in state.starts.drain(..) {
            state.pool.release_start(queue, face, tx, ty);
        }
    }

    /// Starts a batch of stamps. Call it after each submit of an encoder
    /// that holds stamps.
    pub fn begin_batch(&self) {
        self.used_slots.store(0, Ordering::Relaxed);
        self.used_ridge_slots.store(0, Ordering::Relaxed);
        self.used_seamount_slots.store(0, Ordering::Relaxed);
        self.used_margin_passes.store(0, Ordering::Relaxed);
        self.inlets().used = 0;
        for slot in &mut self.shores().slots {
            slot.1 = false;
        }
    }

    /// Adds one stamp to `enc`. The plan comes from a `Heightmap` with the
    /// same face size.
    ///
    /// Returns `false` and adds nothing if the batch is full. Then submit
    /// `enc`, call `begin_batch`, and add the stamp to a new encoder.
    pub fn stamp(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &StampPlan,
    ) -> bool {
        self.stamp_group(queue, enc, std::slice::from_ref(plan)) == 1
    }

    /// Adds the first stamps of `plans` to `enc` as one group, with one pass
    /// for each face. Returns the number of stamps in the group. The result
    /// is the same as that of `stamp` for each one in order.
    ///
    /// The stamps of a group have one mode and the same limits. A smooth
    /// stamp, a weather stamp, a warp stamp, or a push stamp is a group of
    /// one.
    /// A group has `GROUP_STAMPS` stamps at most, and it stops before a stamp
    /// that is far from the others.
    ///
    /// Returns 0 and adds nothing if the batch is full. Then submit `enc`,
    /// call `begin_batch`, and add the stamps to a new encoder.
    pub fn stamp_group(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plans: &[StampPlan],
    ) -> usize {
        let Some(first) = plans.first() else {
            return 0;
        };
        let mode = first.stamp.mode;
        let Some(kind) = StampKind::of_stamp(&first.stamp) else {
            // These stamps change nothing, so they need no pass.
            let same = plans.iter().take_while(|plan| plan.stamp.mode == mode);
            return same.count();
        };
        // A smooth stamp, a shape stamp, a weather stamp, a warp stamp, or a
        // push stamp reads the results of the stamp before it on other
        // texels. The other modes read one texel.
        let most = match mode {
            Mode::Smooth | Mode::Shape | Mode::Weather | Mode::Warp | Mode::Push => 1,
            // The inlet tables of a pass grow with the area of its stamps.
            Mode::Coastline if first.stamp.inlet.kind != InletKind::None => INLET_GROUP_STAMPS,
            _ => GROUP_STAMPS,
        };
        // The values of each slot go to the GPU at the submit, so each pass
        // of the batch needs its own slot.
        let first_slot = self.used_slots.load(Ordering::Relaxed);
        let free = STAMP_SLOTS - first_slot;
        let mut cover = Cover::default();
        let mut count = 0;
        // The shore tiles of the group. The stamps of a group read one shore.
        let mut shores: HashMap<usize, Arc<ShoreTile>> = HashMap::new();
        for plan in plans.iter().take(most) {
            let next = cover.with(plan);
            let other = plan.stamp.mode != mode
                || plan.stamp.limits != first.stamp.limits
                || plan.stamp.channel != first.stamp.channel
                || plan.stamp.inlet != first.stamp.inlet
                || !same_shore(plan.shore.as_deref(), first.shore.as_deref(), &shores);
            let apart = count > 0 && (other || next.is_wide());
            if apart || next.passes() > free {
                break;
            }
            if let Some(field) = &plan.shore {
                assert_eq!(field.tile, self.tile, "the tile size");
                shores.extend(field.tiles.iter().map(|(&k, tile)| (k, tile.clone())));
            }
            cover = next;
            count += 1;
        }
        if count == 0 {
            return 0;
        }
        let group = &plans[..count];
        // The inlet tables of the passes. A batch with no room for them
        // ends, and a pass that is too large for an empty batch reads the
        // ring of bins.
        let mut tables: Vec<[Option<Vec<u32>>; 3]> = (0..FACES)
            .map(|face| match cover.rects[face] {
                Some(rect) => {
                    let [face_lines, window_lines] = self.inlet_tables(&first.stamp, face, rect);
                    [face_lines, window_lines, None]
                }
                None => [None, None, None],
            })
            .collect();
        let words: usize = tables.iter().flatten().flatten().map(Vec::len).sum();
        let used = self.inlets().used;
        if used > 0 && used + words > INLET_TABLE_WORDS - SHORE_TABLE_WORDS {
            return 0;
        }
        if let Some(field) = &first.shore {
            let slots = match self.keep_shores(queue, &shores) {
                Some(slots) => slots,
                None if first_slot > 0 => return 0,
                // The shore of the stamp does not fit into the buffer.
                None => HashMap::new(),
            };
            for (face, tables) in tables.iter_mut().enumerate() {
                tables[2] = cover.rects[face]
                    .map(|rect| GpuHeightmap::shore_table(field, &slots, face, rect));
            }
        }
        self.used_slots
            .store(first_slot + cover.passes(), Ordering::Relaxed);

        let state = &mut *self.state();
        // The faces go in rising order, as in `Heightmap::stamp`. A smooth
        // pass reads the new levels of the faces before it.
        let window = *self.window.lock().expect("no thread stops with the lock");
        let (sides, scales, straight) = {
            let bind = self.bind();
            let [a, b, _] = bind.straight;
            (
                bind.sides,
                [bind.scales[0], bind.scales[1]],
                [a[0], a[1], b[0], b[1]],
            )
        };
        let touched = cover.rects.iter().enumerate();
        let touched = touched.filter_map(|(face, rect)| Some((face, (*rect)?)));
        let touched: Vec<_> = touched.collect();
        // A warp pass or a push pass reads the levels from before the stamp
        // on each face. Thus all passes come before the first copy, and each
        // tile has its memory before the first pass.
        let copy_last = matches!(mode, Mode::Warp | Mode::Push);
        if copy_last {
            for &(face, rect) in &touched {
                self.ensure(queue, state, face, rect);
            }
        }
        if matches!(mode, Mode::Paint | Mode::Coastline) {
            for &(face, rect) in &touched {
                self.keep_start(queue, enc, state, face, rect);
            }
        }
        for (slot, (i, &(face, rect))) in (first_slot..).zip(touched.iter().enumerate()) {
            let offset = slot * self.slot_size;
            let mut uniforms = Uniforms {
                face: face as u32,
                reach: first.reach as i32,
                size: self.face_size as i32,
                count: 0,
                sea: first.elevation.sea_level(),
                shore: [
                    first.shore.as_ref().map_or(0.0, |s| s.limit as f32),
                    0.0,
                    0.0,
                    0.0,
                ],
                channel_size: self.channels.width(),
                window_on: u32::from(window.is_some()),
                window_face: window.map_or(0, |w| w.face as u32),
                window_origin: window.map_or([0; 2], |w| [w.x0 as i32, w.y0 as i32]),
                window_cell: window.map_or(1, |w| w.cell as u32),
                origin: [rect.x0 as i32, rect.y0 as i32],
                limits: packed(first.stamp.limits),
                lines_side: sides[0],
                window_bins: if window.is_some() { sides[1] } else { 0 },
                texel: (FRAC_PI_2 / f64::from(self.face_size)) as f32,
                channel: channel_values(first.stamp.channel),
                straight,
                inlet_tables: self.write_inlet_tables(queue, &tables[face]),
                ..bytemuck::Zeroable::zeroed()
            };
            let blur = (mode == Mode::Smooth).then(|| Blur::new(first.reach));
            if let Some(blur) = &blur {
                uniforms.smooth_step = blur.step as u32;
                uniforms.smooth_nodes = blur.nodes(rect).0.map(|node| node as i32);
                uniforms.smooth_taps = blur.taps as i32;
                uniforms.smooth_variance = blur.variance as f32;
            }
            // A stamp with no rectangle on this face is not in the list.
            for plan in group {
                if let Some(rect) = plan.rects[face] {
                    uniforms.stamps[uniforms.count as usize] =
                        FaceStamp::new(self.face_size, face, rect, plan, scales);
                    uniforms.count += 1;
                }
            }
            let used = size_of::<Uniforms>()
                - (GROUP_STAMPS - uniforms.count as usize) * size_of::<FaceStamp>();
            queue.write_buffer(
                &self.uniforms,
                u64::from(offset),
                &bytemuck::bytes_of(&uniforms)[..used],
            );
            if let Some(blur) = &blur {
                self.draw_nodes(enc, state, rect, blur, offset);
            }
            if copy_last {
                self.draw(kind, enc, state, i, rect, [offset, 0, 0]);
            } else {
                self.pass(kind, queue, enc, state, face, rect, [offset, 0, 0]);
            }
        }
        if copy_last {
            for (i, &(face, rect)) in touched.iter().enumerate() {
                self.copy(enc, state, i, face, rect);
            }
        }
        count
    }

    /// Adds one pass to `enc` for a rectangle of one face, and the copies of
    /// its result to the tiles. `offsets` are the places of the uniforms of
    /// the pass, of the ridge plan, and of the volcanoes.
    #[allow(clippy::too_many_arguments)]
    fn pass(
        &self,
        kind: StampKind,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        state: &mut State,
        face: usize,
        rect: TexelRect,
        offsets: [u32; 3],
    ) {
        self.ensure(queue, state, face, rect);
        if kind == StampKind::Erode {
            self.fill_scratch(enc, state, face, rect);
        }
        self.draw(kind, enc, state, 0, rect, offsets);
        self.copy(enc, state, 0, face, rect);
    }

    /// Makes each pass act as if the GPU left out all its tiles, for a test.
    #[doc(hidden)]
    pub fn skip_draws(&self) {
        self.skip_draws.store(true, Ordering::Relaxed);
    }

    /// Copies the texels of a rectangle to the first render target, which the
    /// pass then loads. If the GPU leaves out some tiles of the pass, they
    /// keep their ground. A clear gives them zeros, the lowest level.
    fn fill_scratch(
        &self,
        enc: &mut wgpu::CommandEncoder,
        state: &mut State,
        face: usize,
        rect: TexelRect,
    ) {
        let scratch = self.scratch(&mut state.scratch[0], rect);
        for (tx, ty, part) in state.pool.tiles_in(0, rect) {
            let slot = state
                .pool
                .slot(0, face, tx, ty)
                .expect("the tile has memory");
            enc.copy_texture_to_texture(
                state.pool.texels(slot, part.x0, part.y0),
                texels(&scratch.texture, part.x0 - rect.x0, part.y0 - rect.y0, 0),
                extent(part),
            );
        }
    }

    /// Gives memory to each tile of a rectangle. A pass reads each tile from
    /// the pool, and a copy writes each tile.
    fn ensure(&self, queue: &wgpu::Queue, state: &mut State, face: usize, rect: TexelRect) {
        for (tx, ty, _) in state.pool.tiles_in(0, rect) {
            state
                .pool
                .ensure(&self.device, queue, 0, face, tx, ty, true);
        }
    }

    /// Keeps the levels of each tile of a rectangle in the start set, for
    /// each tile that has none yet. A tile with no room in the pool shares
    /// its slot of level 0.
    fn keep_start(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        state: &mut State,
        face: usize,
        rect: TexelRect,
    ) {
        let start = state.pool.start_level();
        for (tx, ty, _) in state.pool.tiles_in(0, rect) {
            if state.pool.slot(start, face, tx, ty).is_some() {
                continue;
            }
            let from = state
                .pool
                .ensure(&self.device, queue, 0, face, tx, ty, true);
            state.starts.push((face, tx, ty));
            let Some(to) = state
                .pool
                .try_ensure_start(&self.device, queue, face, tx, ty)
            else {
                state.pool.share_start(queue, face, tx, ty);
                continue;
            };
            let side = self.tile as u32;
            let staging = state.staging.get_or_insert_with(|| {
                self.device.create_texture(&wgpu::TextureDescriptor {
                    label: Some("start tile"),
                    size: wgpu::Extent3d {
                        width: side,
                        height: side,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: wgpu::TextureDimension::D2,
                    format: wgpu::TextureFormat::R16Uint,
                    usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
                    view_formats: &[],
                })
            });
            let size = wgpu::Extent3d {
                width: side,
                height: side,
                depth_or_array_layers: 1,
            };
            enc.copy_texture_to_texture(
                state.pool.texels(from, 0, 0),
                texels(staging, 0, 0, 0),
                size,
            );
            enc.copy_texture_to_texture(
                texels(staging, 0, 0, 0),
                state.pool.texels(to, 0, 0),
                size,
            );
        }
    }

    /// Adds one pass to `enc` that draws a rectangle of one face to the
    /// render target `target`. `offsets` are the places of the uniforms of
    /// the pass, of the ridge plan, and of the volcanoes.
    fn draw(
        &self,
        kind: StampKind,
        enc: &mut wgpu::CommandEncoder,
        state: &mut State,
        target: usize,
        rect: TexelRect,
        offsets: [u32; 3],
    ) {
        let size = extent(rect);
        let scratch = self.scratch(&mut state.scratch[target], rect);
        let pipeline = self.pipelines.get(kind);
        let name = pass_name(kind);
        let time = vale_gpu_time::pass(&self.device, name);
        let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: Some(name),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &scratch.view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: if kind == StampKind::Erode {
                        wgpu::LoadOp::Load
                    } else {
                        wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT)
                    },
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: time.as_ref().map(|t| t.render()),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(pipeline);
        let group = if kind == StampKind::Coastline {
            let shore = self.shores().buffer.clone();
            let bind = &mut *self.bind();
            let parts = &self.bind_parts;
            let make = || parts.group(&self.device, &bind.lines, shore.as_ref());
            bind.shore_group.get_or_insert_with(make).clone()
        } else {
            self.bind().group.clone()
        };
        pass.set_bind_group(0, &group, &offsets);
        pass.set_bind_group(1, state.pool.bind_group(), &[]);
        if kind == StampKind::Smooth {
            let nodes = state.nodes.as_ref().expect("the nodes come first");
            pass.set_bind_group(2, &nodes.groups[2], &[]);
        }
        let skip = self.skip_draws.load(Ordering::Relaxed);
        let width = if skip { 0 } else { size.width };
        pass.set_scissor_rect(0, 0, width, size.height);
        pass.draw(0..3, 0..1);
    }

    /// Adds the passes to `enc` that make the nodes of a smooth stamp for
    /// a rectangle of one face. `offset` is the place of the uniforms.
    fn draw_nodes(
        &self,
        enc: &mut wgpu::CommandEncoder,
        state: &mut State,
        rect: TexelRect,
        blur: &Blur,
        offset: u32,
    ) {
        let size = blur.nodes(rect).1;
        let means = size.map(|size| size + 2 * blur.taps);
        assert!(
            means.iter().all(|&size| size <= MAX_NODES as usize),
            "{means:?}"
        );
        let fine = means.map(|means| blur.fine_nodes(means));
        let side = (fine[0].max(fine[1]) as u32).next_multiple_of(MAX_NODES);
        // Pressure changes the radius in a stroke, so the texture only grows.
        if state.nodes.as_ref().is_none_or(|nodes| nodes.fine < side) {
            let layout = self.pipelines.nodes_layout();
            state.nodes = Some(Nodes::new(&self.device, layout, side));
        }
        let nodes = state.nodes.as_ref().expect("the nodes are set");
        let group = self.bind().group.clone();
        let first = if blur.reads_blocks() {
            StampKind::SmoothBlock
        } else {
            StampKind::SmoothFine
        };
        let kinds = [
            (first, fine),
            (StampKind::SmoothMean, means),
            (StampKind::SmoothBlur, size),
        ];
        for (i, (kind, size)) in kinds.into_iter().enumerate() {
            let name = pass_name(kind);
            let time = vale_gpu_time::pass(&self.device, name);
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(name),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &nodes.views[i],
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: time.as_ref().map(|t| t.render()),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(self.pipelines.get(kind));
            pass.set_bind_group(0, &group, &[offset, 0, 0]);
            pass.set_bind_group(1, state.pool.bind_group(), &[]);
            if i > 0 {
                pass.set_bind_group(2, &nodes.groups[i - 1], &[]);
            }
            pass.set_scissor_rect(0, 0, size[0] as u32, size[1] as u32);
            pass.draw(0..3, 0..1);
        }
    }

    /// Adds the copies of a rectangle from the render target `target` to the
    /// tiles of one face.
    fn copy(
        &self,
        enc: &mut wgpu::CommandEncoder,
        state: &State,
        target: usize,
        face: usize,
        rect: TexelRect,
    ) {
        let scratch = state.scratch[target].as_ref().expect("a pass drew it");
        for (tx, ty, part) in state.pool.tiles_in(0, rect) {
            let slot = state
                .pool
                .slot(0, face, tx, ty)
                .expect("the tile has memory");
            enc.copy_texture_to_texture(
                texels(&scratch.texture, part.x0 - rect.x0, part.y0 - rect.y0, 0),
                state.pool.texels(slot, part.x0, part.y0),
                extent(part),
            );
        }
    }

    /// The render target for a rectangle of texels.
    ///
    /// A pass loads and stores each texel of its target on some GPUs, so the
    /// target is not much larger than the rectangle. A target that is too
    /// small or more than two times too large makes way for a new one.
    fn scratch<'a>(&self, scratch: &'a mut Option<Scratch>, rect: TexelRect) -> &'a Scratch {
        let need = [rect.x1 - rect.x0, rect.y1 - rect.y0];
        let keep = scratch.as_ref().is_some_and(|scratch| {
            let fits = need[0] <= scratch.size[0] && need[1] <= scratch.size[1];
            let large = 2 * need[0] < scratch.size[0] && 2 * need[1] < scratch.size[1];
            fits && !large
        });
        if !keep {
            // A larger target keeps its other side, so a row of stamps and a
            // column of stamps share one target.
            let old = scratch.as_ref().map_or([0; 2], |scratch| scratch.size);
            let grows = need[0] > old[0] || need[1] > old[1];
            let size = [0, 1].map(|i| {
                let side = need[i].next_multiple_of(self.tile);
                if grows { side.max(old[i]) } else { side }
            });
            let size = size.map(|side| side.min(self.face_size as usize));
            let texture = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some("stamp target"),
                size: wgpu::Extent3d {
                    width: size[0] as u32,
                    height: size[1] as u32,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::COPY_SRC
                    | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
            *scratch = Some(Scratch {
                texture,
                view,
                size,
            });
        }
        scratch.as_ref().expect("the target is set")
    }

    /// Adds one step of the erode brush to `enc`, with one pass for each face
    /// that the step can change. The result is that of `Heightmap::erode`.
    /// The step comes from an `Erosion` with the same face size.
    ///
    /// The drops go to the GPU at the next submit, before the commands of
    /// each encoder in that submit. Thus a submit holds one step at most.
    /// A tile that the step can change gets memory.
    ///
    /// Returns `false` and adds nothing if the batch is full. Then submit
    /// `enc`, call `begin_batch`, and add the step to a new encoder.
    pub fn erode(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        step: &ErodeStep,
    ) -> bool {
        let rects = step.rects();
        let first_slot = self.used_slots.load(Ordering::Relaxed);
        let passes = rects.iter().flatten().count() as u32;
        if passes > STAMP_SLOTS - first_slot {
            return false;
        }
        self.used_slots
            .store(first_slot + passes, Ordering::Relaxed);
        let n = self.face_size as usize;
        let state = &mut *self.state();
        let grid = step.grid();
        let window = match grid {
            ErodeGrid::Global { size } => {
                assert_eq!(size as u32 + 2, self.drops.width(), "the cell size");
                None
            }
            ErodeGrid::Window(window) => {
                assert!(window.cells <= DROP_CELLS, "the window size");
                assert_eq!(window.face_size, n, "the face size");
                Some(window)
            }
        };
        // The cells of a window that change, as a rectangle.
        let window_cells = window.and_then(|window| {
            let cells = step.changed_cells(window.cells)?;
            let changes = (cells.y0..cells.y1).flat_map(|y| {
                (cells.x0..cells.x1).map(move |x| {
                    let (drop, rise) = step.cell_change(window.face, x as i64, y as i64);
                    u32::from(drop) | u32::from(rise) << 16
                })
            });
            self.write_window_drops(queue, &changes.collect::<Vec<u32>>());
            Some(cells)
        });
        self.write_lines(queue, 2, step.lines(), None);
        let erode_side = self.bind().sides[2];
        let touched = rects.iter().enumerate();
        let touched = touched.filter_map(|(face, rect)| Some((face, (*rect)?)));
        for (slot, (face, rect)) in (first_slot..).zip(touched) {
            let cells = match grid {
                ErodeGrid::Global { size } => {
                    // The cells that the texels of the rectangle read, in
                    // the texture. The cell one place past the face edge is
                    // at 0 there.
                    let first = |t: usize| ((2 * t + 1) * size + n) / (2 * n);
                    let cells = TexelRect {
                        x0: first(rect.x0),
                        y0: first(rect.y0),
                        x1: first(rect.x1 - 1) + 2,
                        y1: first(rect.y1 - 1) + 2,
                    };
                    self.upload_drops(queue, &self.drops, face as u32, cells, |x, y| {
                        step.cell_change(face, x - 1, y - 1)
                    });
                    cells
                }
                ErodeGrid::Window(_) => window_cells.unwrap_or(TexelRect {
                    x0: 0,
                    y0: 0,
                    x1: 0,
                    y1: 0,
                }),
            };
            let offset = slot * self.slot_size;
            let uniforms = Uniforms {
                face: face as u32,
                size: self.face_size as i32,
                window_on: u32::from(window.is_some()),
                window_face: window.map_or(0, |w| w.face as u32),
                window_origin: window.map_or([0; 2], |w| [w.x0 as i32, w.y0 as i32]),
                window_cell: window.map_or(1, |w| w.cell as u32),
                origin: [rect.x0 as i32, rect.y0 as i32],
                drop_rect: [cells.x0, cells.y0, cells.x1, cells.y1].map(|c| c as i32),
                cells: self.drops.width() - 2,
                limits: packed(step.limits()),
                erode_side,
                texel: (FRAC_PI_2 / f64::from(self.face_size)) as f32,
                channel: channel_values(step.channel()),
                ..bytemuck::Zeroable::zeroed()
            };
            let used = size_of::<Uniforms>() - GROUP_STAMPS * size_of::<FaceStamp>();
            queue.write_buffer(
                &self.uniforms,
                u64::from(offset),
                &bytemuck::bytes_of(&uniforms)[..used],
            );
            self.pass(
                StampKind::Erode,
                queue,
                enc,
                state,
                face,
                rect,
                [offset, 0, 0],
            );
        }
        true
    }

    /// Adds the ocean ridge of a plan to `enc`, with one pass for each face
    /// of the plan. The result is that of `Heightmap::ridge`. The plan comes
    /// from a `RidgeLine` with the same face size.
    ///
    /// A pass reads the ground from before the stroke in the tiles. Thus
    /// before this call, submit each encoder that holds stamps, and call
    /// `upload` with that ground for each rectangle of the plan. A texel of
    /// the plan that the ridge does not reach keeps that ground. A tile that
    /// the plan can change gets memory.
    ///
    /// Returns `false` and adds nothing if the batch is full. A batch holds
    /// `RIDGE_SLOTS` plans at most. Then submit `enc`, call `begin_batch`,
    /// and add the plan to a new encoder.
    pub fn ridge(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &RidgePlan,
    ) -> bool {
        let spec = &plan.ridge;
        let shape = plan.shape();
        let cell = shape.length;
        let length_cell = (plan.length / cell + 0.5).floor();
        let mut header = RidgeUniforms {
            length: [
                length_cell as f32,
                (plan.length - length_cell * cell) as f32,
            ],
            radius: spec.radius as f32,
            segment: cell as f32,
            texel: (2.0 * FRAC_PI_4 / f64::from(self.face_size)) as f32,
            sin_reach: (REACH * spec.radius).sin() as f32,
            crest: f32::from(spec.crest),
            world_km: spec.world_km as f32,
            spread: spec.spread as f32,
            offset: spec.offset as f32,
            seed: spec.seed,
            group: shape.group,
            level: shape.level as f32,
            round: shape.round as f32,
            top: shape.top as f32,
            foot: shape.foot as f32,
            mean: shape.mean as f32,
            magma: shape.magma as f32,
            spacing: shape.spacing as f32,
            hill_height: shape.hill_height as f32,
            hill_scale: shape.hill_scale as f32,
            hill_mean: shape.hill_mean as f32,
            half_texel: shape.half_texel as f32,
            turn_cell: shape.turn_cell as f32,
            blend: shape.blend as f32,
            valley: shape.valley as f32,
            high: shape.high as f32,
            valley_part: shape.valley_part as f32,
            flat_floor: shape.flat_floor as f32,
            band_km: shape.band_km as f32,
            segment_depth: shape.segment_depth as f32,
            fit: shape.fit as f32,
            lift: shape.lift as f32,
            texture_height: shape.texture_height as f32,
            segment_km: (cell * spec.world_km) as f32,
            guide_count: plan.guides.list.len() as u32,
            excluded_count: plan.guides.excluded.len() as u32,
            hill_short: (1.0 / plan.hill_length()) as f32,
            hill_warp: spec.warp as f32,
            ..bytemuck::Zeroable::zeroed()
        };
        for (to, guide) in header.guides.iter_mut().zip(&plan.guides.list) {
            let mut samples = [0.0; 2 * GUIDE_SAMPLES];
            for (to, m) in samples.iter_mut().zip(guide.m.iter().flatten()) {
                *to = *m as f32;
            }
            *to = GuideUniforms {
                j: guide.j,
                rest: (guide.u0 - f64::from(guide.j) * cell) as f32,
                part: guide.part as f32,
                unused: 0.0,
                samples,
            };
        }
        for (to, &j) in header.excluded.iter_mut().zip(&plan.guides.excluded) {
            *to = j;
        }
        self.line_pass(
            StampKind::OceanRidge,
            queue,
            enc,
            &plan.line,
            cell,
            spec.limits,
            header,
            None,
            [0.0; 4],
        )
    }

    /// Adds the mountain range of a plan to `enc`, as `ridge` adds an ocean
    /// ridge. The result is that of `Heightmap::range`.
    pub fn range(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &RangePlan,
    ) -> bool {
        let spec = &plan.range;
        let cell = plan.piece();
        let length_cell = (plan.length / cell + 0.5).floor();
        let header = RidgeUniforms {
            length: [
                length_cell as f32,
                (plan.length - length_cell * cell) as f32,
            ],
            radius: spec.radius as f32,
            segment: cell as f32,
            texel: (2.0 * FRAC_PI_4 / f64::from(self.face_size)) as f32,
            sin_reach: (REACH * spec.radius).sin() as f32,
            seed: plan.seed(),
            range_height: spec.height as f32,
            range_spacing: spec.spacing as f32,
            range_even: spec.uniformity as f32,
            range_piece: cell as f32,
            range_tilt: plan.tilt() as f32,
            ..bytemuck::Zeroable::zeroed()
        };
        self.line_pass(
            StampKind::Range,
            queue,
            enc,
            &plan.line,
            cell,
            spec.limits,
            header,
            None,
            [0.0; 4],
        )
    }

    /// Adds the trench of a plan to `enc`, as `ridge` adds an ocean ridge.
    /// The result is that of `Heightmap::trench`. Call `begin_stroke` at the
    /// start of each stroke, before its first plan.
    pub fn trench(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &TrenchPlan,
    ) -> bool {
        let spec = &plan.trench;
        // The cell of the distances along the line is the brush radius.
        let cell = spec.radius;
        let length_cell = (plan.length / cell + 0.5).floor();
        let back = plan.back_faulting();
        let header = RidgeUniforms {
            length: [
                length_cell as f32,
                (plan.length - length_cell * cell) as f32,
            ],
            radius: spec.radius as f32,
            segment: cell as f32,
            texel: (2.0 * FRAC_PI_4 / f64::from(self.face_size)) as f32,
            sin_reach: (REACH * spec.radius).sin() as f32,
            world_km: spec.world_km as f32,
            seed: spec.seed,
            half_texel: back.half_texel as f32,
            spacing: back.spacing as f32,
            hill_height: back.hill_height as f32,
            hill_scale: back.hill_scale as f32,
            hill_mean: back.hill_mean as f32,
            fit: back.fit as f32,
            lift: back.lift as f32,
            texture_height: back.texture_height as f32,
            segment_km: (cell * spec.world_km) as f32,
            range_height: spec.depth_m as f32,
            range_spacing: (FRAC_PI_4 * plan.alpha_km()) as f32,
            range_piece: match spec.margin {
                TrenchMargin::Accretionary => 0.0,
                TrenchMargin::Eroding => 1.0,
            },
            range_tilt: plan.toward() as f32,
            crest: if spec.arc {
                arc_front_km(spec.dip_deg) as f32
            } else {
                0.0
            },
            spread: if spec.arc && spec.back_arc { 1.0 } else { 0.0 },
            offset: match spec.far_side {
                FarSide::RemnantArc => 0.0,
                FarSide::Continent => 1.0,
            },
            // The Bend and Gap settings go in numbers that the trench does
            // not use otherwise.
            magma: spec.bend as f32,
            foot: spec.gap_km as f32,
            ..bytemuck::Zeroable::zeroed()
        };
        // The sea level and the highest level of the sea after the stroke
        // go in the free numbers of the elevation.
        let range = plan.elevation;
        let (sea, top) = plan.sea_levels();
        let elevation = [range.min as f32, range.max as f32, sea as f32, top as f32];
        // The dent of the inner wall reads the ground from before the
        // stroke in the start set of the pool.
        {
            let state = &mut *self.state();
            for (face, rect) in plan.line.rects.iter().enumerate() {
                if let Some(rect) = *rect {
                    self.keep_start(queue, enc, state, face, rect);
                }
            }
        }
        self.line_pass(
            StampKind::Trench,
            queue,
            enc,
            &plan.line,
            cell,
            spec.limits,
            header,
            None,
            elevation,
        )
    }

    /// Adds the passes of a line brush plan to `enc`, as `ridge`. `header`
    /// holds the settings of the brush. The pass sets the segments and their
    /// count, with `cell` as the cell of `LineSegment::to_f32`. With
    /// `volcanoes`, the pass also takes one of the `SEAMOUNT_SLOTS` of a
    /// batch for them, `VOLCANO_FLOATS` for each. `elevation` goes to the
    /// shader as `Group::elevation`.
    #[allow(clippy::too_many_arguments)]
    fn line_pass(
        &self,
        kind: StampKind,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &LinePlan,
        cell: f64,
        limits: Limits,
        header: RidgeUniforms,
        volcanoes: Option<&[f32]>,
        elevation: [f32; 4],
    ) -> bool {
        assert_eq!(plan.face_size as u32, self.face_size, "the face size");
        assert!(plan.segments.len() <= LINE_SEGMENTS, "the segments");
        let passes = plan.rects.iter().flatten().count() as u32;
        if passes == 0 {
            return true;
        }
        let first_slot = self.used_slots.load(Ordering::Relaxed);
        let ridge_slot = self.used_ridge_slots.load(Ordering::Relaxed);
        let volcano_slot = self.used_seamount_slots.load(Ordering::Relaxed);
        if passes > STAMP_SLOTS - first_slot
            || ridge_slot == RIDGE_SLOTS
            || (volcanoes.is_some() && volcano_slot == SEAMOUNT_SLOTS)
        {
            return false;
        }
        self.used_slots
            .store(first_slot + passes, Ordering::Relaxed);
        self.used_ridge_slots
            .store(ridge_slot + 1, Ordering::Relaxed);
        let mut volcano_offset = 0;
        let mut count = 0;
        if let Some(floats) = volcanoes {
            self.used_seamount_slots
                .store(volcano_slot + 1, Ordering::Relaxed);
            volcano_offset = volcano_slot * self.volcano_slot_size;
            count = (floats.len() / VOLCANO_FLOATS) as u32;
            if !floats.is_empty() {
                queue.write_buffer(
                    &self.volcanoes,
                    u64::from(volcano_offset),
                    bytemuck::cast_slice(floats),
                );
            }
        }
        let mut line = RidgeUniforms {
            count: plan.segments.len() as u32,
            ..header
        };
        for (to, segment) in line.segments.iter_mut().zip(&plan.segments) {
            *to = segment.to_f32(cell);
        }
        // The buffer gets the segments in use, or all of it with guides.
        let used = if line.guide_count > 0 {
            size_of::<RidgeUniforms>()
        } else {
            std::mem::offset_of!(RidgeUniforms, segments)
                + plan.segments.len() * size_of::<[f32; 16]>()
        };
        let ridge_offset = ridge_slot * self.ridge_slot_size;
        queue.write_buffer(
            &self.ridge_uniforms,
            u64::from(ridge_offset),
            &bytemuck::bytes_of(&line)[..used],
        );
        let state = &mut *self.state();
        let touched = plan.rects.iter().enumerate();
        let touched = touched.filter_map(|(face, rect)| Some((face, (*rect)?)));
        for (slot, (face, rect)) in (first_slot..).zip(touched) {
            let offset = slot * self.slot_size;
            let uniforms = Uniforms {
                face: face as u32,
                size: self.face_size as i32,
                count,
                origin: [rect.x0 as i32, rect.y0 as i32],
                limits: packed(limits),
                elevation,
                ..bytemuck::Zeroable::zeroed()
            };
            let used = size_of::<Uniforms>() - GROUP_STAMPS * size_of::<FaceStamp>();
            queue.write_buffer(
                &self.uniforms,
                u64::from(offset),
                &bytemuck::bytes_of(&uniforms)[..used],
            );
            let offsets = [offset, ridge_offset, volcano_offset];
            self.pass(kind, queue, enc, state, face, rect, offsets);
        }
        true
    }

    /// Adds the hotspot track of a plan to `enc`, as `ridge` adds an ocean
    /// ridge. The result is that of `Heightmap::hotspot`. A plan takes one of
    /// the `RIDGE_SLOTS` and one of the `SEAMOUNT_SLOTS` of a batch. A plan
    /// of a line with no chain adds nothing.
    pub fn hotspot(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &HotspotPlan,
    ) -> bool {
        assert!(plan.volcanoes.len() <= PLAN_VOLCANOES, "the volcanoes");
        if !plan.is_finished() {
            return true;
        }
        let spec = &plan.hotspot;
        // The cell of the distances along the line is the brush radius.
        let cell = plan.radius;
        let length_cell = (plan.length / cell + 0.5).floor();
        let (depth, reset, speed, seed, chain_age) = plan.swell_numbers();
        let header = RidgeUniforms {
            length: [
                length_cell as f32,
                (plan.length - length_cell * cell) as f32,
            ],
            radius: plan.radius as f32,
            segment: cell as f32,
            texel: (2.0 * FRAC_PI_4 / f64::from(self.face_size)) as f32,
            sin_reach: (REACH * plan.radius).sin() as f32,
            crest: depth as f32,
            offset: reset as f32,
            spread: speed as f32,
            seed,
            range_height: chain_age as f32,
            ..bytemuck::Zeroable::zeroed()
        };
        let floats = plan.floats();
        let (line, limits) = (&plan.line, spec.limits);
        let elevation = elevation_values(plan.elevation());
        let volcanoes = Some(floats.as_slice());
        self.line_pass(
            StampKind::Hotspot,
            queue,
            enc,
            line,
            cell,
            limits,
            header,
            volcanoes,
            elevation,
        )
    }

    /// Adds the volcanoes of a seamount plan to `enc`, with one pass for
    /// each face of the plan. The result is that of `Heightmap::seamounts`.
    /// The plan comes from a `SeamountStroke` with the same face size.
    ///
    /// A pass reads the ground from before the stroke in the start set of
    /// the pool, as a paint stamp does. Thus call `begin_stroke` at the
    /// start of each stroke, before its first plan. A tile that the plan
    /// can change gets memory.
    ///
    /// Returns `false` and adds nothing if the batch is full. A batch holds
    /// `SEAMOUNT_SLOTS` plans at most. Then submit `enc`, call
    /// `begin_batch`, and add the plan to a new encoder.
    pub fn seamounts(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &SeamountPlan,
    ) -> bool {
        assert_eq!(plan.face_size as u32, self.face_size, "the face size");
        assert!(plan.volcanoes.len() <= PLAN_VOLCANOES, "the volcanoes");
        let passes = plan.rects.iter().flatten().count() as u32;
        if passes == 0 {
            return true;
        }
        let first_slot = self.used_slots.load(Ordering::Relaxed);
        let volcano_slot = self.used_seamount_slots.load(Ordering::Relaxed);
        if passes > STAMP_SLOTS - first_slot || volcano_slot == SEAMOUNT_SLOTS {
            return false;
        }
        self.used_slots
            .store(first_slot + passes, Ordering::Relaxed);
        self.used_seamount_slots
            .store(volcano_slot + 1, Ordering::Relaxed);
        let volcano_offset = volcano_slot * self.volcano_slot_size;
        let floats = plan.floats();
        if !floats.is_empty() {
            queue.write_buffer(
                &self.volcanoes,
                u64::from(volcano_offset),
                bytemuck::cast_slice(&floats),
            );
        }
        let state = &mut *self.state();
        let touched = plan.rects.iter().enumerate();
        let touched: Vec<_> = touched
            .filter_map(|(face, rect)| Some((face, (*rect)?)))
            .collect();
        for &(face, rect) in &touched {
            self.keep_start(queue, enc, state, face, rect);
        }
        for (slot, (face, rect)) in (first_slot..).zip(touched) {
            let offset = slot * self.slot_size;
            let uniforms = Uniforms {
                face: face as u32,
                size: self.face_size as i32,
                count: plan.volcanoes.len() as u32,
                origin: [rect.x0 as i32, rect.y0 as i32],
                limits: packed(plan.limits),
                ..bytemuck::Zeroable::zeroed()
            };
            let used = size_of::<Uniforms>() - GROUP_STAMPS * size_of::<FaceStamp>();
            queue.write_buffer(
                &self.uniforms,
                u64::from(offset),
                &bytemuck::bytes_of(&uniforms)[..used],
            );
            self.pass(
                StampKind::Seamounts,
                queue,
                enc,
                state,
                face,
                rect,
                [offset, 0, volcano_offset],
            );
        }
        true
    }

    /// Grows the plateau of a plan on the ground from before the stroke, as
    /// `seamounts` grows volcanoes. The plan takes a slot of the volcano
    /// buffer. Call `begin_stroke` at the start of each stroke, before its
    /// first plan.
    ///
    /// Returns `false` and adds nothing if the batch is full. Then submit
    /// `enc`, call `begin_batch`, and add the plan to a new encoder.
    pub fn plateau(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &PlateauPlan,
    ) -> bool {
        assert_eq!(plan.face_size as u32, self.face_size, "the face size");
        assert!(plan.floats().len() <= PLATEAU_FLOATS, "the nodes");
        let texels = |r: &TexelRect| (r.x1 - r.x0) * (r.y1 - r.y0);
        assert!(
            (plan.rects.iter().flatten()).all(|r| texels(r) <= PLATEAU_DRAW_TEXELS),
            "the texels of a draw"
        );
        let passes = plan.rects.iter().flatten().count() as u32;
        if passes == 0 {
            return true;
        }
        let first_slot = self.used_slots.load(Ordering::Relaxed);
        let volcano_slot = self.used_seamount_slots.load(Ordering::Relaxed);
        if passes > STAMP_SLOTS - first_slot || volcano_slot == SEAMOUNT_SLOTS {
            return false;
        }
        self.used_slots
            .store(first_slot + passes, Ordering::Relaxed);
        self.used_seamount_slots
            .store(volcano_slot + 1, Ordering::Relaxed);
        let volcano_offset = volcano_slot * self.volcano_slot_size;
        queue.write_buffer(
            &self.volcanoes,
            u64::from(volcano_offset),
            bytemuck::cast_slice(plan.floats()),
        );
        let state = &mut *self.state();
        let touched = plan.rects.iter().enumerate();
        let touched: Vec<_> = touched
            .filter_map(|(face, rect)| Some((face, (*rect)?)))
            .collect();
        for &(face, rect) in &touched {
            self.keep_start(queue, enc, state, face, rect);
        }
        for (slot, (face, rect)) in (first_slot..).zip(touched) {
            let offset = slot * self.slot_size;
            let uniforms = Uniforms {
                face: face as u32,
                size: self.face_size as i32,
                origin: [rect.x0 as i32, rect.y0 as i32],
                limits: packed(plan.limits),
                elevation: elevation_values(plan.elevation),
                ..bytemuck::Zeroable::zeroed()
            };
            let used = size_of::<Uniforms>() - GROUP_STAMPS * size_of::<FaceStamp>();
            queue.write_buffer(
                &self.uniforms,
                u64::from(offset),
                &bytemuck::bytes_of(&uniforms)[..used],
            );
            self.pass(
                StampKind::Plateau,
                queue,
                enc,
                state,
                face,
                rect,
                [offset, 0, volcano_offset],
            );
        }
        true
    }

    /// Adds the abyssal hills of a plan to `enc`, as `ridge` adds an ocean
    /// ridge. The result is that of `Heightmap::abyssal`. A plan takes one
    /// of the `RIDGE_SLOTS` of a batch.
    ///
    /// A pass reads the ground from before the stroke in the start set of
    /// the pool, as a seamounts pass does. Thus call `begin_stroke` at the
    /// start of each stroke, before its first plan.
    pub fn abyssal(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &AbyssalPlan,
    ) -> bool {
        let spec = &plan.spec;
        let f = &plan.faulting;
        // The cell of the distances along the line is the brush radius.
        let cell = plan.radius;
        let length_cell = (plan.length / cell + 0.5).floor();
        let header = RidgeUniforms {
            length: [
                length_cell as f32,
                (plan.length - length_cell * cell) as f32,
            ],
            radius: plan.radius as f32,
            segment: cell as f32,
            texel: (2.0 * FRAC_PI_4 / f64::from(self.face_size)) as f32,
            sin_reach: (REACH * plan.radius).sin() as f32,
            world_km: spec.world_km as f32,
            seed: spec.seed,
            level: f.level as f32,
            spacing: f.spacing as f32,
            hill_height: f.hill_height as f32,
            hill_scale: f.hill_scale as f32,
            hill_mean: f.hill_mean as f32,
            half_texel: f.half_texel as f32,
            fit: f.fit as f32,
            lift: f.lift as f32,
            texture_height: f.texture_height as f32,
            segment_km: (cell * spec.world_km) as f32,
            range_height: plan.hardness as f32,
            range_spacing: plan.tail.start as f32,
            range_piece: plan.joint.map_or(-1.0, |j| j as f32),
            hill_short: (1.0 / (spec.length * RIDGE_HILL_LENGTH)) as f32,
            hill_warp: spec.warp as f32,
            ..bytemuck::Zeroable::zeroed()
        };
        let passes = plan.rects.iter().flatten().count() as u32;
        let free = STAMP_SLOTS - self.used_slots.load(Ordering::Relaxed);
        let ridge_free = self.used_ridge_slots.load(Ordering::Relaxed) < RIDGE_SLOTS;
        if passes > 0 && passes <= free && ridge_free {
            let state = &mut *self.state();
            for (face, rect) in plan.rects.iter().enumerate() {
                if let Some(rect) = *rect {
                    self.keep_start(queue, enc, state, face, rect);
                }
            }
        }
        self.line_pass(
            StampKind::Abyssal,
            queue,
            enc,
            &plan.line,
            cell,
            spec.limits,
            header,
            None,
            [0.0; 4],
        )
    }

    /// Adds the scarp of a plan to `enc`, as `abyssal` adds abyssal hills.
    /// The result is that of `Heightmap::scarp`. A plan takes one of the
    /// `RIDGE_SLOTS` of a batch. Call `begin_stroke` at the start of each
    /// stroke, before its first plan.
    pub fn scarp(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &ScarpPlan,
    ) -> bool {
        // The cell of the distances along the line is the brush radius.
        let cell = plan.radius;
        let length_cell = (plan.length / cell + 0.5).floor();
        let header = RidgeUniforms {
            length: [
                length_cell as f32,
                (plan.length - length_cell * cell) as f32,
            ],
            radius: (plan.radius * LINE_RADIUS) as f32,
            segment: cell as f32,
            texel: (2.0 * FRAC_PI_4 / f64::from(self.face_size)) as f32,
            sin_reach: (REACH * LINE_RADIUS * plan.radius).sin() as f32,
            seed: plan.seed,
            crest: plan.width as f32,
            level: plan.drop_levels() as f32,
            range_height: plan.hardness as f32,
            range_spacing: plan.spec.steps as f32,
            range_piece: plan.scar_count() as f32,
            ..bytemuck::Zeroable::zeroed()
        };
        let passes = plan.rects.iter().flatten().count() as u32;
        let free = STAMP_SLOTS - self.used_slots.load(Ordering::Relaxed);
        let ridge_free = self.used_ridge_slots.load(Ordering::Relaxed) < RIDGE_SLOTS;
        let sides_free = self.used_seamount_slots.load(Ordering::Relaxed) < SEAMOUNT_SLOTS;
        if passes > 0 && passes <= free && ridge_free && sides_free {
            let state = &mut *self.state();
            for (face, rect) in plan.rects.iter().enumerate() {
                if let Some(rect) = *rect {
                    self.keep_start(queue, enc, state, face, rect);
                }
            }
        }
        // The levels of the sides of each segment go in a slot of the
        // volcanoes.
        let sides: Vec<f32> = plan.sides.iter().flatten().copied().collect();
        let limits = plan.spec.limits;
        self.line_pass(
            StampKind::Scarp,
            queue,
            enc,
            &plan.line,
            cell,
            limits,
            header,
            Some(&sides),
            [0.0; 4],
        )
    }

    /// Adds a margin stamp to `enc`, with one pass for each face. The
    /// result is that of `Heightmap::margin`. A pass reads the ground from
    /// before the stroke in the start set of the pool, as a seamounts pass
    /// does, so call `begin_stroke` at the start of each stroke. A plan takes
    /// one of the `RIDGE_SLOTS` of a batch. The passes of one batch read one
    /// distance field.
    ///
    /// Returns `false` and adds nothing if the batch is full, or if it has
    /// passes of another distance field.
    pub fn margin(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &MarginPlan,
    ) -> bool {
        assert_eq!(plan.face_size as u32, self.face_size, "the face size");
        let passes = plan.rects.iter().flatten().count() as u32;
        if passes == 0 {
            return true;
        }
        let first_slot = self.used_slots.load(Ordering::Relaxed);
        let ridge_slot = self.used_ridge_slots.load(Ordering::Relaxed);
        if passes > STAMP_SLOTS - first_slot || ridge_slot == RIDGE_SLOTS {
            return false;
        }
        let field = &plan.field;
        if self.margin_field_id.load(Ordering::Relaxed) != field.id {
            if self.used_margin_passes.load(Ordering::Relaxed) > 0 {
                return false;
            }
            queue.write_buffer(&self.margin_field, 0, bytemuck::cast_slice(&field.cells));
            self.margin_field_id.store(field.id, Ordering::Relaxed);
        }
        self.used_slots
            .store(first_slot + passes, Ordering::Relaxed);
        self.used_ridge_slots
            .store(ridge_slot + 1, Ordering::Relaxed);
        self.used_margin_passes.fetch_add(1, Ordering::Relaxed);
        let spec = &plan.spec;
        let half = 0.5 * field.size as f64 * field.cell;
        let (c, e, n, s) = (field.center, field.east, field.north, plan.center);
        // The order is that of `MarginPass` in `stamp/seafloor.wgsl`.
        let geometry = [
            c[0],
            c[1],
            c[2],
            e[0],
            e[1],
            e[2],
            n[0],
            n[1],
            n[2],
            half,
            field.cell,
            field.size as f64,
            s[0],
            s[1],
            s[2],
            plan.radius,
        ];
        let mut stamp = [0.0f32; 16];
        stamp[0] = plan.hardness as f32;
        stamp[1] = plan.flow as f32;
        let mut header = RidgeUniforms {
            radius: plan.radius as f32,
            crest: spec.shelf_m as f32,
            world_km: spec.world_km as f32,
            seed: spec.seed,
            spacing: plan.texel_km() as f32,
            range_spacing: field.floor_m as f32,
            ..bytemuck::Zeroable::zeroed()
        };
        header.segments[0] = geometry.map(|v| v as f32);
        header.segments[1] = stamp;
        let used = std::mem::offset_of!(RidgeUniforms, segments) + 2 * size_of::<[f32; 16]>();
        let ridge_offset = ridge_slot * self.ridge_slot_size;
        queue.write_buffer(
            &self.ridge_uniforms,
            u64::from(ridge_offset),
            &bytemuck::bytes_of(&header)[..used],
        );
        let state = &mut *self.state();
        let touched: Vec<_> = plan
            .rects
            .iter()
            .enumerate()
            .filter_map(|(face, rect)| Some((face, (*rect)?)))
            .collect();
        for &(face, rect) in &touched {
            self.keep_start(queue, enc, state, face, rect);
        }
        for (slot, (face, rect)) in (first_slot..).zip(touched) {
            let offset = slot * self.slot_size;
            let uniforms = Uniforms {
                face: face as u32,
                size: self.face_size as i32,
                sea: field.elevation.sea_level(),
                origin: [rect.x0 as i32, rect.y0 as i32],
                limits: packed(spec.limits),
                elevation: elevation_values(field.elevation),
                ..bytemuck::Zeroable::zeroed()
            };
            let used = size_of::<Uniforms>() - GROUP_STAMPS * size_of::<FaceStamp>();
            queue.write_buffer(
                &self.uniforms,
                u64::from(offset),
                &bytemuck::bytes_of(&uniforms)[..used],
            );
            self.pass(
                StampKind::Margin,
                queue,
                enc,
                state,
                face,
                rect,
                [offset, ridge_offset, 0],
            );
        }
        true
    }

    /// Adds a plan of a land stroke to `enc`, with one pass for each face. The
    /// result is that of `Heightmap::land`. A pass reads the ground from
    /// before the stroke in the start set of the pool, as a margin pass does,
    /// so call `begin_stroke` at the start of each stroke. A plan takes one
    /// of the `RIDGE_SLOTS` of a batch.
    ///
    /// Returns `false` and adds nothing if the batch is full, or if it has
    /// passes of another distance field.
    pub fn land(
        &self,
        queue: &wgpu::Queue,
        enc: &mut wgpu::CommandEncoder,
        plan: &LandPlan,
    ) -> bool {
        assert_eq!(plan.face_size as u32, self.face_size, "the face size");
        let touched: Vec<_> = (plan.rects.iter().enumerate())
            .filter_map(|(face, rect)| Some((face, (*rect)?)))
            .collect();
        let passes = touched.len() as u32;
        if passes == 0 {
            return true;
        }
        let first_slot = self.used_slots.load(Ordering::Relaxed);
        let ridge_slot = self.used_ridge_slots.load(Ordering::Relaxed);
        if passes > STAMP_SLOTS - first_slot || ridge_slot == RIDGE_SLOTS {
            return false;
        }
        let field = &plan.field;
        if self.margin_field_id.load(Ordering::Relaxed) != field.id {
            if self.used_margin_passes.load(Ordering::Relaxed) > 0 {
                return false;
            }
            let cells: &[u8] = bytemuck::cast_slice(&field.cells);
            queue.write_buffer(&self.margin_field, 0, cells);
            let blocks = bytemuck::cast_slice(&field.blocks);
            queue.write_buffer(&self.margin_field, cells.len() as u64, blocks);
            self.margin_field_id.store(field.id, Ordering::Relaxed);
        }
        self.used_slots
            .store(first_slot + passes, Ordering::Relaxed);
        self.used_ridge_slots
            .store(ridge_slot + 1, Ordering::Relaxed);
        self.used_margin_passes.fetch_add(1, Ordering::Relaxed);
        let (c, e, n) = (field.plane.center, field.plane.east, field.plane.north);
        // The order is that of `land_at` in `stamp/land.wgsl`.
        let geometry = [
            c[0],
            c[1],
            c[2],
            field.origin[0],
            e[0],
            e[1],
            e[2],
            field.origin[1],
            n[0],
            n[1],
            n[2],
            field.size[0] as f64,
            field.cell,
            field.size[1] as f64,
            f64::from(field.most_km),
            f64::from(field.near_km),
        ];
        let mut header: RidgeUniforms = bytemuck::Zeroable::zeroed();
        header.segments[0] = geometry.map(|v| v as f32);
        let used = std::mem::offset_of!(RidgeUniforms, segments) + size_of::<[f32; 16]>();
        let ridge_offset = ridge_slot * self.ridge_slot_size;
        queue.write_buffer(
            &self.ridge_uniforms,
            u64::from(ridge_offset),
            &bytemuck::bytes_of(&header)[..used],
        );
        let (shore, land) = (&plan.shore, &plan.shore.land);
        let mut uniforms = Uniforms {
            size: self.face_size as i32,
            count: plan.bands.len() as u32,
            sea: shore.elevation.sea_level(),
            limits: packed(land.limits),
            texel: shore.texel as f32,
            elevation: elevation_values(shore.elevation),
            ..bytemuck::Zeroable::zeroed()
        };
        for (stamp, band) in uniforms.stamps.iter_mut().zip(&plan.bands) {
            *stamp = FaceStamp {
                radius: land.radius as f32,
                strength: shore.most as f32,
                scale: land.world_km as f32,
                seed: land.seed,
                octaves: shore.octaves,
                ridged: u32::from(land.subtract),
                lower: land.shelf_noise as f32,
                inlet: shore.shelf_octaves,
                motion: band.along.map(|v| v as f32),
                grain_axis: band.side.map(|v| v as f32),
                inlet_width: band.length as f32,
                flow: band.wide[0] as f32,
                grain: band.wide[1] as f32,
                ..bytemuck::Zeroable::zeroed()
            };
        }
        let state = &mut *self.state();
        for &(face, rect) in &touched {
            self.keep_start(queue, enc, state, face, rect);
        }
        for (slot, (face, rect)) in (first_slot..).zip(touched) {
            let offset = slot * self.slot_size;
            uniforms.face = face as u32;
            uniforms.origin = [rect.x0 as i32, rect.y0 as i32];
            queue.write_buffer(
                &self.uniforms,
                u64::from(offset),
                bytemuck::bytes_of(&uniforms),
            );
            self.pass(
                StampKind::Land,
                queue,
                enc,
                state,
                face,
                rect,
                [offset, ridge_offset, 0],
            );
        }
        true
    }

    /// Writes the drops and the rises of a rectangle of cells to one layer of
    /// a drop texture. `change` gives the drop and the rise of the cell at a
    /// texel of the texture.
    fn upload_drops(
        &self,
        queue: &wgpu::Queue,
        texture: &wgpu::Texture,
        layer: u32,
        cells: TexelRect,
        change: impl Fn(i64, i64) -> (u16, u16),
    ) {
        let mut data = Vec::with_capacity(2 * area(cells));
        for y in cells.y0..cells.y1 {
            for x in cells.x0..cells.x1 {
                let (drop, rise) = change(x as i64, y as i64);
                data.extend([drop, rise]);
            }
        }
        let size = extent(cells);
        queue.write_texture(
            texels(texture, cells.x0, cells.y0, layer),
            bytemuck::cast_slice(&data),
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(size.width * 4),
                rows_per_image: Some(size.height),
            },
            size,
        );
    }

    /// Adds a copy of a rectangle to `enc`, for a read on the CPU.
    pub fn read_rect(
        &self,
        device: &wgpu::Device,
        enc: &mut wgpu::CommandEncoder,
        face: u32,
        rect: TexelRect,
    ) -> Readback {
        read_rect(&self.state().pool, device, enc, face, rect)
    }
}

/// The alignment of the start of each part in the buffer of a readback. DX12
/// copies a part with an offset that is not a multiple of 512 through a
/// buffer of its own, and that copy writes over the texels of the parts
/// beside it.
const PART_ALIGN: usize = 512;

/// Adds a copy of a rectangle of the tiles of `pool` to `enc`, for a read on
/// the CPU.
pub(crate) fn read_rect(
    pool: &Pool,
    device: &wgpu::Device,
    enc: &mut wgpu::CommandEncoder,
    face: u32,
    rect: TexelRect,
) -> Readback {
    let mut parts = Vec::new();
    let mut size = 0;
    for (tx, ty, part) in pool.tiles_in(0, rect) {
        if let Some(slot) = pool.slot(0, face as usize, tx, ty) {
            let row_bytes = ((part.x1 - part.x0) * 2).next_multiple_of(ROW_ALIGN);
            let offset = size;
            size = (offset + row_bytes * (part.y1 - part.y0)).next_multiple_of(PART_ALIGN);
            parts.push((
                slot,
                Part {
                    rect: part,
                    offset,
                    row_bytes,
                },
            ));
        }
    }
    let buffer = device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("heightmap readback"),
        size: size.max(PART_ALIGN) as u64,
        usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
        mapped_at_creation: false,
    });
    for (slot, part) in &parts {
        enc.copy_texture_to_buffer(
            pool.texels(*slot, part.rect.x0, part.rect.y0),
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: part.offset as u64,
                    bytes_per_row: Some(part.row_bytes as u32),
                    rows_per_image: None,
                },
            },
            extent(part.rect),
        );
    }
    Readback {
        buffer,
        rect,
        base: pool.base(),
        parts: parts.into_iter().map(|(_, part)| part).collect(),
    }
}

/// A rectangle of texels in the buffer of a readback, row by row from
/// `offset`, with rows of `row_bytes`.
#[derive(Clone, Copy, Debug, PartialEq)]
struct Part {
    rect: TexelRect,
    offset: usize,
    row_bytes: usize,
}

/// Texels on their way from the GPU.
pub struct Readback {
    buffer: wgpu::Buffer,
    rect: TexelRect,
    /// The level of each texel of `rect` in no part.
    base: u16,
    parts: Vec<Part>,
}

impl Readback {
    /// A readback of a buffer that holds each texel of `rect`, with rows of
    /// `row_bytes`.
    pub(crate) fn dense(buffer: wgpu::Buffer, rect: TexelRect, row_bytes: usize) -> Readback {
        Readback {
            buffer,
            rect,
            base: 0,
            parts: vec![Part {
                rect,
                offset: 0,
                row_bytes,
            }],
        }
    }

    /// Asks for the texels. Call it after the submit of the encoder. `done`
    /// gets the texels row by row, during a later poll of the device. If the
    /// device is lost, `done` does not run.
    pub fn map(self, done: impl FnOnce(Vec<u16>) + Send + 'static) {
        let Readback {
            buffer,
            rect,
            base,
            parts,
        } = self;
        let mapped = buffer.clone();
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            if result.is_err() {
                return;
            }
            let Ok(bytes) = mapped.get_mapped_range(..) else {
                return;
            };
            let levels = assemble(rect, base, &parts, &bytes);
            drop(bytes);
            mapped.unmap();
            done(levels);
        });
    }
}

/// The levels of `rect` row by row, from the parts in `bytes`, and `base`
/// outside the parts.
fn assemble(rect: TexelRect, base: u16, parts: &[Part], bytes: &[u8]) -> Vec<u16> {
    let width = rect.x1 - rect.x0;
    let mut levels = vec![base; width * (rect.y1 - rect.y0)];
    for part in parts {
        let part_width = part.rect.x1 - part.rect.x0;
        for y in part.rect.y0..part.rect.y1 {
            let from = part.offset + (y - part.rect.y0) * part.row_bytes;
            let row = &bytes[from..from + part_width * 2];
            let to = (y - rect.y0) * width + part.rect.x0 - rect.x0;
            let pairs = row.as_chunks::<2>().0;
            for (level, pair) in levels[to..to + part_width].iter_mut().zip(pairs) {
                *level = u16::from_le_bytes(*pair);
            }
        }
    }
    levels
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The bytes of a part at `offset`, with the level of each texel from
    /// `code`, and 0xffff in the padding of each row.
    fn put(bytes: &mut Vec<u8>, part: &Part, code: impl Fn(usize, usize) -> u16) {
        let rows = part.rect.y1 - part.rect.y0;
        bytes.resize(part.offset + part.row_bytes * rows, 0xff);
        for y in part.rect.y0..part.rect.y1 {
            for x in part.rect.x0..part.rect.x1 {
                let at = part.offset + (y - part.rect.y0) * part.row_bytes + (x - part.rect.x0) * 2;
                bytes[at..at + 2].copy_from_slice(&code(x, y).to_le_bytes());
            }
        }
    }

    #[test]
    fn assemble_puts_each_part_in_its_place_and_base_in_the_holes() {
        let rect = TexelRect {
            x0: 3,
            y0: 5,
            x1: 13,
            y1: 9,
        };
        let code = |x: usize, y: usize| (y * 100 + x) as u16;
        let left = Part {
            rect: TexelRect {
                x0: 3,
                y0: 5,
                x1: 8,
                y1: 9,
            },
            offset: 0,
            row_bytes: ROW_ALIGN,
        };
        let right = Part {
            rect: TexelRect {
                x0: 8,
                y0: 5,
                x1: 13,
                y1: 7,
            },
            offset: PART_ALIGN * 3,
            row_bytes: ROW_ALIGN,
        };
        let mut bytes = Vec::new();
        put(&mut bytes, &left, code);
        put(&mut bytes, &right, code);
        let levels = assemble(rect, 7, &[left, right], &bytes);
        for y in rect.y0..rect.y1 {
            for x in rect.x0..rect.x1 {
                let want = if x >= 8 && y >= 7 { 7 } else { code(x, y) };
                assert_eq!(
                    levels[(y - rect.y0) * 10 + x - rect.x0],
                    want,
                    "x {x} y {y}"
                );
            }
        }
    }
}
