//! The trench brush.
//!
//! The stroke is the axis of a trench, where one plate bends down under
//! another. The incoming plate follows the universal elastic profile of
//! Caldwell and others (1976): it goes down to the axis, and an outer rise
//! stands before it. Normal faults parallel to the axis break the outer
//! slope into horsts and grabens (Masson 1991). The faults start near the
//! outer rise, and their throw grows toward the axis. The flat floor of
//! the axis changes in width along it. The wall on the side of the
//! overriding plate is steeper, with a steep lower wall. Gullies make it
//! rough, and blocks make its upper part ragged and its top edge uneven. An
//! accretionary margin has a prism of short, curved thrust ridges on the
//! lower wall and a forearc basin behind the wall. An eroding margin has a
//! steeper, rougher wall with slide scars.
//!
//! An arc of volcanoes rises behind the trench, where the sinking plate
//! reaches a depth of about 100 km (England and others 2004). The arc is a
//! raised ridge with steep stratovolcanoes on it. Behind the arc, a
//! back-arc basin spreads apart. Its floor follows the age curve of the
//! Ocean ridge mode, with an axial valley and abyssal hills.
//!
//! The change adds to the ground from before the stroke, so the hills and
//! the seamounts of the incoming plate go down with it. The brush is a line
//! brush, as the range brush is: the new level of a texel is a function of
//! its place on the line and of its level from before the stroke.

use std::f64::consts::{FRAC_PI_2, FRAC_PI_4, SQRT_2, TAU};
use std::ops::Deref;

use crate::cube::Elevation;
use crate::erode::{ErodeBrush, ErodeStep, Erosion};
use crate::flow::Window;
use crate::heightmap::{Limits, hash};
use crate::line::{
    LinePlace, LinePlan, LinePoint, REACH, StrokeLine, TAPER, bump, noise1, smoothstep, unit,
};
use crate::line_field::LineField;
use crate::margin::{circle_window, smooth_min};
use crate::math::{V3, add, cross, dot, normalize, scale};
use crate::ridge::{Faulting, RidgePlan};
use crate::seamount::{GRAVITY, MANTLE, POISSON, WATER, YOUNG, elastic_km, gdh1_depth};

/// The largest radius of a trench stroke, in radians.
pub const MAX_TRENCH_RADIUS: f64 = crate::heightmap::MAX_BRUSH_RADIUS;

/// The largest radius that sets the bend of the axis and the dents of the
/// inner wall, in radians. A wider brush only reaches
/// farther from the axis. It is also the radius of a trench with no arc.
pub const TRENCH_LINE_RADIUS: f64 = 0.08;

/// The trench gets its full depth at this number of kilometers from an end
/// of the line, or at `TAPER` radii if that is nearer.
const TRENCH_TAPER_KM: f64 = 150.0;

/// The radius of the Earth, in kilometers.
const EARTH_KM: f64 = 6371.0;

/// The highest level of the sea after a stroke, in meters.
const TOP_M: f64 = -0.5;

/// The wavelengths in kilometers and the parts of the depth of the two
/// octaves of the field of the depth along the axis.
const DEEPS: [(f64, f64); 2] = [(400.0, 0.3), (100.0, 0.12)];

/// The flexural parameter, and with it the width of the trench, changes
/// along the axis by this part, with this wavelength in kilometers. A
/// shorter octave adds `BEND_FINE` of it.
const BEND_VARY: f64 = 0.25;
const BEND_VARY_KM: f64 = 300.0;
const BEND_FINE: (f64, f64) = (0.08, 90.0);

/// The line field that bends the axis: the size of its largest octave in
/// brush radii, and the amplitude of each octave over its size at a Bend of
/// 1.
const LINE_COARSE: f64 = 2.0;
const LINE_SLOPE: f64 = 0.05;

/// The range of the Bend setting.
pub const TRENCH_BEND_RANGE: std::ops::RangeInclusive<f64> = 0.0..=2.0;

/// Relief on the incoming plate dents the inner wall where it meets the
/// trench. The relief is the highest ground at the places `DENT_NEAR` over
/// the lowest ground at the places `DENT_NEAR` and `DENT_FAR`, less
/// `DENT_FROM_M`. Each place is a part of the bend distance from the axis,
/// and no farther than the brush radius.
const DENT_NEAR: [f64; 4] = [0.0, 0.2, 0.4, 0.6];
const DENT_FAR: [f64; 2] = [1.2, 1.6];
pub(crate) const DENT_PLACES: usize = 6;
const DENT_FROM_M: f64 = 300.0;

/// The foot of the inner wall moves back by this number of kilometers for
/// each meter of relief, by at most `DENT_MOST` of the wall width. The
/// move fades out up the wall between the two parts of the wall width of
/// `DENT_FADE`, and the wall there rises by `DENT_RISE` of the relief.
const DENT_KM_PER_M: f64 = 0.008;
const DENT_MOST: f64 = 0.5;
const DENT_FADE: (f64, f64) = (0.5, 1.5);
const DENT_RISE: f64 = 0.25;

/// The mean of half of the width of the flat floor of the axis, in
/// kilometers, past half of a texel. Each half changes along the axis by
/// up to `FLOOR_VARY` of the mean, with a wavelength of `FLOOR_VARY_KM`.
const FLOOR_KM: f64 = 1.5;
const FLOOR_VARY: f64 = 0.7;
const FLOOR_VARY_KM: f64 = 25.0;

/// The middle of the axis floor moves off the line by up to this number of
/// kilometers, with this wavelength along it.
const AXIS_WANDER_KM: f64 = 1.5;
const AXIS_WANDER_LENGTH_KM: f64 = 45.0;

/// The mean distance between two bending faults, in kilometers and in
/// texels at the least.
const FAULT_KM: f64 = 6.0;
const FAULT_TEXELS: f64 = 3.0;

/// The largest shift of a fault from its place in the row, in fault
/// spacings.
const FAULT_JITTER: f64 = 0.25;

/// The faults move across the axis by up to this number of spacings, with
/// this wavelength along it in kilometers.
const FAULT_WANDER: f64 = 0.6;
const FAULT_WANDER_KM: f64 = 60.0;

/// The length in kilometers of the cells of the fade of a fault along the
/// axis.
const FAULT_LENGTH_KM: f64 = 40.0;

/// The throw of the faults near the axis: a part of the depth, and at most
/// this number of meters.
const THROW_PART: f64 = 0.15;
const THROW_MAX_M: f64 = 500.0;

/// Each stroke has a seeded spacing and throw of the faults, from the first
/// to the second part of `FAULT_KM` and of the throw. Along the axis, each
/// changes by up to a part of it, with a wavelength in kilometers.
const FAULT_SPACING: (f64, f64) = (0.7, 1.5);
const FAULT_SPACING_VARY: (f64, f64) = (0.15, 250.0);
const FAULT_THROW: (f64, f64) = (0.6, 1.5);
const FAULT_THROW_VARY: (f64, f64) = (0.35, 120.0);

/// The width of a scarp, in kilometers and at least one texel.
const SCARP_KM: f64 = 0.8;

/// The parts of the blocks between faults that are tilted, and that are
/// grabens. The rest are horsts.
const TILTED: f64 = 0.6;
const GRABENS: f64 = 0.2;

/// The width of the inner wall, as a part of the distance from the axis
/// to the zero of the outer wall: for an accretionary margin and for an
/// eroding margin.
const WALL: [f64; 2] = [1.0, 0.55];

/// The lower wall is steeper: it takes `LOWER_SHARE` of the depth over
/// `LOWER_WIDTH` of the wall width.
const LOWER_WIDTH: f64 = 0.45;
const LOWER_SHARE: f64 = 0.6;

/// The width of the inner wall changes along the axis by this part, with
/// this wavelength in kilometers.
const WALL_VARY: f64 = 0.15;
const WALL_VARY_KM: f64 = 200.0;

/// Two shorter octaves of the change of the wall width, as the part and
/// the wavelength in kilometers, make the top of the wall uneven.
const WALL_EDGE: [(f64, f64); 2] = [(0.12, 35.0), (0.06, 11.0)];

/// The mean distance between two thrust ridges of a prism, in kilometers
/// and in texels at the least.
const PRISM_KM: f64 = 12.0;
const PRISM_TEXELS: f64 = 4.0;

/// The mean length of a piece of a thrust ridge, in kilometers, and the
/// largest shift of the end of a piece, as a part of that length.
const PRISM_PIECE_KM: f64 = 35.0;
const PRISM_BREAK: f64 = 0.4;

/// Half of the length over which a piece fades in or out, as a part of the
/// piece length.
const PRISM_OVERLAP: f64 = 0.25;

/// A piece bows across the axis by up to this number of ridge spacings at
/// its middle.
const PRISM_BOW: f64 = 0.6;

/// The height of a piece changes along it with this wavelength in
/// kilometers, down to `PRISM_LOW_PART` of its height.
const PRISM_SWELL_KM: f64 = 12.0;
const PRISM_LOW_PART: f64 = 0.25;

/// The prism fades out between these parts of the wall width, so the
/// ridges make the lower wall rough.
const PRISM_TOP: (f64, f64) = (0.35, 0.6);

/// The largest shift of a piece across the axis, in ridge spacings.
const PRISM_SHIFT: f64 = 0.2;

/// A ridge moves across the axis by up to this number of spacings, with
/// this wavelength along it in kilometers.
const PRISM_WANDER: f64 = 0.3;
const PRISM_WANDER_KM: f64 = 40.0;

/// The shift across the axis from one end of a piece to the other end, in
/// ridge spacings.
const PRISM_ECHELON: f64 = 0.5;

/// The width of the face of a ridge toward the axis and of its back, in
/// ridge spacings.
const PRISM_FRONT: f64 = 0.25;
const PRISM_BACK: f64 = 0.55;

/// The lowest and the highest ridge, in meters.
const PRISM_HEIGHT_M: (f64, f64) = (150.0, 400.0);

/// The width of the forearc basin as a part of the width of the wall, and
/// its depth as a part of the depth of the axis. The width changes along
/// the axis by `BASIN_VARY`, with a wavelength of `BASIN_VARY_KM`.
const BASIN_WIDTH: f64 = 0.8;
const BASIN_DEPTH: f64 = 0.2;
const BASIN_VARY: f64 = 0.2;
const BASIN_VARY_KM: f64 = 150.0;

/// The height of the roughness of the inner wall, as a part of the depth
/// of the axis: for an accretionary margin and for an eroding margin.
const ROUGH_PART: [f64; 2] = [0.18, 0.27];

/// The octaves of the roughness: the size along the axis and across it in
/// kilometers, and the weight. The roughness is longer down the wall, as
/// gullies are. Each octave has V-shaped gullies where its noise is zero.
const ROUGH_OCTAVES: [[f64; 3]; 4] = [
    [12.0, 25.0, 1.0],
    [6.0, 12.0, 0.6],
    [3.0, 6.0, 0.36],
    [1.5, 3.0, 0.2],
];

/// The height of the blocks of the upper inner wall, as a part of the
/// depth of the axis: for an accretionary margin and for an eroding
/// margin.
const BLOCK_PART: [f64; 2] = [0.4, 0.6];

/// The octaves of the blocks: the size along the axis and across it in
/// kilometers, and the weight.
const BLOCK_OCTAVES: [[f64; 3]; 2] = [[14.0, 9.0, 1.0], [6.0, 4.0, 0.5]];

/// Half of the width of the step between two blocks, as a part of a block.
const BLOCK_EDGE: f64 = 0.25;

/// The edges of the blocks bend by this part of a block, with a wavelength
/// of `BLOCK_WARP_KM`.
const BLOCK_WARP: f64 = 0.8;
const BLOCK_WARP_KM: f64 = 20.0;

/// The blocks grow up the wall between the first two parts of the wall
/// width, and fade between the last two. Past the top of the wall, only
/// blocks that go down stay, with `BLOCK_DOWN` of their height, out to
/// `BLOCK_PAST` of the wall width past the last part, so they break the
/// edge.
const BLOCK_RISE: [f64; 4] = [0.3, 0.55, 0.9, 1.1];
const BLOCK_PAST: f64 = 0.3;
const BLOCK_DOWN: f64 = 0.6;

/// The length of the cells along the axis that each have one slide scar,
/// in kilometers.
const SCAR_CELL_KM: f64 = 30.0;

/// The narrowest and the widest scar in kilometers, and the narrowest in
/// texels.
const SCAR_WIDTH_KM: (f64, f64) = (8.0, 20.0);
const SCAR_TEXELS: f64 = 4.0;

/// The depth of a scar as a part of the depth of the axis.
const SCAR_DEPTH: f64 = 0.1;

/// The place of the headwall at the middle of a scar, from the lowest to
/// the highest, as a part of the wall width.
const SCAR_HEAD: (f64, f64) = (0.65, 0.85);

/// The length of a scar down the wall, as a part of the wall width.
const SCAR_LENGTH: f64 = 0.5;

/// The width of a headwall, in kilometers and in texels at the least.
const SCAR_HEAD_KM: f64 = 1.0;
const SCAR_HEAD_TEXELS: f64 = 1.5;

/// The range of the dip of the sinking plate, in degrees.
pub const TRENCH_DIP_DEG: std::ops::RangeInclusive<f64> = 15.0..=60.0;

/// The depth of the sinking plate below the volcanic front, in kilometers.
const ARC_SLAB_KM: f64 = 100.0;

/// The volcanic front moves across the axis by `FRONT_VARY` of its distance
/// with a wavelength of `FRONT_VARY_KM`, and by up to `FRONT_WANDER_KM` with
/// a wavelength of `FRONT_WANDER_LENGTH_KM`. The front of the Mariana arc
/// moves by about 25 km over 470 km.
const FRONT_VARY: f64 = 0.06;
const FRONT_VARY_KM: f64 = 300.0;
const FRONT_WANDER_KM: f64 = 15.0;
const FRONT_WANDER_LENGTH_KM: f64 = 110.0;

/// The height of the platform of the arc in meters. It changes along the
/// axis by `PLATFORM_VARY` of the height, with a wavelength of
/// `PLATFORM_VARY_KM`.
/// With the arc, the crust of the overriding plate rises as one high under
/// the forearc, the arc, the back-arc basin, and the far side, so they read
/// as one piece of crust that the basin rifts apart. The high rises by
/// `MASSIF_M` over `MASSIF_RISE_KM` from `MASSIF_FROM` of the width of the
/// inner wall, and it falls over `MASSIF_FALL_KM` past the far side. Its
/// height changes along the axis by `MASSIF_VARY`, with a wavelength of
/// `MASSIF_VARY_KM`.
const MASSIF_M: f64 = 1600.0;
const MASSIF_FROM: f64 = 0.6;
const MASSIF_RISE_KM: f64 = 70.0;
const MASSIF_FALL_KM: f64 = 80.0;
const MASSIF_VARY: f64 = 0.3;
const MASSIF_VARY_KM: f64 = 250.0;

/// Past the arc with no back-arc basin, the high goes on for this number of
/// kilometers past the crest of the platform.
const MASSIF_PAST_KM: f64 = 90.0;

/// One field of blocks and lumps covers the whole high: the height in
/// meters, the octaves of the blocks, and the octaves of the lumps, each
/// the size along the axis and across it in kilometers and the weight.
const CRUST_M: f64 = 750.0;
const CRUST_BLOCKS: [[f64; 3]; 2] = [[40.0, 22.0, 1.0], [16.0, 9.0, 0.5]];
const CRUST_LUMPS: [[f64; 3]; 2] = [[9.0, 7.0, 0.45], [4.0, 3.0, 0.25]];

/// The walls of the back-arc basin step down in this number of fault blocks.
const BACK_STEPS: f64 = 3.0;

const PLATFORM_M: f64 = 700.0;
const PLATFORM_VARY: f64 = 0.5;
const PLATFORM_VARY_KM: f64 = 160.0;

/// The crest of the platform is this number of kilometers behind the
/// front. Half of its width changes along the axis by `PLATFORM_HALF_VARY`,
/// with a wavelength of `PLATFORM_HALF_VARY_KM`.
const PLATFORM_BEHIND_KM: f64 = 15.0;
const PLATFORM_HALF_KM: f64 = 45.0;
const PLATFORM_HALF_VARY: f64 = 0.25;
const PLATFORM_HALF_VARY_KM: f64 = 200.0;

/// The height of the roughness of the platform in meters, and its octaves:
/// the size along the axis and across it in kilometers, and the weight.
const PLATFORM_ROUGH_M: f64 = 200.0;
const PLATFORM_ROUGH: [[f64; 3]; 3] = [[30.0, 15.0, 1.0], [12.0, 6.0, 0.6], [5.0, 2.5, 0.35]];

/// Each volcano stands on an apron: a part of its height, out to this
/// number of base radii.
const APRON: f64 = 0.3;
const APRON_RADII: f64 = 2.2;

/// The aprons of two volcanoes join in a smooth maximum: the root of this
/// power of the sum of the powers of their heights.
const APRON_BLEND: i32 = 4;

/// The length of the cells along the arc in kilometers, and the part of
/// the cells with no large volcano. Each other cell has one large volcano,
/// shifted from the middle of the cell by up to `VOLCANO_JITTER` of the
/// cell. Most neighbors are 50 to 70 km apart, and a few are closer or
/// farther, as at the Mariana arc.
const VOLCANO_CELL_KM: f64 = 55.0;
const VOLCANO_GAP: f64 = 0.12;
const VOLCANO_JITTER: f64 = 0.3;

/// A large volcano is up to this number of kilometers behind the front.
const VOLCANO_BEHIND_KM: f64 = 20.0;

/// The lowest and the highest large volcano above the platform, in meters.
/// The heights change along the arc by `VOLCANO_VARY`, with a wavelength
/// of `VOLCANO_VARY_KM`.
const VOLCANO_HEIGHT_M: (f64, f64) = (1500.0, 3400.0);
const VOLCANO_VARY: f64 = 0.25;
const VOLCANO_VARY_KM: f64 = 200.0;

/// The least and the most height over base radius of a large volcano and
/// of a satellite cone. The flank is concave, so the upper flank is much
/// steeper than this mean. A shield has 0.09 and straight flanks.
const VOLCANO_RATIO: (f64, f64) = (0.12, 0.18);
const SATELLITE_RATIO: (f64, f64) = (0.15, 0.22);

/// The flank of a stratovolcano is concave: the height at a part `q` of the
/// base radius is `(1 - q)` to this power.
const VOLCANO_CONCAVE: f64 = 2.0;

/// The base of a volcano is not a circle: the radius changes by these
/// parts with the second and the third harmonic of the angle.
const VOLCANO_LOBES: [f64; 2] = [0.1, 0.06];

/// Gullies make the flanks of the volcanoes rough: a part of the height,
/// and the octaves of the gullies, the size in kilometers and the weight.
/// Each octave has V-shaped gullies where its noise is zero.
const GULLY: f64 = 0.15;
const GULLY_OCTAVES: [[f64; 2]; 2] = [[5.0, 1.0], [2.5, 0.5]];

/// The least base radius of a volcano, in texels.
const VOLCANO_TEXELS: f64 = 2.0;

/// The part of the large volcanoes with a caldera, the radius of the
/// caldera in base radii, and its depth as a part of the height.
const CALDERA: f64 = 0.4;
const CALDERA_RADII: (f64, f64) = (0.07, 0.13);
const CALDERA_DEPTH: (f64, f64) = (0.05, 0.12);

