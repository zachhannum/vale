//! Writes the sample world of the docs site to a project file.
//!
//! ```sh
//! cargo run --release -p vale-app --example sample_world -- target/sample/Ondrevaal.gpkg
//! ```
//!
//! The world is painted by hand in code: each stroke has a fixed path in
//! longitude and latitude, as a person paints it with the brushes of the
//! app. The brushes run on the CPU with fixed seeds, so each run gives the
//! same world.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::AtomicU32;
use std::time::Instant;

use i_overlay::core::fill_rule::FillRule;
use i_overlay::core::overlay_rule::OverlayRule;
use i_overlay::float::single::SingleFloatOverlay;
use vale_app::document::Document;
use vale_app::globe::brush::{BrushSettings, STAMP_SPACING, Sample, Stroke, set_world};
use vale_app::globe::islands::{ChainErosion, island_chain};
use vale_app::globe::thumbnail;
use vale_app::globe::view::GlobeView;
use vale_app::raster_style;
use vale_app::region::{self, Region};
use vale_app::session::{self, Session};
use vale_import::geojson::{Imported, ImportedLayer};
use vale_store::{
    Feature, FrameRecord, FrameShape, Geometry, GeometryKind, LonLat, MapId, Neatline, PageId,
    Units, Uuid, Value, World,
};
use vale_style::{Color, Stroke as Line, StrokeKind};
use vale_terrain::math::{V3, add, angle, cross, dir_to_lonlat, lonlat_to_dir, normalize, scale};
use vale_terrain::{
    BasinLine, CHANNEL_WIDTH_KM, ChannelShape, ErodeBrush, Erosion, FLOODPLAIN_KM, Heightmap,
    ISLANDS_RADIUS_KM, IslandLine, LINE_SPACING, Limits, MAX_RIDGE_RADIUS, MarginStroke, Mode,
    Mountains, Rain, RangeLine, RidgeLine, Trace, Window, WindowHeights, basin, erode_margin,
    erode_mountains, erode_range, margin_window, mountains_window, polygonize,
};

/// The radius of the world, in kilometers.
const KM: f64 = 6371.0;
/// The face size of the height layer, in texels.
const FACE: usize = 2048;
/// The seed of the world.
const SEED: u32 = 11;
/// The sea floor before the first stroke, in meters.
const FLOOR_M: f64 = -4200.0;

/// A path in degrees of longitude and latitude.
type Path = &'static [(f64, f64)];

fn main() {
    let out = PathBuf::from(
        std::env::args()
            .nth(1)
            .expect("usage: sample_world <out.gpkg>"),
    );
    let start = Instant::now();
    let _ = std::fs::remove_file(&out);

    let brush = BrushSettings {
        world_km: KM,
        ..BrushSettings::default()
    };
    let elevation = brush.elevation;
    let mut map = Heightmap::new(FACE, elevation.level(FLOOR_M));
    map.set_undo_steps(false);

    paint_land(&mut map, &brush);
    eprintln!("land {:.1} s", start.elapsed().as_secs_f64());
    paint_relief(&mut map, &brush);
    eprintln!("relief {:.1} s", start.elapsed().as_secs_f64());
    paint_sea(&mut map, &brush);
    eprintln!("sea {:.1} s", start.elapsed().as_secs_f64());

    let coast = coast_rings(&map);
    let mut doc = Document::empty();
    doc.project.world = World {
        name: "Ondrevaal".to_string(),
        radius_km: KM,
        units: Units::Metric,
        seed: SEED,
        ..World::default()
    };
    add_vectors(&mut doc, &coast);
    add_frame(&mut doc);

    let mut session = Session::open(&out, &mut doc).expect("the project file");
    let id = doc.project.add_raster(
        "Height".to_string(),
        FACE as u32,
        "m".to_string(),
        elevation.min,
        elevation.max,
    );
    let raster = doc.project.raster_mut(id).expect("the new raster");
    session::sync_record(raster, &map);
    raster.hillshade.on = true;
    raster_style::store_raster_styles(&mut doc.project);
    doc.store_styles();
    session
        .flush(&mut doc.project, &mut [(id, &mut map)])
        .expect("the save");
    let view = GlobeView::centered(14.0, 18.0);
    session
        .save_thumbnail(|| vec![thumbnail::Layer::Raster(&map, 1.0)], &view)
        .expect("the picture of the start screen");
    session.wait_for_save();
    drop(session);
    eprintln!(
        "wrote {} in {:.1} s",
        out.display(),
        start.elapsed().as_secs_f64()
    );
}

