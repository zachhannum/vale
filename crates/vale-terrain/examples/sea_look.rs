//! Paints a sea floor brush mode at the scale of the app and saves it next
//! to a GEBCO region at the same cell size, for a comparison by eye.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example sea_look -- MODE [SEED]
//! ```
//!
//! MODE is `abyssal`, `seamounts`, `ridge`, `plateau`, `scarp`, `trench`,
//! `backarc`, `hotspot`, `margin`, `chain`, `islands`, or `all`. SEED is 0 if it is not given. The picture
//! is `target/sea-look/MODE-SEED.png`, with the painted floor on the left.
//! The GEBCO regions go to `target/gebco/look`, and `curl` fetches each
//! region that is not there yet.
//!
//! The scale of the app is a world radius of 6,371 km and a face of 8,192
//! texels. Each mode has the default settings of the app, with a hardness of
//! 0.3 and a flow of 1. The Margin mode paints along the outer edge of a
//! shelf. The Trench mode has its arc on, and it paints over abyssal hills
//! and seamounts on the incoming plate. The mode `backarc` is the Trench
//! mode with its back-arc basin on, next to the Mariana Trough. The variables
//! `SEA_LOOK_DIP` and `SEA_LOOK_GAP` set the dip in degrees and the gap in
//! kilometers. With `SEA_LOOK_CONTINENT` set, the far side is a continent.
//! `SEA_LOOK_FLOOR` sets the depth of the floor in meters.
//! `SEA_LOOK_RADIUS` sets the brush radius, and `SEA_LOOK_LENGTH` sets the
//! length of the stroke, in kilometers.
//!
//! With the feature `gpu` and the variable `SEA_LOOK_GPU` set, the modes
//! `ridge`, `seamounts`, `abyssal`, and `plateau` paint with the GPU shader in place of
//! the CPU steps:
//!
//! ```sh
//! SEA_LOOK_GPU=1 cargo run --release -p vale-terrain --features gpu --example sea_look -- ridge
//! ```
//!
//! The mode `chain` is the Hotspot track mode with its reefs on, along a
//! stroke of 2,550 km, next to the Hawaiian Ridge from Kure Atoll to the
//! Big Island, with cells of 6 km. The mode `islands` is the stroke of
//! `chain` around its highest island from 2.8 to 7.8 million years old,
//! next to Kauai and Oahu, with cells of 463 m. The mode `islandshort` is
//! the Island chain mode along a short stroke of 150 km, next to Bali. The
//! mode `islandbig` is a short stroke of 450 km at three times the default
//! brush radius. The mode `areaisland` is the Mountains mode on a band 25
//! km wide along a narrow island, with no erosion, as the app lays it, next
//! to Crete. With the variable `SEA_LOOK_TINTS` set, the pictures have
//! flat colors in steps of 250 m and no hillshade.
//!
//! The modes `island`, `islandbranch`, `islandsmall`, and `islandlarge` are
//! the Island mode on a painted blob, on a painted area with two arms, on
//! the blob at 0.45 times its size, and on the blob at 2.5 times its size.
//! The mode `islandlaid` is `island` without its erosion.
//! The modes `islandcap` and `islandcapmid` are the Island chain mode
//! along a stroke of 2,200 km, at the largest brush radius of 200 km and
//! at half of it. The modes `islandhuge` and `islandhugemid` are the Island
//! mode on the area that a brush of 500 km and of 250 km paints along the
//! same stroke.
//! The modes `islandmid`, `islandlong`, `islandhook`, `islandpeninsulas`,
//! `islandlagoon`, and `islandtwo` are islands of the size of the Island
//! chain: the blob at 0.3 times its size, a long thin island, a hooked
//! island, an island with five peninsulas, a ring around a lagoon, and two
//! pieces in one area, each in a frame of 475 km. The mode `islandtiny` is
//! the blob at 0.1 times its size, about 55 km across, in a frame of 237 km,
//! next to Mauritius.
//! The variable `SEA_LOOK_FOLLOW` sets how closely the island modes follow
//! the paint, from 0 to 1, and the variable `SEA_LOOK_LAID` leaves out
//! their erosion.
//! The mode `areahigh` is the Mountains mode on the blob of `areablob`,
//! with no erosion, as the app lays it, on high ground in a layer with a
//! top of 9,000 m. The variable `SEA_LOOK_GROUND` sets the ground in meters,
//! 4,000 m if it is not set, and `SEA_LOOK_HEIGHT` sets the Height setting,
//! 7,000 m if it is not set. The variable `SEA_LOOK_TOP` sets the height of
//! the palest land tint, 3,000 m if it is not set.
//! The mode `arearise` is the same stroke on a broad rise in ground at
//! 200 m, with a top at `SEA_LOOK_GROUND`, 1,500 m if it is not set, and a
//! Height of `SEA_LOOK_HEIGHT`, 3,000 m if it is not set. The variable
//! `SEA_LOOK_SHIFT` moves the rise east by that many kilometers, 20 km if
//! it is not set, and `SEA_LOOK_RANGE_TOP` sets the top of the elevation
//! range, 6,000 m if it is not set.
//! The mode `areafront` is a band 150 km wide along the front of a
//! plateau, with no erosion. The plains are at 200 m, the plateau is at
//! `SEA_LOOK_GROUND`, 5,000 m if it is not set, and the front is 20 km
//! wide. The Relief is `SEA_LOOK_HEIGHT`, 3,000 m if it is not set, and the
//! top of the range is 9,000 m.
//! The mode `arearidge` is a band 60 km wide along a ridge of an island
//! 100 km wide, with no erosion. The ridge is at `SEA_LOOK_GROUND`, 1,300 m
//! if it is not set, and the Height is `SEA_LOOK_HEIGHT`, 1,051 m if it is
//! not set.
//!
//! The mode `coastline` is one stroke of the Coastline mode along a wavy
//! coast with slopes of 3 m per km and eroded hills of 500 m on the land,
//! next to the coast of Maine. The mode `coastbase` is that coast before
//! the stroke. The mode `coastria` is the stroke with rias along the
//! rivers, next to Galicia. The mode `fjords` is the stroke with fjords
//! along a coast with slopes of 8 m per km up to 1,000 m and eroded mountains
//! of 1,200 m,
//! next to western Norway, and `fjordbase` is that coast before the stroke.
//! The coasts have the rivers of the app: a channel map and a window of
//! small rivers. The variable `SEA_LOOK_PARTICLES` sets the number of steps
//! of Erode with particles on the land before the stroke, 0 if it is not set. The variable `SEA_LOOK_MOVE` sets the largest move of the
//! shore, 30 km if it is not set, and `SEA_LOOK_RADIUS` sets the brush
//! radius, both in kilometers. The variable `SEA_LOOK_FEATURE` sets the
//! largest feature in kilometers. If it is not set, the feature follows the
//! brush radius, as in the app. The variable `SEA_LOOK_SLOPE` sets the slope
//! of the coast in meters per kilometer, `SEA_LOOK_PROFILE` gives the
//! ground the profile `beach`, `cliffs`, or `shelf`, and `SEA_LOOK_FLOW`
//! sets the flow of each stamp, 0.3 if it is not set, as for a mouse in the
//! app. The variables `SEA_LOOK_INLET_WIDTH`, `SEA_LOOK_INLET_DEPTH`, and
//! `SEA_LOOK_INLET_REACH` set the width of the inlets in kilometers, and
//! their depth and reach in meters. The variable `SEA_LOOK_DETAIL` sets the
//! weight of each octave of the noise as a part of the octave before it.
//! Each stroke ends with `Heightmap::fill_coast_holes`.
//!
//! The modes `hotspot`, `chain`, and `islands` paint on a flat floor at
//! -5,000 m, -5,448 m, and -5,448 m. The variable `SEA_LOOK_FLOOR` sets the
//! depth of the floor in meters. With the variable `SEA_LOOK_UNEVEN` set,
//! the floor is uneven: broad relief of about 1,500 m up and down over a few
//! hundred kilometers around that depth, a ridge across the stroke 500 km
//! west of the middle, and a step 1,200 m up 400 km east of the middle. With
//! the variable `SEA_LOOK_FLAT_AGE` set, the chains of the hotspot modes are
//! non-age-progressive, and `SEA_LOOK_CHAIN_AGE` sets the age of such a
//! chain in millions of years. The variable `SEA_LOOK_SPACING` sets their
//! Spacing.
//!
//! The variable `SEA_LOOK_RADIUS` sets the brush radius of the modes
//! `seamounts`, `abyssal`, and `plateau` in kilometers, 150 km if it is not set. Their
//! strokes grow with the radius. The variable `SEA_LOOK_AT` sets the center
//! of the picture in kilometers east and north and its cell in meters, for
//! example `0,0,6000`. The variables `SEA_LOOK_DENSITY`, `SEA_LOOK_HEIGHT`,
//! and `SEA_LOOK_AGE` set the Density, the Height in meters, and the Age in
//! millions of years of the mode `seamounts`: 50, 400 m, and 60 if they are
//! not set. The variable `SEA_LOOK_SECONDS` sets the time of the brush of the
//! mode `plateau` at each place of its path, in seconds.

use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Arc;

use vale_terrain::math::{V3, add, angle, cross, lonlat_to_dir, normalize, scale};
use vale_terrain::{
    AbyssalHills, AbyssalStroke, CHANNEL_WIDTH_KM, ChainWork, ChannelShape, CoastPreset,
    CoastProfile, CoastSide, Elevation, Erosion, FLOODPLAIN_KM, FarSide, HOTSPOT_CHAIN_AGE_MYR,
    HOTSPOT_HEIGHT_M, HOTSPOT_RADIUS_KM, HOTSPOT_SPACING, HOTSPOT_SPEED_MM, Heightmap, Hotspot,
    HotspotLine, ISLANDS_HEIGHT_M, ISLANDS_LAND, ISLANDS_RADIUS_KM, IslandErosion, IslandLine,
    Islands, LINE_SPACING, Limits, MAX_RIDGE_RADIUS, Margin, MarginStroke, PLATEAU_AGE_MYR,
    PLATEAU_HEIGHT_M, PLATEAU_RATE, Patch, PenPlace, Plateau, PlateauStroke, Rain, RangeMode,
    Ridge, RidgeLine, SCARP_DROP_M, SCARP_WIDTH_KM, SEAMOUNT_RATE, SWELL_REACH, Scarp, ScarpStroke,
    SeamountStroke, Seamounts, TRENCH_LINE_RADIUS, Trench, TrenchLine, TrenchMargin, TrenchSide,
    Window, WindowHeights, erode_islands, erode_margin, erode_trench, hotspot_windows,
    margin_window, refine_island, trench_window,
};
use vale_terrain::{
    CoarseHeights, FJORD_DEPTH_M, FJORD_REACH_M, FJORD_WIDTH_KM, FlowMap, Inlet, InletKind,
    RIA_DEPTH_M, RIA_REACH_M, RIA_WIDTH_KM, window_channels,
};
use vale_terrain::{ErodeBrush, Mode, ParticleBrush, ParticleSettings, Stamp};
use vale_terrain::{
    ISLAND_FOLLOW, Island, IslandArea, erode_island, island_fine_window, island_window,
};
use vale_terrain::{
    MOUNTAINS_HEIGHT_M, MountainArea, Mountains, erode_mountains, mountains_window,
};

/// The radius of the world, in kilometers.
const KM: f64 = 6371.0;
/// The face size of the heightmap, in texels.
const FACE: usize = 8192;
/// The cell of each picture, in meters: the GEBCO grid at a stride of 3.
const CELL_M: f64 = 1390.0;
/// The stride of the GEBCO grid and the cell of the picture of the whole
/// chain of the mode `chain`.
const CHAIN_STRIDE: usize = 13;
const CHAIN_CELL_M: f64 = 6020.0;
/// The side of each picture, in cells.
const SIZE: usize = 512;
const HARDNESS: f64 = 0.3;
const FLOW: f64 = 1.0;
/// The flow of a stamp of the Coastline mode that a mouse paints in the app.
const COAST_FLOW: f64 = 0.3;
/// The erosion setting of the app.
const EROSION: f64 = 0.5;
/// The spacing of the stamps of the stamp modes, as a part of the radius.
const STAMP_SPACING: f64 = 0.12;
/// The brush radius of the stamp modes, in kilometers.
const BRUSH_KM: f64 = 150.0;
/// The radius of the curve of the trench stroke, in kilometers.
const TRENCH_CURVE_KM: f64 = 1500.0;
/// The distance east of the middle of the trench of the back-arc picture,
/// in kilometers. In the Mariana region, the trench is about this far east
/// of the middle, and the trough is near the middle.
const BACK_ARC_TRENCH_KM: f64 = 300.0;