/// A large volcano has up to `SATELLITES` smaller cones in a chain toward
/// the back of the arc. The chain turns from straight back by up to
/// `SATELLITE_TURN` radians. The cones are `SATELLITE_STEP_KM` apart, and
/// each is shifted by up to `SATELLITE_JITTER_KM`.
const SATELLITES: usize = 4;
const SATELLITE_TURN: f64 = 1.0;
const SATELLITE_STEP_KM: (f64, f64) = (6.0, 11.0);
const SATELLITE_JITTER_KM: f64 = 3.0;

/// The height of the first cone of a chain as a part of its large volcano,
/// and the part of each next cone of the cone before it.
const SATELLITE_HEIGHT: (f64, f64) = (0.3, 0.7);
const SATELLITE_FALL: f64 = 0.8;

/// Each cell has up to `SMALL` small cones, from `SMALL_BEHIND_KM.0` to
/// `SMALL_BEHIND_KM.1` behind the front. Their heights go from
/// `SMALL_HEIGHT_M.0` to `SMALL_HEIGHT_M.1`, and most of them are low.
const SMALL: usize = 4;
const SMALL_BEHIND_KM: (f64, f64) = (-25.0, 55.0);
const SMALL_HEIGHT_M: (f64, f64) = (300.0, 1300.0);

/// The most cones of one cell.
const CONES: usize = 1 + SATELLITES + SMALL;

/// The radius of the erode brush of a volcano, in base radii.
const VOLCANO_BRUSH: f64 = 1.3;

/// The number of erode steps of an arc, and their rate at an erosion of 1.
pub const ARC_ERODE_STEPS: usize = 24;
pub const ARC_ERODE_RATE: f64 = 6.0;

/// The near edge of the back-arc basin is the Gap setting behind the
/// volcanic front, and the gap changes along the axis by up to
/// `BACK_GAP_VARY`, with a wavelength of `BACK_GAP_VARY_KM`. The spreading
/// axis is the half of the basin on the side of the arc past that edge,
/// and it moves across by up to the first number of `BACK_WANDER_FINE`
/// with a wavelength of the second.
const BACK_GAP_VARY: f64 = 0.3;
const BACK_GAP_VARY_KM: f64 = 220.0;
const BACK_WANDER_FINE: (f64, f64) = (4.0, 80.0);

/// The range of the Gap setting, in kilometers.
pub const TRENCH_GAP_KM_RANGE: std::ops::RangeInclusive<f64> = 10.0..=150.0;

/// The axis is in segments of about `BACK_SEGMENT_KM`. Each segment moves across
/// by up to `BACK_OFFSET_KM`, and two segments join over `BACK_JOG_KM`.
const BACK_SEGMENT_KM: f64 = 60.0;
const BACK_OFFSET_KM: f64 = 12.0;
const BACK_JOG_KM: f64 = 6.0;

/// The ends of a segment move along the axis by up to this part of a
/// segment.
const BACK_SEGMENT_JITTER: f64 = 0.35;

/// The mean of half of the width of the basin in kilometers. Each side of
/// the axis has its own half, which changes along the axis in octaves of
/// `BACK_HALF_VARY`: the part of the mean and the wavelength in
/// kilometers. Thus the basin swells, pinches, and leans. The floor joins
/// the ground around it over `BACK_EDGE_KM`.
const BACK_HALF_KM: f64 = 85.0;
const BACK_HALF_VARY: [(f64, f64); 3] = [(0.45, 350.0), (0.2, 100.0), (0.1, 30.0)];
const BACK_EDGE_KM: f64 = 36.0;

/// A half is at least this number of kilometers, so the basin pinches to a
/// narrow rift.
const BACK_HALF_LEAST_KM: f64 = 20.0;

/// The halves of the two sides blend over this number of kilometers on
/// each side of the axis.
const BACK_SIDE_BLEND_KM: f64 = 10.0;

/// Noise moves the edges of the basin by octaves of these numbers of
/// kilometers, with features of the second number, so the edges are
/// ragged.
const BACK_RAGGED: [(f64, f64); 2] = [(12.0, 25.0), (5.0, 10.0)];

/// The line field that bends the abyssal hills of the basin: the size of
/// its largest octave and of the smallest octave of the move along the
/// line in kilometers, and the amplitude of each octave over its size
/// across the line and along it. The bend grows over `BACK_HOLD_KM` from
/// the axis.
const BACK_LINE_COARSE_KM: f64 = 200.0;
const BACK_LINE_ALONG_FINE_KM: f64 = 20.0;
const BACK_LINE_SLOPE: [f64; 2] = [0.04, 0.015];
const BACK_HOLD_KM: f64 = 15.0;

/// The full spreading rate in millimeters per year.
const BACK_RATE_MM: f64 = 40.0;

/// A back-arc basin is deeper than ocean floor of the same age by this
/// number of meters (Park and others 1990).
const BACK_DEEPER_M: f64 = 800.0;

/// The depth and half of the width of the axial valley, in meters and in
/// kilometers. The depth changes along the axis by `BACK_VALLEY_VARY`, with
/// a wavelength of `BACK_VALLEY_VARY_KM`.
const BACK_VALLEY_M: f64 = 400.0;
const BACK_VALLEY_KM: f64 = 10.0;
const BACK_VALLEY_VARY: f64 = 0.5;
const BACK_VALLEY_VARY_KM: f64 = 60.0;

/// The abyssal hills grow from the axis over this number of kilometers,
/// and this part of their faults show. Their height is `BACK_HILLS` times
/// the height of the hills of the Ocean ridge mode at the same rate, as the
/// floor of the Mariana Trough is rough.
const BACK_HILL_FROM_KM: f64 = 4.0;
const BACK_HILLS: f64 = 1.4;
const BACK_HILL_SCALE: f64 = 2.0;

/// The hills are shorter along the axis than those of the Ocean ridge mode
/// by this factor, as the ridges of the Mariana Trough are.
const BACK_HILL_SHORT: f64 = 1.7;

/// A slow warp bends the abyssal hills and changes their width: the
/// largest shift across the axis and along it in kilometers, and the size
/// of the warp along the axis and across it in kilometers.
const BACK_WARP_KM: [f64; 2] = [3.0, 5.0];
const BACK_WARP_SIZE_KM: [f64; 2] = [40.0, 16.0];

/// A coarser octave of the warp, with its moves and sizes as above.
const BACK_WARP_COARSE_KM: [f64; 2] = [5.0, 8.0];
const BACK_WARP_COARSE_SIZE_KM: [f64; 2] = [110.0, 45.0];

/// Noise with features of `BACK_CALM_KM` scales the warp and the bend of
/// the hills from the first number of `BACK_BUSY` to the second, so the
/// hills are straight in calm patches and twisted in busy ones.
const BACK_CALM_KM: f64 = 120.0;
const BACK_BUSY: (f64, f64) = (0.1, 0.6);
const BACK_HILL_DENSITY: f64 = 1.0;

/// The remnant arc on the far side of the basin rises this number of
/// meters over the ground. Its height changes along the axis by
/// `REMNANT_VARY`, with a wavelength of `REMNANT_VARY_KM`. The West Mariana
/// Ridge stands about 2,000 m over the floor of the Mariana Trough with its
/// volcanoes, and the aprons of the volcanoes make a part of that.
const REMNANT_M: f64 = 1100.0;
const REMNANT_VARY: f64 = 0.25;
const REMNANT_VARY_KM: f64 = 180.0;

/// The face of the remnant arc toward the basin is steep: its crest is
/// about `REMNANT_FACE_KM` past the edge of the basin, and this distance
/// changes by `REMNANT_FACE_VARY` with a wavelength of
/// `REMNANT_FACE_VARY_KM`. Its back slope goes down over `REMNANT_BACK_KM`.
const REMNANT_FACE_KM: f64 = 33.0;
const REMNANT_FACE_VARY: f64 = 0.2;
const REMNANT_FACE_VARY_KM: f64 = 120.0;
const REMNANT_BACK_KM: f64 = 80.0;

/// Sediment covers the remnant arc, so it is smoother than the basin: the
/// height of its roughness in meters, with the octaves of
/// `PLATFORM_ROUGH`.
const REMNANT_ROUGH_M: f64 = 150.0;

/// The old volcanoes of the remnant arc are in cells of
/// `REMNANT_CELL_KM` along the axis, with `REMNANT_FEWEST` to
/// `REMNANT_CONES` in a cell, scattered from `REMNANT_SPREAD_KM.0` to `REMNANT_SPREAD_KM.1` past the
/// edge of the basin.
const REMNANT_CELL_KM: f64 = 40.0;
const REMNANT_CONES: usize = 8;
const REMNANT_FEWEST: usize = 3;
const REMNANT_SPREAD_KM: (f64, f64) = (5.0, 90.0);

/// The lowest and the highest old volcano above the ridge in meters. Most
/// of them are low.
const REMNANT_HEIGHT_M: (f64, f64) = (600.0, 2700.0);

/// The old volcanoes are eroded, so they are less steep than the young
/// volcanoes: the least and the most height over base radius.
const REMNANT_RATIO: (f64, f64) = (0.09, 0.14);

/// Waves cut the top of an old volcano flat, and then it sank: the least
/// and the most depth of the flat top below the sea, in meters. The flat
/// tops of the West Mariana Ridge are 60 to 400 m deep, and most of its
/// volcanoes stop deeper than that.
const REMNANT_CAP_M: (f64, f64) = (100.0, 900.0);

/// The remnant arc sank. On a shallow floor, its ridge sinks as one piece:
/// its mean level above the first level gets lower and does not reach the
/// second level, in meters. The relief of the ridge keeps its height.
const REMNANT_SINK_M: (f64, f64) = (-2000.0, -1000.0);

/// The relief of the ridge above the first level gets lower, so only an
/// island rises above the second level, in meters.
const REMNANT_TOP_M: (f64, f64) = (-400.0, -60.0);

/// This part of the old volcanoes higher than `ISLE_LEAST_M` can be islands,
/// as the Lau Islands are. The top of an island is near `ISLE_CAP_M.0` where
/// the ridge does not sink, and near `ISLE_CAP_M.1` where it sinks by
/// `ISLE_SINK_M.1` or more. The top is round over `ISLE_ROUND_M`.
const ISLE_PART: f64 = 0.35;
const ISLE_LEAST_M: f64 = 1500.0;
const ISLE_CAP_M: (f64, f64) = (-300.0, 700.0);
const ISLE_SINK_M: (f64, f64) = (200.0, 900.0);
const ISLE_ROUND_M: f64 = 500.0;

/// The edge of a flat top is round over about this number of meters.
const CAP_ROUND_M: f64 = 120.0;

/// The flat top of an old volcano also cuts its apron. The cut rises by
/// this number of meters from the base of the cone to the edge of its
/// apron, so it ends there.
const CAP_RELAX_M: f64 = 4000.0;

/// On a continent, the far side of the basin is a terrace of thinned
/// crust at `TERRACE_M`, with roughness of `TERRACE_ROUGH_M`. Its width is
/// `TERRACE_KM` and changes by `TERRACE_VARY` of that width, with a
/// wavelength of `TERRACE_VARY_KM`. The Korea Plateau is up to 100 km wide,
/// at 1,100 to 1,500 m.
const TERRACE_M: f64 = -1300.0;
const TERRACE_ROUGH_M: f64 = 120.0;
const TERRACE_KM: f64 = 60.0;
const TERRACE_VARY: f64 = 0.9;
const TERRACE_VARY_KM: f64 = 150.0;
const TERRACE_VARY_FINE: f64 = 0.4;
const TERRACE_VARY_FINE_KM: f64 = 50.0;

/// The terrace is broken into rifted blocks: steps of up to
/// `TERRACE_BLOCK_M`, in blocks of `TERRACE_BLOCK_KM` along the axis and
/// across it.
const TERRACE_BLOCK_M: f64 = 400.0;
const TERRACE_BLOCK_KM: [f64; 2] = [35.0, 20.0];

/// The foot of the terrace moves across by up to `TERRACE_FOOT_KM`, with a
/// wavelength of `TERRACE_FOOT_LENGTH_KM`.
const TERRACE_FOOT_KM: f64 = 15.0;
const TERRACE_FOOT_LENGTH_KM: f64 = 40.0;

/// A steep slope goes up from the terrace to the ground over this number
/// of kilometers. The slope off the coast of Korea goes down 1,500 m in
/// about 35 km.
const SLOPE_KM: f64 = 35.0;

/// The terrace goes down to the floor of the basin over this number of
/// kilometers. Off Korea, it goes down from 1,200 m to 2,700 m over about
/// 50 km.
const TERRACE_EDGE_KM: f64 = 50.0;

/// The foot of the slope moves across by up to `COAST_WOBBLE_KM`, with a
/// wavelength of `COAST_WOBBLE_LENGTH_KM`, so the new coast is not straight.
const COAST_WOBBLE_KM: f64 = 8.0;
const COAST_WOBBLE_LENGTH_KM: f64 = 30.0;

/// The continent fills a basin against it with sediment, which buries the
/// abyssal hills down to this part of their height, as on the smooth floor
/// of the Sea of Japan.
const BURIED: f64 = 0.08;

/// The sediment from the continent also raises the floor of the basin by
/// this number of meters. The basins of the Sea of Japan hold 1 to 2 km of
/// sediment.
const FILL_M: f64 = 900.0;

/// The basement under the sediment shows through it as gentle swells in
/// all directions: their height in meters, and the size and the weight of
/// their two octaves in kilometers.
const SWELL_M: f64 = 330.0;
const SWELLS: [[f64; 2]; 2] = [[30.0, 1.0], [12.0, 0.7]];

/// Small knolls scatter over a basin against a continent and over its
/// terrace, as on the Korea Plateau: `KNOLLS_FEWEST` to `KNOLLS` in each
/// cell of `KNOLL_CELL_KM` along the axis, from `KNOLL_HEIGHT_M.0` to
/// `KNOLL_HEIGHT_M.1` high.
const KNOLLS: usize = 7;
const KNOLLS_FEWEST: usize = 3;
const KNOLL_CELL_KM: f64 = 40.0;
const KNOLL_HEIGHT_M: (f64, f64) = (150.0, 800.0);

/// Sediment covers the knolls, so they are gentle: the least and the most
/// height over base radius.
const KNOLL_RATIO: (f64, f64) = (0.08, 0.15);

/// The rift lifts the continent behind the new coast: a shoulder of
/// `SHOULDER_M` at most, which changes along the axis by `SHOULDER_VARY`
/// with a wavelength of `SHOULDER_VARY_KM`. It grows to its height over
/// `SHOULDER_IN_KM` inland of the coast and goes down over `SHOULDER_OUT_KM`
/// more. The Taebaek Mountains stand about 800 m high 20 km inland, and
/// about 400 m high 60 km inland, on ground of a few hundred meters.
const SHOULDER_M: f64 = 500.0;
const SHOULDER_VARY: f64 = 0.3;
const SHOULDER_VARY_KM: f64 = 200.0;
const SHOULDER_IN_KM: f64 = 20.0;
const SHOULDER_OUT_KM: f64 = 90.0;

/// A few young volcanoes grow in a basin against a continent and on its
/// terrace, as Ulleungdo does: one in each cell of `ISLAND_CELL_KM` along
/// the axis at most, in `ISLAND_PART` of the cells, from `ISLAND_SPREAD.0`
/// of the half width of the basin in front of its far edge to
/// `ISLAND_SPREAD.1` kilometers past the terrace.
const ISLAND_CELL_KM: f64 = 120.0;
const ISLAND_PART: f64 = 0.6;
const ISLAND_SPREAD: (f64, f64) = (0.6, 10.0);
const ISLAND_HEIGHT_M: (f64, f64) = (1500.0, 3200.0);

const SALT_DEEP: u32 = 0x7472_6e63;
const SALT_FAULT: u32 = 0x666c_7473;
const SALT_PRISM: u32 = 0x7072_736d;
const SALT_ROUGH: u32 = 0x7267_6877;
const SALT_SCAR: u32 = 0x7363_7273;
const SALT_BLOCK: u32 = 0x626c_6b73;
const SALT_ARC: u32 = 0x6172_6373;
const SALT_BACK: u32 = 0x6261_636b;
const SALT_ARC_FIELD: u32 = 0x6172_6366;
const SALT_ARC_ROUGH: u32 = 0x6172_6372;
const SALT_BACK_WARP: u32 = 0x6277_7270;
const SALT_BACK_LINE: u32 = 0x626b_6c66;
const SALT_FAR: u32 = 0x6661_7273;
const SALT_SWELL: u32 = 0x7377_6c6c;
const SALT_MASSIF: u32 = 0x6d61_7373;
const SALT_LINE: u32 = 0x6178_6973;

/// The channels of the hashes and the noise.
const DEEP_WIDE: u32 = 0;
const DEEP_FINE: u32 = 1;
const BEND: u32 = 2;
const WALL_CHANNEL: u32 = 3;
const BASIN: u32 = 4;
const FLOOR_IN: u32 = 5;
const FLOOR_OVER: u32 = 6;
const AXIS_WANDER: u32 = 7;
const WALL_EDGE_CHANNEL: u32 = 8;
const BEND_FINE_CHANNEL: u32 = 10;
const SPACING_VARY: u32 = 5;
const THROW_VARY: u32 = 6;
const STROKE: u32 = 7;
const BOW: u32 = 5;
const SWELL: u32 = 6;
const WARP: u32 = 4;
const PLACE: u32 = 0;
const THROW: u32 = 1;
const KIND: u32 = 2;
const WANDER: u32 = 3;
const FADE: u32 = 4;
const PHASE: u32 = 0;
const BREAK: u32 = 1;
const SHIFT: u32 = 2;
const HEIGHT: u32 = 3;
const SIDE: u32 = 4;
const CENTER: u32 = 0;
const WIDTH: u32 = 1;
const HEAD: u32 = 2;
const DEPTH: u32 = 3;
const FRONT: u32 = 0;
const FRONT_WANDER: u32 = 1;
const PLATFORM_VARY_CHANNEL: u32 = 2;
const PLATFORM_HALF: u32 = 3;
const TALL_VARY: u32 = 4;
const GAP: u32 = 0;
const ALONG: u32 = 1;
const BEHIND: u32 = 2;
const TALL: u32 = 3;
const RATIO: u32 = 4;
const LOBE: u32 = 5;
const CALDERA_CHANNEL: u32 = 6;
const COUNT: u32 = 7;
const CHAIN: u32 = 8;
const SMALL_COUNT: u32 = 9;
const BACK_VALLEY: u32 = 2;
const BACK_SEGMENT: u32 = 3;
/// The channels of the noise of the back-arc shape, with 5 as the second
/// number, so they do not meet the hashes of the segments.
const BACK_SHAPE: u32 = 20;
const REMNANT_VARY_CHANNEL: u32 = 4;
const REMNANT_FACE: u32 = 5;
const TERRACE: u32 = 6;
const TERRACE_ROUGH: u32 = 7;
const SHOULDER: u32 = 8;
const CAP: u32 = 10;
const COAST: u32 = 11;
const TERRACE_FINE: u32 = 12;
const TERRACE_FOOT: u32 = 13;
const TERRACE_BLOCK: u32 = 14;

/// The side of the overriding plate, from the direction of the stroke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrenchSide {
    Left,
    Right,
}

/// The kind of the margin of the overriding plate.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrenchMargin {
    /// A prism of thrust ridges on the inner wall and a forearc basin
    /// behind it.
    Accretionary,
    /// A steep, rough inner wall with slide scars.
    Eroding,
}

/// The kind of the ground on the far side of a back-arc basin.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FarSide {
    /// The half of the old arc that the basin split off: a ridge with old,
    /// sunken volcanoes.
    RemnantArc,
    /// The rifted margin of a continent: a terrace, a steep slope up to the
    /// ground, and a shoulder behind the coast.
    Continent,
}