/// The strokes of the height layer, in the order that a person paints
/// them.
fn paint_land(map: &mut Heightmap, brush: &BrushSettings) {
    // The shelves: raise strokes up to a ceiling below sea level.
    let shelf = BrushSettings {
        mode: Mode::Raise,
        hardness: 0.3,
        strength_m: 12000.0,
        ceiling_on: true,
        ceiling_m: -120.0,
        ..*brush
    };
    for (radius_km, path) in SHELF {
        stamps(map, &shelf, *radius_km, path, 0);
    }
    // The land masses: raise strokes up to a ceiling of low plains.
    let raise = BrushSettings {
        mode: Mode::Raise,
        hardness: 0.35,
        strength_m: 12000.0,
        ceiling_on: true,
        ceiling_m: 250.0,
        ..*brush
    };
    for (radius_km, path) in LAND {
        stamps(map, &raise, *radius_km, path, 1);
    }
    // Gulfs and bays.
    let lower = BrushSettings {
        mode: Mode::Lower,
        hardness: 0.3,
        strength_m: 2500.0,
        floor_on: true,
        floor_m: -1500.0,
        ..*brush
    };
    for (radius_km, path) in SEA {
        stamps(map, &lower, *radius_km, path, 2);
    }
    // The warp brush bends the round edges of the stamps.
    let warp = BrushSettings {
        mode: Mode::Warp,
        hardness: 0.2,
        warp_km: 500.0,
        scale_km: 1200.0,
        ..*brush
    };
    for (radius_km, path) in WARP {
        stamps(map, &warp, *radius_km, path, 3);
    }
    // The coastline brush along each coast.
    let coastline = BrushSettings {
        mode: Mode::Coastline,
        hardness: 0.4,
        coast_land_m: 700.0,
        coast_sea_m: 500.0,
        ..*brush
    };
    for (radius_km, scale_km, band_m, path) in COASTS {
        let coastline = BrushSettings {
            coast_scale_km: *scale_km,
            coast_land_m: *band_m,
            coast_sea_m: *band_m,
            ..coastline
        };
        stamps(map, &coastline, *radius_km, path, 4);
    }
}

/// The shelf strokes: the brush radius in kilometers and the path.
const SHELF: &[(f64, Path)] = &[
    (
        1120.0,
        &[(-8.0, 30.0), (2.0, 29.0), (12.0, 28.0), (20.0, 28.0)],
    ),
    (
        1120.0,
        &[(-6.0, 20.0), (4.0, 20.0), (14.0, 19.0), (22.0, 16.0)],
    ),
    (
        770.0,
        &[(20.0, 30.0), (26.0, 33.0), (32.0, 35.0), (36.0, 37.0)],
    ),
    (
        770.0,
        &[(20.0, 14.0), (27.0, 14.0), (33.0, 13.0), (36.0, 11.0)],
    ),
    (
        770.0,
        &[
            (6.0, 12.0),
            (9.0, 6.0),
            (11.0, 0.0),
            (12.0, -5.0),
            (15.0, -9.0),
        ],
    ),
    (630.0, &[(-10.0, 32.0), (-15.0, 36.0), (-17.0, 39.0)]),
    (560.0, &[(44.0, 44.0), (47.0, 40.0), (48.0, 37.0)]),
];