/// A GEBCO region: the name, and the center as a longitude and a latitude.
struct Region(&'static str, f64, f64);

const MODES: [(&str, Region); 57] = [
    ("coastbase", Region("maine", -68.6, 44.0)),
    ("coastline", Region("maine", -68.6, 44.0)),
    ("coastria", Region("galicia", -8.8, 42.5)),
    ("fjordbase", Region("norway", 5.5, 61.0)),
    ("fjords", Region("norway", 5.5, 61.0)),
    ("abyssal", Region("epr", -105.35, 11.6)),
    ("seamounts", Region("epr", -105.35, 11.6)),
    ("ridge", Region("mar", -45.0, 26.5)),
    ("plateau", Region("manihiki", -161.0, -11.0)),
    ("scarp", Region("manihiki", -161.0, -11.0)),
    ("trench", Region("aleutian", -172.0, 51.0)),
    ("backarc", Region("mariana", 144.5, 18.0)),
    ("hotspot", Region("hawaii", -157.3, 20.6)),
    ("margin", Region("useast", -72.4, 38.3)),
    ("chain", Region("hawaiian-ridge", -164.4, 24.0)),
    ("islands", Region("kauai-oahu", -158.75, 21.75)),
    ("islandchain", Region("lesser-sunda", 119.0, -8.7)),
    ("islandnear", Region("lombok-sumbawa", 117.4, -8.6)),
    ("islandclose", Region("lombok", 116.35, -8.5)),
    ("islandarc", Region("japan", 137.5, 37.0)),
    ("islandshort", Region("bali", 115.1, -8.4)),
    ("islandbig", Region("lesser-sunda", 119.0, -8.7)),
    ("area", Region("alps", 10.0, 46.4)),
    ("areafar", Region("alps-far", 11.0, 45.5)),
    ("areabranch", Region("alps", 10.0, 46.4)),
    ("areablob", Region("alps", 10.0, 46.4)),
    ("areasmall", Region("alps", 10.0, 46.4)),
    ("areatiny", Region("basin-range", -116.5, 39.5)),
    ("areabasins", Region("basin-range", -116.5, 39.5)),
    ("areapaint", Region("alps", 10.0, 46.4)),
    ("areaover", Region("alps", 10.0, 46.4)),
    ("areacoast", Region("alps", 10.0, 46.4)),
    ("areahills", Region("alps", 10.0, 46.4)),
    ("island", Region("crete", 24.9, 35.2)),
    ("islandmid", Region("crete", 24.9, 35.2)),
    ("islandlong", Region("evia", 23.8, 38.6)),
    ("islandhook", Region("new-britain", 151.0, -5.5)),
    ("islandpeninsulas", Region("halmahera", 128.0, 1.0)),
    ("islandlagoon", Region("kwajalein", 167.4, 9.0)),
    ("islandtwo", Region("corsica-sardinia", 9.1, 41.0)),
    ("islandbranch", Region("sulawesi", 121.0, -1.5)),
    ("islandsmall", Region("corsica", 9.1, 42.1)),
    ("islandtiny", Region("mauritius", 57.57, -20.28)),
    ("islandlarge", Region("madagascar", 46.9, -19.0)),
    ("islandcap", Region("lesser-sunda", 119.0, -8.7)),
    ("islandcapmid", Region("lesser-sunda", 119.0, -8.7)),
    ("islandhuge", Region("madagascar", 46.9, -19.0)),
    ("islandhugemid", Region("madagascar", 46.9, -19.0)),
    ("islandlaid", Region("crete", 24.9, 35.2)),
    ("tibet", Region("tibet", 87.0, 32.5)),
    ("tibetnear", Region("everest", 86.9, 28.6)),
    ("tibetfar", Region("tibet-far", 87.0, 32.5)),
    ("areaisland", Region("crete", 24.9, 35.25)),
    ("areahigh", Region("alps", 10.0, 46.4)),
    ("arearise", Region("alps", 10.0, 46.4)),
    ("arearidge", Region("crete", 24.9, 35.25)),
    ("areafront", Region("everest", 86.9, 28.6)),
];

/// The stroke of the mode `chain`, in kilometers east and north of the
/// middle, from its old end to the hotspot. It has the trend of the
/// Hawaiian Ridge.
const CHAIN_STROKE: [(f64, f64); 2] = [(-1200.0, 500.0), (1150.0, -490.0)];

/// The stroke of the modes `islandchain` and `islandnear`, in kilometers
/// east and north of the middle. It has a gentle curve, as the Lesser Sunda
/// Islands have.
const ISLAND_STROKE: [(f64, f64); 9] = [
    (-1100.0, 130.0),
    (-825.0, 50.0),
    (-550.0, -5.0),
    (-275.0, -40.0),
    (0.0, -50.0),
    (275.0, -40.0),
    (550.0, -5.0),
    (825.0, 50.0),
    (1100.0, 130.0),
];

/// The stroke of the mode `islandarc`, in kilometers east and north of the
/// middle: a long arc, as the islands of Japan are.
const ARC_STROKE: [(f64, f64); 8] = [
    (-850.0, -700.0),
    (-500.0, -480.0),
    (-150.0, -330.0),
    (150.0, -150.0),
    (330.0, 150.0),
    (450.0, 500.0),
    (650.0, 800.0),
    (900.0, 1000.0),
];

/// The stroke of the mode `islandshort`, in kilometers east and north of
/// the middle: a short line of 150 km, as a tap of the pen gives.
const SHORT_STROKE: [(f64, f64); 2] = [(-75.0, 0.0), (75.0, 0.0)];
/// The stroke of the mode `islandbig`: a short line at three times the
/// default brush radius.
const BIG_STROKE: [(f64, f64); 2] = [(-225.0, 0.0), (225.0, 0.0)];
const BIG: f64 = 3.0;
/// The stroke of the modes `islandcap` and `islandhuge`: a line of
/// 2,200 km, 20 degrees of the equator.
const LONG_STROKE: [(f64, f64); 2] = [(-1100.0, 0.0), (1100.0, 0.0)];
/// The largest brush radius of the Island chain mode and of the Island
/// mode, in kilometers.
const CHAIN_CAP_KM: f64 = 200.0;
const ISLAND_CAP_KM: f64 = 500.0;

/// The area that a brush of `radius_km` paints along `LONG_STROKE`.
fn long_band(radius_km: f64) -> Vec<(f64, f64)> {
    let half = LONG_STROKE[1].0;
    let arc = |from: f64, x: f64| {
        (0..=12).map(move |k| {
            let a = from + std::f64::consts::PI * f64::from(k) / 12.0;
            (x + radius_km * a.cos(), radius_km * a.sin())
        })
    };
    let east = arc(-std::f64::consts::FRAC_PI_2, half);
    let west = arc(std::f64::consts::FRAC_PI_2, -half);
    east.chain(west).collect()
}

/// The stroke of the mountain modes, in kilometers east and north of the
/// middle: a gentle arc of 1,500 km.
const RANGE_STROKE: [(f64, f64); 7] = [
    (-750.0, -250.0),
    (-500.0, -60.0),
    (-250.0, 40.0),
    (0.0, 70.0),
    (250.0, 40.0),
    (500.0, -60.0),
    (750.0, -250.0),
];

/// The ring of the mode `area`: a painted band along `RANGE_STROKE`, wide
/// in places and narrow in others, with round ends.
fn band_ring() -> Vec<V3> {
    band_ring_to(1.0)
}

/// The ring of the band painted up to a part of its length.
fn band_ring_to(part: f64) -> Vec<V3> {
    let all = path(&RANGE_STROKE, 10.0 / KM);
    let total = all.len();
    let n = ((total as f64 * part) as usize).clamp(3, total);
    let pts = &all[..n];
    let width = |t: f64, side: f64| {
        let wave = |f: f64, p: f64| (std::f64::consts::TAU * (f * t + p)).sin();
        if side > 0.0 {
            95.0 + 35.0 * wave(1.3, 0.1) + 20.0 * wave(3.1, 0.4)
        } else {
            80.0 + 30.0 * wave(1.7, 0.6) + 15.0 * wave(4.3, 0.2)
        }
    };
    // Each end is round, as the end of a stroke of a round brush. The end
    // of the paint moves on as the paint grows, and the start stays.
    let round = |k: usize| {
        let m = 10.0;
        let x = (1.0 - k as f64 / m).max(0.0);
        (1.0 - x * x).sqrt()
    };
    let side_point = |i: usize, side: f64| {
        let t = i as f64 / (total - 1) as f64;
        let (a, b) = (pts[i.saturating_sub(1)], pts[(i + 1).min(n - 1)]);
        let left = scale(
            normalize(cross(normalize(add(b, scale(a, -1.0))), pts[i])),
            -1.0,
        );
        let cap = round(i).min(round(n - 1 - i)).max(0.05);
        normalize(add(pts[i], scale(left, side * width(t, side) * cap / KM)))
    };
    let mut ring: Vec<V3> = (0..n).map(|i| side_point(i, 1.0)).collect();
    ring.extend((0..n).rev().map(|i| side_point(i, -1.0)));
    ring
}

/// A ring of places in kilometers east and north of the middle.
fn ring_of(places: &[(f64, f64)]) -> Vec<V3> {
    places.iter().map(|&(e, n)| at(e, n)).collect()
}

/// The ring of the mode `areabranch`: a range that splits into two arms,
/// as a user paints it.
const BRANCH_RING: [(f64, f64); 18] = [
    (-420.0, -120.0),
    (-300.0, -40.0),
    (-120.0, -20.0),
    (40.0, 40.0),
    (180.0, 150.0),
    (330.0, 260.0),
    (380.0, 200.0),
    (250.0, 60.0),
    (160.0, -10.0),
    (300.0, -60.0),
    (420.0, -170.0),
    (360.0, -240.0),
    (200.0, -150.0),
    (60.0, -110.0),
    (-100.0, -130.0),
    (-260.0, -170.0),
    (-380.0, -230.0),
    (-450.0, -190.0),
];

/// The ring of the plateau modes: a wide area of 1,900 by 900 km, about
/// the size of Tibet.
const PLATEAU_RING: [(f64, f64); 12] = [
    (-950.0, -150.0),
    (-700.0, 250.0),
    (-300.0, 420.0),
    (200.0, 450.0),
    (650.0, 350.0),
    (950.0, 150.0),
    (900.0, -200.0),
    (550.0, -380.0),
    (100.0, -450.0),
    (-350.0, -420.0),
    (-750.0, -400.0),
    (-950.0, -300.0),
];

/// The ring of the mode `areablob`: a broad, uneven massif.
const BLOB_RING: [(f64, f64); 12] = [
    (-250.0, -60.0),
    (-180.0, 120.0),
    (-40.0, 190.0),
    (90.0, 140.0),
    (230.0, 170.0),
    (290.0, 40.0),
    (220.0, -90.0),
    (240.0, -210.0),
    (80.0, -230.0),
    (-60.0, -170.0),
    (-160.0, -200.0),
    (-260.0, -150.0),
];

/// The stroke of the mode `areaisland`, in kilometers east and north of
/// the middle, and the radius of its band.
const ISLAND_RIDGE: [(f64, f64); 5] = [
    (-95.0, -10.0),
    (-50.0, 5.0),
    (0.0, 0.0),
    (50.0, 8.0),
    (95.0, -5.0),
];
const ISLAND_BAND_KM: f64 = 12.5;

/// The ring of a band with a radius along a stroke, with round ends.
fn band_along(stroke: &[(f64, f64)], radius_km: f64) -> Vec<V3> {
    let pts = path(stroke, 2.0 / KM);
    let n = pts.len();
    let side = |i: usize, sign: f64| {
        let (a, b) = (pts[i.saturating_sub(1)], pts[(i + 1).min(n - 1)]);
        let left = normalize(cross(pts[i], normalize(add(b, scale(a, -1.0)))));
        normalize(add(pts[i], scale(left, sign * radius_km / KM)))
    };
    let mut ring: Vec<V3> = (0..n).map(|i| side(i, 1.0)).collect();
    let cap = |c: V3, dir: V3, from: V3| {
        // Half a circle around `c`, from `from` around the side of `dir`.
        let u = normalize(add(from, scale(c, -1.0)));
        (1..8).map(move |k| {
            let t = std::f64::consts::PI * k as f64 / 8.0;
            let d = add(scale(u, t.cos()), scale(dir, t.sin()));
            normalize(add(c, scale(d, radius_km / KM)))
        })
    };
    let fwd = normalize(add(pts[n - 1], scale(pts[n - 2], -1.0)));
    ring.extend(cap(pts[n - 1], fwd, side(n - 1, 1.0)));
    ring.extend((0..n).rev().map(|i| side(i, -1.0)));
    let back = normalize(add(pts[0], scale(pts[1], -1.0)));
    ring.extend(cap(pts[0], back, side(0, -1.0)));
    ring
}

/// A narrow island at 50 m, about 230 km long and 40 km wide, in the sea
/// at -1,000 m.
fn island_map() -> Heightmap {
    let mut map = flat(-1000.0);
    let (f0, x0, y0) = map.texel_of(at(-150.0, -60.0));
    let (_, x1, y1) = map.texel_of(at(150.0, 60.0));
    let c = lonlat_to_dir(0.0, 0.0);
    let e = normalize(cross([0.0, 0.0, 1.0], c));
    let nn = cross(c, e);
    let land = elev().level(50.0);
    for y in y0.min(y1)..y0.max(y1) {
        for x in x0.min(x1)..x0.max(x1) {
            let p = map.texel_dir(f0, x, y);
            let (east, north) = (
                vale_terrain::math::dot(p, e) * KM,
                vale_terrain::math::dot(p, nn) * KM,
            );
            let mid = 4.0 * (east / 30.0).sin();
            let half = (20.0 + 6.0 * (east / 23.0).sin()) * (1.0 - (east / 115.0).powi(8)).max(0.0);
            if (north - mid).abs() < half {
                map.set(f0, x, y, land);
            }
        }
    }
    map
}

/// Plains at 200 m to the south and a plateau at `top_m` to the north of a
/// front 20 km wide along the middle.
fn front_map(top_m: f64) -> Heightmap {
    let mut map = flat(RANGE_GROUND_M);
    let (f0, x0, y0) = map.texel_of(at(-500.0, -500.0));
    let (_, x1, y1) = map.texel_of(at(500.0, 500.0));
    let c = lonlat_to_dir(0.0, 0.0);
    let e = normalize(cross([0.0, 0.0, 1.0], c));
    let nn = cross(c, e);
    for y in y0.min(y1)..y0.max(y1) {
        for x in x0.min(x1)..x0.max(x1) {
            let p = map.texel_dir(f0, x, y);
            let north = vale_terrain::math::dot(p, nn) * KM;
            let t = ((north + 10.0) / 20.0).clamp(0.0, 1.0);
            let t = t * t * (3.0 - 2.0 * t);
            let m = RANGE_GROUND_M + (top_m - RANGE_GROUND_M) * t;
            map.set(f0, x, y, elev().level(m));
        }
    }
    map
}

/// An island 100 km wide and 900 km long in the sea at -1,000 m, with a
/// ridge at `top_m` along its middle.
fn ridge_map(top_m: f64) -> Heightmap {
    let mut map = flat(-1000.0);
    let (f0, x0, y0) = map.texel_of(at(-500.0, -500.0));
    let (_, x1, y1) = map.texel_of(at(500.0, 500.0));
    let c = lonlat_to_dir(0.0, 0.0);
    let e = normalize(cross([0.0, 0.0, 1.0], c));
    let nn = cross(c, e);
    for y in y0.min(y1)..y0.max(y1) {
        for x in x0.min(x1)..x0.max(x1) {
            let p = map.texel_dir(f0, x, y);
            let (east, north) = (
                vale_terrain::math::dot(p, e) * KM,
                vale_terrain::math::dot(p, nn) * KM,
            );
            let across = (north / 50.0).powi(2) + (east / 450.0).powi(8);
            if across < 1.0 {
                let m = 50.0 + (top_m - 50.0) * (1.0 - across).powi(2);
                map.set(f0, x, y, elev().level(m));
            }
        }
    }
    map
}

/// Ground at 200 m with a broad rise to `top_m` under the blob of
/// `areablob`. The rise is 60 km wider than the blob, and its sides are 60
/// km wide.
fn rise_map(top_m: f64) -> Heightmap {
    let mut map = flat(RANGE_GROUND_M);
    let (f0, x0, y0) = map.texel_of(at(-500.0, -500.0));
    let (_, x1, y1) = map.texel_of(at(500.0, 500.0));
    let c = lonlat_to_dir(0.0, 0.0);
    let e = normalize(cross([0.0, 0.0, 1.0], c));
    let nn = cross(c, e);
    for y in y0.min(y1)..y0.max(y1) {
        for x in x0.min(x1)..x0.max(x1) {
            let p = map.texel_dir(f0, x, y);
            let (east, north) = (
                vale_terrain::math::dot(p, e) * KM,
                vale_terrain::math::dot(p, nn) * KM,
            );
            let shift = env_or("SEA_LOOK_SHIFT", 20.0);
            let r = ((east - shift) / 330.0).hypot(north / 270.0);
            let t = ((1.0 + 60.0 / 300.0 - r) / (60.0 / 300.0)).clamp(0.0, 1.0);
            let t = t * t * (3.0 - 2.0 * t);
            let m = RANGE_GROUND_M + (top_m - RANGE_GROUND_M) * t;
            map.set(f0, x, y, elev().level(m));
        }
    }
    map
}

/// Ground at 200 m with the sea to the south of a wavy coast, at -1,500 m.
fn coast_map() -> Heightmap {
    let mut map = flat(RANGE_GROUND_M);
    let (f0, x0, y0) = map.texel_of(at(-1100.0, -1100.0));
    let (_, x1, y1) = map.texel_of(at(1100.0, 1100.0));
    let c = lonlat_to_dir(0.0, 0.0);
    let e = normalize(cross([0.0, 0.0, 1.0], c));
    let nn = cross(c, e);
    let sea = elev().level(-1500.0);
    for y in y0.min(y1)..y0.max(y1) {
        for x in x0.min(x1)..x0.max(x1) {
            let p = map.texel_dir(f0, x, y);
            let (east, north) = (
                vale_terrain::math::dot(p, e) * KM,
                vale_terrain::math::dot(p, nn) * KM,
            );
            if north < -40.0 + 50.0 * (east / 170.0).sin() {
                map.set(f0, x, y, sea);
            }
        }
    }
    map
}

/// The signed distance north of the wavy coast of `slope_coast_map`, in
/// kilometers.
fn coast_north(east: f64, north: f64) -> f64 {
    north + 40.0 - 50.0 * (east / 170.0).sin()
}

/// The slope of the ground of a coast on each side of the coast, in meters
/// for each kilometer, the highest ground in meters, and the height of the
/// mountains on the land in meters.
struct CoastShape {
    slope: f64,
    top_m: f64,
    height_m: f64,
}

/// A low coast with hills, for the modes `coastbase`, `coastline`, and
/// `coastria`.
const LOW_COAST: CoastShape = CoastShape {
    slope: 3.0,
    top_m: 900.0,
    height_m: 500.0,
};

/// A high, steep coast with mountains, for the modes `fjordbase` and
/// `fjords`.
const FJORD_COAST: CoastShape = CoastShape {
    slope: 8.0,
    top_m: 1000.0,
    height_m: 1200.0,
};

/// The number of cells along one side of the window of small rivers of the
/// coast modes. A cell is one texel, and the window holds the picture.
const COAST_WINDOW_CELLS: usize = 1024;

/// Ground that rises from a wavy coast and falls from it at the slope of
/// `shape`, between -600 m and the top of `shape`.
fn slope_coast_map(shape: &CoastShape) -> Heightmap {
    let mut map = flat(shape.top_m);
    let slope = env_or("SEA_LOOK_SLOPE", shape.slope);
    let (f0, x0, y0) = map.texel_of(at(-1100.0, -1100.0));
    let (_, x1, y1) = map.texel_of(at(1100.0, 1100.0));
    let c = lonlat_to_dir(0.0, 0.0);
    let e = normalize(cross([0.0, 0.0, 1.0], c));
    let nn = cross(c, e);
    for y in y0.min(y1)..y0.max(y1) {
        for x in x0.min(x1)..x0.max(x1) {
            let p = map.texel_dir(f0, x, y);
            let (east, north) = (
                vale_terrain::math::dot(p, e) * KM,
                vale_terrain::math::dot(p, nn) * KM,
            );
            let m = (slope * coast_north(east, north)).clamp(-600.0, shape.top_m);
            map.set(f0, x, y, elev().level(m));
        }
    }
    map
}

/// One stroke of the Coastline mode along the coast of `slope_coast_map`,
/// with inlets of a kind. The variables `SEA_LOOK_MOVE`,
/// `SEA_LOOK_RADIUS`, and `SEA_LOOK_FEATURE` set the largest move of the
/// shore, the brush radius, and the largest feature in kilometers. The variables
/// `SEA_LOOK_INLET_WIDTH`, `SEA_LOOK_INLET_DEPTH`, and `SEA_LOOK_INLET_REACH`
/// set the width of the inlets in kilometers and their depth and reach in
/// meters, with the defaults of the kind if not set.
fn coastline(seed: u32, mut map: Heightmap, kind: InletKind) -> Heightmap {
    let var =
        |name: &str, default: f64| std::env::var(name).map_or(default, |v| v.parse().unwrap());
    let move_km = var("SEA_LOOK_MOVE", 30.0);
    let brush_km = var("SEA_LOOK_RADIUS", BRUSH_KM);
    let feature_km = var("SEA_LOOK_FEATURE", (0.4 * brush_km).max(move_km));
    let detail = var("SEA_LOOK_DETAIL", 0.0);
    let (width, depth, reach) = match kind {
        InletKind::Fjord => (FJORD_WIDTH_KM, FJORD_DEPTH_M, FJORD_REACH_M),
        _ => (RIA_WIDTH_KM, RIA_DEPTH_M, RIA_REACH_M),
    };
    let inlet = Inlet::new(
        kind,
        var("SEA_LOOK_INLET_WIDTH", width),
        var("SEA_LOOK_INLET_DEPTH", depth),
        var("SEA_LOOK_INLET_REACH", reach),
        KM,
        elev(),
    );
    // The preset of the profile, if the variable names one.
    let profile = std::env::var("SEA_LOOK_PROFILE").ok().map(|name| {
        let preset = match name.as_str() {
            "beach" => CoastPreset::Beach,
            "cliffs" => CoastPreset::Cliffs,
            "shelf" => CoastPreset::Shelf,
            _ => panic!("no profile `{name}`"),
        };
        let side = |(width, height, curve)| CoastSide::new(width, height, curve, KM, elev());
        let [land, sea] = preset.sides().map(|s| Some(side(s)));
        CoastProfile { land, sea }
    });
    let radius = brush_km / KM;
    let line: Vec<(f64, f64)> = (-12..=12)
        .map(|i| {
            let east = 100.0 * f64::from(i);
            (east, -40.0 + 50.0 * (east / 170.0).sin())
        })
        .collect();
    map.begin_stroke();
    for center in path(&line, STAMP_SPACING * radius) {
        map.stamp(&Stamp {
            center,
            radius,
            hardness: HARDNESS,
            flow: env_or("SEA_LOOK_FLOW", COAST_FLOW),
            mode: Mode::Coastline,
            level: 0,
            strength: move_km / KM,
            lower: move_km / KM,
            talus: 0.0,
            scale: feature_km / KM,
            seed,
            motion: [0.0; 3],
            ridged: false,
            invert: false,
            relief: detail,
            irregularity: 0.0,
            shape: Default::default(),
            grain: 0.0,
            channel: ChannelShape::default(),
            inlet,
            profile,
            limits: Limits::default(),
        });
    }
    // The land that the stroke took below sea level away from the water
    // goes back to sea level, as in the app.
    let t = std::time::Instant::now();
    let filled = map.fill_coast_holes();
    eprintln!(
        "holes {} rects, {:.2} s",
        filled.len(),
        t.elapsed().as_secs_f64()
    );
    map.end_stroke();
    map
}

/// Strokes of Erode with particles along the land of `slope_coast_map`.
fn erode_coast(map: &mut Heightmap) {
    let t = std::time::Instant::now();
    map.begin_stroke();
    let window = Window::centered(at(0.0, 40.0), FACE, 1, COAST_WINDOW_CELLS);
    let mut erosion = Erosion::window_alone(&WindowHeights::new(map, window));
    erosion.set_branching(1, 0.5);
    let brushes: Vec<ErodeBrush> = (-6..=6)
        .flat_map(|i| [40.0, 140.0].map(|north| (80.0 * f64::from(i), north)))
        .map(|(east, north)| ErodeBrush {
            center: at(east, north),
            radius: 170.0 / KM,
            hardness: 0.4,
            flow: 1.0,
        })
        .collect();
    let particles = ParticleBrush {
        settings: ParticleSettings::default(),
        world_km: KM,
        runs: 4,
    };
    for _ in 0..env_or("SEA_LOOK_PARTICLES", 0.0) as usize {
        let step = erosion.particle_step(&brushes, &particles);
        map.erode(&step);
    }
    map.end_stroke();
    eprintln!("particles {:.2} s", t.elapsed().as_secs_f64());
}

/// The ring of the land of `slope_coast_map`, 5 km inside the coast, out
/// to 560 km from the middle.
fn coast_land_ring() -> Vec<V3> {
    let mut places: Vec<(f64, f64)> = (-28..=28)
        .map(|i| {
            let east = 20.0 * f64::from(i);
            (east, 5.0 - 40.0 + 50.0 * (east / 170.0).sin())
        })
        .collect();
    places.extend([(560.0, 560.0), (-560.0, 560.0)]);
    ring_of(&places)
}

/// The Valleys setting of the mountain modes: 0.3, or the variable
/// `SEA_LOOK_VALLEYS`.
fn valleys() -> f64 {
    std::env::var("SEA_LOOK_VALLEYS").map_or(0.3, |v| v.parse().unwrap())
}

/// The Plateau setting of the mountain modes: 0, or the variable
/// `SEA_LOOK_PLATEAU`.
fn plateau() -> f64 {
    std::env::var("SEA_LOOK_PLATEAU").map_or(0.0, |v| v.parse().unwrap())
}

/// The Basins setting of the mountain modes: 0, or the variable
/// `SEA_LOOK_BASINS`.
fn basins() -> f64 {
    std::env::var("SEA_LOOK_BASINS").map_or(0.0, |v| v.parse().unwrap())
}

/// The Variance setting of the mountain modes: 0.5, or the variable
/// `SEA_LOOK_VARIANCE`.
fn variance() -> f64 {
    std::env::var("SEA_LOOK_VARIANCE").map_or(0.5, |v| v.parse().unwrap())
}

/// The modes of an island of the size of the Island chain.
const CHAIN_SIZE: [&str; 6] = [
    "islandmid",
    "islandlong",
    "islandhook",
    "islandpeninsulas",
    "islandlagoon",
    "islandtwo",
];

/// A ring of `n` places at the angles of a closed curve, in kilometers
/// east and north of the middle, with the radius at each angle.
fn ring_around(n: usize, radius: impl Fn(f64) -> f64, east: f64, north: f64) -> Vec<(f64, f64)> {
    (0..n)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / n as f64;
            let r = radius(a);
            (east + r * a.cos(), north + r * a.sin())
        })
        .collect()
}