/// The settings of a trench stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Trench {
    /// The brush radius as an angle, in radians. The ground farther from
    /// the line than 1.5 radii does not change.
    pub radius: f64,
    /// The depth of the axis below the floor at full flow, in meters.
    pub depth_m: f64,
    /// The age of the incoming plate in millions of years. It sets the
    /// width of the bend.
    pub age_myr: f64,
    pub side: TrenchSide,
    pub margin: TrenchMargin,
    /// A volcanic arc behind the trench.
    pub arc: bool,
    /// The dip of the sinking plate in degrees. The volcanic front is where
    /// the plate is 100 km deep.
    pub dip_deg: f64,
    /// A back-arc basin behind the arc. It needs the arc.
    pub back_arc: bool,
    /// The ground on the far side of the back-arc basin.
    pub far_side: FarSide,
    /// The bend of the axis, from 0 to 2. At 1, each octave of the line
    /// field moves the axis by up to 5% of its size.
    pub bend: f64,
    /// The distance from the volcanic front to the near edge of the
    /// back-arc basin, in kilometers.
    pub gap_km: f64,
    /// The radius of the world, in kilometers.
    pub world_km: f64,
    /// The seed of the pattern.
    pub seed: u32,
    pub limits: Limits,
}

impl Trench {
    /// The brush radius that holds the trench, the arc, and the back-arc
    /// basin, in radians.
    pub fn fit_radius(&self) -> f64 {
        let trench_km = TRENCH_LINE_RADIUS * self.world_km.min(EARTH_KM);
        (trench_km.max(self.extent_km()) / self.world_km).min(MAX_TRENCH_RADIUS)
    }

    /// The mean distance from the axis to the far end of the arc, or of the
    /// back-arc basin and its far side, in kilometers. It is 0 with no arc.
    /// A brush with this radius holds them at their full height.
    fn extent_km(&self) -> f64 {
        if !self.arc {
            return 0.0;
        }
        let front = arc_front_km(self.dip_deg);
        if !self.back_arc {
            return front + PLATFORM_BEHIND_KM + MASSIF_PAST_KM;
        }
        let basin = front + self.gap_km + 2.0 * BACK_HALF_KM;
        basin
            + match self.far_side {
                FarSide::RemnantArc => REMNANT_FACE_KM + REMNANT_BACK_KM,
                FarSide::Continent => TERRACE_KM + SLOPE_KM + SHOULDER_IN_KM + SHOULDER_OUT_KM,
            }
    }
}

/// The line of one trench stroke.
#[derive(Clone, Debug)]
pub struct TrenchLine {
    spec: Trench,
    line: StrokeLine,
    elevation: Elevation,
}

/// The part of the heightmap that changes after new points of a line, and
/// the segments that give the levels there.
#[derive(Clone, Debug)]
pub struct TrenchPlan {
    /// The settings, inside their limits.
    pub trench: Trench,
    pub line: LinePlan,
    /// The elevation range of the heightmap.
    pub elevation: Elevation,
}

impl Deref for TrenchPlan {
    type Target = LinePlan;

    fn deref(&self) -> &LinePlan {
        &self.line
    }
}

impl TrenchLine {
    /// Starts a line with no points on a heightmap with `face_size` texels
    /// along one side of a face and the range `elevation`. The settings go
    /// inside their limits.
    pub fn new(spec: Trench, face_size: usize, elevation: Elevation) -> TrenchLine {
        let step = FRAC_PI_2 / face_size as f64;
        let radius = spec.radius.max(4.0 * step).min(MAX_TRENCH_RADIUS);
        let spec = Trench {
            radius,
            depth_m: spec.depth_m.clamp(0.0, elevation.max - elevation.min),
            age_myr: spec.age_myr.clamp(0.0, 200.0),
            dip_deg: spec
                .dip_deg
                .clamp(*TRENCH_DIP_DEG.start(), *TRENCH_DIP_DEG.end()),
            bend: spec
                .bend
                .clamp(*TRENCH_BEND_RANGE.start(), *TRENCH_BEND_RANGE.end()),
            gap_km: spec
                .gap_km
                .clamp(*TRENCH_GAP_KM_RANGE.start(), *TRENCH_GAP_KM_RANGE.end()),
            world_km: spec.world_km.max(1.0),
            ..spec
        };
        TrenchLine {
            spec,
            line: StrokeLine::new(radius, face_size),
            elevation,
        }
    }

    /// The settings, inside their limits.
    pub fn spec(&self) -> Trench {
        self.spec
    }

    /// Adds a point with a flow from 0 to 1. A point closer to the last
    /// point than a quarter of a texel step is not added.
    pub fn push(&mut self, dir: V3, flow: f64) {
        self.line.push(dir, flow);
    }

    /// The number of points.
    pub fn len(&self) -> usize {
        self.line.len()
    }

    pub fn is_empty(&self) -> bool {
        self.line.is_empty()
    }

    /// The plan for the points from `from` on, as `StrokeLine::plan`.
    pub fn plan(&self, from: usize) -> TrenchPlan {
        TrenchPlan {
            trench: self.spec,
            line: self.line.plan(from),
            elevation: self.elevation,
        }
    }

    /// As `StrokeLine::margin`.
    #[doc(hidden)]
    pub fn margin(&self, p: V3) -> f64 {
        self.line.margin(p)
    }
}

/// One volcano of an arc, in kilometers along the line and behind the axis.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct ArcVolcano {
    pub u: f64,
    pub y: f64,
    /// The height above the platform at full flow, in meters.
    pub height: f64,
    /// The base radius, in kilometers.
    pub radius: f64,
    /// The phases of the lobes of the base, in radians.
    pub lobes: [f64; 2],
    /// The radius of the caldera in kilometers and its depth in meters, or
    /// zero.
    pub caldera: [f64; 2],
}

/// The change of a texel by a back-arc basin and its far side.
#[derive(Clone, Copy, Debug)]
pub(crate) struct BackArc {
    /// The weight of the floor over the ground, and the level of the floor
    /// in meters.
    pub weight: f64,
    pub floor_m: f64,
    /// The rise of the far side over the ground, in meters.
    pub rise_m: f64,
    /// The height of the highest volcano of the far side in meters, and the
    /// highest level of its top in meters.
    pub cone_m: f64,
    pub cap_m: f64,
    /// The height of the highest volcano that can be an island, in meters.
    pub isle_m: f64,
    /// The part of the rise that the ridge of a remnant arc makes with no
    /// relief, in meters.
    pub ridge_m: f64,
    /// The texel is on the side of a remnant arc.
    pub remnant: bool,
}

/// The moves of the line fields at a texel.
#[derive(Clone, Copy, Debug, Default)]
pub(crate) struct Bends {
    /// The move of the axis across the line, in radians.
    pub axis: f64,
    /// The move of the hills of the back-arc basin across the line and
    /// along it, in kilometers.
    pub back: [f64; 2],
}

/// The settings of the profile across the axis at one place along it.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Section {
    /// The depth of the axis below the floor, in meters.
    pub depth: f64,
    /// The distance from the axis to the zero of the outer wall, in
    /// kilometers: π/4 times the flexural parameter.
    pub bend: f64,
    /// The flow times the taper times the window of the brush.
    pub amp: f64,
}

/// The flat floor of the axis at one place along it, in kilometers.
#[derive(Clone, Copy, Debug)]
pub(crate) struct Floor {
    /// The distance of the middle of the floor from the line, toward the
    /// incoming plate.
    pub middle: f64,
    /// The width of the floor from the middle to the foot of the outer
    /// wall, and to the foot of the inner wall.
    pub incoming: f64,
    pub overriding: f64,
}

/// The flexural parameter of a plate in kilometers, from the elastic
/// thickness at its age in millions of years.
fn alpha_km(age_myr: f64) -> f64 {
    let te = elastic_km(age_myr) * 1000.0;
    let rigidity = YOUNG * te.powi(3) / (12.0 * (1.0 - POISSON * POISSON));
    (4.0 * rigidity / ((MANTLE - WATER) * GRAVITY)).powf(0.25) / 1000.0
}

/// The distance from the axis to the top of the outer rise in kilometers,
/// on a plate of an age in millions of years. The bending faults start
/// there.
pub fn outer_rise_km(age_myr: f64) -> f64 {
    FRAC_PI_2 * alpha_km(age_myr)
}

/// The distance from the axis to the volcanic front in kilometers, for a
/// dip of the sinking plate in degrees.
pub fn arc_front_km(dip_deg: f64) -> f64 {
    ARC_SLAB_KM / dip_deg.to_radians().tan()
}

impl TrenchPlan {
    /// The flexural parameter of the incoming plate, in kilometers, from
    /// the elastic thickness at its age.
    pub(crate) fn alpha_km(&self) -> f64 {
        alpha_km(self.trench.age_myr)
    }

    /// The radius that sets the bend of the axis and the dents, in radians.
    fn line_radius(&self) -> f64 {
        self.trench.radius.min(TRENCH_LINE_RADIUS)
    }

    /// The width of a texel at the center of a face, in kilometers.
    pub(crate) fn texel_km(&self) -> f64 {
        FRAC_PI_2 / self.line.face_size as f64 * self.trench.world_km
    }

    /// 1 if the incoming plate is on the left of the line, and -1 if it is
    /// on the right.
    pub(crate) fn toward(&self) -> f64 {
        match self.trench.side {
            TrenchSide::Left => -1.0,
            TrenchSide::Right => 1.0,
        }
    }

    fn seed(&self, salt: u32) -> u32 {
        self.trench.seed ^ salt
    }

    /// The profile settings at a distance along the line in kilometers, for
    /// the weight `amp` of the brush.
    pub(crate) fn section(&self, u_km: f64, amp: f64) -> Section {
        let seed = self.seed(SALT_DEEP);
        let field = 1.0
            + DEEPS[0].1 * noise1(u_km / DEEPS[0].0, DEEP_WIDE, 0, seed).0
            + DEEPS[1].1 * noise1(u_km / DEEPS[1].0, DEEP_FINE, 0, seed).0;
        let vary = 1.0
            + BEND_VARY * noise1(u_km / BEND_VARY_KM, BEND, 0, seed).0
            + BEND_FINE.0 * noise1(u_km / BEND_FINE.1, BEND_FINE_CHANNEL, 0, seed).0;
        Section {
            depth: self.trench.depth_m * field * amp,
            bend: FRAC_PI_4 * self.alpha_km() * vary,
            amp,
        }
    }

    /// The change of the level in meters at a distance `x` in kilometers
    /// from the axis toward the incoming plate, at a distance along the line
    /// in kilometers. A distance below zero is on the overriding plate.
    /// `relief_m` is the relief of the incoming plate that dents the inner
    /// wall there.
    pub(crate) fn profile(&self, u_km: f64, x: f64, s: Section, relief_m: f64) -> f64 {
        let floor = self.floor(u_km);
        if x >= floor.middle {
            let xp = (x - floor.middle - floor.incoming).max(0.0);
            s.depth * caldwell(xp / s.bend - 1.0) + self.faults(u_km, xp, s)
        } else {
            let yp = (floor.middle - x - floor.overriding).max(0.0);
            let (dented, rise) = self.dent(u_km, yp, s, relief_m);
            self.overriding(u_km, dented, s) + rise
        }
    }

    /// The distance from the edge of the axis floor with the dent of the
    /// relief `relief_m`, and the rise of the wall above the dent in meters,
    /// at a distance `yp` in kilometers from the edge of the axis floor.
    pub(crate) fn dent(&self, u_km: f64, yp: f64, s: Section, relief_m: f64) -> (f64, f64) {
        if relief_m <= 0.0 {
            return (yp, 0.0);
        }
        let wall = self.wall_km(u_km, s);
        let reach = DENT_FADE.1 * wall;
        if yp >= reach {
            return (yp, 0.0);
        }
        let shift = (DENT_KM_PER_M * relief_m).min(DENT_MOST * wall) * s.amp;
        let fade = 1.0 - smoothstep(DENT_FADE.0 * wall, reach, yp);
        let t = yp / reach;
        let bump = 4.0 * t * (1.0 - t);
        (
            (yp - shift * fade).max(0.0),
            DENT_RISE * relief_m * s.amp * bump * bump,
        )
    }

    /// The field that bends the axis.
    pub(crate) fn line_field(&self) -> LineField {
        let r = self.line_radius();
        LineField {
            seed: self.seed(SALT_LINE),
            coarse: LINE_COARSE * r,
            texel: FRAC_PI_2 / self.line.face_size as f64,
            along_fine: LINE_COARSE * r,
            slope: LINE_SLOPE * self.trench.bend,
            along_slope: 0.0,
        }
    }

    /// The move of the axis across the line at a unit direction `p`, in
    /// radians. It fades out toward the reach of the brush.
    pub(crate) fn axis_bend(&self, p: V3, at: LinePoint) -> f64 {
        let r = self.trench.radius;
        let hold = 1.0 - smoothstep(r, REACH * r, at.across.hypot(at.past));
        hold * self.line_field().bend(p)[0]
    }

    /// The places on the incoming plate whose ground sets the dent of the
    /// inner wall at a texel at `p`, with the level `start` from before the
    /// stroke and the move `bend` of the axis. None where no dent can reach
    /// the texel.
    pub(crate) fn dent_places(
        &self,
        start: u16,
        p: V3,
        at: LinePoint,
        bend: f64,
    ) -> Option<[V3; DENT_PLACES]> {
        let (u_km, x, amp) = self.place_km(at)?;
        if f64::from(start) >= self.sea_levels().0 {
            return None;
        }
        let km = self.trench.world_km;
        let s = self.section(u_km, amp);
        let floor = self.floor(u_km);
        let yp = floor.middle - (x + self.toward() * bend * km) - floor.overriding;
        if yp <= 0.0 || yp >= DENT_FADE.1 * self.wall_km(u_km, s) {
            return None;
        }
        let side = scale(at.n, dot(p, at.n));
        let flat = normalize([p[0] - side[0], p[1] - side[1], p[2] - side[2]]);
        let r_km = self.line_radius() * km;
        let mut parts = DENT_NEAR.into_iter().chain(DENT_FAR);
        Some(std::array::from_fn(|_| {
            let d = (parts.next().unwrap_or(0.0) * s.bend).min(r_km);
            let across = self.toward() * d / km - bend;
            add(scale(flat, across.cos()), scale(at.n, across.sin()))
        }))
    }

    /// The relief in meters that dents the inner wall, from the levels at
    /// the places of `dent_places`.
    pub(crate) fn relief_m(&self, levels: [f64; DENT_PLACES]) -> f64 {
        let near = levels[..DENT_NEAR.len()]
            .iter()
            .copied()
            .fold(f64::MIN, f64::max);
        let low = levels.iter().copied().fold(f64::MAX, f64::min);
        ((near - low) * self.elevation.meters_per_level() - DENT_FROM_M).max(0.0)
    }

    /// The flat floor of the axis at a distance along the line in
    /// kilometers.
    pub(crate) fn floor(&self, u_km: f64) -> Floor {
        let seed = self.seed(SALT_DEEP);
        let base = 0.5 * self.texel_km();
        let half = |channel: u32| {
            let n = noise1(u_km / FLOOR_VARY_KM, channel, 0, seed).0;
            base + FLOOR_KM * (1.0 + FLOOR_VARY * n)
        };
        Floor {
            middle: AXIS_WANDER_KM * noise1(u_km / AXIS_WANDER_LENGTH_KM, AXIS_WANDER, 0, seed).0,
            incoming: half(FLOOR_IN),
            overriding: half(FLOOR_OVER),
        }
    }

    /// The relief of the bending faults at a distance `xp` in kilometers
    /// from the edge of the axis floor, in meters.
    pub(crate) fn faults(&self, u_km: f64, xp: f64, s: Section) -> f64 {
        let texel = self.texel_km();
        let seed = self.seed(SALT_FAULT);
        let stroke = |channel: u32, range: (f64, f64)| {
            range.0 + (range.1 - range.0) * unit(hash(0, channel, STROKE, seed))
        };
        let vary = |channel: u32, (part, length): (f64, f64)| {
            1.0 + part * noise1(u_km / length, channel, 0, seed).0
        };
        let spacing =
            (FAULT_KM * stroke(0, FAULT_SPACING) * vary(SPACING_VARY, FAULT_SPACING_VARY))
                .max(FAULT_TEXELS * texel);
        let scarp = SCARP_KM.max(texel);
        let most = (THROW_PART * s.depth).min(THROW_MAX_M * s.amp)
            * stroke(1, FAULT_THROW)
            * vary(THROW_VARY, FAULT_THROW_VARY);
        let wander = FAULT_WANDER * spacing * noise1(u_km / FAULT_WANDER_KM, WANDER, 0, seed).0;
        let place = |j: i32| {
            let jitter = FAULT_JITTER * (2.0 * unit(hash(j as u32, PLACE, 0, seed)) - 1.0);
            spacing * (f64::from(j) + jitter) + wander
        };
        let k = ((xp - wander) / spacing).floor() as i32;
        let mut sum = 0.0;
        for j in k - 1..=k + 1 {
            let (a, b) = (place(j), place(j + 1));
            let window = smoothstep(a - 0.5 * scarp, a + 0.5 * scarp, xp)
                - smoothstep(b - 0.5 * scarp, b + 0.5 * scarp, xp);
            if window <= 0.0 {
                continue;
            }
            // The throw grows from the outer rise to the axis, and each
            // fault dies out along the axis.
            let middle = 0.5 * (a + b) / s.bend - 1.0;
            let grow = 1.0 - smoothstep(-1.0, 1.0, middle);
            let fade = noise1(u_km / FAULT_LENGTH_KM, j as u32, FADE, seed).0;
            let throw = most
                * grow
                * smoothstep(-0.3, 0.3, fade)
                * (0.6 + 0.4 * unit(hash(j as u32, THROW, 0, seed)));
            // A tilted block steps down toward the axis at its scarp.
            let kind = unit(hash(j as u32, KIND, 0, seed));
            let block = if kind < TILTED {
                let t = ((xp - a) / (b - a)).clamp(0.0, 1.0);
                throw * (0.5 - t)
            } else if kind < TILTED + GRABENS {
                -0.5 * throw
            } else {
                0.5 * throw
            };
            sum += window * block;
        }
        sum * smoothstep(0.0, spacing, xp)
    }

    /// The width of the inner wall in kilometers.
    pub(crate) fn wall_km(&self, u_km: f64, s: Section) -> f64 {
        let part = match self.trench.margin {
            TrenchMargin::Accretionary => WALL[0],
            TrenchMargin::Eroding => WALL[1],
        };
        let seed = self.seed(SALT_DEEP);
        let mut vary = WALL_VARY * noise1(u_km / WALL_VARY_KM, WALL_CHANNEL, 0, seed).0;
        for (i, (part, length)) in WALL_EDGE.into_iter().enumerate() {
            vary += part * noise1(u_km / length, WALL_EDGE_CHANNEL + i as u32, 0, seed).0;
        }
        part * s.bend * (1.0 + vary)
    }