/// The land strokes: the brush radius in kilometers and the path.
const LAND: &[(f64, Path)] = &[
    (
        720.0,
        &[(-8.0, 30.0), (2.0, 29.0), (12.0, 28.0), (20.0, 28.0)],
    ),
    (
        720.0,
        &[(-6.0, 20.0), (4.0, 20.0), (14.0, 19.0), (22.0, 16.0)],
    ),
    (
        440.0,
        &[(20.0, 30.0), (26.0, 33.0), (32.0, 35.0), (36.0, 37.0)],
    ),
    (
        460.0,
        &[(20.0, 14.0), (27.0, 14.0), (33.0, 13.0), (36.0, 11.0)],
    ),
    (
        440.0,
        &[
            (6.0, 12.0),
            (9.0, 6.0),
            (11.0, 0.0),
            (12.0, -5.0),
            (15.0, -9.0),
        ],
    ),
    (320.0, &[(-10.0, 32.0), (-15.0, 36.0), (-17.0, 39.0)]),
    (440.0, &[(-2.0, 13.0), (4.0, 13.0)]),
    (380.0, &[(-12.0, 24.0), (-12.0, 18.0)]),
    (440.0, &[(2.0, 34.0), (10.0, 35.0)]),
    (290.0, &[(44.0, 44.0), (47.0, 40.0), (48.0, 37.0)]),
    (160.0, &[(-21.0, 23.0), (-22.0, 20.0)]),
];

/// The strokes that lower the ground for gulfs and bays.
const SEA: &[(f64, Path)] = &[
    (340.0, &[(38.0, 22.0), (31.0, 22.0), (25.0, 21.0)]),
    (220.0, &[(6.0, 39.0), (6.0, 35.0)]),
];

/// The warp strokes along the coasts.
const WARP: &[(f64, Path)] = &[(700.0, COAST)];

/// The coastline strokes, from broad to fine: the brush radius and the
/// size of the largest features in kilometers, the rise and the drop in
/// meters, and the path.
const COASTS: &[(f64, f64, f64, Path)] = &[
    (700.0, 500.0, 1500.0, COAST),
    (400.0, 100.0, 400.0, COAST),
    (300.0, 35.0, 250.0, COAST),
];

/// A path around the coast of the continent.
const COAST: Path = &[
    (-18.0, 40.0),
    (-15.0, 30.0),
    (-15.0, 18.0),
    (-6.0, 10.0),
    (4.0, 6.0),
    (8.0, -4.0),
    (14.0, -12.0),
    (16.0, -2.0),
    (16.0, 8.0),
    (26.0, 10.0),
    (37.0, 9.0),
    (36.0, 17.0),
    (26.0, 20.0),
    (24.0, 26.0),
    (34.0, 32.0),
    (38.0, 39.0),
    (28.0, 37.0),
    (18.0, 34.0),
    (8.0, 39.0),
    (-4.0, 36.0),
    (-12.0, 37.0),
    (-18.0, 40.0),
];