/// A band along a curve of places in kilometers, with a half-width at
/// each part from 0 to 1 of its length.
fn band(line: &[(f64, f64)], half: impl Fn(f64) -> f64) -> Vec<(f64, f64)> {
    let n = line.len();
    let side = |k: usize, s: f64| {
        let (a, b) = (line[k.saturating_sub(1)], line[(k + 1).min(n - 1)]);
        let (dx, dy) = (b.0 - a.0, b.1 - a.1);
        let len = dx.hypot(dy);
        let w = half(k as f64 / (n - 1) as f64);
        (line[k].0 - s * w * dy / len, line[k].1 + s * w * dx / len)
    };
    let mut ring: Vec<(f64, f64)> = (0..n).map(|k| side(k, 1.0)).collect();
    ring.extend((0..n).rev().map(|k| side(k, -1.0)));
    ring
}

/// The rings of the island modes at the size of the Island chain, in
/// kilometers east and north of the middle.
fn island_rings(mode: &str) -> Vec<Vec<(f64, f64)>> {
    // A half-width that narrows to round ends.
    let ends = |w: f64| move |t: f64| w * (1.0 - (2.0 * t - 1.0).powi(4)).max(0.0).sqrt().max(0.05);
    match mode {
        "islandlong" => {
            let line: Vec<(f64, f64)> = (0..=40)
                .map(|k| {
                    let x = -125.0 + 250.0 * k as f64 / 40.0;
                    (x, 12.0 * (x / 70.0).sin())
                })
                .collect();
            vec![band(&line, ends(25.0))]
        }
        "islandhook" => {
            let line: Vec<(f64, f64)> = (0..=40)
                .map(|k| {
                    let a = (-150.0 + 220.0 * k as f64 / 40.0).to_radians();
                    let r = 85.0 - 25.0 * k as f64 / 40.0;
                    (r * a.cos(), r * a.sin())
                })
                .collect();
            vec![band(&line, ends(22.0))]
        }
        "islandpeninsulas" => {
            let arms = [
                (0.3, 95.0),
                (1.5, 70.0),
                (2.6, 110.0),
                (3.7, 60.0),
                (5.0, 85.0),
            ];
            vec![ring_around(
                180,
                |a| {
                    let arm = arms.iter().fold(0.0f64, |m, &(at, len)| {
                        let d = (a - at + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU)
                            - std::f64::consts::PI;
                        m.max((len - 40.0) * (-(d / 0.18).powi(2)).exp())
                    });
                    40.0 + arm
                },
                0.0,
                0.0,
            )]
        }
        "islandlagoon" => vec![
            ring_around(90, |a| 75.0 + 8.0 * (3.0 * a).sin(), 0.0, 0.0),
            ring_around(90, |a| 52.0 + 6.0 * (3.0 * a + 0.5).sin(), 3.0, 0.0),
        ],
        "islandtwo" => {
            let piece = |k: f64, e: f64, n: f64| {
                BLOB_RING
                    .iter()
                    .map(|&(x, y)| (k * x + e, k * y + n))
                    .collect::<Vec<_>>()
            };
            vec![piece(0.17, -70.0, 40.0), piece(0.22, 75.0, -35.0)]
        }
        _ => vec![BLOB_RING.iter().map(|&(e, n)| (0.3 * e, 0.3 * n)).collect()],
    }
}