    /// The change on the overriding plate at a distance `yp` in kilometers
    /// from the edge of the axis floor, in meters.
    pub(crate) fn overriding(&self, u_km: f64, yp: f64, s: Section) -> f64 {
        let wall = self.wall_km(u_km, s);
        let rise = LOWER_SHARE * smoothstep(0.0, LOWER_WIDTH * wall, yp)
            + (1.0 - LOWER_SHARE) * smoothstep(0.0, wall, yp);
        let mut change = -s.depth * (1.0 - rise);
        // Gullies and slides make the wall rough.
        let t = (yp / wall).clamp(0.0, 1.0);
        let rough = self.roughness(u_km, yp) * 4.0 * t * (1.0 - t) * s.depth;
        // Blocks make the upper wall ragged, and blocks that slid down
        // break its top edge.
        let q = yp / wall;
        let b = self.blocks(u_km, yp);
        let blocks = (b
            * smoothstep(BLOCK_RISE[0], BLOCK_RISE[1], q)
            * (1.0 - smoothstep(BLOCK_RISE[2], BLOCK_RISE[3], q))
            + BLOCK_DOWN * b.min(0.0) * bump((q - BLOCK_RISE[3]) / BLOCK_PAST))
            * s.depth;
        match self.trench.margin {
            TrenchMargin::Accretionary => {
                let vary = noise1(u_km / BASIN_VARY_KM, BASIN, 0, self.seed(SALT_DEEP)).0;
                let width = BASIN_WIDTH * wall * (1.0 + BASIN_VARY * vary);
                let basin = smoothstep(0.95 * wall, wall + 0.3 * width, yp)
                    * (1.0 - smoothstep(wall + 0.7 * width, wall + width, yp));
                let toe = smoothstep(0.0, 0.15 * wall, yp);
                let top = 1.0 - smoothstep(PRISM_TOP.0 * wall, PRISM_TOP.1 * wall, yp);
                change += self.prism(u_km, yp) * s.amp * toe * top - BASIN_DEPTH * s.depth * basin;
                change += ROUGH_PART[0] * rough + BLOCK_PART[0] * blocks;
            }
            TrenchMargin::Eroding => {
                change += ROUGH_PART[1] * rough + BLOCK_PART[1] * blocks;
                change -= self.scars(u_km, yp, wall, s);
            }
        }
        change
    }

    /// The blocks of the inner wall, from -1 to 1: value noise with steep
    /// steps between flat cells, and bent edges.
    pub(crate) fn blocks(&self, u_km: f64, yp: f64) -> f64 {
        let seed = self.seed(SALT_BLOCK);
        let warp = |octave: u32| {
            BLOCK_WARP
                * noise2(
                    u_km / BLOCK_WARP_KM,
                    yp / BLOCK_WARP_KM,
                    WARP + octave,
                    seed,
                )
        };
        let (du, dy) = (warp(0), warp(1));
        // A step is at least half of a texel wide.
        let edge = |cell: f64| BLOCK_EDGE.max(0.5 * self.texel_km() / cell).min(0.5);
        let (mut sum, mut total) = (0.0, 0.0);
        for (i, [along, across, weight]) in BLOCK_OCTAVES.into_iter().enumerate() {
            let (x, y) = (u_km / along + du, yp / across + dy);
            let n = steps2_with(x, y, [edge(along), edge(across)], i as u32, seed);
            sum += weight * n;
            total += weight;
        }
        sum / total
    }

    /// The thrust ridges of an accretionary prism, in meters, at a distance
    /// `yp` in kilometers from the edge of the axis floor.
    pub(crate) fn prism(&self, u_km: f64, yp: f64) -> f64 {
        let seed = self.seed(SALT_PRISM);
        let spacing = PRISM_KM.max(PRISM_TEXELS * self.texel_km());
        let piece = PRISM_PIECE_KM;
        let overlap = PRISM_OVERLAP * piece;
        let side = if hash(0, 0, SIDE, seed) & 1 == 0 {
            1.0
        } else {
            -1.0
        };
        let tilt = side * PRISM_ECHELON * spacing / piece;
        let h = |k: i32, j: i32, c: u32| hash(k as u32, j as u32, c, seed);
        let start = |k: i32, j: i32, phase: f64| {
            let jitter = PRISM_BREAK * (2.0 * unit(h(k, j, BREAK)) - 1.0);
            (f64::from(j) + phase + jitter) * piece
        };
        let k0 = (yp / spacing).round() as i32;
        let mut best: f64 = 0.0;
        for k in k0 - 2..=k0 + 2 {
            let phase = unit(h(k, 0, PHASE));
            let wander = PRISM_WANDER * noise1(u_km / PRISM_WANDER_KM, k as u32, WANDER, seed).0;
            let j0 = (u_km / piece - phase).floor() as i32;
            for j in j0 - 1..=j0 + 1 {
                let (b0, b1) = (start(k, j, phase), start(k, j + 1, phase));
                let along = smoothstep(b0 - overlap, b0 + overlap, u_km)
                    * (1.0 - smoothstep(b1 - overlap, b1 + overlap, u_km));
                if along <= 0.0 {
                    continue;
                }
                // Each piece is a curve, and its height swells and fades
                // along it.
                let shift = PRISM_SHIFT * (2.0 * unit(h(k, j, SHIFT)) - 1.0);
                let middle = 0.5 * (b0 + b1);
                let q = ((u_km - middle) / (0.5 * (b1 - b0))).clamp(-1.0, 1.0);
                let bow = PRISM_BOW * (2.0 * unit(h(k, j, BOW)) - 1.0) * (1.0 - q * q);
                let center =
                    spacing * (f64::from(k) + shift + wander + bow) + tilt * (u_km - middle);
                let d = yp - center;
                let width = (if d < 0.0 { PRISM_FRONT } else { PRISM_BACK }) * spacing;
                let swell = noise1(u_km / PRISM_SWELL_KM, k as u32, SWELL, seed).0;
                let height = (PRISM_HEIGHT_M.0
                    + (PRISM_HEIGHT_M.1 - PRISM_HEIGHT_M.0) * unit(h(k, j, HEIGHT)))
                    * (PRISM_LOW_PART + (1.0 - PRISM_LOW_PART) * smoothstep(-0.6, 0.6, swell));
                best = best.max(height * along * bump(d.abs() / width));
            }
        }
        best
    }

    /// The roughness of the inner wall, from -1 to 1.
    pub(crate) fn roughness(&self, u_km: f64, yp: f64) -> f64 {
        let seed = self.seed(SALT_ROUGH);
        let texel = self.texel_km();
        let (mut sum, mut total) = (0.0, 0.0);
        for (i, [along, across, weight]) in ROUGH_OCTAVES.into_iter().enumerate() {
            // An octave of less than 1.5 texels fades out.
            let fade = smoothstep(texel, 1.5 * texel, along);
            let n = noise2(u_km / along, yp / across, i as u32, seed);
            sum += fade * weight * (2.0 * n.abs() - 1.0);
            total += weight;
        }
        sum / total
    }

    /// The depth of the slide scars of an eroding wall in meters, at a
    /// distance `yp` in kilometers from the edge of the axis floor. The
    /// wall is `wall` kilometers wide.
    pub(crate) fn scars(&self, u_km: f64, yp: f64, wall: f64, s: Section) -> f64 {
        let seed = self.seed(SALT_SCAR);
        let texel = self.texel_km();
        let head_width = SCAR_HEAD_KM.max(SCAR_HEAD_TEXELS * texel);
        let length = SCAR_LENGTH * wall;
        let c0 = (u_km / SCAR_CELL_KM).floor() as i32;
        let mut deepest: f64 = 0.0;
        for c in c0 - 1..=c0 + 1 {
            let r = |channel: u32| unit(hash(c as u32, channel, 0, seed));
            let center = (f64::from(c) + 0.2 + 0.6 * r(CENTER)) * SCAR_CELL_KM;
            let width = (SCAR_WIDTH_KM.0 + (SCAR_WIDTH_KM.1 - SCAR_WIDTH_KM.0) * r(WIDTH))
                .max(SCAR_TEXELS * texel);
            let q = (u_km - center) / (0.5 * width);
            let lateral = bump(q);
            if lateral <= 0.0 {
                continue;
            }
            // The headwall curves down the wall at the sides of the scar.
            let head = wall * (SCAR_HEAD.0 + (SCAR_HEAD.1 - SCAR_HEAD.0) * r(HEAD))
                - 0.35 * length * q * q;
            let below = 1.0 - smoothstep(head - head_width, head, yp);
            let down = smoothstep(head - length, head - 0.3 * length, yp);
            let depth = SCAR_DEPTH * s.depth * (0.7 + 0.6 * r(DEPTH));
            deepest = deepest.max(depth * lateral * below * down);
        }
        deepest
    }

    /// The distance along the line and the distance from the axis toward
    /// the incoming plate in kilometers, and the weight of the brush, at a
    /// place on the line. None where the brush has no weight.
    pub(crate) fn place_km(&self, at: LinePoint) -> Option<(f64, f64, f64)> {
        let r = self.trench.radius;
        let km = self.trench.world_km;
        let window = 1.0 - smoothstep(r, REACH * r, at.across.hypot(at.past));
        let taper = smoothstep(0.0, (TAPER * r).min(TRENCH_TAPER_KM / km), at.end);
        let amp = at.flow * taper * window;
        (amp > 0.0).then(|| (at.u * km, self.toward() * at.across * km, amp))
    }

    /// The change of the level in meters at a place on the line, with no
    /// arc and no back-arc basin.
    #[cfg(test)]
    pub(crate) fn change_m(&self, at: LinePoint) -> f64 {
        let Some((u_km, x, amp)) = self.place_km(at) else {
            return 0.0;
        };
        self.profile(u_km, x, self.section(u_km, amp), 0.0)
    }

    /// The distance from the axis to the volcanic front, in kilometers, at a
    /// distance along the line in kilometers.
    pub(crate) fn front_km(&self, u_km: f64) -> f64 {
        let seed = self.seed(SALT_ARC_FIELD);
        let vary = noise1(u_km / FRONT_VARY_KM, FRONT, 0, seed).0;
        let wander = noise1(u_km / FRONT_WANDER_LENGTH_KM, FRONT_WANDER, 0, seed).0;
        arc_front_km(self.trench.dip_deg) * (1.0 + FRONT_VARY * vary) + FRONT_WANDER_KM * wander
    }

    /// The base radius in kilometers of a volcano with a height in meters
    /// and a ratio of the height over the base radius.
    fn cone_radius(&self, height: f64, ratio: f64) -> f64 {
        (0.001 * height / ratio).max(VOLCANO_TEXELS * self.texel_km())
    }

    /// The cones of cell `j` of the arc, and the number of them: the large
    /// volcano and the cones of its chain, and then the small cones. A cell
    /// with no large volcano has only small cones.
    pub(crate) fn volcanoes(&self, j: i32) -> ([ArcVolcano; CONES], usize) {
        let mut cones = [ArcVolcano::default(); CONES];
        let seed = self.seed(SALT_ARC);
        let r = |channel: u32, k: u32| unit(hash(j as u32, channel, k, seed));
        let lerp = |(a, b): (f64, f64), t: f64| a + (b - a) * t;
        let mut n = 0;
        if r(GAP, 0) >= VOLCANO_GAP {
            n = self.chain(j, &mut cones);
        }
        let small = ((r(SMALL_COUNT, 0) * (SMALL + 1) as f64) as usize).min(SMALL);
        for i in 0..small {
            let k = (16 + i) as u32;
            let u = (f64::from(j) + r(ALONG, k)) * VOLCANO_CELL_KM;
            let height = lerp(SMALL_HEIGHT_M, r(TALL, k).powi(2));
            cones[n] = ArcVolcano {
                u,
                y: self.front_km(u) + lerp(SMALL_BEHIND_KM, r(BEHIND, k)),
                height,
                radius: self.cone_radius(height, lerp(SATELLITE_RATIO, r(RATIO, k))),
                lobes: [TAU * r(LOBE, 2 * k), TAU * r(LOBE, 2 * k + 1)],
                caldera: [0.0; 2],
            };
            n += 1;
        }
        (cones, n)
    }

    /// Puts the large volcano of cell `j` and the cones of its chain in
    /// `cones`, and returns their number.
    fn chain(&self, j: i32, cones: &mut [ArcVolcano; CONES]) -> usize {
        let seed = self.seed(SALT_ARC);
        let r = |channel: u32, k: u32| unit(hash(j as u32, channel, k, seed));
        let lerp = |(a, b): (f64, f64), t: f64| a + (b - a) * t;
        let u = (f64::from(j) + 0.5 + VOLCANO_JITTER * (2.0 * r(ALONG, 0) - 1.0)) * VOLCANO_CELL_KM;
        let field = noise1(u / VOLCANO_VARY_KM, TALL_VARY, 0, self.seed(SALT_ARC_FIELD)).0;
        let height = lerp(VOLCANO_HEIGHT_M, r(TALL, 0)) * (1.0 + VOLCANO_VARY * field);
        let radius = self.cone_radius(height, lerp(VOLCANO_RATIO, r(RATIO, 0)));
        let caldera = if r(CALDERA_CHANNEL, 0) < CALDERA {
            [
                lerp(CALDERA_RADII, r(CALDERA_CHANNEL, 1)) * radius,
                lerp(CALDERA_DEPTH, r(CALDERA_CHANNEL, 2)) * height,
            ]
        } else {
            [0.0; 2]
        };
        let main = ArcVolcano {
            u,
            y: self.front_km(u) + VOLCANO_BEHIND_KM * r(BEHIND, 0),
            height,
            radius,
            lobes: [TAU * r(LOBE, 0), TAU * r(LOBE, 1)],
            caldera,
        };
        cones[0] = main;
        // The chain runs back from the large volcano, with smaller cones.
        let count = ((r(COUNT, 0) * (SATELLITES + 1) as f64) as usize).min(SATELLITES);
        let turn = SATELLITE_TURN * (2.0 * r(CHAIN, 0) - 1.0);
        let step = lerp(SATELLITE_STEP_KM, r(CHAIN, 1));
        let mut tall = height * lerp(SATELLITE_HEIGHT, r(CHAIN, 2));
        for (s, cone) in cones.iter_mut().enumerate().skip(1).take(count) {
            let k = s as u32;
            let out = step * s as f64;
            let jitter = |channel: u32| SATELLITE_JITTER_KM * (2.0 * r(channel, k) - 1.0);
            *cone = ArcVolcano {
                u: u + turn.sin() * out + jitter(ALONG),
                y: main.y + turn.cos() * out + jitter(BEHIND),
                height: tall,
                radius: self.cone_radius(tall, lerp(SATELLITE_RATIO, r(RATIO, k))),
                lobes: [TAU * r(LOBE, 2 * k), TAU * r(LOBE, 2 * k + 1)],
                caldera: [0.0; 2],
            };
            tall *= SATELLITE_FALL;
        }
        1 + count
    }

    /// The height of a volcano of the arc in meters at full flow, at `du`
    /// and `dy` kilometers from its center along the line and across it.
    pub(crate) fn cone(v: &ArcVolcano, du: f64, dy: f64) -> f64 {
        let theta = dy.atan2(du);
        let radius = v.radius
            * (1.0
                + VOLCANO_LOBES[0] * (2.0 * theta + v.lobes[0]).cos()
                + VOLCANO_LOBES[1] * (3.0 * theta + v.lobes[1]).cos());
        let d = du.hypot(dy);
        if d >= radius {
            return 0.0;
        }
        let [caldera, depth] = v.caldera;
        if d < caldera {
            // A flat floor inside a steep rim.
            let rim = v.height * (1.0 - caldera / radius).powf(VOLCANO_CONCAVE);
            return rim - depth * (1.0 - smoothstep(0.6 * caldera, caldera, d));
        }
        v.height * (1.0 - d / radius).powf(VOLCANO_CONCAVE)
    }

    /// The roughness of the platform of the arc, from -1 to 1.
    /// The rise of the shared high of the overriding plate and the height of
    /// its blocks and lumps in meters, at `y` kilometers behind the axis. `wall` is the width of the inner wall in
    /// kilometers.
    pub(crate) fn massif_m(&self, u_km: f64, y: f64, amp: f64, wall: f64) -> (f64, f64) {
        if !self.trench.arc {
            return (0.0, 0.0);
        }
        let start = MASSIF_FROM * wall;
        let end = if self.trench.back_arc {
            let far = self.back_axis_km(u_km) + self.back_half_km(u_km);
            match self.trench.far_side {
                FarSide::RemnantArc => far + REMNANT_FACE_KM + 0.5 * REMNANT_BACK_KM,
                FarSide::Continent => far,
            }
        } else {
            self.front_km(u_km) + PLATFORM_BEHIND_KM + MASSIF_PAST_KM
        };
        let shape = smoothstep(start, start + MASSIF_RISE_KM, y)
            * (1.0 - smoothstep(end, end + MASSIF_FALL_KM, y));
        if shape <= 0.0 {
            return (0.0, 0.0);
        }
        let seed = self.seed(SALT_MASSIF);
        let vary = noise1(u_km / MASSIF_VARY_KM, 0, 0, seed).0;
        (
            amp * shape * MASSIF_M * (1.0 + MASSIF_VARY * vary),
            amp * shape * CRUST_M * self.crust(u_km, y),
        )
    }

    /// The blocks and the lumps of the shared high, from about -1 to 1.
    pub(crate) fn crust(&self, u_km: f64, y: f64) -> f64 {
        let seed = self.seed(SALT_MASSIF);
        let texel = self.texel_km();
        let edge = |cell: f64| BLOCK_EDGE.max(0.5 * texel / cell).min(0.5);
        let (mut sum, mut total) = (0.0, 0.0);
        for (i, [along, across, weight]) in CRUST_BLOCKS.into_iter().enumerate() {
            let n = steps2_with(
                u_km / along,
                y / across,
                [edge(along), edge(across)],
                1 + i as u32,
                seed,
            );
            sum += weight * n;
            total += weight;
        }
        for (i, [along, across, weight]) in CRUST_LUMPS.into_iter().enumerate() {
            let fade = smoothstep(texel, 1.5 * texel, along);
            sum += fade * weight * noise2(u_km / along, y / across, 10 + i as u32, seed);
            total += weight;
        }
        sum / total
    }

    fn platform_roughness(&self, u_km: f64, y: f64) -> f64 {
        let seed = self.seed(SALT_ARC_ROUGH);
        let (mut sum, mut total) = (0.0, 0.0);
        for (i, [along, across, weight]) in PLATFORM_ROUGH.into_iter().enumerate() {
            sum += weight * noise2(u_km / along, y / across, i as u32, seed);
            total += weight;
        }
        sum / total
    }

    /// The rise of the arc in meters at `y` kilometers behind the axis, for
    /// the weight `amp` of the brush: the platform, the aprons, and the
    /// highest volcano.
    pub(crate) fn arc_m(&self, u_km: f64, y: f64, amp: f64) -> f64 {
        if !self.trench.arc {
            return 0.0;
        }
        let seed = self.seed(SALT_ARC_FIELD);
        let vary = noise1(u_km / PLATFORM_VARY_KM, PLATFORM_VARY_CHANNEL, 0, seed).0;
        let half_vary = noise1(u_km / PLATFORM_HALF_VARY_KM, PLATFORM_HALF, 0, seed).0;
        let half = PLATFORM_HALF_KM * (1.0 + PLATFORM_HALF_VARY * half_vary);
        let crest = self.front_km(u_km) + PLATFORM_BEHIND_KM;
        let shape = bump((y - crest) / half);
        let platform = shape
            * (PLATFORM_M * (1.0 + PLATFORM_VARY * vary)
                + PLATFORM_ROUGH_M * self.platform_roughness(u_km, y));
        let k = (u_km / VOLCANO_CELL_KM).floor() as i32;
        let (mut top, mut apron): (f64, f64) = (0.0, 0.0);
        for j in k - 2..=k + 2 {
            let (cones, count) = self.volcanoes(j);
            for v in &cones[..count] {
                let (du, dy) = (u_km - v.u, y - v.y);
                top = top.max(Self::cone(v, du, dy));
                let out = du.hypot(dy) / (APRON_RADII * v.radius);
                apron += (APRON * v.height * bump(out)).powi(APRON_BLEND);
            }
        }
        let apron = apron.powf(1.0 / f64::from(APRON_BLEND));
        amp * (platform + apron + top * (1.0 + GULLY * self.gullies(u_km, y)))
    }