/// The strokes of the relief of the land.
fn paint_relief(map: &mut Heightmap, brush: &BrushSettings) {
    // Broad soft raises tilt the plains down from the uplands to the coasts.
    for (radius_km, strength_m, path) in TILT {
        let tilt = BrushSettings {
            mode: Mode::Raise,
            hardness: 0.0,
            strength_m: *strength_m,
            floor_on: true,
            floor_m: 1.0,
            ..*brush
        };
        stamps(map, &tilt, *radius_km, path, 6);
    }
    // Low hills on the plains.
    let noise = BrushSettings {
        mode: Mode::Noise,
        hardness: 0.3,
        noise_raise_m: 500.0,
        noise_lower_m: 100.0,
        scale_km: 350.0,
        noise_relief: 0.0,
        floor_on: true,
        floor_m: 1.0,
        ..*brush
    };
    for (radius_km, path) in HILLS {
        stamps(map, &noise, *radius_km, path, 5);
    }
    for (k, (height_m, valleys, ring)) in MOUNTAINS.iter().enumerate() {
        let settings = BrushSettings {
            mode: Mode::Mountains,
            mountains_height_m: *height_m,
            mountains_valleys: *valleys,
            ..*brush
        };
        let ring: Vec<V3> = ring
            .iter()
            .map(|&(lon, lat)| lonlat_to_dir(lon, lat))
            .collect();
        let anchor = ring[0];
        let area = settings.mountains_area(vec![ring], anchor, KM, SEED + 10 + k as u32);
        let mountains = Mountains::new(area, map);
        let mut cells = erosion(map, mountains_window(&mountains, FACE), brush);
        let step = erode_mountains(&mut cells, &mountains, brush.erosion);
        map.begin_stroke();
        map.mountains(&mountains);
        map.erode(&step);
        map.end_stroke();
    }
    // The old range along the spine of the southern peninsula.
    let range = BrushSettings {
        mode: Mode::Range,
        strength_m: 1400.0,
        range_spacing_km: 35.0,
        ..*brush
    };
    let radius = 130.0 / KM;
    let mut line = RangeLine::new(range.range_spec(radius, KM, SEED + 20), FACE);
    for dir in densify(RANGE, LINE_SPACING * radius) {
        line.push(dir, 1.0);
    }
    let middle = lonlat_to_dir(RANGE[RANGE.len() / 2].0, RANGE[RANGE.len() / 2].1);
    let mut cells = erosion(map, Window::centered(middle, FACE, 1, 512), brush);
    let step = erode_range(&mut cells, &line, 0.0..line.length(), brush.erosion);
    map.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        map.range(&plan);
        from = plan.end;
    }
    map.erode(&step);
    map.end_stroke();
    // The basin of the great river of the interior.
    let settings = BrushSettings {
        mode: Mode::Basin,
        strength_m: 300.0,
        basin_uplift: false,
        ..*brush
    };
    let ring: Vec<V3> = BASIN
        .iter()
        .map(|&(lon, lat)| lonlat_to_dir(lon, lat))
        .collect();
    let spec = settings.basin_spec(KM, SEED + 30, Rain::default());
    let line = BasinLine::new(spec, &[ring], FACE);
    let cut = basin(map, &line);
    map.begin_stroke();
    map.basin(&cut);
    map.end_stroke();
    // The erode brush over the plains.
    let radius = 700.0 / KM;
    let brushes: Vec<ErodeBrush> = ERODE
        .iter()
        .flat_map(|path| densify(path, STAMP_SPACING * radius))
        .map(|center| ErodeBrush {
            center,
            radius,
            hardness: 0.3,
            flow: 1.0,
        })
        .collect();
    let mut cells = erosion(
        map,
        Window::centered(lonlat_to_dir(12.0, 18.0), FACE, 2, 640),
        brush,
    );
    let step = cells.steps(&brushes, ERODE_RATE, 8);
    map.begin_stroke();
    map.erode(&step);
    map.end_stroke();
}

/// The strokes at sea.
fn paint_sea(map: &mut Heightmap, brush: &BrushSettings) {
    // The passive margin along the east and south coasts.
    let radius = 260.0 / KM;
    let mut stroke = MarginStroke::new(brush.margin_spec(KM, SEED + 40), FACE);
    let plans: Vec<_> = densify(MARGIN, STAMP_SPACING * radius)
        .into_iter()
        .map(|c| stroke.stamp(map, c, radius, 0.3, 1.0))
        .filter(|p| !p.is_empty())
        .collect();
    let mut cells = erosion(map, margin_window(&plans, FACE), brush);
    let step = erode_margin(&mut cells, &plans, brush.erosion);
    map.begin_stroke();
    for plan in &plans {
        map.margin(plan);
    }
    map.erode(&step);
    map.end_stroke();
    // The ocean ridge in the east.
    let radius = MAX_RIDGE_RADIUS;
    let mut line = RidgeLine::new(
        brush.ridge_spec(radius, KM, SEED + 50),
        FACE,
        brush.elevation,
    );
    for dir in densify(RIDGE, LINE_SPACING * radius) {
        line.push(dir, 1.0);
    }
    map.begin_stroke();
    let mut from = 0;
    while from < line.len() {
        let plan = line.plan(from);
        map.ridge(&plan);
        from = plan.end;
    }
    map.end_stroke();
    // The island chain in the southeast.
    let radius = ISLANDS_RADIUS_KM / KM;
    let mut line = IslandLine::new(brush.islands_spec(radius, KM, SEED + 60), FACE);
    for dir in densify(CHAIN, LINE_SPACING * radius) {
        line.push(dir, 1.0);
    }
    let settings = ChainErosion {
        amount: brush.erosion,
        rain: Rain::default(),
        channel: brush.channel_shape(KM),
        branching: (SEED + 60, brush.branching),
    };
    let mut laid = Vec::new();
    let eroded = island_chain(
        map.snapshot(),
        line,
        settings,
        |texels| laid = texels,
        &AtomicU32::new(0),
    );
    map.begin_stroke();
    for (face, rect, levels) in laid.iter().chain(&eroded) {
        let width = rect.x1 - rect.x0;
        for (i, level) in levels.iter().enumerate() {
            map.set(*face, rect.x0 + i % width, rect.y0 + i / width, *level);
        }
    }
    map.end_stroke();
}