/// The ground under the mountain modes, in meters.
const RANGE_GROUND_M: f64 = 200.0;

/// The stride of the GEBCO grid and the cell of the picture of a mode.
fn scale_of(mode: &str) -> (usize, f64) {
    if mode == "chain"
        || mode == "islandchain"
        || mode == "islandarc"
        || mode == "islandbig"
        || mode == "islandlarge"
        || mode.starts_with("islandcap")
        || mode.starts_with("islandhuge")
        || mode.ends_with("far")
    {
        (CHAIN_STRIDE, CHAIN_CELL_M)
    } else if mode.starts_with("island") && CHAIN_SIZE.contains(&mode) {
        // An island of the size of the Island chain, in a frame of 475 km.
        (2, CELL_M * 2.0 / 3.0)
    } else if mode == "islandbranch" {
        // The two arms of the area are wider than a picture at a stride of 3.
        (5, CELL_M * 5.0 / 3.0)
    } else if mode == "islands"
        || mode == "islandclose"
        || mode == "areaisland"
        || mode == "islandtiny"
    {
        (1, CELL_M / 3.0)
    } else {
        (3, CELL_M)
    }
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let usage = "usage: sea_look MODE [SEED]";
    let mode = args.first().expect(usage).as_str();
    let seed: u32 = args.get(1).map_or(0, |s| s.parse().expect(usage));
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let modes: Vec<_> = MODES
        .iter()
        .filter(|(name, _)| mode == "all" || *name == mode)
        .collect();
    if modes.is_empty() {
        eprintln!("unknown mode: {mode}");
        std::process::exit(2);
    }
    for (name, region) in modes {
        let (stride, cell_m) = scale_of(name);
        // Without the GEBCO grid, the right side is blank.
        let gebco = gebco(&root.join("gebco/look"), region, stride).map_or_else(
            || image::RgbImage::from_pixel(SIZE as u32, SIZE as u32, image::Rgb([200, 200, 200])),
            |heights| draw_any(&heights, cell_m),
        );
        let t = std::time::Instant::now();
        let map = paint(name, seed);
        let (center, cell_m) = match std::env::var("SEA_LOOK_AT") {
            Ok(v) => {
                let n: Vec<f64> = v.split(',').map(|x| x.parse().unwrap()).collect();
                (at(n[0], n[1]), n[2])
            }
            Err(_) if *name == "islands" => (old_island(&map), cell_m),
            Err(_) if *name == "islandclose" => (highest(&map), cell_m),
            Err(_) => (lonlat_to_dir(0.0, 0.0), cell_m),
        };
        let patch = Patch::from_heightmap(&map, center, KM, SIZE, cell_m);
        let top = patch.heights.iter().fold(f32::MIN, |a, &b| a.max(b));
        let at_top = patch.heights.iter().filter(|&&h| h >= top - 1.0).count();
        let near = patch.heights.iter().filter(|&&h| h >= top - 100.0).count();
        eprintln!("highest point {top:.0} m, {at_top} cells within 1 m of it, {near} within 100 m");
        let painted = draw_any(&patch.heights, cell_m);
        let gap = 12;
        let mut out = image::RgbImage::from_pixel(
            2 * SIZE as u32 + gap,
            SIZE as u32,
            image::Rgb([255, 255, 255]),
        );
        image::imageops::replace(&mut out, &painted, 0, 0);
        image::imageops::replace(&mut out, &gebco, i64::from(SIZE as u32 + gap), 0);
        let dir = root.join("sea-look");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join(format!("{name}-{seed}.png"));
        out.save(&path).unwrap();
        eprintln!("{} in {:.0} s", path.display(), t.elapsed().as_secs_f64());
    }
}

/// Draws a grid with `draw`, or with `draw_tints` if the variable
/// `SEA_LOOK_TINTS` is set.
fn draw_any(heights: &[f32], cell_m: f64) -> image::RgbImage {
    if std::env::var_os("SEA_LOOK_TINTS").is_some() {
        draw_tints(heights)
    } else {
        draw(heights, cell_m)
    }
}

/// The colors of the land in `draw_tints`: a height in meters and a color.
const LAND_TINTS: [(f64, [f64; 3]); 8] = [
    (0.0, [52.0, 120.0, 64.0]),
    (500.0, [128.0, 176.0, 84.0]),
    (1000.0, [226.0, 214.0, 120.0]),
    (1500.0, [214.0, 160.0, 76.0]),
    (2000.0, [176.0, 104.0, 56.0]),
    (2500.0, [128.0, 76.0, 64.0]),
    (3000.0, [190.0, 170.0, 176.0]),
    (3500.0, [255.0, 255.0, 255.0]),
];