    /// The gullies of the flanks of the volcanoes, from -1 to 1.
    fn gullies(&self, u_km: f64, y: f64) -> f64 {
        let seed = self.seed(SALT_ARC_ROUGH);
        let (mut sum, mut total) = (0.0, 0.0);
        for (i, [size, weight]) in GULLY_OCTAVES.into_iter().enumerate() {
            let n = noise2(u_km / size, y / size, 8 + i as u32, seed);
            sum += weight * (2.0 * n.abs() - 1.0);
            total += weight;
        }
        sum / total
    }

    /// The distance from the axis to the spreading axis of the back-arc
    /// basin in kilometers, at a distance along the line in kilometers.
    pub(crate) fn back_axis_km(&self, u_km: f64) -> f64 {
        let seed = self.seed(SALT_BACK);
        // Each segment has its own offset, and two segments join at a jog.
        let offset = |k: f64| {
            BACK_OFFSET_KM * (2.0 * unit(hash(k as i32 as u32, BACK_SEGMENT, 0, seed)) - 1.0)
        };
        let end = |k: f64| {
            let jitter = 2.0 * unit(hash(k as i32 as u32, BACK_SEGMENT, 1, seed)) - 1.0;
            (k + BACK_SEGMENT_JITTER * jitter) * BACK_SEGMENT_KM
        };
        let mut k = (u_km / BACK_SEGMENT_KM).floor();
        if u_km < end(k) {
            k -= 1.0;
        } else if u_km >= end(k + 1.0) {
            k += 1.0;
        }
        let jog = |at: f64| {
            let at = end(at);
            smoothstep(at - 0.5 * BACK_JOG_KM, at + 0.5 * BACK_JOG_KM, u_km)
        };
        let segments = offset(k - 1.0)
            + (offset(k) - offset(k - 1.0)) * jog(k)
            + (offset(k + 1.0) - offset(k)) * jog(k + 1.0);
        let fine = noise1(u_km / BACK_WANDER_FINE.1, BACK_SHAPE, 5, seed).0;
        // The segments move the axis, and the near edge stays.
        // Only the slow octave of the half on the side of the arc moves the
        // axis, so the hills do not wave with the shorter ones.
        let slow = noise1(u_km / BACK_HALF_VARY[0].1, BACK_SHAPE + 6, 5, seed).0;
        let slow = (BACK_HALF_KM * (1.0 + BACK_HALF_VARY[0].0 * slow)).max(BACK_HALF_LEAST_KM);
        let half = slow + segments + BACK_WANDER_FINE.0 * fine;
        self.near_edge_km(u_km) + half.max(BACK_HALF_LEAST_KM)
    }

    /// The near edge of the back-arc basin, in kilometers behind the axis
    /// of the trench.
    pub(crate) fn near_edge_km(&self, u_km: f64) -> f64 {
        let seed = self.seed(SALT_BACK);
        let vary = noise1(u_km / BACK_GAP_VARY_KM, BACK_SHAPE + 30, 5, seed).0;
        self.front_km(u_km) + self.trench.gap_km * (1.0 + BACK_GAP_VARY * vary)
    }

    /// The faults and the abyssal hills of the back-arc basin, as the Ocean
    /// ridge mode makes them at the spreading rate of the basin.
    pub(crate) fn back_faulting(&self) -> Faulting {
        let half_texel = 0.5 * self.texel_km();
        let level = 1000.0 / self.elevation.meters_per_level();
        Faulting::new(
            BACK_RATE_MM,
            0.0,
            BACK_HILLS,
            [half_texel, BACK_HILL_SCALE],
            level,
        )
    }

    /// Half of the width of the back-arc basin in kilometers, at a distance
    /// along the line in kilometers.
    /// This is the half on the far side of the axis.
    pub(crate) fn back_half_km(&self, u_km: f64) -> f64 {
        self.half_on(u_km, 1)
    }

    /// Half of the width of the back-arc basin on the side of the arc.
    pub(crate) fn arc_half_km(&self, u_km: f64) -> f64 {
        self.back_axis_km(u_km) - self.near_edge_km(u_km)
    }

    /// The half of the basin on side 1 or 2 of the axis.
    fn half_on(&self, u_km: f64, side: u32) -> f64 {
        let seed = self.seed(SALT_BACK);
        let mut vary = 0.0;
        for (i, (part, length)) in BACK_HALF_VARY.into_iter().enumerate() {
            let channel = BACK_SHAPE + 3 * side + i as u32;
            vary += part * noise1(u_km / length, channel, 5, seed).0;
        }
        (BACK_HALF_KM * (1.0 + vary)).max(BACK_HALF_LEAST_KM)
    }

    /// The move of the edges of the basin at a place, in kilometers.
    fn ragged_km(&self, u_km: f64, off: f64) -> f64 {
        let seed = self.seed(SALT_BACK);
        let mut sum = 0.0;
        for (i, (km, size)) in BACK_RAGGED.into_iter().enumerate() {
            sum += km * noise2(u_km / size, off / size, BACK_SHAPE + 20 + i as u32, seed);
        }
        sum
    }

    /// The field that bends the abyssal hills of the back-arc basin.
    pub(crate) fn back_line_field(&self) -> LineField {
        let km = self.trench.world_km;
        LineField {
            seed: self.seed(SALT_BACK_LINE),
            coarse: BACK_LINE_COARSE_KM / km,
            texel: FRAC_PI_2 / self.line.face_size as f64,
            along_fine: BACK_LINE_ALONG_FINE_KM / km,
            slope: BACK_LINE_SLOPE[0],
            along_slope: BACK_LINE_SLOPE[1],
        }
    }

    /// The moves of the axis and of the hills of the back-arc basin at a
    /// unit direction `p`.
    pub(crate) fn bends(&self, p: V3, at: LinePoint) -> Bends {
        let back = if self.trench.arc && self.trench.back_arc {
            self.back_line_field()
                .bend(p)
                .map(|b| b * self.trench.world_km)
        } else {
            [0.0; 2]
        };
        Bends {
            axis: self.axis_bend(p, at),
            back,
        }
    }

    /// The width of the terrace of a continent past the far edge of the
    /// basin in kilometers, at a distance along the line in kilometers.
    pub(crate) fn terrace_km(&self, u_km: f64) -> f64 {
        let seed = self.seed(SALT_FAR);
        let n = TERRACE_VARY * noise1(u_km / TERRACE_VARY_KM, TERRACE, 0, seed).0
            + TERRACE_VARY_FINE * noise1(u_km / TERRACE_VARY_FINE_KM, TERRACE_FINE, 0, seed).0;
        (TERRACE_KM * (1.0 + n)).max(0.0)
    }

    /// The floor of the back-arc basin in meters, `off` kilometers from its
    /// axis toward the far side.
    fn basin_floor_m(&self, u_km: f64, off: f64, bend: [f64; 2]) -> f64 {
        let seed = self.seed(SALT_BACK);
        let d = off.abs();
        // The floor sinks with its age away from the axis, as the floor of
        // the Ocean ridge mode does, and it has the same abyssal hills.
        let valley = BACK_VALLEY_M
            * (1.0 + BACK_VALLEY_VARY * noise1(u_km / BACK_VALLEY_VARY_KM, BACK_VALLEY, 0, seed).0)
            * bump(d / BACK_VALLEY_KM);
        let f = self.back_faulting();
        let side = u32::from(off > 0.0);
        let patch = [1.0, BACK_HILL_DENSITY];
        let warp_seed = seed ^ SALT_BACK_WARP;
        let calm = noise2(u_km / BACK_CALM_KM, off / BACK_CALM_KM, 4, warp_seed);
        let busy = BACK_BUSY.0 + (BACK_BUSY.1 - BACK_BUSY.0) * smoothstep(-0.5, 0.5, calm);
        let warp = |i: usize| {
            let fine = noise2(
                u_km / BACK_WARP_SIZE_KM[0],
                off / BACK_WARP_SIZE_KM[1],
                i as u32,
                warp_seed,
            );
            let coarse = noise2(
                u_km / BACK_WARP_COARSE_SIZE_KM[0],
                off / BACK_WARP_COARSE_SIZE_KM[1],
                2 + i as u32,
                warp_seed,
            );
            busy * (BACK_WARP_KM[i] * fine + BACK_WARP_COARSE_KM[i] * coarse)
        };
        // The line field bends the hills away from the axis, toward the side
        // of each texel.
        let hold = smoothstep(0.0, BACK_HOLD_KM, d);
        let toward = if off > 0.0 { 1.0 } else { -1.0 };
        let across = (d + toward * hold * busy * bend[0] + warp(0)).max(0.0);
        let along = (u_km + busy * bend[1] + warp(1)) * BACK_HILL_SHORT;
        // The fine texture of the Ocean ridge mode lies on the hills.
        let hills = RidgePlan::hills(seed, &f, 0, side, [along, across], patch)
            - BACK_HILL_DENSITY * f.hill_mean
            + RidgePlan::texture(seed, &f, 0, side, [along, across], 1.0);
        let (buried, fill) = if self.trench.far_side == FarSide::Continent {
            let (mut sum, mut total) = (0.0, 0.0);
            for (i, [size, weight]) in SWELLS.into_iter().enumerate() {
                sum += weight * noise2(u_km / size, off / size, i as u32, seed ^ SALT_SWELL);
                total += weight;
            }
            (BURIED, FILL_M + SWELL_M * sum / total)
        } else {
            (1.0, 0.0)
        };
        let hills = 1000.0 * buried * hills * smoothstep(0.0, BACK_HILL_FROM_KM, d);
        let age = d / (0.5 * BACK_RATE_MM);
        -(gdh1_depth(age) + BACK_DEEPER_M + valley - hills - fill)
    }

    /// The old volcanoes of cell `j` of the remnant arc, with the depth of
    /// the flat top of each below the sea in meters, and their number.
    pub(crate) fn remnant_cones(&self, j: i32) -> ([(ArcVolcano, f64); REMNANT_CONES], usize) {
        let mut cones = [(ArcVolcano::default(), 0.0); REMNANT_CONES];
        let seed = self.seed(SALT_FAR);
        let r = |channel: u32, k: u32| unit(hash(j as u32, channel, k, seed));
        let lerp = |(a, b): (f64, f64), t: f64| a + (b - a) * t;
        let more = REMNANT_CONES - REMNANT_FEWEST;
        let count = REMNANT_FEWEST + ((r(COUNT, 0) * (more + 1) as f64) as usize).min(more);
        for (i, cone) in cones.iter_mut().enumerate().take(count) {
            let k = i as u32;
            let u = (f64::from(j) + r(ALONG, k)) * REMNANT_CELL_KM;
            let past = lerp(REMNANT_SPREAD_KM, r(BEHIND, k));
            let height = lerp(REMNANT_HEIGHT_M, r(TALL, k).powf(1.5));
            let v = ArcVolcano {
                u,
                y: self.back_axis_km(u) + self.back_half_km(u) + past,
                height,
                radius: self.cone_radius(height, lerp(REMNANT_RATIO, r(RATIO, k))),
                lobes: [TAU * r(LOBE, 2 * k), TAU * r(LOBE, 2 * k + 1)],
                caldera: [0.0; 2],
            };
            *cone = (v, lerp(REMNANT_CAP_M, r(CAP, k)));
        }
        (cones, count)
    }

    /// Whether old volcano `i` of cell `j` of the remnant arc can be an
    /// island.
    fn is_isle(&self, j: i32, i: u32, v: &ArcVolcano) -> bool {
        let part = unit(hash(j as u32, GAP, i, self.seed(SALT_FAR)));
        part < ISLE_PART && v.height > ISLE_LEAST_M
    }

    /// The young volcano of cell `j` of a basin against a continent, if
    /// the cell has one.
    pub(crate) fn island(&self, j: i32) -> Option<ArcVolcano> {
        let seed = self.seed(SALT_FAR);
        let r = |channel: u32| unit(hash(j as u32, channel, 64, seed));
        if r(GAP) >= ISLAND_PART {
            return None;
        }
        let lerp = |(a, b): (f64, f64), t: f64| a + (b - a) * t;
        let u = (f64::from(j) + 0.5 + VOLCANO_JITTER * (2.0 * r(ALONG) - 1.0)) * ISLAND_CELL_KM;
        let half = self.back_half_km(u);
        let near = (1.0 - ISLAND_SPREAD.0) * half;
        let far = half + self.terrace_km(u) + ISLAND_SPREAD.1;
        let height = lerp(ISLAND_HEIGHT_M, r(TALL));
        Some(ArcVolcano {
            u,
            y: self.back_axis_km(u) + lerp((near, far), r(BEHIND)),
            height,
            radius: self.cone_radius(height, lerp(SATELLITE_RATIO, r(RATIO))),
            lobes: [TAU * r(LOBE), TAU * r(CHAIN)],
            caldera: [0.0; 2],
        })
    }

    /// The knolls of cell `j` of a basin against a continent, and their
    /// number.
    pub(crate) fn knolls(&self, j: i32) -> ([ArcVolcano; KNOLLS], usize) {
        let mut cones = [ArcVolcano::default(); KNOLLS];
        let seed = self.seed(SALT_FAR);
        let r = |channel: u32, k: u32| unit(hash(j as u32, channel, 128 + k, seed));
        let lerp = |(a, b): (f64, f64), t: f64| a + (b - a) * t;
        let more = KNOLLS - KNOLLS_FEWEST;
        let count = KNOLLS_FEWEST + ((r(COUNT, 0) * (more + 1) as f64) as usize).min(more);
        for (i, cone) in cones.iter_mut().enumerate().take(count) {
            let k = 1 + i as u32;
            let u = (f64::from(j) + r(ALONG, k)) * KNOLL_CELL_KM;
            let half = self.back_half_km(u);
            let spread = (-0.5 * half, half + self.terrace_km(u));
            let height = lerp(KNOLL_HEIGHT_M, r(TALL, k));
            *cone = ArcVolcano {
                u,
                y: self.back_axis_km(u) + lerp(spread, r(BEHIND, k)),
                height,
                radius: self.cone_radius(height, lerp(KNOLL_RATIO, r(RATIO, k))),
                lobes: [TAU * r(LOBE, 2 * k), TAU * r(LOBE, 2 * k + 1)],
                caldera: [0.0; 2],
            };
        }
        (cones, count)
    }

    /// The back-arc basin and its far side at `y` kilometers behind the
    /// axis, for the weight `amp` of the brush. None outside them.
    /// `bend` is the move of the hills of the basin across and along the
    /// line, in kilometers.
    pub(crate) fn back_arc(&self, u_km: f64, y: f64, amp: f64, bend: [f64; 2]) -> Option<BackArc> {
        if !(self.trench.arc && self.trench.back_arc) {
            return None;
        }
        let off = y - self.back_axis_km(u_km);
        let d = off.abs();
        // The two halves blend across the axis, so a pinched side has no
        // step there.
        let side = smoothstep(-BACK_SIDE_BLEND_KM, BACK_SIDE_BLEND_KM, off);
        let (near, far) = (self.arc_half_km(u_km), self.back_half_km(u_km));
        let half = near + (far - near) * side + self.ragged_km(u_km, off);
        // The wall steps down in fault blocks.
        let t = smoothstep(half - BACK_EDGE_KM, half, d) * BACK_STEPS;
        let k = t.floor().min(BACK_STEPS - 1.0);
        let edge = 1.0 - (k + smoothstep(0.6, 1.0, t - k)) / BACK_STEPS;
        let continent = self.trench.far_side == FarSide::Continent;
        let mut out = BackArc {
            weight: amp * edge,
            floor_m: 0.0,
            rise_m: 0.0,
            cone_m: 0.0,
            cap_m: f64::INFINITY,
            isle_m: 0.0,
            ridge_m: 0.0,
            remnant: off > 0.0 && !continent,
        };
        let seed = self.seed(SALT_FAR);
        let past = d - half;
        if off > 0.0 && continent {
            // The basin steps up to a terrace of thinned crust, and a steep
            // slope goes up from the terrace to the ground. The rift lifts
            // the ground behind the new coast.
            let wobble = noise1(u_km / COAST_WOBBLE_LENGTH_KM, COAST, 0, seed).0;
            let terrace = self.terrace_km(u_km) + COAST_WOBBLE_KM * wobble;
            out.weight = amp * (1.0 - smoothstep(terrace, terrace + SLOPE_KM, past));
            let coast = past - terrace - SLOPE_KM;
            let vary = noise1(u_km / SHOULDER_VARY_KM, SHOULDER, 0, seed).0;
            out.rise_m = amp
                * SHOULDER_M
                * (1.0 + SHOULDER_VARY * vary)
                * smoothstep(-10.0, SHOULDER_IN_KM, coast)
                * (1.0 - smoothstep(SHOULDER_IN_KM, SHOULDER_IN_KM + SHOULDER_OUT_KM, coast));
        } else if off > 0.0 {
            // The remnant arc has a steep face toward the basin and a
            // gentle back slope, and sediment makes it smooth.
            let face_vary = noise1(u_km / REMNANT_FACE_VARY_KM, REMNANT_FACE, 0, seed).0;
            let face = REMNANT_FACE_KM * (1.0 + REMNANT_FACE_VARY * face_vary);
            let vary = noise1(u_km / REMNANT_VARY_KM, REMNANT_VARY_CHANNEL, 0, seed).0;
            let shape = smoothstep(0.0, face, past)
                * (1.0 - smoothstep(face, face + REMNANT_BACK_KM, past));
            let rough = self.platform_roughness(u_km, y);
            out.ridge_m = amp * shape * REMNANT_M * (1.0 + REMNANT_VARY * vary);
            out.rise_m = out.ridge_m + amp * shape * REMNANT_ROUGH_M * rough;
        }
        if out.weight > 0.0 {
            out.floor_m = self.basin_floor_m(u_km, off, bend);
            if off > 0.0 && continent {
                let blocks = steps2(
                    u_km / TERRACE_BLOCK_KM[0],
                    past / TERRACE_BLOCK_KM[1],
                    TERRACE_BLOCK,
                    seed,
                );
                let rough = TERRACE_BLOCK_M * blocks
                    + TERRACE_ROUGH_M * noise2(u_km / 10.0, past / 5.0, TERRACE_ROUGH, seed);
                let foot = TERRACE_FOOT_KM
                    * noise1(u_km / TERRACE_FOOT_LENGTH_KM, TERRACE_FOOT, 0, seed).0;
                let step = smoothstep(
                    foot - 0.5 * TERRACE_EDGE_KM,
                    foot + 0.5 * TERRACE_EDGE_KM,
                    past,
                );
                out.floor_m += (TERRACE_M + rough - out.floor_m) * step;
            }
        }
        // The volcanoes of the far side.
        let (mut apron, mut top, mut cap): (f64, f64, f64) = (0.0, 0.0, f64::INFINITY);
        let mut isle: f64 = 0.0;
        let mut add = |v: &ArcVolcano, depth: f64, island: bool| {
            let (du, dy) = (u_km - v.u, y - v.y);
            let cone = Self::cone(v, du, dy);
            if island {
                isle = isle.max(cone);
            } else {
                top = top.max(cone);
            }
            let r = du.hypot(dy) / v.radius;
            if depth.is_finite() && !island && r < APRON_RADII {
                cap = cap.min(-depth + CAP_RELAX_M * smoothstep(1.0, APRON_RADII, r));
            }
            let out = du.hypot(dy) / (APRON_RADII * v.radius);
            apron += (APRON * v.height * bump(out)).powi(APRON_BLEND);
        };
        if continent {
            let k = (u_km / ISLAND_CELL_KM).floor() as i32;
            for j in k - 1..=k + 1 {
                if let Some(v) = self.island(j) {
                    add(&v, f64::NEG_INFINITY, false);
                }
            }
            let k = (u_km / KNOLL_CELL_KM).floor() as i32;
            for j in k - 1..=k + 1 {
                let (cones, count) = self.knolls(j);
                for v in &cones[..count] {
                    add(v, f64::NEG_INFINITY, false);
                }
            }
        } else {
            let k = (u_km / REMNANT_CELL_KM).floor() as i32;
            for j in k - 2..=k + 2 {
                let (cones, count) = self.remnant_cones(j);
                for (i, (v, depth)) in cones[..count].iter().enumerate() {
                    add(v, *depth, self.is_isle(j, i as u32, v));
                }
            }
        }
        out.rise_m += amp * apron.powf(1.0 / f64::from(APRON_BLEND));
        let gullies = 1.0 + GULLY * self.gullies(u_km, y);
        out.cone_m = amp * top * gullies;
        out.isle_m = amp * isle * gullies;
        out.cap_m = cap;
        (out.remnant || out.weight > 0.0 || out.rise_m > 0.0 || out.cone_m > 0.0).then_some(out)
    }