/// The erosion of a stroke in a window, with the settings of the brush.
fn erosion(map: &Heightmap, window: Window, brush: &BrushSettings) -> Erosion {
    let mut cells = Erosion::window_alone(&WindowHeights::new(map, window));
    cells.set_limits(Limits::default());
    cells.set_rain(Rain::default());
    cells.set_channel(ChannelShape::new(CHANNEL_WIDTH_KM, FLOODPLAIN_KM, KM));
    cells.set_branching(SEED, brush.branching);
    cells
}

/// The rate of the erode brush over the plains.
const ERODE_RATE: f64 = 2.0;

/// The raise strokes that tilt the plains: the brush radius in kilometers,
/// the strength in meters, and the path.
const TILT: &[(f64, f64, Path)] = &[
    (1300.0, 600.0, &[(-9.0, 36.0), (-7.0, 26.0), (-3.0, 16.0)]),
    (1600.0, 250.0, &[(8.0, 26.0), (14.0, 22.0)]),
    (700.0, 300.0, &[(28.0, 32.0), (34.0, 35.0)]),
    (500.0, 250.0, &[(10.0, 6.0), (12.0, -5.0)]),
    (350.0, 300.0, &[(45.0, 43.0), (47.5, 38.5)]),
];

/// The noise strokes over the plains.
const HILLS: &[(f64, Path)] = &[
    (900.0, &[(-6.0, 30.0), (8.0, 30.0), (22.0, 30.0)]),
    (900.0, &[(-4.0, 20.0), (10.0, 19.0), (22.0, 16.0)]),
    (500.0, &[(26.0, 34.0), (35.0, 36.0)]),
    (500.0, &[(24.0, 12.0), (35.0, 12.0)]),
    (450.0, &[(9.0, 8.0), (12.0, -6.0)]),
    (350.0, &[(46.0, 42.0), (47.0, 38.0)]),
];

/// The areas of the Mountains brush: the height of the highest peaks in
/// meters, the Valleys setting, and the ring of the painted area.
const MOUNTAINS: &[(f64, f64, Path)] = &[
    // The young cordillera along the west coast.
    (
        4200.0,
        0.3,
        &[
            (-12.5, 38.5),
            (-9.5, 37.0),
            (-8.0, 33.0),
            (-7.5, 28.0),
            (-7.0, 23.0),
            (-5.0, 18.0),
            (-1.0, 15.0),
            (1.0, 13.5),
            (-1.5, 12.5),
            (-6.0, 15.5),
            (-9.0, 19.0),
            (-10.5, 24.0),
            (-10.5, 29.0),
            (-11.0, 33.0),
            (-14.0, 38.5),
        ],
    ),
    // The hills of the northeastern island.
    (
        1500.0,
        0.4,
        &[
            (44.0, 44.5),
            (46.0, 43.5),
            (48.0, 39.5),
            (48.5, 37.5),
            (47.0, 38.0),
            (45.0, 41.0),
        ],
    ),
    // The old highlands of the northeast.
    (
        1700.0,
        0.6,
        &[
            (26.0, 31.0),
            (31.0, 32.5),
            (36.0, 35.0),
            (35.5, 37.0),
            (31.0, 35.5),
            (26.5, 33.5),
        ],
    ),
];