/// Draws a grid with row 0 at the south, with no hillshade: the land in
/// steps of 250 m from green at 0 m through yellow and brown to white at
/// 3,500 m, and the sea in blues to -6,000 m.
fn draw_tints(heights: &[f32]) -> image::RgbImage {
    let n = SIZE;
    let mut image = image::RgbImage::new(n as u32, n as u32);
    for y in 0..n {
        for x in 0..n {
            let z = f64::from(heights[y * n + x]);
            let p = if z > 0.0 {
                let z = (z / 250.0).floor() * 250.0 + 125.0;
                let k = LAND_TINTS
                    .windows(2)
                    .position(|w| z < w[1].0)
                    .unwrap_or(LAND_TINTS.len() - 2);
                let ((z0, c0), (z1, c1)) = (LAND_TINTS[k], LAND_TINTS[k + 1]);
                let t = ((z - z0) / (z1 - z0)).clamp(0.0, 1.0);
                [0, 1, 2].map(|i| (c0[i] + (c1[i] - c0[i]) * t) as u8)
            } else {
                let t = ((z + 6000.0) / 6000.0).clamp(0.0, 1.0);
                [
                    (40.0 + 120.0 * t) as u8,
                    (70.0 + 130.0 * t) as u8,
                    (140.0 + 100.0 * t) as u8,
                ]
            };
            image.put_pixel(x as u32, (n - 1 - y) as u32, image::Rgb(p));
        }
    }
    image
}

/// Draws a grid with row 0 at the south, with tints from -6,000 m to 0 m,
/// land in tints from green-brown at 0 m to pale at 3,000 m, and a hillshade from the northwest with a vertical
/// exaggeration of 2.
fn draw(heights: &[f32], cell_m: f64) -> image::RgbImage {
    let n = SIZE;
    let bands = std::env::var("SEA_LOOK_BANDS").is_ok();
    let at = |x: usize, y: usize| f64::from(heights[y.min(n - 1) * n + x.min(n - 1)]);
    let mut image = image::RgbImage::new(n as u32, n as u32);
    for y in 0..n {
        for x in 0..n {
            let z = at(x, y);
            let dx = (at(x + 1, y) - at(x.saturating_sub(1), y)) / cell_m;
            let dy = (at(x, y + 1) - at(x, y.saturating_sub(1))) / cell_m;
            let shade = ((dx - dy) * 0.707 + 1.0) / (1.0 + dx * dx + dy * dy).sqrt() * 0.707;
            let t = ((z + 6000.0) / 6000.0).clamp(0.0, 1.0);
            let tint = if z > 0.0 && bands {
                band_color(z)
            } else if z > 0.0 {
                let h = (z / env_or("SEA_LOOK_TOP", 3000.0)).clamp(0.0, 1.0);
                [120.0 + 100.0 * h, 135.0 + 75.0 * h, 90.0 + 100.0 * h]
            } else {
                [30.0 + 140.0 * t, 60.0 + 140.0 * t, 130.0 + 100.0 * t]
            };
            let k = (0.35 + 0.9 * shade).clamp(0.0, 1.3);
            let p = tint.map(|c| (c * k).clamp(0.0, 255.0) as u8);
            image.put_pixel(x as u32, (n - 1 - y) as u32, image::Rgb(p));
        }
    }
    image
}

/// The color of land in bands of 250 m, from green at sea level to red
/// at 3,000 m, for the variable `SEA_LOOK_BANDS`.
fn band_color(z: f64) -> [f64; 3] {
    const STOPS: [[f64; 3]; 5] = [
        [70.0, 120.0, 100.0],
        [120.0, 170.0, 130.0],
        [240.0, 235.0, 200.0],
        [230.0, 175.0, 110.0],
        [210.0, 100.0, 70.0],
    ];
    let t = ((z / 250.0).floor() * 250.0 / 3000.0).clamp(0.0, 1.0) * 4.0;
    let i = (t as usize).min(3);
    let f = t - i as f64;
    [0, 1, 2].map(|c| STOPS[i][c] + (STOPS[i + 1][c] - STOPS[i][c]) * f)
}

/// The middle `SIZE` by `SIZE` cells of the GEBCO grid of a region, with
/// square cells and row 0 at the south. Fetches the grid if it is not in
/// `dir`.
fn gebco(dir: &Path, Region(name, lon, lat): &Region, stride: usize) -> Option<Vec<f32>> {
    let path = dir.join(format!("{name}.asc"));
    if !path.exists() && !fetch(&path, *lon, *lat, stride) {
        eprintln!("the fetch of {name} failed");
        return None;
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let mut lines = text.lines();
    let mut head = std::collections::HashMap::new();
    for _ in 0..6 {
        let mut it = lines.next().unwrap().split_whitespace();
        let key = it.next().unwrap().to_string();
        head.insert(key, it.next().unwrap().parse::<f64>().unwrap());
    }
    let (nc, nr) = (head["ncols"] as usize, head["nrows"] as usize);
    let rows: Vec<Vec<f32>> = lines
        .map(|l| l.split_whitespace().map(|v| v.parse().unwrap()).collect())
        .collect();
    let k = lat.to_radians().cos();
    let (j0, i0) = ((nr - SIZE) / 2, (nc as f64 * k - SIZE as f64) as usize / 2);
    let mut heights = Vec::with_capacity(SIZE * SIZE);
    for j in 0..SIZE {
        // The rows of the file run from north to south.
        let row = &rows[nr - 1 - (j0 + j)];
        for i in 0..SIZE {
            heights.push(row[(((i0 + i) as f64 / k) as usize).min(nc - 1)]);
        }
    }
    Some(heights)
}

/// Fetches the GEBCO 2020 grid around a center at a stride, to `path`. At
/// a stride of 3, the cells are 0.0125 degrees. The grid has `SIZE` rows
/// and some more.
fn fetch(path: &PathBuf, lon: f64, lat: f64, stride: usize) -> bool {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let half = 4.25 * stride as f64 / 3.0;
    // The grid is a little wider than the picture, so a region near the
    // date line does not cross it.
    let cell_deg = stride as f64 / 240.0;
    let half_lon = 0.51 * SIZE as f64 * cell_deg / lat.to_radians().cos();
    let url = format!(
        "https://coastwatch.pfeg.noaa.gov/erddap/griddap/GEBCO_2020.esriAscii?\
         elevation%5B({:.3}):{stride}:({:.3})%5D%5B({:.3}):{stride}:({:.3})%5D",
        lat - half,
        lat + half,
        lon - half_lon,
        lon + half_lon
    );
    eprintln!("fetching {url}");
    let status = Command::new("curl")
        .args(["-sSf", "--connect-timeout", "30", "-m", "600", "-o"])
        .arg(path)
        .arg(&url)
        .status()
        .expect("curl");
    if !status.success() {
        let _ = std::fs::remove_file(path);
    }
    status.success()
}

fn paint(mode: &str, seed: u32) -> Heightmap {
    let s = Strokes { seed };
    match mode {
        "coastbase" => s.valley_coast(LOW_COAST),
        "coastline" => coastline(seed, s.valley_coast(LOW_COAST), InletKind::None),
        "coastria" => coastline(seed, s.valley_coast(LOW_COAST), InletKind::Ria),
        "fjordbase" => s.valley_coast(FJORD_COAST),
        "fjords" => coastline(seed, s.valley_coast(FJORD_COAST), InletKind::Fjord),
        "abyssal" => s.abyssal(),
        "seamounts" => s.seamounts(),
        "ridge" => s.ridge(),
        "plateau" => s.plateau(),
        "scarp" => s.scarp(),
        "trench" => s.trench(0.0, false),
        "backarc" => s.trench(BACK_ARC_TRENCH_KM, true),
        "hotspot" => s.hotspot(&[(-600.0, 150.0), (250.0, -100.0)], false, floor(-5000.0)),
        // The floor of the chain is as deep as the floor near Hawaii.
        "chain" | "islands" => s.hotspot(&CHAIN_STROKE, true, floor(-5448.0)),
        "margin" => s.margin(),
        "islandchain" | "islandnear" | "islandclose" => {
            s.island_chain(&ISLAND_STROKE, ISLANDS_LAND, 1.0)
        }
        "islandarc" => s.island_chain(&ARC_STROKE, 0.9, 1.0),
        "islandshort" => s.island_chain(&SHORT_STROKE, ISLANDS_LAND, 1.0),
        "islandbig" => s.island_chain(&BIG_STROKE, ISLANDS_LAND, BIG),
        "islandcap" => s.island_chain(&LONG_STROKE, ISLANDS_LAND, CHAIN_CAP_KM / ISLANDS_RADIUS_KM),
        "islandcapmid" => s.island_chain(
            &LONG_STROKE,
            ISLANDS_LAND,
            0.5 * CHAIN_CAP_KM / ISLANDS_RADIUS_KM,
        ),
        "islandhuge" => s.island_rings(&[long_band(ISLAND_CAP_KM)], true),
        "islandhugemid" => s.island_rings(&[long_band(0.5 * ISLAND_CAP_KM)], true),
        "area" | "areafar" => s.mountains(&[band_ring()]),
        "areabranch" => s.mountains(&[ring_of(&BRANCH_RING)]),
        "areablob" | "areabasins" => s.mountains(&[ring_of(&BLOB_RING)]),
        // The blob at less than half of its size, as a small painted area.
        "areasmall" => {
            let small: Vec<(f64, f64)> = BLOB_RING
                .iter()
                .map(|&(e, n)| (0.45 * e, 0.45 * n))
                .collect();
            s.mountains(&[ring_of(&small)])
        }
        // The blob at the size of a short stroke, about 90 km across.
        "areatiny" => {
            let tiny: Vec<(f64, f64)> = BLOB_RING
                .iter()
                .map(|&(e, n)| (0.17 * e, 0.17 * n))
                .collect();
            s.mountains(&[ring_of(&tiny)])
        }
        "areapaint" => s.paint_mountains(),
        // A band 25 km wide along a narrow island, as a small brush paints
        // it.
        "areaisland" => {
            let band = band_along(&ISLAND_RIDGE, ISLAND_BAND_KM);
            s.mountains_as_app(island_map(), &[band], MOUNTAINS_HEIGHT_M)
        }
        // The band across an older massif.
        "areaover" => {
            let first = s.mountains_on(flat(RANGE_GROUND_M), &[ring_of(&BLOB_RING)], 2500.0, 1);
            s.mountains_on(first, &[band_ring()], MOUNTAINS_HEIGHT_M, 0)
        }
        // The band across a coast, with the sea to the south.
        "areacoast" => s.mountains_on(coast_map(), &[band_ring()], MOUNTAINS_HEIGHT_M, 0),
        // The band across low hills.
        "tibet" | "tibetnear" | "tibetfar" => s.mountains_plateau(
            flat(RANGE_GROUND_M),
            &[ring_of(&PLATEAU_RING)],
            5000.0,
            0,
            0.8,
        ),
        "island" => s.island(&BLOB_RING, 1.0, true),
        "islandlaid" => s.island(&BLOB_RING, 1.0, false),
        "islandbranch" => s.island(&BRANCH_RING, 1.0, true),
        "islandsmall" => s.island(&BLOB_RING, 0.45, true),
        "islandtiny" => s.island(&BLOB_RING, 0.1, true),
        "islandmid" | "islandlong" | "islandhook" | "islandpeninsulas" | "islandlagoon"
        | "islandtwo" => s.island_rings(&island_rings(mode), true),
        "islandlarge" => s.island(&BLOB_RING, 2.5, true),
        "areahigh" => {
            let ground = env_or("SEA_LOOK_GROUND", 4000.0);
            let mut map = flat(ground);
            map.set_range(HIGH_RANGE, RangeMode::Keep).unwrap();
            let height = env_or("SEA_LOOK_HEIGHT", 7000.0);
            s.mountains_as_app(map, &[ring_of(&BLOB_RING)], height)
        }
        "arearise" => {
            let height = env_or("SEA_LOOK_HEIGHT", 3000.0);
            let mut rise = rise_map(env_or("SEA_LOOK_GROUND", 1500.0));
            let top = env_or("SEA_LOOK_RANGE_TOP", 6000.0);
            let range = Elevation::new(-6000.0, top).unwrap();
            rise.set_range(range, RangeMode::Keep).unwrap();
            s.mountains_as_app(rise, &[ring_of(&BLOB_RING)], height)
        }
        "areafront" => {
            let height = env_or("SEA_LOOK_HEIGHT", 3000.0);
            let mut front = front_map(env_or("SEA_LOOK_GROUND", 5000.0));
            front.set_range(HIGH_RANGE, RangeMode::Keep).unwrap();
            let band = band_along(&[(-300.0, 0.0), (300.0, 0.0)], 75.0);
            s.mountains_as_app(front, &[band], height)
        }
        "arearidge" => {
            let height = env_or("SEA_LOOK_HEIGHT", 1051.0);
            let ridge = ridge_map(env_or("SEA_LOOK_GROUND", 1300.0));
            let band = band_along(&[(-300.0, 0.0), (300.0, 0.0)], 30.0);
            s.mountains_as_app(ridge, &[band], height)
        }
        "areahills" => {
            let hills = s.mountains_on(
                flat(RANGE_GROUND_M),
                &[ring_of(&[
                    (-900.0, -500.0),
                    (900.0, -500.0),
                    (900.0, 500.0),
                    (-900.0, 500.0),
                ])],
                600.0,
                2,
            );
            s.mountains_on(hills, &[band_ring()], MOUNTAINS_HEIGHT_M, 0)
        }
        _ => unreachable!(),
    }
}

/// The highest place within 80 km of the stroke of `chain`, from 250 to 700
/// km before its end. The plate speed is 90 mm/yr, so the islands there are
/// 2.8 to 7.8 million years old.
fn old_island(map: &Heightmap) -> V3 {
    let [(x0, y0), (x1, y1)] = CHAIN_STROKE;
    let length = (x1 - x0).hypot(y1 - y0);
    let (ex, ey) = ((x1 - x0) / length, (y1 - y0) / length);
    let mut best = (0, lonlat_to_dir(0.0, 0.0));
    for back in (250..=700).step_by(2) {
        for side in (-80..=80).step_by(2) {
            let (b, s) = (f64::from(back), f64::from(side));
            let d = at(x1 - b * ex - s * ey, y1 - b * ey + s * ex);
            let (face, x, y) = map.texel_of(d);
            let level = map.get(face, x as i64, y as i64);
            if level > best.0 {
                best = (level, d);
            }
        }
    }
    best.1
}

/// The highest place of the picture of the whole chain.
fn highest(map: &Heightmap) -> V3 {
    let patch = Patch::from_heightmap(map, lonlat_to_dir(0.0, 0.0), KM, SIZE, CHAIN_CELL_M);
    let (k, _) = (patch.heights.iter().enumerate()).fold((0, f32::MIN), |best, (k, &h)| {
        if h > best.1 { (k, h) } else { best }
    });
    let half = SIZE as f64 / 2.0;
    let km = CHAIN_CELL_M / 1000.0;
    at(
        ((k % SIZE) as f64 - half) * km,
        ((k / SIZE) as f64 - half) * km,
    )
}

/// The elevation range of the mode `areahigh`.
const HIGH_RANGE: Elevation = Elevation {
    min: -6000.0,
    max: 9000.0,
};

/// The brush radius of the modes `seamounts` and `plateau` in radians, and
/// its ratio to `BRUSH_KM`. The variable `SEA_LOOK_RADIUS` sets the radius
/// in kilometers, and the stroke grows with it.
fn stamp_radius() -> (f64, f64) {
    let km = env_or("SEA_LOOK_RADIUS", BRUSH_KM);
    (km / KM, km / BRUSH_KM)
}

/// The seconds of the seamounts brush at each place of a path. At this time,
/// a volcano that many places reach grows fully, and a volcano at the edge
/// of the path grows as much as the sum of the falloff of the places.
const SEAMOUNT_SECONDS: f64 = 1.0 / SEAMOUNT_RATE as f64;

/// The seamounts or the plateau brush at a place, with a radius in radians.
fn pen_place(center: V3, radius: f64) -> PenPlace {
    PenPlace {
        center,
        radius,
        hardness: HARDNESS,
        flow: FLOW,
        joined: false,
    }
}

/// The value of the variable `name`, or `default` if it is not set.
fn env_or(name: &str, default: f64) -> f64 {
    std::env::var(name).map_or(default, |v| v.parse().unwrap())
}

/// The floor of the hotspot modes: flat at `default_m`, or at the depth of
/// the variable `SEA_LOOK_FLOOR`, and uneven if the variable
/// `SEA_LOOK_UNEVEN` is set.
fn floor(default_m: f64) -> Heightmap {
    let base = std::env::var("SEA_LOOK_FLOOR").map_or(default_m, |v| v.parse().unwrap());
    let mut map = flat(base);
    if std::env::var_os("SEA_LOOK_UNEVEN").is_none() {
        return map;
    }
    let reach = 1900.0;
    let (f0, x0, y0) = map.texel_of(at(-reach, -reach));
    let (_, x1, y1) = map.texel_of(at(reach, reach));
    let c = lonlat_to_dir(0.0, 0.0);
    let e = normalize(cross([0.0, 0.0, 1.0], c));
    let nn = cross(c, e);
    for y in y0.min(y1)..y0.max(y1) {
        for x in x0.min(x1)..x0.max(x1) {
            let p = map.texel_dir(f0, x, y);
            let (east, north) = (
                vale_terrain::math::dot(p, e) * KM,
                vale_terrain::math::dot(p, nn) * KM,
            );
            let broad = 900.0 * (east / 260.0 + 0.7).sin() * (north / 310.0 - 0.4).cos()
                + 450.0 * ((east + 0.6 * north) / 170.0 + 1.3).sin()
                + 250.0 * ((0.8 * east - north) / 90.0 + 2.1).sin();
            // The ridge and the step cross the stroke of `chain` nearly at
            // a right angle.
            let ridge_d = east + 500.0 + 0.4 * north;
            let ridge = 1300.0 * (-(ridge_d / 60.0).powi(2)).exp();
            let step_d = east - 400.0 + 0.4 * north;
            let step = 600.0 * (1.0 + (step_d / 40.0).tanh());
            let m = (base + broad + ridge + step).min(-200.0);
            map.set(f0, x, y, elev().level(m));
        }
    }
    map
}

fn elev() -> Elevation {
    Elevation::default()
}

fn flat(m: f64) -> Heightmap {
    Heightmap::new(FACE, elev().level(m))
}

/// The place `east` and `north` kilometers from the middle of the picture.
fn at(east: f64, north: f64) -> V3 {
    let c = lonlat_to_dir(0.0, 0.0);
    let e = normalize(cross([0.0, 0.0, 1.0], c));
    let n = cross(c, e);
    normalize(add(c, add(scale(e, east / KM), scale(n, north / KM))))
}

/// Points along the polyline through the places in kilometers, `spacing`
/// radians apart, as the pen samples become stamps.
fn path(points: &[(f64, f64)], spacing: f64) -> Vec<V3> {
    let dirs: Vec<V3> = points.iter().map(|&(e, n)| at(e, n)).collect();
    let mut out = vec![dirs[0]];
    let mut carry = 0.0;
    for w in dirs.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = angle(a, b);
        let tangent = cross(normalize(cross(a, b)), a);
        let mut s = spacing - carry;
        while s <= len {
            out.push(add(scale(a, s.cos()), scale(tangent, s.sin())));
            s += spacing;
        }
        carry = len - (s - spacing);
    }
    out
}