    /// The lowest level of land, and the highest level of the sea after a
    /// stroke: the level of `TOP_M` or below.
    pub(crate) fn sea_levels(&self) -> (f64, f64) {
        let per_m = 1.0 / self.elevation.meters_per_level();
        let sea = f64::from(self.elevation.sea_level());
        let top = ((TOP_M - self.elevation.min) * per_m).floor();
        (sea, top)
    }

    /// The new level of a texel with the level `start` from before the
    /// stroke, at a place on the line. The trench does not change land, and
    /// the sea does not rise above `TOP_M` with it or with the back-arc
    /// basin. The basin opens land too. The arc and the shoulder of
    /// a continent rise on land and above the sea. The ridge of a
    /// remnant arc stays below the sea, and a few of its old volcanoes can be
    /// islands on a shallow floor. `bend` is the move of the axis
    /// across the line in radians, and `relief_m` is the relief of the
    /// incoming plate that dents the inner wall.
    pub(crate) fn level(&self, start: u16, at: LinePoint, bends: Bends, relief_m: f64) -> u16 {
        let old = f64::from(start);
        let Some((u_km, x, amp)) = self.place_km(at) else {
            return start;
        };
        let (sea, top) = self.sea_levels();
        let per_m = 1.0 / self.elevation.meters_per_level();
        let land = old >= sea;
        // `base` is the level with no relief of the arc or of the basin.
        let (mut level, mut base) = (old, old);
        if !land {
            let bent = x + self.toward() * bends.axis * self.trench.world_km;
            let s = self.section(u_km, amp);
            let (massif, crust) = self.massif_m(u_km, -x, amp, self.wall_km(u_km, s));
            level += (self.profile(u_km, bent, s, relief_m) + massif + crust) * per_m;
            base += massif * per_m;
        }
        let back = self.back_arc(u_km, -x, amp, bends.back);
        let mut rise = self.arc_m(u_km, -x, amp);
        if let Some(b) = back {
            if b.weight > 0.0 {
                let floor = (b.floor_m - self.elevation.min) * per_m;
                level += b.weight * (floor - level);
                base += b.weight * (floor - base);
            }
            rise += b.rise_m;
            base += b.ridge_m * per_m;
        }
        let ceiling = if land { old } else { top.max(old) };
        let mut new = (level + 0.5).floor().clamp(0.0, ceiling);
        new = (new + (rise * per_m + 0.5).floor()).clamp(0.0, 65535.0);
        let mut isle = 0.0;
        if let Some(b) = back.filter(|b| b.remnant) {
            let at = |m: f64| (m - self.elevation.min) * per_m;
            // Ground that is higher before the stroke keeps its level.
            let below = |v: f64, (from, most): (f64, f64)| {
                let from = at(from).max(old);
                let room = (at(most) - from).max(0.0);
                if v <= from {
                    return v;
                }
                from + room * (1.0 - ((from - v) / room.max(1.0)).exp())
            };
            let sink = base - below(base, REMNANT_SINK_M);
            let ground = below(new - sink, REMNANT_TOP_M).max(new.min(old));
            new = (ground + 0.5).floor();
            if b.isle_m > 0.0 {
                let (low, high) = (ISLE_SINK_M.0 * per_m, ISLE_SINK_M.1 * per_m);
                let up = smoothstep(low, high, sink);
                let cap = at(ISLE_CAP_M.0 + (ISLE_CAP_M.1 - ISLE_CAP_M.0) * up);
                isle = smooth_min(new + b.isle_m * per_m, cap, ISLE_ROUND_M * per_m);
            }
        }
        if let Some(b) = back.filter(|b| b.cone_m > 0.0 || b.cap_m.is_finite()) {
            let cap = ((b.cap_m - self.elevation.min) * per_m).floor();
            let cone = new + (b.cone_m * per_m + 0.5).floor();
            // Only the old volcanoes of a remnant arc have flat tops. The
            // cut does not lower the ridge under them.
            let flat = if b.cap_m.is_finite() {
                smooth_min(cone, cap, CAP_ROUND_M * per_m).max(new)
            } else {
                cone
            };
            new = (flat + 0.5).floor().clamp(0.0, 65535.0);
        }
        new = new.max((isle + 0.5).floor());
        self.trench.limits.apply(old, new) as u16
    }
}

impl TrenchLine {
    /// One erode brush over each volcano of the arc along the line.
    fn volcano_brushes(&self) -> Vec<ErodeBrush> {
        if !self.spec.arc || self.line.len() < 2 {
            return Vec::new();
        }
        let plan = self.plan_all();
        let km = self.spec.world_km;
        let length = self.line.length() * km;
        let toward = plan.toward();
        let last = (length / VOLCANO_CELL_KM).ceil() as i32;
        let mut brushes = Vec::new();
        for j in -1..=last + 1 {
            let (cones, count) = plan.volcanoes(j);
            for v in cones[..count]
                .iter()
                .filter(|v| v.u >= 0.0 && v.u <= length)
            {
                let (dir, tangent, _) = self.line.frame(v.u / km);
                // The left of the line is the cross product of the
                // direction and the tangent.
                let left = cross(dir, tangent);
                let across = -toward * v.y / km;
                brushes.push(ErodeBrush {
                    center: add(scale(dir, across.cos()), scale(left, across.sin())),
                    radius: VOLCANO_BRUSH * v.radius / km,
                    hardness: 0.6,
                    flow: 1.0,
                });
            }
        }
        // The young volcanoes of a basin against a continent can be islands.
        if self.spec.back_arc && self.spec.far_side == FarSide::Continent {
            let last = (length / ISLAND_CELL_KM).ceil() as i32;
            for v in (-1..=last + 1).filter_map(|j| plan.island(j)) {
                if v.u < 0.0 || v.u > length {
                    continue;
                }
                let (dir, tangent, _) = self.line.frame(v.u / km);
                let left = cross(dir, tangent);
                let across = -toward * v.y / km;
                brushes.push(ErodeBrush {
                    center: add(scale(dir, across.cos()), scale(left, across.sin())),
                    radius: VOLCANO_BRUSH * v.radius / km,
                    hardness: 0.6,
                    flow: 1.0,
                });
            }
        }
        brushes
    }

    /// The plan of the whole line.
    pub(crate) fn plan_all(&self) -> TrenchPlan {
        TrenchPlan {
            trench: self.spec,
            line: self.line.plan_between(0.0..self.line.length()),
            elevation: self.elevation,
        }
    }
}

/// The window of the cells of the erosion of a finished trench: the
/// volcanoes of the arc and room around them, as `margin_window`. With no
/// arc, it is the window around the end of the line.
pub fn trench_window(line: &TrenchLine, face_size: usize) -> Window {
    let mut circles: Vec<(V3, f64)> = (line.volcano_brushes().iter())
        .map(|b| (b.center, b.radius))
        .collect();
    if circles.is_empty() && !line.is_empty() {
        circles.push((line.line.at(line.line.length()), line.spec.radius));
    }
    if circles.is_empty() {
        circles.push(([1.0, 0.0, 0.0], line.spec.radius));
    }
    circle_window(&circles, face_size)
}

/// Erodes the volcanoes of the arc of a finished trench with stream power,
/// as the Erode brush erodes land. `erosion` holds the cells of the ground
/// from before the stroke. The cells under the volcanoes get the levels of
/// the line, and then `ARC_ERODE_STEPS` steps erode them. The sea is the
/// base level: the sea floor does not change, and the land goes down to the
/// sea and no lower. `amount` from 0 to 1 sets the rate. Returns the drops:
/// the levels of the line minus the eroded levels. Lay each plan of the
/// line before the step.
pub fn erode_trench(erosion: &mut Erosion, line: &TrenchLine, amount: f64) -> ErodeStep {
    let brushes = line.volcano_brushes();
    if brushes.is_empty() {
        return erosion.drops_since(erosion.levels(), &brushes);
    }
    let limits = line.spec.limits;
    let plan = line.plan_all();
    let (sea, _) = plan.sea_levels();
    erosion.set_limits(Limits {
        floor: limits.floor.max(sea as u16),
        ..limits
    });
    erosion.lift_cells(&brushes, |_, dir, now| match plan.line.place(dir) {
        LinePlace::On(at) => Some(plan.level(now, at, plan.bends(dir, at), 0.0)),
        _ => None,
    });
    let lifted = erosion.levels().to_vec();
    let radius = brushes.iter().map(|b| b.radius).fold(0.0, f64::max);
    let rate = amount * ARC_ERODE_RATE * (radius / erosion.cell_angle() / 16.0).sqrt();
    erosion.steps_without_deposits(&brushes, rate, ARC_ERODE_STEPS);
    erosion.drops_since(&lifted, &brushes)
}

/// The universal elastic profile of a plate at a trench (Caldwell and
/// others 1976), as a part of the depth of the axis. `x` is the distance
/// from the zero of the profile over the distance from the axis to that
/// zero, so the axis is at -1 with a value of -1, and the outer rise is at
/// 1 with a value of e^(-π/2).
pub(crate) fn caldwell(x: f64) -> f64 {
    SQRT_2 * (-FRAC_PI_4 * (x + 1.0)).exp() * (FRAC_PI_4 * x).sin()
}

/// Value noise of two numbers with cells of size 1, from -1 to 1. The
/// value at each lattice point is from a hash, and a smoothstep joins the
/// values.
pub(crate) fn noise2(x: f64, y: f64, octave: u32, seed: u32) -> f64 {
    let (sx, sy) = (x - x.floor(), y - y.floor());
    let fade = |t: f64| t * t * (3.0 - 2.0 * t);
    lattice2(x, y, fade(sx), fade(sy), octave, seed)
}

/// Value noise of two numbers as `noise2`, but flat near each lattice
/// point, with a step of a width of `2 BLOCK_EDGE` halfway between two.
pub(crate) fn steps2(x: f64, y: f64, octave: u32, seed: u32) -> f64 {
    steps2_with(x, y, [BLOCK_EDGE; 2], octave, seed)
}

/// `steps2` with a step of a width of `2 edge[0]` along `x` and of `2
/// edge[1]` along `y`.
fn steps2_with(x: f64, y: f64, edge: [f64; 2], octave: u32, seed: u32) -> f64 {
    let (sx, sy) = (x - x.floor(), y - y.floor());
    let fade = |t: f64, e: f64| smoothstep(0.5 - e, 0.5 + e, t);
    lattice2(x, y, fade(sx, edge[0]), fade(sy, edge[1]), octave, seed)
}