/// The range along the southern peninsula.
const RANGE: Path = &[(9.5, 8.0), (10.5, 3.0), (11.5, -2.0), (12.5, -6.5)];

/// The area of the basin of the interior.
const BASIN: Path = &[
    (-2.0, 14.0),
    (8.0, 13.0),
    (18.0, 14.0),
    (24.0, 17.0),
    (22.0, 24.0),
    (16.0, 29.0),
    (6.0, 30.0),
    (-2.0, 26.0),
];

/// The strokes of the erode brush.
const ERODE: &[Path] = &[
    &[(-4.0, 31.0), (10.0, 31.0), (22.0, 30.0)],
    &[(-2.0, 20.0), (10.0, 18.0), (24.0, 14.0), (34.0, 12.0)],
];

/// The margin stroke, along the outer edge of the shelf.
const MARGIN: Path = &[
    (40.0, 17.0),
    (40.0, 10.0),
    (36.0, 6.0),
    (28.0, 5.0),
    (20.0, 2.0),
    (17.5, -6.0),
    (16.0, -12.0),
];

/// The ocean ridge stroke.
const RIDGE: Path = &[
    (66.0, 48.0),
    (62.0, 32.0),
    (65.0, 15.0),
    (60.0, 0.0),
    (62.0, -16.0),
];

/// The island chain stroke.
const CHAIN: Path = &[(22.0, -14.0), (30.0, -13.0), (37.0, -9.0), (43.0, -4.0)];

/// A stroke of a stamp mode along a path, as the pen gives it at full
/// pressure.
fn stamps(map: &mut Heightmap, brush: &BrushSettings, radius_km: f64, path: Path, seed: u32) {
    let n = map.face_size();
    let radius = radius_km / KM;
    let mut out = Vec::new();
    let mut stroke = Stroke::default();
    for dir in densify(path, 0.25 * radius) {
        let sample = Sample {
            dir: Some(dir),
            flow: 1.0,
            radius,
        };
        stroke.add_sample(brush, n, sample, |d| map.sample(d), &mut out);
    }
    stroke.finish(brush, n, &mut out);
    map.begin_stroke();
    for mut stamp in out {
        set_world(&mut stamp, brush, n, KM, SEED + seed);
        map.stamp(&stamp);
    }
    if brush.mode == Mode::Coastline {
        map.fill_coast_holes();
    }
    map.end_stroke();
}

/// Points along the great circles through the places of a path, `spacing`
/// radians apart.
fn densify(path: &[(f64, f64)], spacing: f64) -> Vec<V3> {
    let dirs: Vec<V3> = path
        .iter()
        .map(|&(lon, lat)| lonlat_to_dir(lon, lat))
        .collect();
    let mut out = vec![dirs[0]];
    for w in dirs.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = angle(a, b);
        let steps = (len / spacing).ceil().max(1.0) as usize;
        let tangent = normalize(cross(normalize(cross(a, b)), a));
        for k in 1..=steps {
            let s = len * k as f64 / steps as f64;
            out.push(add(scale(a, s.cos()), scale(tangent, s.sin())));
        }
    }
    out
}

/// The rings of the land at sea level, in degrees. A ring of less than
/// `MIN_RING_DEG2` leaves out an islet or a pond.
fn coast_rings(map: &Heightmap) -> Vec<Vec<[f64; 2]>> {
    let sea = f64::from(map.bands.level(0.0));
    let trace = Trace {
        sigma: 1.5,
        tolerance: 0.7,
    };
    let contours = polygonize(map, &[sea], trace, &|_| true).expect("the trace");
    contours.limits[0]
        .iter()
        .map(|ring| {
            ring.iter()
                .map(|&d| {
                    let (lon, lat) = dir_to_lonlat(d);
                    [lon, lat]
                })
                .collect::<Vec<_>>()
        })
        .filter(|ring| area(ring).abs() >= MIN_RING_DEG2)
        .collect()
}