/// Back-and-forth passes north and south, `step` km apart, from `-reach`
/// to `reach` km on both axes.
fn passes(reach: f64, step: f64) -> Vec<(f64, f64)> {
    let mut points = Vec::new();
    let mut x = -reach;
    let mut up = true;
    while x <= reach + 1e-9 {
        let (a, b) = if up { (-reach, reach) } else { (reach, -reach) };
        points.push((x, a));
        points.push((x, b));
        up = !up;
        x += step;
    }
    points
}

/// The erosion that the app sets up for a margin, a hotspot track, or the
/// arc of a trench, at the default branching.
fn erosion(map: &Heightmap, window: Window, seed: u32) -> Erosion {
    let mut erosion = Erosion::window_alone(&WindowHeights::new(map, window));
    erosion.set_limits(Limits::default());
    set_erosion(&mut erosion, seed);
    erosion
}

/// Sets the rain, the channels, and the branching of `erosion`.
fn set_erosion(erosion: &mut Erosion, seed: u32) {
    erosion.set_rain(Rain::default());
    erosion.set_channel(ChannelShape::new(CHANNEL_WIDTH_KM, FLOODPLAIN_KM, KM));
    erosion.set_branching(seed, 0.5);
}

/// The strokes of the modes, with the seed of the strokes.
struct Strokes {
    seed: u32,
}