/// The values of the lattice points of the cell of `x` and `y`, joined
/// with the weights `tx` and `ty`.
fn lattice2(x: f64, y: f64, tx: f64, ty: f64, octave: u32, seed: u32) -> f64 {
    let (i, j) = (x.floor() as i32, y.floor() as i32);
    let value = |a: i32, b: i32| 2.0 * unit(hash(a as u32, b as u32, octave, seed)) - 1.0;
    let low = value(i, j) + (value(i.wrapping_add(1), j) - value(i, j)) * tx;
    let high = value(i, j.wrapping_add(1))
        + (value(i.wrapping_add(1), j.wrapping_add(1)) - value(i, j.wrapping_add(1))) * tx;
    low + (high - low) * ty
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::cube::{DEFAULT_ELEV_MAX, DEFAULT_ELEV_MIN, FACES};
    use crate::heightmap::Heightmap;
    use crate::line::LINE_SPACING;
    use crate::math::lonlat_to_dir;

    const EARTH_KM: f64 = 6371.0;

    /// The 16-bit steps of one meter in the default range.
    const LEVELS_PER_M: f64 = 65535.0 / (DEFAULT_ELEV_MAX - DEFAULT_ELEV_MIN);

    fn meters_to_level(m: f64) -> u16 {
        Elevation::default().level(m)
    }

    fn spec(margin: TrenchMargin) -> Trench {
        Trench {
            radius: 0.05,
            depth_m: 2500.0,
            age_myr: 120.0,
            side: TrenchSide::Left,
            margin,
            arc: false,
            dip_deg: 30.0,
            back_arc: false,
            far_side: FarSide::RemnantArc,
            bend: 1.0,
            gap_km: 60.0,
            world_km: EARTH_KM,
            seed: 11,
            limits: Limits::default(),
        }
    }

    /// A line east along the equator from `from` to `to` degrees of
    /// longitude, with the point spacing of the app, at full flow.
    fn straight(spec: Trench, n: usize, from: f64, to: f64) -> TrenchLine {
        straight_in(spec, n, from, to, Elevation::default())
    }

    /// The line of `straight` on a heightmap with the range `elevation`.
    fn straight_in(spec: Trench, n: usize, from: f64, to: f64, elevation: Elevation) -> TrenchLine {
        let mut line = TrenchLine::new(spec, n, elevation);
        let step = (LINE_SPACING * line.spec().radius).to_degrees();
        let count = ((to - from) / step).ceil() as usize;
        for i in 0..=count {
            let lon = from + (to - from) * i as f64 / count as f64;
            line.push(lonlat_to_dir(lon, 0.0), 1.0);
        }
        line
    }

    /// The plan of a long straight line on an Earth with texels near
    /// 920 m, for the profile alone.
    fn plan(margin: TrenchMargin) -> TrenchPlan {
        straight(spec(margin), 10752, -20.0, 20.0).plan(0)
    }

    /// A place far from the ends, `u_km` along the line and `x` kilometers
    /// from the axis toward the incoming plate.
    fn at(plan: &TrenchPlan, u_km: f64, x: f64) -> LinePoint {
        let km = plan.trench.world_km;
        LinePoint {
            n: [0.0, 0.0, 1.0],
            u: u_km / km,
            across: x / km * plan.toward(),
            past: 0.0,
            flow: 1.0,
            end: 1.0,
        }
    }

    /// Lays a line in one stroke.
    fn lay(map: &mut Heightmap, line: &TrenchLine) {
        map.begin_stroke();
        let mut from = 0;
        while from < line.len() {
            let plan = line.plan(from);
            map.trench(&plan);
            from = plan.end;
        }
        map.end_stroke();
    }

    fn levels(map: &Heightmap) -> Vec<u16> {
        let n = map.face_size();
        let mut out = Vec::new();
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    out.push(map.get(face, x as i64, y as i64));
                }
            }
        }
        out
    }

    #[test]
    fn the_caldwell_profile_has_its_axis_and_its_outer_rise() {
        assert!((caldwell(-1.0) + 1.0).abs() < 1e-12);
        assert!(caldwell(0.0).abs() < 1e-12);
        let rise = (-FRAC_PI_2).exp();
        assert!((caldwell(1.0) - rise).abs() < 1e-12);
        for x in [0.5, 0.9, 1.1, 1.5, 2.5] {
            assert!(caldwell(x) < caldwell(1.0), "at {x}");
        }
    }

    #[test]
    fn the_incoming_plate_follows_the_caldwell_profile() {
        let plan = plan(TrenchMargin::Accretionary);
        for u_km in [500.0, 900.0, 1700.0] {
            let s = plan.section(u_km, 1.0);
            let floor = plan.floor(u_km);
            for i in 0..60 {
                let xp = 4.0 * f64::from(i);
                let change = plan.change_m(at(&plan, u_km, xp + floor.middle + floor.incoming));
                let faults = plan.faults(u_km, xp, s);
                let expected = s.depth * caldwell(xp / s.bend - 1.0);
                assert!(
                    (change - faults - expected).abs() < 1e-6,
                    "at {u_km} km, {xp} km: {change} m, {faults} m of faults, {expected} m"
                );
            }
        }
        // The age sets the width: the flexural parameter of plate of 100
        // million years is near 75 km.
        let old = TrenchPlan {
            trench: Trench {
                age_myr: 100.0,
                ..plan.trench
            },
            ..plan.clone()
        };
        assert!((old.alpha_km() - 75.0).abs() < 3.0, "{}", old.alpha_km());
        let young = TrenchPlan {
            trench: Trench {
                age_myr: 10.0,
                ..plan.trench
            },
            ..plan
        };
        assert!(young.alpha_km() < 0.5 * old.alpha_km());
    }

    #[test]
    fn on_old_floor_the_outer_rise_is_a_few_hundred_meters_high_and_100_to_200_km_out() {
        let n = 2048;
        let floor = meters_to_level(-3000.0);
        let mut map = Heightmap::new(n, floor);
        let line = straight(spec(TrenchMargin::Accretionary), n, -20.0, 20.0);
        lay(&mut map, &line);
        // The mean change across the line, from many places along it.
        let texel_km = FRAC_PI_2 / n as f64 * EARTH_KM;
        let mut best = (f64::MIN, 0.0);
        for i in 0..60 {
            let x = 30.0 + texel_km * f64::from(i);
            let mut sum = 0.0;
            for k in 0..200 {
                let lon = -12.0 + 24.0 * f64::from(k) / 200.0;
                let level = map.sample(lonlat_to_dir(lon, -(x / EARTH_KM).to_degrees()));
                sum += (f64::from(level) - f64::from(floor)) / LEVELS_PER_M;
            }
            let mean = sum / 200.0;
            if mean > best.0 {
                best = (mean, x);
            }
        }
        let (height, x) = best;
        assert!(height > 200.0 && height < 900.0, "a rise of {height} m");
        assert!(x > 100.0 && x < 200.0, "the rise at {x} km");
        // The panel gives this distance.
        let told = outer_rise_km(line.spec().age_myr);
        assert!(
            (x - told).abs() < 15.0,
            "the rise at {x} km, told {told} km"
        );
    }

    #[test]
    fn land_does_not_change_and_the_sea_does_not_rise_above_half_a_meter_down() {
        let n = 512;
        let line = straight(spec(TrenchMargin::Accretionary), n, -20.0, 20.0);
        // On land, nothing changes.
        let land = meters_to_level(100.0);
        let mut map = Heightmap::new(n, land);
        lay(&mut map, &line);
        assert!(levels(&map).iter().all(|&l| l == land));
        // On a shallow sea, the outer rise and the inner wall stop below
        // the sea level, and the axis goes down.
        let shallow = meters_to_level(-100.0);
        let mut map = Heightmap::new(n, shallow);
        lay(&mut map, &line);
        let all = levels(&map);
        let top = meters_to_level(-0.5);
        assert!(all.iter().all(|&l| l <= top.max(shallow)));
        assert!(all.iter().any(|&l| l > shallow), "the rise");
        assert!(*all.iter().min().unwrap() < meters_to_level(-2000.0));
    }

    #[test]
    fn the_trench_has_the_same_depths_in_another_range() {
        let n = 512;
        let range = Elevation::new(-11000.0, 3000.0).unwrap();
        let mut depths = Vec::new();
        for elevation in [Elevation::default(), range] {
            let line = straight_in(spec(TrenchMargin::Eroding), n, -20.0, 20.0, elevation);
            // A floor at 3,000 m, with land north of 6 degrees.
            let mut map = Heightmap::new(n, Elevation::default().level(-3000.0));
            for y in 0..n {
                for x in 0..n {
                    if map.texel_dir(0, x, y)[2] > 6f64.to_radians().sin() {
                        map.set(0, x, y, Elevation::default().level(200.0));
                    }
                }
            }
            map.set_range(elevation, crate::heightmap::RangeMode::Keep);
            assert_eq!(map.elevation(), elevation);
            let before = levels(&map);
            lay(&mut map, &line);
            let after = levels(&map);
            // The land does not change, and the sea does not rise above
            // half a meter down.
            for (a, b) in after.iter().zip(&before) {
                if elevation.meters(*b) > 0.0 {
                    assert_eq!(a, b, "the land changed");
                } else {
                    assert!(elevation.meters(*a) <= -0.5 || a == b);
                }
            }
            // The default range ends above the deepest places.
            depths.push(
                after
                    .iter()
                    .map(|&l| elevation.meters(l).max(DEFAULT_ELEV_MIN))
                    .collect::<Vec<_>>(),
            );
        }
        // The change in meters is the same in both ranges, within a step of
        // each range.
        let step = range.meters_per_level() + Elevation::default().meters_per_level();
        let worst = depths[0]
            .iter()
            .zip(&depths[1])
            .map(|(a, b)| (a - b).abs())
            .fold(0.0, f64::max);
        assert!(worst <= 1.5 * step, "{worst} m");
        let deepest = depths[1].iter().copied().fold(f64::MAX, f64::min);
        assert!(deepest < -5000.0, "the axis at {deepest} m");
    }

    /// The RMS of the fault relief over the line in a band of the profile
    /// coordinate of `caldwell`.
    fn fault_rms(plan: &TrenchPlan, band: (f64, f64)) -> (f64, f64) {
        let (mut sum, mut count, mut most) = (0.0, 0.0, 0.0f64);
        for k in 0..400 {
            let u_km = 300.0 + 7.3 * f64::from(k);
            let s = plan.section(u_km, 1.0);
            for i in 0..80 {
                let x = band.0 + (band.1 - band.0) * f64::from(i) / 80.0;
                let f = plan.faults(u_km, (x + 1.0) * s.bend, s);
                (sum, count, most) = (sum + f * f, count + 1.0, most.max(f.abs()));
            }
        }
        ((sum / count).sqrt(), most)
    }

    #[test]
    fn the_faults_start_near_the_outer_rise_and_grow_toward_the_axis() {
        let plan = plan(TrenchMargin::Accretionary);
        let (beyond, _) = fault_rms(&plan, (1.2, 2.5));
        let (outer, _) = fault_rms(&plan, (0.2, 0.7));
        let (inner, most) = fault_rms(&plan, (-0.8, -0.3));
        assert!(beyond < 1e-9, "{beyond} m past the outer rise");
        assert!(outer > 5.0, "{outer} m on the outer slope");
        assert!(
            inner > 2.0 * outer,
            "{inner} m near the axis, {outer} m out"
        );
        assert!(most <= THROW_MAX_M, "a throw of {most} m");
    }

    #[test]
    fn the_faults_break_the_slope_into_blocks_along_the_axis() {
        // Along a line across the slope, the relief steps at the faults;
        // along the axis, a fault keeps its place for a while and dies out.
        let plan = plan(TrenchMargin::Accretionary);
        let s = plan.section(1000.0, 1.0);
        let x = 0.3 * s.bend;
        let across: Vec<f64> = (0..400)
            .map(|i| plan.faults(1000.0, x + 0.1 * f64::from(i), s))
            .collect();
        let steps = across
            .windows(2)
            .filter(|w| (w[1] - w[0]).abs() > 10.0)
            .count();
        assert!(steps > 5, "{steps} steep steps across the slope");
        let along: Vec<f64> = (0..400)
            .map(|i| plan.faults(1000.0 + 0.5 * f64::from(i), x, s))
            .collect();
        let jumps = along
            .windows(2)
            .filter(|w| (w[1] - w[0]).abs() > 10.0)
            .count();
        assert!(
            jumps < steps / 2,
            "{jumps} steep steps along the axis, {steps} across"
        );
        let (low, high) = along
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        assert!(high - low > 20.0, "the faults do not change along the axis");
    }

    #[test]
    fn a_seamount_on_the_incoming_plate_goes_down_with_it() {
        let n = 1024;
        let floor = meters_to_level(-3000.0);
        let line = straight(spec(TrenchMargin::Accretionary), n, -10.0, 10.0);
        let mut flat = Heightmap::new(n, floor);
        let mut mount = Heightmap::new(n, floor);
        // A cone 1,500 m high and 40 km in radius, 60 km from the axis.
        let center = lonlat_to_dir(0.0, -(60.0 / EARTH_KM).to_degrees());
        let mut cone = Vec::new();
        for y in 0..n {
            for x in 0..n {
                let d = crate::math::angle(mount.texel_dir(0, x, y), center) * EARTH_KM;
                if d < 40.0 {
                    let height = 1500.0 * (1.0 - d / 40.0) * LEVELS_PER_M;
                    let level = floor + height as u16;
                    mount.set(0, x, y, level);
                    cone.push((x, y, level - floor));
                }
            }
        }
        assert!(cone.len() > 20);
        lay(&mut flat, &line);
        lay(&mut mount, &line);
        for (x, y, height) in cone {
            let (a, b) = (
                flat.get(0, x as i64, y as i64),
                mount.get(0, x as i64, y as i64),
            );
            assert_eq!(b - a, height, "at {x}, {y}");
            assert!(a != floor, "no change at {x}, {y}");
        }
    }

    /// The largest slope of the mean profile on each side of the axis, in
    /// meters per kilometer: the incoming plate and the overriding plate.
    fn wall_slopes(plan: &TrenchPlan) -> (f64, f64) {
        let mean = |x: f64| {
            let sum: f64 = (0..200)
                .map(|k| plan.change_m(at(plan, 300.0 + 11.0 * f64::from(k), x)))
                .sum();
            sum / 200.0
        };
        let steepest = |sign: f64| {
            (0..150)
                .map(|i| {
                    let x = sign * f64::from(i);
                    (mean(x + sign) - mean(x)).abs()
                })
                .fold(0.0, f64::max)
        };
        (steepest(1.0), steepest(-1.0))
    }

    #[test]
    fn the_inner_wall_is_steeper_than_the_outer_wall() {
        for margin in [TrenchMargin::Accretionary, TrenchMargin::Eroding] {
            let (outer, inner) = wall_slopes(&plan(margin));
            assert!(
                inner > 1.3 * outer,
                "{margin:?}: {inner} m/km, {outer} m/km out"
            );
        }
    }

    #[test]
    fn an_accretionary_margin_has_thrust_ridges_and_a_forearc_basin() {
        let plan = plan(TrenchMargin::Accretionary);
        let u_km = 1200.0;
        let s = plan.section(u_km, 1.0);
        let wall = plan.wall_km(u_km, s);
        let floor = plan.floor(u_km);
        let half = floor.overriding - floor.middle;
        // Ridges on the wall: local highs of the prism across the axis.
        let prism: Vec<f64> = (0..200)
            .map(|i| plan.prism(u_km, wall * f64::from(i) / 200.0))
            .collect();
        let crests = prism
            .windows(3)
            .filter(|w| w[1] > w[0] && w[1] >= w[2] && w[1] > 100.0)
            .count();
        assert!(crests >= 2, "{crests} thrust ridges");
        // The basin behind the wall is lower than the top of the wall.
        let change = |y: f64| plan.change_m(at(&plan, u_km, -(y + half)));
        let basin = change(wall + 0.5 * BASIN_WIDTH * wall);
        let top = change(0.95 * wall);
        assert!(basin < -0.12 * s.depth, "a basin {basin} m deep");
        assert!(top > basin + 0.1 * s.depth, "the top at {top} m");
        // The eroding margin has no basin.
        let eroding = TrenchPlan {
            trench: Trench {
                margin: TrenchMargin::Eroding,
                ..plan.trench
            },
            ..plan.clone()
        };
        let wall = eroding.wall_km(u_km, s);
        let past = eroding.change_m(at(&eroding, u_km, -(1.4 * wall + half)));
        assert!(past.abs() < 0.01 * s.depth, "{past} m past an eroding wall");
    }

    /// The RMS of the second difference of the change along the axis, with
    /// steps of 1.5 km, on the inner wall.
    fn wall_roughness(plan: &TrenchPlan) -> f64 {
        let (mut sum, mut count) = (0.0, 0.0);
        for i in 0..10 {
            for k in 0..600 {
                let u = 700.0 + f64::from(k);
                // The place keeps its part of the wall, which changes in
                // width along the axis.
                let y = plan.wall_km(u, plan.section(u, 1.0)) * (0.1 + 0.08 * f64::from(i));
                let f = |u: f64| plan.change_m(at(plan, u, -y));
                let d = f(u + 1.5) - 2.0 * f(u) + f(u - 1.5);
                (sum, count) = (sum + d * d, count + 1.0);
            }
        }
        (sum / count).sqrt()
    }

    #[test]
    fn an_eroding_wall_is_steeper_and_rougher_with_slide_scars() {
        let (accretionary, eroding) = (
            plan(TrenchMargin::Accretionary),
            plan(TrenchMargin::Eroding),
        );
        let (_, inner_a) = wall_slopes(&accretionary);
        let (_, inner_e) = wall_slopes(&eroding);
        assert!(inner_e > 1.3 * inner_a, "{inner_e} m/km, {inner_a} m/km");
        let (rough_a, rough_e) = (wall_roughness(&accretionary), wall_roughness(&eroding));
        assert!(rough_e > 1.5 * rough_a, "{rough_e} m, {rough_a} m");
        // Scars cut the upper wall in some places along the axis.
        let s = eroding.section(1000.0, 1.0);
        let wall = eroding.wall_km(1000.0, s);
        let cut = (0..400)
            .map(|k| eroding.scars(500.0 + f64::from(k), 0.55 * wall, wall, s))
            .filter(|&d| d > 0.04 * s.depth)
            .count();
        assert!(cut > 40 && cut < 360, "{cut} km of 400 with scars");
    }

    #[test]
    fn the_axis_depth_changes_along_the_line() {
        let plan = plan(TrenchMargin::Accretionary);
        let depths: Vec<f64> = (0..300)
            .map(|k| -plan.change_m(at(&plan, 200.0 + 10.0 * f64::from(k), 0.0)))
            .collect();
        let (low, high) = depths
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        assert!(low > 0.0);
        assert!(high - low > 0.3 * 2500.0, "from {low} m to {high} m");
    }

    #[test]
    fn the_trench_is_shallower_toward_each_end_and_stays_inside_its_reach() {
        let n = 1024;
        let floor = meters_to_level(-3000.0);
        let mut map = Heightmap::new(n, floor);
        let line = straight(spec(TrenchMargin::Eroding), n, -10.0, 10.0);
        lay(&mut map, &line);
        let r = line.spec().radius;
        let axis = |lon: f64| floor - map.sample(lonlat_to_dir(lon, 0.0));
        let middle = axis(0.0);
        let taper = TRENCH_TAPER_KM / line.spec().world_km;
        let near_end = axis(10.0 - 0.25 * taper.to_degrees());
        assert!(near_end < middle / 3, "{near_end} near the end, {middle}");
        assert_eq!(axis(10.0 + 0.2 * r.to_degrees()), 0);
        let reach = REACH * r;
        let mut changed = 0;
        for face in 0..FACES {
            for y in 0..n {
                for x in 0..n {
                    let level = map.get(face, x as i64, y as i64);
                    let p = map.texel_dir(face, x, y);
                    let (lon, lat) = crate::math::dir_to_lonlat(p);
                    let to_line = if lon.abs() <= 10.0 {
                        lat.to_radians().abs()
                    } else {
                        crate::math::angle(p, lonlat_to_dir(10f64.copysign(lon), 0.0))
                    };
                    if to_line > reach {
                        assert_eq!(level, floor, "a texel past the reach");
                    }
                    changed += usize::from(level != floor);
                }
            }
        }
        assert!(changed > 10_000, "{changed} texels changed");
    }

    #[test]
    fn a_short_trench_has_its_full_depth_in_the_middle() {
        let trench = Trench {
            radius: TRENCH_LINE_RADIUS,
            ..spec(TrenchMargin::Eroding)
        };
        let half = 0.5 * 400.0 / trench.world_km;
        let line = straight(trench, 1024, -half.to_degrees(), half.to_degrees());
        let plan = line.plan_all();
        let LinePlace::On(at) = plan.line.place(lonlat_to_dir(0.0, 0.0)) else {
            panic!("no place on the line");
        };
        assert_eq!(plan.place_km(at).unwrap().2, 1.0);
    }

    #[test]
    fn equal_strokes_give_equal_levels() {
        let n = 512;
        let floor = meters_to_level(-3000.0);
        let line = straight(spec(TrenchMargin::Accretionary), n, -5.0, 8.0);
        let (mut a, mut b) = (Heightmap::new(n, floor), Heightmap::new(n, floor));
        lay(&mut a, &line);
        lay(&mut b, &line);
        assert_eq!(levels(&a), levels(&b));
        let other = straight(
            Trench {
                seed: 12,
                ..spec(TrenchMargin::Accretionary)
            },
            n,
            -5.0,
            8.0,
        );
        let mut c = Heightmap::new(n, floor);
        lay(&mut c, &other);
        assert_ne!(levels(&a), levels(&c));
    }

    /// The latitude in kilometers of the deepest texel of each column of
    /// face 0 between longitudes -6 and 6, for a stroke east along the
    /// equator on a floor at -3,000 m.
    fn axis_rows(seed: u32) -> Vec<f64> {
        axis_rows_with(seed, 1.0)
    }

    /// `axis_rows` with a Bend setting.
    fn axis_rows_with(seed: u32, bend: f64) -> Vec<f64> {
        let n = 2048;
        let line = straight(
            Trench {
                seed,
                bend,
                ..spec(TrenchMargin::Accretionary)
            },
            n,
            -10.0,
            10.0,
        );
        let mut map = Heightmap::new(n, meters_to_level(-3000.0));
        lay(&mut map, &line);
        let texel_km = FRAC_PI_2 / n as f64 * EARTH_KM;
        let (first, last) = ((0.5 - 6.0 / 90.0) * n as f64, (0.5 + 6.0 / 90.0) * n as f64);
        (first as usize..last as usize)
            .map(|x| {
                let deepest = (n / 2 - 40..n / 2 + 40)
                    .min_by_key(|&y| map.get(0, x as i64, y as i64))
                    .unwrap();
                (deepest as f64 - n as f64 / 2.0) * texel_km
            })
            .collect()
    }

    #[test]
    fn the_axis_bends_at_several_scales() {
        let rows = axis_rows(11);
        let (low, high) = rows
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        assert!(high - low > 12.0, "the axis moves {} km", high - low);
        // The axis turns back and forth along the line, in long bends and
        // short ones.
        let smooth = |k: usize| -> Vec<f64> {
            rows.windows(k)
                .map(|w| w.iter().sum::<f64>() / k as f64)
                .collect()
        };
        let turns = |v: &[f64]| {
            let slopes: Vec<f64> = v
                .windows(2)
                .map(|w| w[1] - w[0])
                .filter(|d| *d != 0.0)
                .collect();
            slopes.windows(2).filter(|w| w[0] * w[1] < 0.0).count()
        };
        let (long, short) = (turns(&smooth(60)), turns(&rows));
        assert!(long >= 2, "{long} long bends");
        assert!(short > 3 * long, "{short} short bends, {long} long bends");
        assert_ne!(rows, axis_rows(12));
    }

    #[test]
    fn the_bend_setting_sets_the_size_of_the_bends() {
        let spread = |bend: f64| {
            let rows = axis_rows_with(11, bend);
            let (low, high) = rows
                .iter()
                .fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v), h.max(v)));
            high - low
        };
        let texel_km = FRAC_PI_2 / 2048.0 * EARTH_KM;
        // With no bend, the deepest row moves by no more than the floor of
        // the axis and its wander.
        let (none, one, two) = (spread(0.0), spread(1.0), spread(2.0));
        assert!(none <= 2.0 * texel_km, "{none} km with no bend");
        assert!(one > 3.0 * none.max(texel_km), "{one} km, {none} km");
        assert!(two > 1.5 * one, "{two} km, {one} km");
    }

    #[test]
    fn the_depth_and_the_width_change_along_the_axis_with_the_seed() {
        let spread = |seed: u32| {
            let plan = straight(
                Trench {
                    seed,
                    ..spec(TrenchMargin::Accretionary)
                },
                10752,
                -20.0,
                20.0,
            )
            .plan(0);
            let sections: Vec<Section> = (0..400)
                .map(|k| plan.section(10.0 * f64::from(k), 1.0))
                .collect();
            let range = |f: &dyn Fn(&Section) -> f64| {
                let (l, h) = sections
                    .iter()
                    .fold((f64::MAX, f64::MIN), |(l, h), s| (l.min(f(s)), h.max(f(s))));
                h / l
            };
            let widths: Vec<f64> = sections.iter().map(|s| s.bend).collect();
            (range(&|s| s.depth), range(&|s| s.bend), widths)
        };
        let (depth, width, a) = spread(11);
        assert!(depth > 1.4, "the depth changes by a factor of {depth}");
        assert!(width > 1.3, "the width changes by a factor of {width}");
        let (_, _, b) = spread(12);
        let apart = a
            .iter()
            .zip(&b)
            .map(|(a, b)| (a - b).abs() / a)
            .sum::<f64>()
            / a.len() as f64;
        assert!(apart > 0.05, "the widths differ by {apart} of the width");
    }

    /// The number of fault scarps for each 100 km across the outer slope,
    /// and the RMS of the fault relief, at a distance along the line.
    fn fault_pattern(plan: &TrenchPlan, u_km: f64) -> (f64, f64) {
        let s = plan.section(u_km, 1.0);
        let (from, to) = (0.1 * s.bend, 1.2 * s.bend);
        let mut scarps = 0;
        let (mut sum, mut count) = (0.0, 0.0);
        // Faults die out along the axis, so the pattern takes several
        // places along it.
        for k in 0..20 {
            let u = u_km + 3.0 * f64::from(k);
            let relief: Vec<f64> = (0..((to - from) / 0.1) as usize)
                .map(|i| plan.faults(u, from + 0.1 * i as f64, s))
                .collect();
            let steps = relief.windows(2).map(|w| (w[1] - w[0]).abs());
            // A scarp is a run of steep steps.
            let mut steep = false;
            for d in steps {
                if d > 2.0 && !steep {
                    scarps += 1;
                }
                steep = d > 2.0;
            }
            for r in relief {
                (sum, count) = (sum + r * r, count + 1.0);
            }
        }
        (
            100.0 * f64::from(scarps) / (20.0 * (to - from)),
            (sum / count).sqrt(),
        )
    }

    #[test]
    fn the_fault_spacing_and_throw_are_seeded_and_change_along_the_axis() {
        let of = |seed: u32| {
            straight(
                Trench {
                    seed,
                    ..spec(TrenchMargin::Accretionary)
                },
                10752,
                -20.0,
                20.0,
            )
            .plan(0)
        };
        let patterns: Vec<(f64, f64)> = (0..6)
            .map(|seed| fault_pattern(&of(seed), 1000.0))
            .collect();
        let spread = |f: &dyn Fn(&(f64, f64)) -> f64| {
            let (l, h) = patterns
                .iter()
                .fold((f64::MAX, f64::MIN), |(l, h), p| (l.min(f(p)), h.max(f(p))));
            h / l
        };
        assert!(spread(&|p| p.0) > 1.3, "{patterns:?}");
        assert!(spread(&|p| p.1) > 1.3, "{patterns:?}");
        // Along one stroke, the throw changes.
        let plan = of(3);
        let along: Vec<f64> = (0..8)
            .map(|k| fault_pattern(&plan, 200.0 + 400.0 * f64::from(k)).1)
            .collect();
        let (l, h) = along
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        assert!(h > 1.3 * l, "{along:?}");
    }

    #[test]
    fn a_seamount_at_the_axis_dents_the_inner_wall() {
        let n = 2048;
        let floor = meters_to_level(-3000.0);
        let line = straight(spec(TrenchMargin::Accretionary), n, -10.0, 10.0);
        let plan = line.plan(0);
        let mut flat = Heightmap::new(n, floor);
        let mut mount = Heightmap::new(n, floor);
        // A cone 2,500 m high and 28 km in radius on the incoming plate, 30
        // km from the line.
        let center = lonlat_to_dir(0.0, -(30.0 / EARTH_KM).to_degrees());
        for y in 0..n {
            for x in 0..n {
                let d = crate::math::angle(mount.texel_dir(0, x, y), center) * EARTH_KM;
                if d < 28.0 {
                    let height = 2500.0 * (1.0 - d / 28.0) * LEVELS_PER_M;
                    mount.set(0, x, y, floor + height as u16);
                }
            }
        }
        lay(&mut flat, &line);
        lay(&mut mount, &line);
        let texel_km = FRAC_PI_2 / n as f64 * EARTH_KM;
        let wall = plan.wall_km(0.0, plan.section(0.0, 1.0));
        // The mean level of a band of the inner wall on the overriding
        // plate, at a longitude in degrees, from one texel to 0.6 of the
        // wall past the axis.
        let band = |map: &Heightmap, lon: f64| {
            let x = ((0.5 + lon / 90.0) * n as f64) as i64;
            // The axis bends, so the band starts at the deepest row of the
            // trench on flat ground.
            let axis = (n as i64 / 2 - 40..n as i64 / 2 + 40)
                .min_by_key(|&y| flat.get(0, x, y))
                .unwrap();
            let rows = 1..(0.6 * wall / texel_km).ceil() as i64;
            let count = rows.end - rows.start;
            let sum: f64 = rows
                .map(|r| Elevation::default().meters(map.get(0, x, axis + r)))
                .sum();
            sum / count as f64
        };
        // At the seamount, the wall moves back, so the band is deeper.
        let dent = band(&flat, 0.0) - band(&mount, 0.0);
        assert!(dent > 150.0, "the band is {dent} m deeper at the seamount");
        // Far along the axis, the wall does not change.
        assert_eq!(band(&flat, 4.0), band(&mount, 4.0));
    }

    fn arc_spec(back_arc: bool) -> Trench {
        Trench {
            arc: true,
            back_arc,
            ..spec(TrenchMargin::Eroding)
        }
    }

    /// The large volcanoes of the cells from `from` to `to`.
    fn large(plan: &TrenchPlan, cells: std::ops::Range<i32>) -> Vec<ArcVolcano> {
        let mut out = Vec::new();
        for j in cells {
            let mut cones = [ArcVolcano::default(); CONES];
            if plan.chain(j, &mut cones) > 0
                && unit(hash(j as u32, GAP, 0, plan.seed(SALT_ARC))) >= VOLCANO_GAP
            {
                out.push(cones[0]);
            }
        }
        out
    }

    fn arc_plan(back_arc: bool) -> TrenchPlan {
        TrenchPlan {
            trench: arc_spec(back_arc),
            ..plan(TrenchMargin::Eroding)
        }
    }

    #[test]
    fn the_volcanic_front_is_where_the_plate_is_100_km_deep() {
        for dip in [20.0, 30.0, 45.0] {
            let front = arc_front_km(dip);
            assert!((front * f64::to_radians(dip).tan() - 100.0).abs() < 1e-9);
            let plan = TrenchPlan {
                trench: Trench {
                    dip_deg: dip,
                    ..arc_spec(false)
                },
                ..plan(TrenchMargin::Eroding)
            };
            let (near, far) = (
                (1.0 - FRONT_VARY) * front - FRONT_WANDER_KM,
                (1.0 + FRONT_VARY) * front + FRONT_WANDER_KM + VOLCANO_BEHIND_KM,
            );
            for v in large(&plan, 0..60) {
                assert!(
                    v.y > near && v.y < far,
                    "dip {dip}: a volcano {} km from the axis, the front at {front} km",
                    v.y
                );
            }
            // The mean rise is low far in front of the arc.
            let mean = |y: f64| {
                let sum: f64 = (0..300)
                    .map(|k| plan.arc_m(200.0 + 9.0 * f64::from(k), y, 1.0))
                    .sum();
                sum / 300.0
            };
            let crest = mean(front + PLATFORM_BEHIND_KM);
            let before = mean(front - 90.0);
            assert!(
                before < 0.05 * crest,
                "dip {dip}: {before} m in front, {crest} m"
            );
        }
        // A steeper plate has its arc closer to the axis.
        assert!(arc_front_km(45.0) < arc_front_km(20.0));
    }

    #[test]
    fn most_large_volcanoes_are_50_to_70_km_apart_with_seeded_spacing_and_size() {
        let plan = arc_plan(false);
        let volcanoes = large(&plan, 0..400);
        let mut gaps: Vec<f64> = volcanoes.windows(2).map(|w| w[1].u - w[0].u).collect();
        gaps.sort_by(f64::total_cmp);
        let median = gaps[gaps.len() / 2];
        assert!(
            (50.0..=70.0).contains(&median),
            "a median gap of {median} km"
        );
        // The spacing is not even: some neighbors are close, and some
        // stretches have no large volcano.
        assert!(gaps[gaps.len() / 10] < 40.0, "{gaps:?}");
        assert!(gaps[gaps.len() * 9 / 10] > 80.0, "{gaps:?}");
        let heights: Vec<f64> = volcanoes.iter().map(|v| v.height).collect();
        let (low, high) = heights
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        assert!(high - low > 1500.0, "from {low} m to {high} m");
        // Smaller cones cluster around the large volcanoes, and the cells
        // have different numbers of cones.
        let counts: Vec<usize> = (0..100).map(|j| plan.volcanoes(j).1).collect();
        assert!(counts.iter().sum::<usize>() > 400, "{counts:?}");
        assert!(counts.iter().min() < counts.iter().max());
        // Another seed gives other volcanoes.
        let other = TrenchPlan {
            trench: Trench {
                seed: 12,
                ..plan.trench
            },
            ..plan.clone()
        };
        let (a, b) = (large(&plan, 0..20), large(&other, 0..20));
        assert!(a.iter().zip(&b).any(|(a, b)| a.u != b.u));
    }

    #[test]
    fn the_arc_is_a_raised_ridge_with_volcanoes_on_it() {
        let plan = arc_plan(false);
        // The mean rise across the arc has its crest near the front.
        let front = arc_front_km(30.0);
        let mean = |y: f64| {
            let sum: f64 = (0..300)
                .map(|k| plan.arc_m(200.0 + 9.0 * f64::from(k), y, 1.0))
                .sum();
            sum / 300.0
        };
        let (best, y) = (0..140)
            .map(|i| {
                let y = front - 60.0 + f64::from(i);
                (mean(y), y)
            })
            .fold((f64::MIN, 0.0), |a, b| if b.0 > a.0 { b } else { a });
        assert!(best > 800.0, "a ridge {best} m high");
        assert!(
            (y - front).abs() < 40.0,
            "the crest at {y} km, the front at {front} km"
        );
        // The large volcanoes stand high above the mean of the ridge.
        let tallest = large(&plan, 0..20)
            .into_iter()
            .max_by(|a, b| a.height.total_cmp(&b.height))
            .unwrap();
        let top = plan.arc_m(tallest.u, tallest.y, 1.0);
        assert!(
            top > mean(tallest.y) + 1000.0,
            "a volcano {top} m high, the ridge {} m",
            mean(tallest.y)
        );
        // With no arc, nothing rises.
        let none = TrenchPlan {
            trench: spec(TrenchMargin::Eroding),
            ..plan.clone()
        };
        assert_eq!(none.arc_m(tallest.u, tallest.y, 1.0), 0.0);
    }

    #[test]
    fn a_stratovolcano_is_a_steep_cone_steeper_than_a_shield() {
        let plan = arc_plan(false);
        const SHIELD_RATIO: f64 = 0.09;
        let mut calderas = 0;
        for v in large(&plan, 0..40) {
            // The mean slope of the upper half of the flank, along each of
            // four directions.
            for (du, dy) in [(1.0, 0.0), (0.0, 1.0), (-1.0, 0.0), (0.0, -1.0)] {
                let mut r = v.caldera[0];
                while TrenchPlan::cone(&v, du * r, dy * r) > 0.5 * v.height {
                    r += 0.05;
                }
                let upper = 0.001 * (0.5 * v.height) / (r - v.caldera[0]).max(0.05);
                assert!(upper > 1.8 * SHIELD_RATIO, "an upper slope of {upper}");
            }
            // The flank is concave: steeper near the summit.
            let slope = |q: f64| {
                let (a, b) = (q * v.radius, (q + 0.05) * v.radius);
                (TrenchPlan::cone(&v, a, 0.0) - TrenchPlan::cone(&v, b, 0.0)) / (b - a)
            };
            assert!(slope(0.2) > 1.5 * slope(0.8));
            // A caldera has a floor below its rim.
            if v.caldera[0] > 0.0 {
                calderas += 1;
                let rim = TrenchPlan::cone(&v, v.caldera[0], 0.0);
                assert!(TrenchPlan::cone(&v, 0.0, 0.0) < rim - 0.04 * v.height);
            }
        }
        assert!(calderas > 3, "{calderas} calderas");
    }

    #[test]
    fn the_back_arc_basin_spreads_from_an_axis_with_the_ridge_model() {
        let plan = TrenchPlan {
            trench: arc_spec(true),
            ..plan(TrenchMargin::Eroding)
        };
        let axis = |u_km: f64| plan.back_axis_km(u_km);
        let mut away = Vec::new();
        for k in 0..200 {
            let u_km = 300.0 + 11.0 * f64::from(k);
            let a = axis(u_km);
            let floor = |d: f64| plan.back_arc(u_km, a + d, 1.0, [0.0; 2]).map(|b| b.floor_m);
            // The floor near the axis has the depth of young floor, with
            // the axial valley.
            let b = plan.back_arc(u_km, a, 1.0, [0.0; 2]).unwrap();
            let (weight, at_axis) = (b.weight, b.floor_m);
            assert!((weight - 1.0).abs() < 1e-9);
            assert!(
                at_axis < -3500.0 && at_axis > -4100.0,
                "the axis at {at_axis} m"
            );
            // The basin pinches in places, so the floor away from the axis
            // is where each side is wide.
            if plan.arc_half_km(u_km).min(plan.back_half_km(u_km)) > 80.0 {
                away.push((floor(-50.0).unwrap(), floor(50.0).unwrap()));
            }
            // Past the basin, the ground does not change.
            let widest = BACK_HALF_KM * (1.0 + BACK_HALF_VARY.iter().map(|v| v.0).sum::<f64>())
                + BACK_RAGGED.iter().map(|v| v.0).sum::<f64>();
            let past = plan.back_arc(u_km, a - widest - 1.0, 1.0, [0.0; 2]);
            assert!(past.is_none_or(|b| b.weight == 0.0));
        }
        assert!(away.len() > 20, "{} wide places", away.len());
        // The floor sinks with its age on each side of the axis: 2 Myr of
        // floor is deeper than the crest of the age curve.
        let mean = |side: usize| {
            away.iter()
                .map(|p| if side == 0 { p.0 } else { p.1 })
                .sum::<f64>()
                / away.len() as f64
        };
        let young = -gdh1_depth(0.0) - BACK_DEEPER_M;
        assert!(
            mean(0) < young - 200.0 && mean(1) < young - 200.0,
            "{} m, {} m",
            mean(0),
            mean(1)
        );
        // Abyssal hills make the floor rough along the axis.
        let along: Vec<f64> = (0..200)
            .map(|k| {
                let u = 1000.0 + f64::from(k);
                let y = axis(u) + 0.5 * plan.back_half_km(u);
                plan.back_arc(u, y, 1.0, [0.0; 2]).unwrap().floor_m
            })
            .collect();
        let (low, high) = along
            .iter()
            .fold((f64::MAX, f64::MIN), |(l, h), &v| (l.min(v), h.max(v)));
        assert!(high - low > 100.0, "hills of {} m", high - low);
        // The basin needs the arc.
        let alone = TrenchPlan {
            trench: Trench {
                arc: false,
                ..plan.trench
            },
            ..plan.clone()
        };
        assert!(
            alone
                .back_arc(1000.0, axis(1000.0), 1.0, [0.0; 2])
                .is_none()
        );
    }

    /// The plan of a long straight line with an arc and a back-arc basin
    /// with `far_side`, with a radius that holds the far side inside
    /// the brush.
    fn far_plan(far_side: FarSide) -> TrenchPlan {
        let plan = plan(TrenchMargin::Eroding);
        TrenchPlan {
            trench: Trench {
                radius: TRENCH_LINE_RADIUS,
                far_side,
                ..arc_spec(true)
            },
            ..plan
        }
    }

    /// The elevation in meters after the stroke `y` kilometers behind the
    /// axis, on ground at `ground_m`.
    fn after(plan: &TrenchPlan, u_km: f64, y: f64, ground_m: f64) -> f64 {
        let start = meters_to_level(ground_m);
        Elevation::default().meters(plan.level(start, at(plan, u_km, -y), Bends::default(), 0.0))
    }

    /// The mean of `f` over 200 places along the line, `y` kilometers past
    /// the far edge of the basin.
    fn mean_past(plan: &TrenchPlan, y: f64, f: impl Fn(f64, f64) -> f64) -> f64 {
        let sum: f64 = (0..200)
            .map(|k| {
                let u = 300.0 + 13.0 * f64::from(k);
                f(u, plan.back_axis_km(u) + plan.back_half_km(u) + y)
            })
            .sum();
        sum / 200.0
    }

    #[test]
    fn only_islands_of_a_remnant_arc_reach_the_sea_and_no_flat_top_cuts_the_ground() {
        let plan = far_plan(FarSide::RemnantArc);
        let mut islands = 0;
        for ground in [-5000.0, -4000.0, -3000.0, -1500.0, -300.0] {
            for j in 0..40 {
                let (list, count) = plan.remnant_cones(j);
                for (v, _) in &list[..count] {
                    let top = after(&plan, v.u, v.y, ground);
                    let back = plan.back_arc(v.u, v.y, 1.0, [0.0; 2]).unwrap();
                    islands += usize::from(top > 0.0);
                    if top > 0.0 {
                        assert!(ground > -5000.0, "an island on ground at {ground} m");
                        assert!(back.isle_m > 0.0, "land that is not an island");
                    }
                    if v.y > plan.back_axis_km(v.u) + plan.back_half_km(v.u) + 40.0 {
                        assert!(top >= ground - 1.0, "{top} m is a cut in {ground} m");
                    }
                }
            }
        }
        assert!(islands > 0);
    }

    #[test]
    fn a_basin_against_a_continent_opens_the_land_and_lifts_a_shoulder() {
        let plan = far_plan(FarSide::Continent);
        let land = 300.0;
        // The trench does not change the land, and the arc rises on it.
        let mean_at = |y: f64| {
            let sum: f64 = (0..200)
                .map(|k| after(&plan, 300.0 + 13.0 * f64::from(k), y, land))
                .sum();
            sum / 200.0
        };
        assert!(mean_at(5.0) >= land, "the trench lowered the land");
        assert!(mean_at(arc_front_km(30.0) + 10.0) > land + 500.0);
        // The basin opens the land down to its floor.
        let axis = |u: f64| after(&plan, u, plan.back_axis_km(u) + 30.0, land);
        let deep = (0..200)
            .map(|k| axis(300.0 + 13.0 * f64::from(k)))
            .sum::<f64>()
            / 200.0;
        assert!(deep < -2000.0, "the basin at {deep} m");
        // Past the basin, a terrace, a steep slope, a new coast, and a
        // shoulder behind it.
        let past = |y: f64| mean_past(&plan, y, |u, y| after(&plan, u, y, land));
        let terrace = past(0.3 * TERRACE_KM);
        assert!(
            (-1900.0..-700.0).contains(&terrace),
            "the terrace at {terrace} m"
        );
        let coast = |u: f64, y: f64| after(&plan, u, y, land);
        let (mut shoulders, mut lows) = (0.0, 0.0);
        for k in 0..200 {
            let u = 300.0 + 13.0 * f64::from(k);
            let edge = plan.back_axis_km(u) + plan.back_half_km(u);
            // The coast: the first place past the basin above the sea.
            let shore = (0..400)
                .map(|i| edge + 0.5 * f64::from(i))
                .find(|&y| coast(u, y) > 0.0)
                .expect("a coast");
            // The slope goes down to the terrace within 50 km of the coast.
            let low = (0..=50)
                .map(|i| coast(u, shore - f64::from(i)))
                .fold(f64::MAX, f64::min);
            assert!(low < -600.0, "at {u} km, {low} m");
            lows += low;
            shoulders += coast(u, shore + SHOULDER_IN_KM + 10.0) - land;
        }
        assert!(lows / 200.0 < -1200.0, "a mean low of {} m", lows / 200.0);
        let shoulder = shoulders / 200.0;
        assert!(shoulder > 250.0, "a shoulder of {shoulder} m");
        // Far behind the coast, the land does not change.
        let far = mean_past(&plan, 400.0, |u, y| after(&plan, u, y, land));
        assert!((far - land).abs() < 1.0, "{far} m far behind the coast");
    }

    #[test]
    fn the_volcanoes_above_the_sea_erode_and_the_sea_floor_does_not() {
        use crate::flow::WindowHeights;
        let n = 1024;
        let line = straight(arc_spec(false), n, -6.0, 6.0);
        let floor = meters_to_level(-1500.0);
        let lay_eroded = |amount: f64| {
            let mut map = Heightmap::new(n, floor);
            let window = trench_window(&line, n);
            let mut erosion = Erosion::window_alone(&WindowHeights::new(&map, window));
            erosion.set_branching(line.spec().seed, 0.5);
            let step = erode_trench(&mut erosion, &line, amount);
            map.begin_stroke();
            let mut from = 0;
            while from < line.len() {
                let plan = line.plan(from);
                map.trench(&plan);
                from = plan.end;
            }
            map.erode(&step);
            map.end_stroke();
            levels(&map)
        };
        let (raw, eroded) = (lay_eroded(0.0), lay_eroded(1.0));
        let sea = Elevation::default().sea_level() as u16;
        let (mut dropped, mut above) = (0.0, 0);
        for (&a, &b) in raw.iter().zip(&eroded) {
            if a < sea {
                assert_eq!(a, b, "the sea floor changed");
            } else {
                assert!(b <= a && b >= sea - 1);
                dropped += f64::from(a - b);
                above += 1;
            }
        }
        assert!(above > 50, "{above} texels above the sea");
        assert!(
            dropped / f64::from(above) > 5.0,
            "a mean drop of {} levels",
            dropped / f64::from(above)
        );
    }
}