/// The smallest ring of the coast, in square degrees.
const MIN_RING_DEG2: f64 = 0.15;

/// The signed area of a ring, in square degrees.
fn area(ring: &[[f64; 2]]) -> f64 {
    let n = ring.len();
    (0..n)
        .map(|i| {
            let (a, b) = (ring[i], ring[(i + 1) % n]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum::<f64>()
        / 2.0
}

/// The first UUID of the features.
const UUID_BASE: u128 = 0x5a3e_0000_0000_4000_8000_0000_0000_0000;

/// A feature with a UUID that each run gives again.
fn feature(n: u128, geometry: Geometry, name: &str) -> Feature {
    let mut attributes = BTreeMap::new();
    attributes.insert("name".to_string(), Value::Text(name.to_string()));
    Feature::with_uuid(Uuid::from_u128(UUID_BASE + n), geometry, attributes)
}

/// The countries: a name and a region drawn by hand. The land inside the
/// region is the country, so its coast is the coast of the height layer.
/// The borders follow the foothills of the cordillera and the lower course
/// of the great river.
const COUNTRIES: &[(&str, Path)] = &[
    (
        "Calvorn",
        &[
            (-30.0, 48.0),
            (4.0, 48.0),
            (3.0, 41.0),
            (4.5, 37.0),
            (2.0, 33.0),
            (3.5, 29.0),
            (3.0, 25.5),
            (6.0, 22.0),
            (7.5, 18.0),
            (10.0, 15.5),
            (8.0, 12.5),
            (6.0, 10.0),
            (-30.0, 0.0),
        ],
    ),
    (
        "Ishtavel",
        &[
            (4.0, 48.0),
            (60.0, 48.0),
            (60.0, 21.0),
            (26.0, 20.0),
            (21.0, 21.5),
            (17.0, 20.5),
            (13.0, 22.0),
            (9.0, 21.0),
            (6.0, 22.0),
            (3.0, 25.5),
            (3.5, 29.0),
            (2.0, 33.0),
            (4.5, 37.0),
            (3.0, 41.0),
        ],
    ),
    (
        "Morrund",
        &[
            (-30.0, 0.0),
            (6.0, 10.0),
            (8.0, 12.5),
            (10.0, 15.5),
            (7.5, 18.0),
            (6.0, 22.0),
            (9.0, 21.0),
            (13.0, 22.0),
            (17.0, 20.5),
            (21.0, 21.5),
            (26.0, 20.0),
            (60.0, 21.0),
            (60.0, -25.0),
            (-30.0, -25.0),
        ],
    ),
];

/// The towns: a name, the longitude, and the latitude.
const TOWNS: &[(&str, f64, f64)] = &[
    ("Kestrabel", -3.0, 24.0),
    ("Pellisk", -4.0, 32.0),
    ("Ambrecht", 10.0, 26.0),
    ("Saltreach", 19.0, 31.5),
    ("Corrowin", 30.0, 31.0),
    ("Isk", 44.8, 40.6),
    ("Varek", 13.0, 15.0),
    ("Selvane", 30.0, 12.5),
    ("Dravick", 14.0, -4.0),
];

/// The roads: a name and a path through the towns.
const ROADS: &[(&str, Path)] = &[
    (
        "North road",
        &[
            (-4.0, 32.0),
            (-3.5, 28.0),
            (-3.0, 24.0),
            (2.0, 25.5),
            (6.0, 25.0),
            (10.0, 26.0),
            (14.0, 29.0),
            (16.0, 30.5),
            (19.0, 31.5),
            (25.0, 31.5),
            (30.0, 31.0),
        ],
    ),
    (
        "River road",
        &[
            (10.0, 26.0),
            (11.0, 22.0),
            (12.5, 18.0),
            (13.0, 15.0),
            (17.0, 14.0),
            (22.0, 14.5),
            (26.0, 13.0),
            (30.0, 12.5),
        ],
    ),
    (
        "South road",
        &[
            (13.0, 15.0),
            (11.5, 11.0),
            (12.0, 6.0),
            (13.0, 2.0),
            (13.5, -1.0),
            (14.0, -4.0),
        ],
    ),
];

fn add_vectors(doc: &mut Document, coast: &[Vec<[f64; 2]>]) {
    let mut n = 0;
    let mut next = || {
        n += 1;
        n
    };
    let mut countries = Vec::new();
    for (name, region) in COUNTRIES {
        let region: Vec<[f64; 2]> = region.iter().map(|&(lon, lat)| [lon, lat]).collect();
        let land = coast
            .to_vec()
            .overlay(&region, OverlayRule::Intersect, FillRule::EvenOdd);
        let polygons: Vec<Vec<Vec<LonLat>>> = land
            .into_iter()
            .map(|shape| {
                shape
                    .into_iter()
                    .map(|ring| ring.into_iter().collect())
                    .collect()
            })
            .collect();
        countries.push(feature(next(), Geometry::Polygons(polygons), name));
    }
    let roads = ROADS
        .iter()
        .map(|(name, path)| {
            let line = path.iter().map(|&(lon, lat)| [lon, lat]).collect();
            feature(next(), Geometry::Lines(vec![line]), name)
        })
        .collect();
    let towns = TOWNS
        .iter()
        .map(|&(name, lon, lat)| feature(next(), Geometry::Points(vec![[lon, lat]]), name))
        .collect();
    let imported = Imported {
        layers: vec![
            ImportedLayer {
                name: "Countries".to_string(),
                kind: GeometryKind::Polygon,
                features: countries,
            },
            ImportedLayer {
                name: "Roads".to_string(),
                kind: GeometryKind::Line,
                features: roads,
            },
            ImportedLayer {
                name: "Towns".to_string(),
                kind: GeometryKind::Point,
                features: towns,
            },
        ],
        skipped: 0,
    };
    let ids = doc.add_imported(imported, None);
    let (countries, roads, towns) = (ids[0], ids[1], ids[2]);

    let s = &mut doc.entry_mut(countries).unwrap().style;
    s.set_fill(None);
    s.set_stroke(Some(Line {
        color: Color::rgb(110, 60, 110),
        width: 1.3,
        kind: StrokeKind::dashed(),
    }));
    s.label.enabled = true;
    s.label.text = "name".to_string();
    s.label.size = 13.0;
    s.label.color = Color::rgb(90, 40, 50);

    let s = &mut doc.entry_mut(roads).unwrap().style;
    s.set_stroke(Some(Line::solid(Color::rgb(125, 95, 60), 0.9)));
    s.label.enabled = false;

    let s = &mut doc.entry_mut(towns).unwrap().style;
    s.set_fill(Some(Color::rgb(40, 40, 40)));
    s.set_stroke(Some(Line::solid(Color::rgb(255, 255, 255), 1.0)));
    s.set_point_radius(2.5);
    s.label.enabled = true;
    s.label.text = "name".to_string();
    s.label.size = 11.0;
    s.label.color = Color::rgb(30, 30, 30);
}

/// The frame of the continent on page 0, in the projection that the app
/// suggests for the region of the continent, at 1:35,000,000.
fn add_frame(doc: &mut Document) {
    let region = Region::new(-18.0, 66.0, -13.0, 46.0);
    let (_, spec) = region::suggest(&region);
    let atlas = &mut doc.project.atlas;
    atlas.maps[0].projection = spec.to_proj();
    let page = atlas.pages[0].clone();
    let margin = 12.0;
    let rect = [
        margin,
        margin,
        page.width_mm - margin,
        page.height_mm - margin,
    ];
    let (center, scale) = (region.center, 35_000_000.0);
    let frame = FrameRecord {
        id: vale_store::FrameId(0),
        map: MapId(0),
        shape: FrameShape::Rectangle(rect),
        center,
        scale,
        rotation: 0.0,
        graticule: Default::default(),
        neatline: Neatline::default(),
        world_outline: Neatline::world_outline(),
        border: Default::default(),
        frame_break: Default::default(),
    };
    atlas.add_frame(PageId(0), frame).expect("the frame");
}