impl Strokes {
    fn abyssal(&self) -> Heightmap {
        let mut map = flat(-4000.0);
        let spec = AbyssalHills {
            rate: 60.0,
            hills: 1.0,
            fit: true,
            scale: 1.0,
            length: 1.0,
            warp: 0.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let (r, k) = stamp_radius();
        let mut stroke = AbyssalStroke::new(spec, FACE, elev());
        let plans: Vec<_> = path(&passes(400.0 * k, 160.0 * k), r * STAMP_SPACING)
            .into_iter()
            .flat_map(|c| {
                stroke.push(pen_place(c, r));
                stroke.plans()
            })
            .collect();
        #[cfg(feature = "gpu")]
        if std::env::var_os("SEA_LOOK_GPU").is_some() {
            return flat_on_gpu(map, &plans, |p| p.rects, |m, q, e, p| m.abyssal(q, e, p));
        }
        map.begin_stroke();
        for plan in &plans {
            map.abyssal(plan);
        }
        map.end_stroke();
        map
    }

    fn seamounts(&self) -> Heightmap {
        let mut map = flat(-4500.0);
        let spec = Seamounts {
            density: env_or("SEA_LOOK_DENSITY", 50.0),
            height_m: env_or("SEA_LOOK_HEIGHT", 400.0),
            age_myr: env_or("SEA_LOOK_AGE", 60.0),
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let (r, k) = stamp_radius();
        let mut stroke = SeamountStroke::new(spec, FACE);
        let plans: Vec<_> = path(&passes(400.0 * k, 160.0 * k), r * STAMP_SPACING)
            .into_iter()
            .flat_map(|c| stroke.step(&map, &[pen_place(c, r)], SEAMOUNT_SECONDS))
            .collect();
        #[cfg(feature = "gpu")]
        if std::env::var_os("SEA_LOOK_GPU").is_some() {
            return flat_on_gpu(map, &plans, |p| p.rects, |m, q, e, p| m.seamounts(q, e, p));
        }
        map.begin_stroke();
        for plan in &plans {
            map.seamounts(plan);
        }
        map.end_stroke();
        map
    }

    /// A stroke through the middle at the largest radius. It runs 22 degrees
    /// east of north, as the axis of the GEBCO region does.
    fn ridge(&self) -> Heightmap {
        let mut map = flat(-4500.0);
        let radius = MAX_RIDGE_RADIUS;
        let spec = Ridge {
            radius,
            crest: elev().level(-1500.0),
            segment: 400.0 / KM,
            offset: 100.0 / KM,
            spread: 0.5 * 25.0 / KM,
            magma: 0.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
            hills: 1.0,
            fit: true,
            scale: 1.0,
            length: 1.0,
            warp: 0.0,
        };
        let mut line = RidgeLine::new(spec, FACE, elev());
        let (east, north) = (
            1500.0 * 22f64.to_radians().sin(),
            1500.0 * 22f64.to_radians().cos(),
        );
        for p in path(&[(-east, -north), (east, north)], LINE_SPACING * radius) {
            line.push(p, FLOW);
        }
        let mut plans = vec![line.plan(0)];
        while plans[plans.len() - 1].end < line.len() {
            plans.push(line.plan(plans[plans.len() - 1].end));
        }
        #[cfg(feature = "gpu")]
        if std::env::var_os("SEA_LOOK_GPU").is_some() {
            return ridge_on_gpu(map, &plans);
        }
        map.begin_stroke();
        for plan in &plans {
            map.ridge(plan);
        }
        map.end_stroke();
        map
    }

    /// A short scribble that fills an area of about 300 km.
    fn plateau(&self) -> Heightmap {
        let mut map = flat(-5000.0);
        let spec = Plateau {
            height_m: PLATEAU_HEIGHT_M,
            age_myr: PLATEAU_AGE_MYR,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let (r, k) = stamp_radius();
        let scribble = [
            (-50.0, -50.0),
            (50.0, -50.0),
            (-50.0, 0.0),
            (50.0, 0.0),
            (-50.0, 50.0),
            (50.0, 50.0),
        ];
        let seconds = env_or("SEA_LOOK_SECONDS", 1.0 / PLATEAU_RATE);
        let mut stroke = PlateauStroke::new(spec, FACE);
        let scribble = scribble.map(|(x, y)| (x * k, y * k));
        let plans: Vec<_> = path(&scribble, r * STAMP_SPACING)
            .into_iter()
            .flat_map(|c| stroke.step(&map, &[pen_place(c, r)], seconds))
            .collect();
        #[cfg(feature = "gpu")]
        if std::env::var_os("SEA_LOOK_GPU").is_some() {
            return flat_on_gpu(map, &plans, |p| p.rects, |m, q, e, p| m.plateau(q, e, p));
        }
        map.begin_stroke();
        for plan in &plans {
            map.plateau(plan);
        }
        map.end_stroke();
        map
    }

    fn scarp(&self) -> Heightmap {
        let mut map = flat(-4000.0);
        let spec = Scarp {
            drop_m: SCARP_DROP_M,
            width_km: SCARP_WIDTH_KM,
            steps: 1,
            scars: false,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let r = BRUSH_KM / KM;
        let mut stroke = ScarpStroke::new(spec, FACE, elev());
        let plans: Vec<_> = path(&[(0.0, -450.0), (0.0, 450.0)], r * STAMP_SPACING)
            .into_iter()
            .map(|c| stroke.stamp(&map, c, r, HARDNESS, FLOW))
            .filter(|p| !p.is_empty())
            .collect();
        map.begin_stroke();
        for plan in &plans {
            map.scarp(plan);
        }
        map.end_stroke();
        map
    }

    /// Abyssal hills and seamounts east of a trench `east` kilometers east
    /// of the middle, with the default settings, as strokes along arcs that
    /// follow the trench.
    fn incoming(&self, map: &mut Heightmap, east: f64) {
        let r = BRUSH_KM / KM;
        // Arcs around the center of the curve of the trench, back and forth.
        let mut points = Vec::new();
        for (i, d) in [60.0, 200.0, 340.0].into_iter().enumerate() {
            let radius = TRENCH_CURVE_KM + d;
            let mut arc: Vec<(f64, f64)> = (-8..=8)
                .map(|k| {
                    let angle = f64::from(k) * 500.0 / radius / 8.0;
                    (
                        east + radius * angle.cos() - TRENCH_CURVE_KM,
                        radius * angle.sin(),
                    )
                })
                .collect();
            if i % 2 == 1 {
                arc.reverse();
            }
            points.extend(arc);
        }
        let centers = path(&points, r * STAMP_SPACING);
        let hills = AbyssalHills {
            rate: 60.0,
            hills: 1.0,
            fit: true,
            scale: 1.0,
            length: 1.0,
            warp: 0.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let mut stroke = AbyssalStroke::new(hills, FACE, elev());
        map.begin_stroke();
        for &c in &centers {
            stroke.push(pen_place(c, r));
        }
        for plan in stroke.plans() {
            map.abyssal(&plan);
        }
        map.end_stroke();
        let spec = Seamounts {
            density: 50.0,
            height_m: 400.0,
            age_myr: 60.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let mut stroke = SeamountStroke::new(spec, FACE);
        map.begin_stroke();
        for &c in &centers {
            for plan in stroke.step(map, &[pen_place(c, r)], SEAMOUNT_SECONDS) {
                map.seamounts(&plan);
            }
        }
        map.end_stroke();
    }

    /// A stroke north `east` kilometers east of the middle at the largest
    /// radius, with the arc, the erosion of the arc, and the back-arc basin
    /// if `back_arc`. The stroke is an arc of a circle of
    /// `TRENCH_CURVE_KM`, convex toward the incoming plate, as the
    /// Aleutian Trench and the Mariana Trench are.
    fn trench(&self, east: f64, back_arc: bool) -> Heightmap {
        let mut map = flat(env_or("SEA_LOOK_FLOOR", -5000.0));
        self.incoming(&mut map, east);
        let mut spec = Trench {
            radius: TRENCH_LINE_RADIUS,
            depth_m: 2000.0,
            age_myr: 100.0,
            side: TrenchSide::Left,
            margin: TrenchMargin::Accretionary,
            arc: true,
            dip_deg: env_or("SEA_LOOK_DIP", 30.0),
            back_arc,
            far_side: if std::env::var_os("SEA_LOOK_CONTINENT").is_some() {
                FarSide::Continent
            } else {
                FarSide::RemnantArc
            },
            bend: 1.0,
            gap_km: env_or("SEA_LOOK_GAP", 60.0),
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        spec.radius = env_or("SEA_LOOK_RADIUS", spec.fit_radius() * KM) / KM;
        let radius = spec.radius;
        let mut line = TrenchLine::new(spec, FACE, elev());
        let half_km = 0.5 * env_or("SEA_LOOK_LENGTH", 1600.0);
        let curve: Vec<(f64, f64)> = (-8..=8)
            .map(|i| {
                let angle = f64::from(i) * half_km / TRENCH_CURVE_KM / 8.0;
                (
                    east + TRENCH_CURVE_KM * (angle.cos() - 1.0),
                    TRENCH_CURVE_KM * angle.sin(),
                )
            })
            .collect();
        for p in path(&curve, LINE_SPACING * radius) {
            line.push(p, FLOW);
        }
        let mut erosion = erosion(&map, trench_window(&line, FACE), self.seed);
        let step = erode_trench(&mut erosion, &line, EROSION);
        map.begin_stroke();
        let mut from = 0;
        while from < line.len() {
            let plan = line.plan(from);
            map.trench(&plan);
            from = plan.end;
        }
        map.erode(&step);
        map.end_stroke();
        map
    }

    /// A hotspot track on the floor `map` along a path of places in
    /// kilometers east and north of the middle, from its old end to the
    /// hotspot.
    fn hotspot(&self, places: &[(f64, f64)], reefs: bool, mut map: Heightmap) -> Heightmap {
        let radius = HOTSPOT_RADIUS_KM / KM;
        let spec = Hotspot {
            radius,
            height_m: HOTSPOT_HEIGHT_M,
            speed_mm: HOTSPOT_SPEED_MM,
            reefs,
            spacing: std::env::var("SEA_LOOK_SPACING")
                .map_or(HOTSPOT_SPACING, |v| v.parse().unwrap()),
            age_progression: std::env::var_os("SEA_LOOK_FLAT_AGE").is_none(),
            chain_age_myr: std::env::var("SEA_LOOK_CHAIN_AGE")
                .map_or(HOTSPOT_CHAIN_AGE_MYR, |v| v.parse().unwrap()),
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let mut line = HotspotLine::new(spec, FACE);
        // The points are as far apart as for a brush as wide as the swell.
        for p in path(places, LINE_SPACING * SWELL_REACH * radius) {
            line.push(p, FLOW);
        }
        // The heightmap holds the ground from before the stroke.
        line.finish(&map);
        let windows = hotspot_windows(&line, FACE);
        let parts: Vec<WindowHeights> = (windows.parts.iter())
            .map(|&part| WindowHeights::new(&map, part))
            .collect();
        let mut erosion = IslandErosion::new(&windows, &parts);
        erosion.set_rain(Rain::default());
        erosion.set_channel(ChannelShape::new(CHANNEL_WIDTH_KM, FLOODPLAIN_KM, KM));
        erosion.set_branching(self.seed, 0.5);
        let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
        let step = erode_islands(&mut erosion, &line, EROSION, threads);
        map.begin_stroke();
        let mut from = 0;
        while from < line.len() {
            let plan = line.plan(from);
            map.hotspot(&plan);
            from = plan.end;
        }
        map.erode(&step);
        map.end_stroke();
        map
    }

    /// Land in the west third of the picture, a shelf at 100 m for 150 km
    /// east of the coast, and deep sea beyond it. The stroke runs north
    /// along the outer edge of the shelf.
    /// An island chain along a path of places in kilometers east and north
    /// of the middle, on a floor at -4,000 m, at `size` times the default
    /// brush radius.
    fn island_chain(&self, places: &[(f64, f64)], land: f64, size: f64) -> Heightmap {
        let map = flat(-4000.0);
        let spec = Islands {
            radius: size * ISLANDS_RADIUS_KM / KM,
            height_m: ISLANDS_HEIGHT_M,
            land,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let mut line = IslandLine::new(spec, FACE);
        for p in path(places, LINE_SPACING * spec.radius) {
            line.push(p, FLOW);
        }
        let seed = self.seed;
        let work = ChainWork::new(map, EROSION, move |cells| set_erosion(cells, seed));
        work.finish(&line, |_| {}, |_, _| {}).0
    }

    /// The island brush on a ring of places in kilometers, scaled by
    /// `size`, on a floor at -4,000 m, with its erosion if `erode` is true.
    fn island(&self, places: &[(f64, f64)], size: f64, erode: bool) -> Heightmap {
        let scaled: Vec<(f64, f64)> = places.iter().map(|&(e, n)| (size * e, size * n)).collect();
        self.island_rings(&[scaled], erode)
    }

    /// The island brush on rings of places in kilometers, by the even-odd
    /// rule, on a floor at -4,000 m, with its erosion if `erode` is true.
    fn island_rings(&self, rings: &[Vec<(f64, f64)>], erode: bool) -> Heightmap {
        let mut map = flat(-4000.0);
        let rings: Vec<Vec<V3>> = rings.iter().map(|r| ring_of(r)).collect();
        let area = IslandArea {
            anchor: rings[0][0],
            rings,
            height_m: ISLANDS_HEIGHT_M,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
            follow: std::env::var("SEA_LOOK_FOLLOW").map_or(ISLAND_FOLLOW, |v| v.parse().unwrap()),
        };
        let t = std::time::Instant::now();
        let island = Island::new(area, &map);
        let t_new = t.elapsed().as_secs_f64();
        let start = map.snapshot();
        map.begin_stroke();
        map.island(&island, None);
        let t_lay = t.elapsed().as_secs_f64() - t_new;
        if erode && std::env::var("SEA_LOOK_LAID").is_err() {
            let window = island_window(&island, FACE);
            let mut erosion = erosion(&map, window, self.seed);
            let before = WindowHeights::new(&start, window);
            let step = erode_island(&mut erosion, &before, &island, EROSION);
            let laid = map.snapshot();
            map.erode(&step);
            if let Some(window) = island_fine_window(&island, FACE) {
                let mut fine = self::erosion(&map, window, self.seed);
                let before = WindowHeights::new(&start, window);
                let laid = WindowHeights::new(&laid, window);
                map.erode(&refine_island(&mut fine, &before, &laid, &island, EROSION));
            }
        }
        let t_erode = t.elapsed().as_secs_f64() - t_new - t_lay;
        map.end_stroke();
        eprintln!("island {t_new:.2} s, lay {t_lay:.2} s, erosion {t_erode:.2} s");
        map
    }

    /// The band of `area` painted in 8 parts, with only the changes laid
    /// after each part, as the app lays them while you paint.
    fn paint_mountains(&self) -> Heightmap {
        let mut map = flat(RANGE_GROUND_M);
        let anchor = path(&RANGE_STROKE, 10.0 / KM)[0];
        map.begin_stroke();
        let mut old: Option<Mountains> = None;
        let parts: usize = std::env::var("SEA_LOOK_PARTS").map_or(8, |v| v.parse().unwrap());
        for k in 1..=parts {
            let t = std::time::Instant::now();
            let area = MountainArea {
                rings: vec![band_ring_to(k as f64 / 8.0)],
                anchor,
                height_m: MOUNTAINS_HEIGHT_M,
                world_km: KM,
                seed: self.seed,
                limits: Limits::default(),
                plateau: 0.0,
                basins: basins(),
                valleys: valleys(),
                variance: variance(),
                divide: 0.5,
                rock: None,
                water: None,
            };
            let m = Mountains::grow(area, &map, old.as_ref());
            let t_new = t.elapsed().as_secs_f64();
            let changes = m.changes(old.as_ref());
            let t_changes = t.elapsed().as_secs_f64() - t_new;
            let count = map.mountain_changes(&m, &changes);
            let t_lay = t.elapsed().as_secs_f64() - t_new - t_changes;
            eprintln!(
                "part {k}: network {t_new:.2} s, changes {t_changes:.2} s ({} tiles), lay {t_lay:.2} s ({count} texels)",
                changes.len()
            );
            old = Some(m);
        }
        map.end_stroke();
        map
    }

    /// The mountain area brush on rings of an area.
    fn mountains(&self, rings: &[Vec<V3>]) -> Heightmap {
        self.mountains_on(flat(RANGE_GROUND_M), rings, MOUNTAINS_HEIGHT_M, 0)
    }

    /// The mountain area brush on a map, with a height and the seed plus
    /// `more`.
    fn mountains_on(
        &self,
        map: Heightmap,
        rings: &[Vec<V3>],
        height_m: f64,
        more: u32,
    ) -> Heightmap {
        self.mountains_plateau(map, rings, height_m, more, plateau())
    }

    /// The coast of `slope_coast_map` with eroded mountains on the land, and
    /// the rivers as the app sets them: the channel map and a window of
    /// small rivers around the picture.
    fn valley_coast(&self, shape: CoastShape) -> Heightmap {
        let base = slope_coast_map(&shape);
        let mut map = self.mountains_on(base, &[coast_land_ring()], shape.height_m, 0);
        if env_or("SEA_LOOK_PARTICLES", 0.0) > 0.0 {
            erode_coast(&mut map);
        }
        let t = std::time::Instant::now();
        let flow = FlowMap::new(&CoarseHeights::new(&map));
        map.set_channels(Some(Arc::new(flow.channels(KM))));
        let window = Window::centered(at(0.0, 0.0), FACE, 1, COAST_WINDOW_CELLS);
        let window = window_channels(&WindowHeights::new(&map, window), &flow, KM);
        map.set_window(Some(Arc::new(window)));
        eprintln!("rivers {:.2} s", t.elapsed().as_secs_f64());
        map
    }

    /// The mountain area brush with no erosion, as the app lays it.
    fn mountains_as_app(&self, mut map: Heightmap, rings: &[Vec<V3>], height_m: f64) -> Heightmap {
        let area = MountainArea {
            anchor: rings[0][0],
            rings: rings.to_vec(),
            height_m,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
            plateau: plateau(),
            basins: basins(),
            valleys: valleys(),
            variance: variance(),
            divide: 0.5,
            rock: None,
            water: None,
        };
        let mountains = Mountains::new(area, &map);
        map.begin_stroke();
        map.mountains(&mountains);
        map.end_stroke();
        map
    }

    /// The mountain area brush with a plateau setting.
    fn mountains_plateau(
        &self,
        mut map: Heightmap,
        rings: &[Vec<V3>],
        height_m: f64,
        more: u32,
        plateau: f64,
    ) -> Heightmap {
        let area = MountainArea {
            anchor: rings[0][0],
            rings: rings.to_vec(),
            height_m,
            world_km: KM,
            seed: self.seed + more,
            limits: Limits::default(),
            plateau,
            basins: basins(),
            valleys: valleys(),
            variance: variance(),
            divide: 0.5,
            rock: None,
            water: None,
        };
        let t = std::time::Instant::now();
        let mountains = Mountains::new(area, &map);
        let t_new = t.elapsed().as_secs_f64();
        let mut erosion = erosion(&map, mountains_window(&mountains, FACE), self.seed);
        let step = erode_mountains(&mut erosion, &mountains, EROSION);
        let t_erode = t.elapsed().as_secs_f64() - t_new;
        map.begin_stroke();
        map.mountains(&mountains);
        let t_lay = t.elapsed().as_secs_f64() - t_new - t_erode;
        map.erode(&step);
        map.end_stroke();
        eprintln!("network {t_new:.2} s, erosion {t_erode:.2} s, lay {t_lay:.2} s");
        map
    }

    fn margin(&self) -> Heightmap {
        const COAST_KM: f64 = -356.0 + 712.0 / 3.0;
        const SHELF_KM: f64 = 150.0;
        let mut map = flat(-4500.0);
        let land = elev().level(200.0);
        let shelf = elev().level(-100.0);
        let lon_of = |km: f64| (km / KM).to_degrees();
        let corners = [
            map.texel_of(lonlat_to_dir(-12.0, -12.0)),
            map.texel_of(lonlat_to_dir(12.0, 12.0)),
            map.texel_of(lonlat_to_dir(-12.0, 12.0)),
            map.texel_of(lonlat_to_dir(12.0, -12.0)),
        ];
        assert!(corners.iter().all(|c| c.0 == 0));
        let x = corners.map(|c| c.1);
        let y = corners.map(|c| c.2);
        for ty in *y.iter().min().unwrap()..=*y.iter().max().unwrap() {
            for tx in *x.iter().min().unwrap()..=*x.iter().max().unwrap() {
                let d = map.texel_dir(0, tx, ty);
                let lon = d[1].atan2(d[0]).to_degrees();
                if lon < lon_of(COAST_KM) {
                    map.set(0, tx, ty, land);
                } else if lon < lon_of(COAST_KM + SHELF_KM) {
                    map.set(0, tx, ty, shelf);
                }
            }
        }
        let spec = Margin {
            shelf_m: -130.0,
            world_km: KM,
            seed: self.seed,
            limits: Limits::default(),
        };
        let r = BRUSH_KM / KM;
        let line_x = COAST_KM + SHELF_KM;
        let mut stroke = MarginStroke::new(spec, FACE);
        let plans: Vec<_> = path(&[(line_x, -450.0), (line_x, 450.0)], r * STAMP_SPACING)
            .into_iter()
            .map(|c| stroke.stamp(&map, c, r, HARDNESS, FLOW))
            .filter(|p| !p.is_empty())
            .collect();
        let mut erosion = erosion(&map, margin_window(&plans, FACE), self.seed);
        let step = erode_margin(&mut erosion, &plans, EROSION);
        map.begin_stroke();
        for plan in &plans {
            map.margin(plan);
        }
        map.erode(&step);
        map.end_stroke();
        map
    }
}

/// Lays the plans of a ridge on `start` with the GPU shader.
/// Paints the plans of a stroke on a flat heightmap with the GPU shader.
/// `rects` gives the rectangles of a plan, and `add` adds a plan to an
/// encoder, or returns `false` if the batch is full.
#[cfg(feature = "gpu")]
fn flat_on_gpu<P>(
    mut start: Heightmap,
    plans: &[P],
    rects: impl Fn(&P) -> [Option<vale_terrain::TexelRect>; 6],
    add: impl Fn(&vale_terrain::GpuHeightmap, &wgpu::Queue, &mut wgpu::CommandEncoder, &P) -> bool,
) -> Heightmap {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).expect("a wgpu adapter");
    eprintln!("adapter: {}", adapter.get_info().name);
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("the adapter gives a device");
    let map = vale_terrain::GpuHeightmap::new(&device, FACE as u32);
    map.clear(&queue, start.base());
    map.begin_stroke(&queue);
    let mut changed: [Option<vale_terrain::TexelRect>; 6] = [None; 6];
    let mut enc = device.create_command_encoder(&Default::default());
    for plan in plans {
        for (face, rect) in rects(plan).iter().enumerate() {
            let Some(rect) = *rect else { continue };
            changed[face] = Some(changed[face].map_or(rect, |r| vale_terrain::TexelRect {
                x0: r.x0.min(rect.x0),
                y0: r.y0.min(rect.y0),
                x1: r.x1.max(rect.x1),
                y1: r.y1.max(rect.y1),
            }));
        }
        if !add(&map, &queue, &mut enc, plan) {
            let full =
                std::mem::replace(&mut enc, device.create_command_encoder(&Default::default()));
            queue.submit([full.finish()]);
            map.begin_batch();
            assert!(add(&map, &queue, &mut enc, plan));
        }
    }
    queue.submit([enc.finish()]);
    map.begin_batch();
    let mut enc = device.create_command_encoder(&Default::default());
    let reads: Vec<_> = changed
        .iter()
        .enumerate()
        .filter_map(|(face, rect)| Some((face, (*rect)?)))
        .map(|(face, rect)| {
            (
                face,
                rect,
                map.read_rect(&device, &mut enc, face as u32, rect),
            )
        })
        .collect();
    queue.submit([enc.finish()]);
    let receivers: Vec<_> = reads
        .into_iter()
        .map(|(face, rect, readback)| {
            let (sender, receiver) = std::sync::mpsc::channel();
            readback.map(move |levels| sender.send(levels).expect("the reader waits"));
            (face, rect, receiver)
        })
        .collect();
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the device answers");
    for (face, rect, receiver) in receivers {
        let levels = receiver.recv().expect("the readback runs");
        start.store_rect(face, rect, &levels);
    }
    start
}

#[cfg(feature = "gpu")]
fn ridge_on_gpu(mut start: Heightmap, plans: &[vale_terrain::RidgePlan]) -> Heightmap {
    let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
    let adapter =
        pollster::block_on(instance.request_adapter(&Default::default())).expect("a wgpu adapter");
    eprintln!("adapter: {}", adapter.get_info().name);
    let (device, queue) =
        pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("the adapter gives a device");
    let map = vale_terrain::GpuHeightmap::new(&device, FACE as u32);
    map.clear(&queue, start.base());
    map.begin_stroke(&queue);
    let mut changed: [Option<vale_terrain::TexelRect>; 6] = [None; 6];
    for plan in plans {
        for (face, rect) in plan.rects.iter().enumerate() {
            let Some(rect) = *rect else { continue };
            let mut data = Vec::new();
            start.read_rect(face, rect, &mut data);
            map.upload(&queue, face as u32, rect, &data);
            changed[face] = Some(changed[face].map_or(rect, |r| vale_terrain::TexelRect {
                x0: r.x0.min(rect.x0),
                y0: r.y0.min(rect.y0),
                x1: r.x1.max(rect.x1),
                y1: r.y1.max(rect.y1),
            }));
        }
        let mut enc = device.create_command_encoder(&Default::default());
        assert!(map.ridge(&queue, &mut enc, plan));
        queue.submit([enc.finish()]);
        map.begin_batch();
    }
    let mut enc = device.create_command_encoder(&Default::default());
    let reads: Vec<_> = changed
        .iter()
        .enumerate()
        .filter_map(|(face, rect)| Some((face, (*rect)?)))
        .map(|(face, rect)| {
            (
                face,
                rect,
                map.read_rect(&device, &mut enc, face as u32, rect),
            )
        })
        .collect();
    queue.submit([enc.finish()]);
    let receivers: Vec<_> = reads
        .into_iter()
        .map(|(face, rect, readback)| {
            let (sender, receiver) = std::sync::mpsc::channel();
            readback.map(move |levels| sender.send(levels).expect("the reader waits"));
            (face, rect, receiver)
        })
        .collect();
    device
        .poll(wgpu::PollType::wait_indefinitely())
        .expect("the device answers");
    for (face, rect, receiver) in receivers {
        let levels = receiver.recv().expect("the readback runs");
        start.store_rect(face, rect, &levels);
    }
    start
}
