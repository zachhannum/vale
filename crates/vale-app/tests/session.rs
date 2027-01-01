mod images;

use std::time::{Duration, Instant};

use vale_app::document::Document;
use vale_app::memory;
use vale_app::pipeline::Quality;
use vale_app::ramps::DraftFrom;
use vale_app::session::{SAVE_DELAY, STEP_POLL, Session, latest_project, new_project_path, worlds};
use vale_app::ui::block::Block;
use vale_app::ui::{
    Action, AppState, LayerRef, Layout, NO_ROCK_MEMORY, RampApply, RampSource, RasterSpec,
    Workspace,
};
use vale_store::{
    BlendMode, GeometryKind, Hillshade, Project, ProjectFile, RasterDisplay, RasterId, Smoothing,
    Units, World,
};
use vale_style::expr::Filter;
use vale_style::{LayerStyle, PointSymbolizer, Rule, Style, Symbolizer};
use vale_terrain::math::lonlat_to_dir;
use vale_terrain::{
    Bands, CoarseHeights, Elevation, ErodeBrush, Erosion, FACES, FoldsSpec, FoldsStroke, Heightmap,
    Limits, Mode, RangeMode, RockMap, RockRule, Stamp, TexelRect, Window, WindowHeights,
};

const BASE: u16 = 19114;

/// One stroke of one stamp at a place.
fn paint(map: &mut Heightmap, lon: f64, lat: f64, radius: f64) {
    map.begin_stroke();
    map.stamp(&Stamp {
        center: lonlat_to_dir(lon, lat),
        radius,
        hardness: 0.3,
        flow: 1.0,
        mode: Mode::Raise,
        level: 0,
        strength: 9000.0,
        lower: 0.0,
        talus: 0.0,
        scale: 0.0,
        seed: 0,
        motion: [0.0; 3],
        ridged: false,
        relief: 0.0,
        grain: 0.0,
        channel: vale_terrain::ChannelShape::default(),
        invert: false,
        inlet: vale_terrain::Inlet::default(),
        irregularity: 0.0,
        profile: None,
        limits: Limits::default(),
    });
    assert!(map.end_stroke());
}

/// Each texel of the heightmap, face by face.
fn texels(map: &Heightmap) -> Vec<u16> {
    let n = map.face_size();
    let all = TexelRect {
        x0: 0,
        y0: 0,
        x1: n,
        y1: n,
    };
    let mut out = Vec::new();
    (0..FACES).for_each(|face| map.read_rect(face, all, &mut out));
    out
}

/// The ID of the first raster layer of a world.
const HEIGHT: RasterId = RasterId(0);

/// Gives the world a height layer for the heightmap. The first raster layer
/// of a world has the ID `HEIGHT`.
fn add_height(doc: &mut Document, map: &Heightmap) -> RasterId {
    let face_size = map.face_size() as u32;
    let (name, unit) = ("Height".to_string(), "m".to_string());
    doc.project
        .add_raster(name, face_size, unit, -6000.0, 6000.0)
}

/// The heightmap of the height layer, for a save.
fn maps(map: &mut Heightmap) -> [(RasterId, &mut Heightmap); 1] {
    [(HEIGHT, map)]
}

/// The heightmap of the height layer of a new start of the app with the
/// file.
fn reopen(path: &std::path::Path) -> (Session, Document, Heightmap) {
    let mut doc = Document::sample();
    let session = Session::open(path, &mut doc).unwrap();
    let (id, map) = session.load_maps().unwrap().remove(0);
    assert_eq!(id, HEIGHT);
    (session, doc, map)
}

#[test]
fn a_painted_world_opens_again_with_the_same_pixels() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    assert!(session.load_maps().unwrap().is_empty());

    // The corner of three faces, a place on one face, and a pole.
    let mut map = Heightmap::new(1024, BASE);
    add_height(&mut doc, &map);
    paint(&mut map, 45.0, 35.3, 0.2);
    paint(&mut map, -100.0, 5.0, 0.05);
    paint(&mut map, 0.0, 90.0, 0.1);
    map.bands.add(1234.5).unwrap();
    map.bands.set_color(1, [1, 2, 3]);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert!(session.last_save().tiles_written > 3);
    assert_eq!(session.last_save().tiles_written, map.allocated_tiles());
    assert!(!map.has_changes());
    drop(session);

    let (mut session, mut doc, mut loaded) = reopen(&path);
    assert_eq!(loaded.face_size(), 1024);
    assert_eq!(loaded.base(), BASE);
    assert_eq!(loaded.bands, map.bands);
    assert_eq!(loaded.allocated_tiles(), map.allocated_tiles());
    assert!(
        texels(&loaded) == texels(&map),
        "the texels are not the same"
    );
    assert!(texels(&loaded).iter().any(|&level| level > BASE + 5000));
    // The file holds the heightmap that the app loaded.
    assert!(!loaded.has_changes() && !loaded.can_undo());
    assert_eq!(doc.project.rasters().len(), 1);
    let start = Instant::now();
    let tick = session.tick(&mut doc.project, &mut maps(&mut loaded), false, start);
    assert_eq!(tick.unwrap(), None);
}

/// A project file and a world with a height layer. The heightmap of the
/// layer keeps no undo steps in memory, as the app has it.
fn start(path: &std::path::Path) -> (Session, Document, Heightmap) {
    let mut doc = Document::sample();
    let session = Session::open(path, &mut doc).unwrap();
    let mut map = Heightmap::new(1024, BASE);
    map.set_undo_steps(false);
    add_height(&mut doc, &map);
    (session, doc, map)
}

#[test]
fn undo_works_after_a_close_and_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    assert!(!session.can_undo());
    paint(&mut map, 45.0, 35.3, 0.2);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let first = texels(&map);
    paint(&mut map, -100.0, 5.0, 0.05);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let second = texels(&map);
    assert!(first != second && !map.can_undo());
    drop(session);

    let (mut session, mut doc, mut map) = reopen(&path);
    map.take_reset();
    map.take_dirty();
    assert!(session.can_undo() && !session.can_redo());
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert!(texels(&map) == first, "the texels are not the same");
    // The GPU gets the tiles, and the file needs no save.
    assert!(map.take_dirty().iter().any(Option::is_some));
    assert!(!map.has_changes());
    let tick = session.tick(&mut doc.project, &mut maps(&mut map), false, Instant::now());
    assert_eq!(tick.unwrap(), None);
    assert!(session.can_undo() && session.can_redo());
    drop(session);

    // The redo step is in the file too.
    let (mut session, mut doc, mut map) = reopen(&path);
    assert!(texels(&map) == first, "the texels are not the same");
    assert!(session.redo(&mut doc, &mut maps(&mut map)).unwrap());
    assert!(texels(&map) == second, "the texels are not the same");
    assert!(!session.can_redo());

    // The first save has the new layer and its first stroke. The undo of
    // that save frees the tiles, and the world has no raster layer again.
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.allocated_tiles(), 0);
    assert!(texels(&map).iter().all(|&level| level == BASE));
    assert!(!session.can_undo());
    assert!(!session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(doc.project.rasters(), []);

    // A new stroke removes the redo steps.
    assert!(session.can_redo());
    let next = add_height(&mut doc, &map);
    assert_ne!(next, HEIGHT);
    paint(&mut map, 0.0, 90.0, 0.1);
    let project = &mut doc.project;
    session.flush(project, &mut [(next, &mut map)]).unwrap();
    assert!(session.can_undo() && !session.can_redo());
}

#[test]
fn brush_strokes_and_vector_edits_use_the_same_log() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    let entries = doc.frame.entries.len();

    paint(&mut map, 45.0, 35.3, 0.2);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    // The save gives the height layer its style.
    let layers = doc.project.layers().to_vec();
    let painted = texels(&map);
    let layer = |name: &str| doc.project.layers().iter().find(|l| l.name == name);
    let places = layer("Places").unwrap().id;
    doc.remove_layer(places);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    paint(&mut map, -100.0, 5.0, 0.05);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let last = texels(&map);
    // The height layer and two vector layers stay.
    assert_eq!(doc.project.layers().len(), 3);

    // The edits go back in the reverse order.
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert!(texels(&map) == painted, "the texels are not the same");
    assert_eq!(doc.project.layers().len(), 3);
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert!(texels(&map) == painted, "the texels are not the same");
    assert_eq!(doc.project.layers(), layers);
    assert_eq!(doc.frame.entries.len(), entries);
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.allocated_tiles(), 0);
    // The first save had the new height layer and the first stroke.
    assert_eq!(doc.project.layers(), &layers[1..]);
    assert_eq!(doc.project.rasters(), []);
    assert!(!session.can_undo());

    for _ in 0..3 {
        assert!(session.redo(&mut doc, &mut maps(&mut map)).unwrap());
    }
    assert!(texels(&map) == last, "the texels are not the same");
    assert_eq!(doc.project.layers().len(), 3);
    assert_eq!(doc.frame.entries.len(), entries - 1);
    assert!(!session.can_redo());
}

/// The app stops while a stroke is open. The file has no part of it.
#[test]
fn a_stroke_that_did_not_end_is_not_in_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    paint(&mut map, 45.0, 35.3, 0.2);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let first = texels(&map);

    map.begin_stroke();
    map.stamp(&Stamp {
        center: lonlat_to_dir(-100.0, 5.0),
        radius: 0.05,
        hardness: 0.3,
        flow: 1.0,
        mode: Mode::Raise,
        level: 0,
        strength: 9000.0,
        lower: 0.0,
        talus: 0.0,
        scale: 0.0,
        seed: 0,
        motion: [0.0; 3],
        ridged: false,
        relief: 0.0,
        grain: 0.0,
        channel: vale_terrain::ChannelShape::default(),
        invert: false,
        inlet: vale_terrain::Inlet::default(),
        irregularity: 0.0,
        profile: None,
        limits: Limits::default(),
    });
    assert!(texels(&map) != first);
    drop(session);

    let (mut session, mut doc, mut map) = reopen(&path);
    assert!(texels(&map) == first, "the texels are not the same");
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert!(!session.can_undo());
}

#[test]
fn one_hold_of_a_control_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    // The file holds the band limits and the ramp of a painted heightmap.
    paint(&mut map, 45.0, 35.3, 0.2);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let bands = map.bands.clone();
    let stored = ProjectFile::open(&path).unwrap().1;

    let start = Instant::now();
    for i in 0..3 {
        map.bands.set_color(1, [i as u8 + 1, 2, 3]);
        let now = start + 2 * SAVE_DELAY * i;
        let tick = session.tick(&mut doc.project, &mut maps(&mut map), true, now);
        assert_eq!(tick.unwrap(), Some(SAVE_DELAY));
    }
    assert_eq!(ProjectFile::open(&path).unwrap().1, stored);
    // The save comes at the end of the hold, with no delay.
    doc.project.world.name = "Held".to_string();
    let tick = session.tick(&mut doc.project, &mut maps(&mut map), false, start);
    assert_eq!(tick.unwrap(), None);
    session.wait_for_save();
    assert_eq!(ProjectFile::open(&path).unwrap().1, doc.project);

    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.bands, bands);
    assert_eq!(doc.project, stored);
    let tick = session.tick(
        &mut doc.project,
        &mut maps(&mut map),
        false,
        start + SAVE_DELAY,
    );
    assert_eq!(tick.unwrap(), None);
    assert!(session.can_redo());
    // The step before the hold is the stroke.
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert!(!session.can_undo());
}

#[test]
fn undo_restores_a_band_color() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    paint(&mut map, 45.0, 35.3, 0.2);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let before = map.bands.clone();
    assert!(map.bands.set_color(2, [1, 2, 3]));
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let colors = |path: &std::path::Path| {
        let project = ProjectFile::open(path).unwrap().1;
        let style = raster_colors(&project, HEIGHT).colors;
        assert_eq!(project.rasters()[0].colors, style);
        style
    };
    assert_eq!(colors(&path)[2], [1, 2, 3]);

    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.bands, before);
    assert_eq!(colors(&path), before.colors());
    assert_eq!(raster_colors(&doc.project, HEIGHT).colors, before.colors());
    assert!(session.redo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.bands.colors()[2], [1, 2, 3]);
}

#[test]
fn band_names_survive_a_save_an_undo_and_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    paint(&mut map, 45.0, 35.3, 0.2);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert!(map.bands.set_name(2, "Lowland"));
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let names = |path: &std::path::Path| {
        let project = ProjectFile::open(path).unwrap().1;
        let style = raster_colors(&project, HEIGHT).names;
        assert_eq!(project.rasters()[0].names, style);
        style
    };
    assert_eq!(names(&path)[2], "Lowland");

    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.bands.name(2), "");
    assert!(names(&path).is_empty());
    assert!(session.redo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.bands.name(2), "Lowland");
    assert_eq!(raster_colors(&doc.project, HEIGHT).names[2], "Lowland");
    drop(session);

    let (_session, doc, loaded) = reopen(&path);
    assert_eq!(loaded.bands.name(2), "Lowland");
    assert_eq!(doc.project.rasters()[0].names[2], "Lowland");
}

#[test]
fn opening_a_file_with_band_names_does_not_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    assert!(map.bands.set_name(1, "Shelf"));
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert!(session.can_undo());
    drop(session);

    // A save on open would start a new undo log.
    let (session, _, loaded) = reopen(&path);
    assert_eq!(loaded.bands.name(1), "Shelf");
    assert!(session.can_undo());
}

#[test]
fn applying_a_labeled_ramp_names_the_bands() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    let climate = RasterSpec {
        name: "Climate".to_string(),
        unit: "class".to_string(),
        min: 0.0,
        max: 300.0,
        face_size: 128,
        rock_cell: None,
    };
    let climate = state.add_raster(climate).unwrap();
    let ramps = state.ramps.list();
    let at = ramps
        .iter()
        .position(|r| r.name == "Köppen climate")
        .unwrap();
    let labels = ramps[at].labels.clone();
    state
        .apply_ramp(
            climate,
            at,
            RampApply::Make(labels.len()),
            vale_terrain::Part::All,
            None,
        )
        .unwrap();
    assert_eq!(state.globe.bands_mut(climate).unwrap().names(), labels);

    state.save_waiting().unwrap();
    let (_, stored) = ProjectFile::open(&path).unwrap();
    assert_eq!(stored.raster(climate).unwrap().names, labels);
    assert_eq!(raster_colors(&stored, climate).names, labels);
}

/// The values of the stops of layer `id` between its lowest and its
/// highest value.
fn inner_stops(state: &mut AppState, id: RasterId) -> Vec<f64> {
    let stops = state.globe.bands_mut(id).unwrap().stops().to_vec();
    stops[1..stops.len() - 1].iter().map(|s| s.value).collect()
}

#[test]
fn area_spacing_places_round_stops_and_keeps_sea_level() {
    use vale_terrain::{Part, Round};
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    let height = state.add_height();
    state.select(Some(LayerRef::Raster(height)));
    paint(&mut state.globe.map, 45.0, 35.3, 0.6);
    paint(&mut state.globe.map, -120.0, -40.0, 0.3);
    let at = (state.ramps.list().iter())
        .position(|r| r.name == "Topography")
        .unwrap();
    let count = 12;

    // Series: each stop is 0, or a round value that is a multiple of the
    // interval, or the same value below 0.
    for balance in [0.5, 1.0] {
        let how = RampApply::Area {
            count,
            round: Round::Series,
            interval: 50.0,
            balance,
        };
        state.apply_ramp(height, at, how, Part::All, None).unwrap();
        let values = inner_stops(&mut state, height);
        assert!(values.contains(&0.0), "{balance}: {values:?}");
        for v in values.iter().map(|v| v.abs()).filter(|v| *v != 0.0) {
            let scale = 10f64.powf(v.log10().floor());
            let m = v / scale;
            let series = vale_terrain::SERIES.iter().any(|s| (m - s).abs() < 1e-9);
            assert!(series && v % 50.0 == 0.0, "{balance}: {v} in {values:?}");
        }
        assert!(values.windows(2).all(|w| w[0] < w[1]), "{values:?}");
        // Each stop is a different round value, so there are `count` bands.
        let bands = state.globe.bands_mut(height).unwrap();
        assert_eq!(bands.colors().len(), count, "{balance}");
        assert_eq!(bands.colors().len(), values.len() + 1);
    }

    // Interval: each stop is a multiple of the interval.
    let how = RampApply::Area {
        count,
        round: Round::Interval,
        interval: 250.0,
        balance: 0.5,
    };
    state.apply_ramp(height, at, how, Part::All, None).unwrap();
    let values = inner_stops(&mut state, height);
    assert!(values.contains(&0.0), "{values:?}");
    assert!(values.iter().all(|v| v % 250.0 == 0.0), "{values:?}");

    // The height grows with the latitude, so most of the area is low, and
    // a lower balance moves the stops up toward the even spacing.
    let bands = state.globe.bands_mut(height).unwrap().clone();
    let map = &mut state.globe.map;
    let n = map.face_size();
    for face in 0..FACES {
        for (x, y) in (0..n).flat_map(|y| (0..n).map(move |x| (x, y))) {
            let lat = map.texel_dir(face, x, y)[2].asin().to_degrees();
            map.set(face, x, y, bands.level(lat * 60.0));
        }
    }
    let mut top = |balance: f64| {
        let how = RampApply::Area {
            count,
            round: Round::Interval,
            interval: 50.0,
            balance,
        };
        state.apply_ramp(height, at, how, Part::All, None).unwrap();
        inner_stops(&mut state, height)
    };
    let (low, high) = (top(0.2), top(1.0));
    assert!(low.last() > high.last(), "{low:?} {high:?}");
}

#[test]
fn a_save_after_one_stroke_writes_only_the_changed_tiles() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut map = Heightmap::new(2048, BASE);
    add_height(&mut doc, &map);
    paint(&mut map, 45.0, 35.3, 0.4);
    paint(&mut map, -120.0, -40.0, 0.4);
    let start = Instant::now();
    let project = &mut doc.project;
    assert_eq!(
        session
            .tick(project, &mut maps(&mut map), false, start)
            .unwrap(),
        Some(SAVE_DELAY)
    );
    // While a stroke waits for its texels, there is no save.
    let later = start + SAVE_DELAY;
    assert!(
        session
            .tick(project, &mut maps(&mut map), true, later)
            .unwrap()
            .is_some()
    );
    assert!(map.has_changes());
    assert_eq!(
        session
            .tick(project, &mut maps(&mut map), false, later)
            .unwrap(),
        None
    );
    let painted = map.allocated_tiles();
    assert!(painted > 20, "{painted} tiles");
    assert_eq!(session.last_save().tiles_written, painted);

    // One small stroke on the painted ground.
    paint(&mut map, 45.0, 35.3, 0.01);
    let stroke: Vec<usize> = map.changed().collect();
    assert!((1..=4).contains(&stroke.len()), "{stroke:?}");
    assert_eq!(map.allocated_tiles(), painted);
    session.flush(project, &mut maps(&mut map)).unwrap();
    assert_eq!(session.last_save().tiles_written, stroke.len());
    assert_eq!(session.last_save().tiles_deleted, 0);

    // A change of the bands writes the record and no tile.
    map.bands.add(77.0).unwrap();
    session.flush(project, &mut maps(&mut map)).unwrap();
    assert_eq!(session.last_save(), Default::default());
    drop(session);
    let (_, _, loaded) = reopen(&path);
    assert_eq!(loaded.bands, map.bands);
    assert!(
        texels(&loaded) == texels(&map),
        "the texels are not the same"
    );
}

/// One stroke of a thin line of stamps from one place to another.
fn paint_line(map: &mut Heightmap, from: (f64, f64), to: (f64, f64), radius: f64) {
    map.begin_stroke();
    let steps = 400;
    for i in 0..=steps {
        let t = f64::from(i) / f64::from(steps);
        let (lon, lat) = (from.0 + (to.0 - from.0) * t, from.1 + (to.1 - from.1) * t);
        map.stamp(&Stamp {
            center: lonlat_to_dir(lon, lat),
            radius,
            hardness: 0.5,
            flow: 1.0,
            mode: Mode::Raise,
            level: 0,
            strength: 9000.0,
            lower: 0.0,
            talus: 0.0,
            scale: 0.0,
            seed: 0,
            motion: [0.0; 3],
            ridged: false,
            relief: 0.0,
            grain: 0.0,
            channel: vale_terrain::ChannelShape::default(),
            invert: false,
            inlet: vale_terrain::Inlet::default(),
            irregularity: 0.0,
            profile: None,
            limits: Limits::default(),
        });
    }
    assert!(map.end_stroke());
}

#[test]
fn a_thin_stroke_saves_only_its_tiles_and_an_undo_restores_only_them() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut map = Heightmap::new(8192, BASE);
    map.set_undo_steps(false);
    add_height(&mut doc, &map);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();

    // A thin diagonal line across most of one face.
    paint_line(&mut map, (-30.0, -20.0), (30.0, 25.0), 0.002);
    let stroke: Vec<usize> = map.changed().collect();
    let keys: Vec<_> = stroke.iter().map(|&index| map.tile_key(index)).collect();
    assert!(keys.iter().all(|&(face, _, _)| face == keys[0].0));
    let span = |of: fn(&(usize, usize, usize)) -> usize| {
        let values = keys.iter().map(of);
        values.clone().max().unwrap() - values.min().unwrap() + 1
    };
    let around = span(|k| k.1) * span(|k| k.2);
    assert!(stroke.len() * 4 < around, "{} of {around}", stroke.len());
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert_eq!(session.last_save().tiles_written, stroke.len());

    // The undo frees the tiles of the stroke, and the GPU gets only them.
    map.take_reset();
    map.take_dirty_parts();
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.allocated_tiles(), 0);
    let parts = map.take_dirty_parts();
    let area: usize = parts
        .iter()
        .map(|(_, r)| (r.x1 - r.x0) * (r.y1 - r.y0))
        .sum();
    assert_eq!(area, stroke.len() * map.tile_size() * map.tile_size());

    // The redo puts the tiles back.
    assert!(session.redo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.changed().count(), 0);
    let mut restored: Vec<usize> = map.allocated().collect();
    restored.sort_unstable();
    assert_eq!(restored, stroke);
}

#[test]
fn a_save_on_its_thread_is_in_the_file_before_an_undo_and_after_wait_for_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    paint(&mut map, 45.0, 35.3, 0.2);
    let painted = texels(&map);
    session
        .start_save(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert!(!map.has_changes());
    // A stroke after the start of the save is not in the save.
    paint(&mut map, -100.0, 5.0, 0.05);
    session
        .start_save(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert!(texels(&map) == painted, "the texels are not the same");
    assert!(session.can_undo() && session.can_redo());

    session
        .start_save(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    session.wait_for_save();
    let (reader, project) = vale_store::read_project(&path).unwrap();
    let mut tiles = 0;
    let raster = project.raster(HEIGHT).unwrap();
    reader.load_tiles(raster, |_, _| tiles += 1).unwrap();
    assert_eq!(tiles, map.allocated_tiles());
    assert!(tiles > 0);
}

#[cfg(unix)]
#[test]
fn the_next_save_writes_the_tiles_of_a_save_that_failed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    paint(&mut map, 45.0, 35.3, 0.2);
    // The folder takes no new file, so the save fails.
    let mode = |m| std::fs::Permissions::from_mode(m);
    std::fs::set_permissions(dir.path(), mode(0o555)).unwrap();
    session
        .start_save(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    session.wait_for_save();
    std::fs::set_permissions(dir.path(), mode(0o755)).unwrap();
    assert!(!map.has_changes());
    let tick = session.tick(&mut doc.project, &mut maps(&mut map), false, Instant::now());
    assert!(tick.is_err());
    // The change waits for the next save.
    let tick = session.tick(&mut doc.project, &mut maps(&mut map), false, Instant::now());
    assert_eq!(tick.unwrap(), Some(SAVE_DELAY));
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert_eq!(session.last_save().tiles_written, map.allocated_tiles());

    // The next save also writes the rock of a save that failed.
    map.load_rock(Some(RockMap::new(1024, 2)));
    raise_land(&mut map, -100.0, 5.0, 300.0);
    std::fs::set_permissions(dir.path(), mode(0o555)).unwrap();
    session
        .start_save(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    session.wait_for_save();
    std::fs::set_permissions(dir.path(), mode(0o755)).unwrap();
    let tick = session.tick(&mut doc.project, &mut maps(&mut map), false, Instant::now());
    assert!(tick.is_err());
    assert!(session.has_unsaved());
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert!(!session.has_unsaved());
    assert!(session.last_save().rock_written > 0);
    drop(session);
    let (_, _, loaded) = reopen(&path);
    assert!(
        texels(&loaded) == texels(&map),
        "the texels are not the same"
    );
    assert_eq!(loaded.rock(), map.rock());
}

#[test]
fn a_heightmap_opens_again_with_its_face_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut map = Heightmap::new(2048, BASE);
    add_height(&mut doc, &map);
    paint(&mut map, 10.0, 10.0, 0.1);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    drop(session);

    let (mut session, mut doc, loaded) = reopen(&path);
    assert_eq!(loaded.face_size(), 2048);
    assert_eq!(doc.project.rasters()[0].face_size, 2048);

    // A heightmap of another face size does not go to the file. The world
    // goes to the file, and the file keeps its tiles.
    let mut small = Heightmap::new(1024, Elevation::default().level(0.0));
    paint(&mut small, -50.0, -50.0, 0.1);
    doc.project.world.name = "Other".to_string();
    session
        .flush(&mut doc.project, &mut maps(&mut small))
        .unwrap();
    assert_eq!(session.last_save(), Default::default());
    assert!(small.has_changes());
    drop(session);
    let (_, doc, again) = reopen(&path);
    assert_eq!(doc.project.world.name, "Other");
    assert_eq!(again.face_size(), 2048);
    assert!(
        texels(&again) == texels(&map),
        "the texels are not the same"
    );
}

#[test]
fn a_world_is_the_same_after_a_close_and_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("app data/project.gpkg");

    // The first start makes the file from the document.
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let start = Instant::now();
    session.flush(&mut doc.project, &mut []).unwrap();
    let mut tick =
        |doc: &mut Document, now| session.tick(&mut doc.project, &mut [], false, now).unwrap();
    assert_eq!(tick(&mut doc, start), None);

    // A change is on disk after the delay, and not before it.
    doc.project.world.name = "Aerth".to_string();
    (doc.project.world.wind_deg, doc.project.world.rain_shadow) = (45.0, 0.6);
    doc.set_radius_km(2500.0);
    let places = doc.project.layers()[2].id;
    doc.remove_layer(places);
    assert_eq!(tick(&mut doc, start), Some(SAVE_DELAY));
    let half = SAVE_DELAY / 2;
    assert_eq!(tick(&mut doc, start + half), Some(half));
    assert_ne!(ProjectFile::open(&path).unwrap().1, doc.project);
    assert_eq!(tick(&mut doc, start + SAVE_DELAY), None);
    session.wait_for_save();
    assert_eq!(ProjectFile::open(&path).unwrap().1, doc.project);

    // The app stops with no exit call. The next start has the same world,
    // and the layers keep the styles of the sample.
    drop(session);
    let mut next = Document::sample();
    assert_ne!(next.project, doc.project);
    let mut session = Session::open(&path, &mut next).unwrap();
    assert_eq!(next.project, doc.project);
    assert_eq!(next.frame.entries, doc.frame.entries);
    assert_eq!(next.frame.entries.len(), 2);

    // The exit saves a change that is newer than the delay.
    next.project.world.name = "Last".to_string();
    let now = Instant::now();
    assert!(session.load_maps().unwrap().is_empty());
    let project = &mut next.project;
    assert!(
        session
            .tick(project, &mut [], false, now)
            .unwrap()
            .is_some()
    );
    session.flush(project, &mut []).unwrap();
    assert_eq!(ProjectFile::open(&path).unwrap().1, next.project);
}

#[test]
fn a_new_layer_of_the_file_gets_an_entry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    drop(Session::open(&path, &mut doc).unwrap());

    let mut empty = Document::empty();
    drop(Session::open(&path, &mut empty).unwrap());
    assert_eq!(empty.project, doc.project);
    let names = |d: &Document| -> Vec<String> {
        let entries = d.frame.entries.iter();
        entries
            .map(|e| d.layer(e.layer).unwrap().name.clone())
            .collect()
    };
    assert_eq!(names(&empty), ["Land", "Rivers", "Places"]);
    assert_eq!(names(&empty), names(&doc));
}

#[test]
fn a_save_adds_no_raster_layer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::empty();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut map = Heightmap::new(1024, BASE);

    // A save of a world with no raster layer adds none.
    doc.project.world.name = "Aerth".to_string();
    let now = Instant::now();
    let tick = session.tick(&mut doc.project, &mut maps(&mut map), false, now);
    assert!(tick.unwrap().is_some());
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert_eq!(doc.project.rasters(), []);

    // A painted heightmap with no raster layer does not go to the file.
    paint(&mut map, 10.0, 20.0, 0.1);
    let tick = session.tick(&mut doc.project, &mut maps(&mut map), false, now);
    assert_eq!(tick.unwrap(), None);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert_eq!(doc.project.rasters(), []);
    assert!(session.load_maps().unwrap().is_empty());
    drop(session);
    let (file, saved) = ProjectFile::open(&path).unwrap();
    assert_eq!(saved.world.name, "Aerth");
    assert_eq!(saved.rasters(), []);
    drop(file);

    // The heightmap goes to the file after the world has its raster layer.
    let mut doc = Document::empty();
    let mut session = Session::open(&path, &mut doc).unwrap();
    add_height(&mut doc, &map);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert_eq!(doc.project.rasters().len(), 1);
    let layer = doc.project.raster_layer(HEIGHT).unwrap();
    assert_eq!(layer.name, "Height");
    drop(session);
    let (_, _, loaded) = reopen(&path);
    assert!(texels(&loaded) == texels(&map));
}

#[test]
fn a_new_raster_layer_and_the_removal_of_one_are_undo_steps() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    assert!(!state.can_undo());
    let height = state.add_height();
    let empty = layer_texels(&state, height);
    paint_layer(&mut state, height, 45.0, 35.3);
    let painted = layer_texels(&state, height);
    assert!(state.remove_raster(height));
    assert!(state.doc.project.rasters().is_empty());
    assert!(state.globe.raster_map(height).is_none());
    assert_eq!((state.globe.raster(), state.selected_layer), (None, None));
    let (file, stored) = ProjectFile::open(&path).unwrap();
    assert!(stored.rasters().is_empty());
    drop(file);

    // The undo of the removal puts back the layer with its tiles.
    state.undo();
    assert_eq!(state.doc.project.rasters().len(), 1);
    assert!(layer_texels(&state, height) == painted);
    // No layer is selected, so the brush paints no layer.
    assert_eq!(state.globe.raster(), None);
    assert_eq!(state.shown_raster().map(|raster| raster.id), Some(height));
    state.redo();
    assert!(state.doc.project.rasters().is_empty() && !state.can_redo());
    state.undo();

    // The stroke and the new layer are the two steps before it.
    state.undo();
    assert!(layer_texels(&state, height) == empty);
    assert_eq!(state.doc.project.rasters().len(), 1);
    state.undo();
    assert!(state.doc.project.rasters().is_empty() && !state.can_undo());
    assert!(state.globe.raster_map(height).is_none());
    state.redo();
    assert_eq!(state.doc.project.rasters()[0].id, height);
    assert!(layer_texels(&state, height) == empty);
    state.redo();
    assert!(layer_texels(&state, height) == painted);
}

/// The record of a raster layer in the project.
fn record(project: &Project, id: RasterId) -> &vale_store::Raster {
    project.raster(id).unwrap()
}

/// The name, the raster, and the visibility of a layer record.
fn row(layer: &vale_store::Layer) -> (&str, Option<RasterId>, bool) {
    (layer.name.as_str(), layer.raster(), layer.visible)
}

#[test]
fn the_project_file_stores_each_raster_layer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::empty();
    let mut session = Session::open(&path, &mut doc).unwrap();

    let project = &mut doc.project;
    let (name, unit) = ("Height".to_string(), "m".to_string());
    let height = project.add_raster(name, 1024, unit, -6000.0, 6000.0);
    let (name, unit) = ("Rain".to_string(), "mm".to_string());
    let rain = project.add_raster(name, 512, unit, 0.0, 4000.0);
    // A vector layer is between the two raster layers in the draw order.
    let lines = project.add_layer(
        "Roads".to_string(),
        vale_store::GeometryKind::Line,
        Vec::new(),
    );
    assert!(project.move_layer(lines, 1));
    let rain_layer = project.raster_layer(rain).unwrap().id;
    assert!(project.set_layer_visible(rain_layer, false));
    assert!(project.set_raster_opacity(rain, 0.25));
    let mut ground = Heightmap::new(1024, BASE);
    ground.bands.add(1234.5).unwrap();
    let mut wet = Heightmap::new(512, 0);
    wet.bands = Bands::with_range(0.0, 4000.0, false).unwrap();
    wet.bands.add(250.0).unwrap();
    wet.bands.set_color(1, [1, 2, 3]);
    paint(&mut ground, 45.0, 35.3, 0.2);
    paint(&mut wet, -100.0, 5.0, 0.1);
    paint(&mut wet, 0.0, 90.0, 0.1);
    let mut both = [(height, &mut ground), (rain, &mut wet)];
    session.flush(project, &mut both).unwrap();
    let tiles = ground.allocated_tiles() + wet.allocated_tiles();
    assert_eq!(session.last_save().tiles_written, tiles);
    assert!(!ground.has_changes() && !wet.has_changes());
    drop(session);

    let mut doc = Document::empty();
    let session = Session::open(&path, &mut doc).unwrap();
    let project = &doc.project;
    let ids: Vec<RasterId> = project.rasters().iter().map(|r| r.id).collect();
    assert_eq!(ids, [height, rain]);
    // The layer records have the order, the names, and the visibility.
    let rows: Vec<_> = project.layers().iter().map(row).collect();
    assert_eq!(
        rows,
        [
            ("Height", Some(height), true),
            ("Roads", None, true),
            ("Rain", Some(rain), false)
        ]
    );
    let (first, second) = (record(project, height), record(project, rain));
    assert_eq!((first.unit.as_str(), first.opacity), ("m", 1.0));
    assert_eq!((first.value_min, first.value_max), (-6000.0, 6000.0));
    assert_eq!(first.face_size, 1024);
    let values = |stops: &[vale_store::Stop]| stops.iter().map(|s| s.value).collect::<Vec<_>>();
    let map_values = |bands: &Bands| bands.stops().iter().map(|s| s.value).collect::<Vec<_>>();
    assert_eq!(values(&first.stops), map_values(&ground.bands));
    assert!(values(&first.stops).contains(&1234.5));
    assert_eq!((second.unit.as_str(), second.opacity), ("mm", 0.25));
    assert_eq!((second.value_min, second.value_max), (0.0, 4000.0));
    assert_eq!(second.face_size, 512);
    assert_eq!(values(&second.stops), map_values(&wet.bands));
    assert!(values(&second.stops).contains(&250.0));
    assert_eq!(second.colors[1], [1, 2, 3]);

    let loaded = session.load_maps().unwrap();
    assert_eq!(loaded.len(), 2);
    for ((id, loaded), (of, map)) in loaded.iter().zip([(height, &ground), (rain, &wet)]) {
        assert_eq!(*id, of);
        assert_eq!(loaded.face_size(), map.face_size());
        assert_eq!(loaded.base(), map.base());
        assert_eq!(loaded.bands, map.bands);
        assert_eq!(loaded.allocated_tiles(), map.allocated_tiles());
        assert!(texels(loaded) == texels(map), "the texels of {id:?}");
        assert!(!loaded.has_changes());
    }
    assert!(texels(&loaded[0].1) != vec![BASE; texels(&ground).len()]);
    assert!(loaded[1].1.allocated_tiles() > 0);
}

/// Each texel of the heightmap of a raster layer of the app.
fn layer_texels(state: &AppState, id: RasterId) -> Vec<u16> {
    texels(state.globe.raster_map(id).unwrap())
}

/// One stroke on a raster layer of the app, and its save.
fn paint_layer(state: &mut AppState, id: RasterId, lon: f64, lat: f64) {
    state.select(Some(LayerRef::Raster(id)));
    assert_eq!(state.globe.raster(), Some(id));
    paint(&mut state.globe.map, lon, lat, 0.1);
    state.save_waiting().unwrap();
}

#[test]
fn undo_and_redo_work_for_a_stroke_on_each_raster_layer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    let a = state.add_height();
    let b = state
        .add_raster(RasterSpec {
            name: "Rain".to_string(),
            unit: "mm".to_string(),
            min: 0.0,
            max: 4000.0,
            face_size: 512,
            rock_cell: None,
        })
        .unwrap();
    let empty = [layer_texels(&state, a), layer_texels(&state, b)];
    paint_layer(&mut state, a, 45.0, 35.3);
    paint_layer(&mut state, b, -100.0, 5.0);
    let painted = [layer_texels(&state, a), layer_texels(&state, b)];
    assert!(painted[0] != empty[0] && painted[1] != empty[1]);
    let check = |state: &AppState, a_painted: bool, b_painted: bool, step: &str| {
        let want_a = if a_painted { &painted[0] } else { &empty[0] };
        let want_b = if b_painted { &painted[1] } else { &empty[1] };
        assert!(layer_texels(state, a) == *want_a, "{step}: the first layer");
        assert!(
            layer_texels(state, b) == *want_b,
            "{step}: the second layer"
        );
    };

    // The second layer is selected. The second undo puts back the first
    // layer, which the globe does not show.
    assert_eq!(state.selected_raster(), Some(b));
    assert!(state.can_undo() && !state.can_redo());
    state.undo();
    check(&state, true, false, "the first undo");
    state.undo();
    check(&state, false, false, "the second undo");
    assert_eq!(state.globe.raster(), Some(b));
    assert_eq!(state.doc.project.rasters().len(), 2);
    state.redo();
    check(&state, true, false, "the first redo");
    state.redo();
    check(&state, true, true, "the second redo");
    assert!(!state.can_redo());

    // The first layer is selected. The first undo puts back the second
    // layer.
    state.select(Some(LayerRef::Raster(a)));
    assert_eq!(state.globe.raster(), Some(a));
    state.undo();
    check(
        &state,
        true,
        false,
        "the undo with the first layer selected",
    );
    state.undo();
    check(
        &state,
        false,
        false,
        "the second undo with the first layer selected",
    );
    state.redo();
    state.redo();
    check(&state, true, true, "the redo with the first layer selected");

    // The file has each stroke after a close and an open.
    state.save_waiting().unwrap();
    drop(state);
    let mut doc = Document::empty();
    let session = Session::open(&path, &mut doc).unwrap();
    let loaded = session.load_maps().unwrap();
    assert!(texels(&loaded[0].1) == painted[0]);
    assert!(texels(&loaded[1].1) == painted[1]);
    assert!(session.can_undo());
}

#[test]
fn a_new_radius_keeps_each_longitude_and_latitude() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut map = Heightmap::new(1024, BASE);
    add_height(&mut doc, &map);
    paint(&mut map, 10.0, 20.0, 0.1);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let layers = doc.project.layers().to_vec();
    let before = texels(&map);

    doc.set_radius_km(200.0);
    doc.project.world.units = Units::Imperial;
    assert_eq!(doc.project.layers(), layers);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    drop(session);

    let (_, next, loaded) = reopen(&path);
    assert_eq!(next.project.world.radius_km, 200.0);
    assert_eq!(next.project.world.units, Units::Imperial);
    assert_eq!(next.project.layers(), layers);
    assert!(texels(&loaded) == before);
}

#[test]
fn a_new_project_file_has_the_name_of_its_world_and_a_free_path() {
    let dir = tempfile::tempdir().unwrap();
    assert_eq!(latest_project(dir.path()), None);
    let first = new_project_path(dir.path(), " Pebble ");
    assert_eq!(first, dir.path().join("Pebble.gpkg"));
    std::fs::write(&first, b"").unwrap();
    std::fs::write(dir.path().join("notes.txt"), b"").unwrap();
    assert_eq!(latest_project(dir.path()), Some(first));
    let second = new_project_path(dir.path(), "Pebble");
    assert_eq!(second, dir.path().join("Pebble 2.gpkg"));
    let odd = new_project_path(dir.path(), "a/b: c");
    assert_eq!(odd, dir.path().join("a_b_ c.gpkg"));
    assert_eq!(
        new_project_path(dir.path(), ""),
        dir.path().join("World.gpkg")
    );
}

#[test]
fn the_list_of_the_worlds_has_a_name_for_each_file() {
    let dir = tempfile::tempdir().unwrap();
    assert!(worlds(dir.path()).is_empty());
    let world = |name: &str| World {
        name: name.to_string(),
        ..World::default()
    };
    for (file, name) in [("b", "Pebble"), ("a", "Aerth"), ("c", "Pebble")] {
        let path = dir.path().join(format!("{file}.gpkg"));
        drop(ProjectFile::create(&path, &Project::new(world(name))).unwrap());
    }
    std::fs::write(dir.path().join("broken.gpkg"), b"no").unwrap();
    std::fs::write(dir.path().join("notes.txt"), b"").unwrap();
    let list = worlds(dir.path());
    let names: Vec<&str> = list.iter().map(|world| world.name.as_str()).collect();
    // Two worlds with one name show the names of their files.
    assert_eq!(names, ["Aerth", "b", "broken", "c"]);
    assert_eq!(list[0].path, dir.path().join("a.gpkg"));
}

/// The face size of a raster layer that has a reduced heightmap.
const LARGE: usize = 4096;

/// A world with a project file and two large raster layers: a height and a
/// rain layer. The brush paints the rain layer.
fn large_world(path: &std::path::Path) -> (AppState, RasterId, RasterId) {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(path, &mut state.doc).unwrap());
    let height = state
        .add_raster(RasterSpec::height("Height", LARGE))
        .unwrap();
    let rain = RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: LARGE,
        rock_cell: None,
    };
    let rain = state.add_raster(rain).unwrap();
    (state, height, rain)
}

/// True if two heightmaps have the same tiles, texel for texel.
fn same_tiles(a: &Heightmap, b: &Heightmap) -> bool {
    let per_side = a.face_size().div_ceil(a.tile_size());
    let same = |index| match (a.tile(index), b.tile(index)) {
        (Some(a), Some(b)) => a == b,
        (None, None) => true,
        (Some(tile), None) => tile.iter().all(|level| *level == b.base()),
        (None, Some(tile)) => tile.iter().all(|level| *level == a.base()),
    };
    a.face_size() == b.face_size() && (0..FACES * per_side * per_side).all(same)
}

/// The whole heightmap of a raster layer of the app from its project file.
fn stored_map(state: &AppState, id: RasterId) -> Heightmap {
    let session = state.session.as_ref().unwrap();
    session
        .load_map(state.doc.project.raster(id).unwrap())
        .unwrap()
}

/// The whole heightmap of a raster layer of the app: from the main memory,
/// or else from the project file.
fn whole_map(state: &AppState, id: RasterId) -> Heightmap {
    match state.globe.raster_map(id) {
        Some(map) => map.snapshot(),
        None => stored_map(state, id),
    }
}

/// The texels that a reduced heightmap of a whole heightmap has.
fn reduced_texels(whole: &Heightmap, size: usize) -> Vec<u16> {
    let factor = whole.face_size() / size;
    let all = TexelRect {
        x0: 0,
        y0: 0,
        x1: size,
        y1: size,
    };
    let mut out = Vec::new();
    (0..FACES).for_each(|face| whole.read_reduced(face, all, factor, &mut out));
    out
}

#[test]
fn a_layer_that_is_not_the_brush_layer_holds_only_its_reduced_tiles() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, height, rain) = large_world(&dir.path().join("project.gpkg"));
    // The brush layer has its whole heightmap. Its strokes go to the file.
    paint_layer(&mut state, height, 45.0, 35.3);
    paint_layer(&mut state, height, -100.0, 5.0);
    let whole = state.globe.map.snapshot();
    let whole_bytes = state.globe.map_bytes(height);
    assert!(whole.allocated_tiles() >= 16, "{}", whole.allocated_tiles());
    assert!(state.globe.raster_map(height).is_some());
    assert!(state.globe.raster_map(rain).is_none());

    // The other layer has only its reduced heightmap, with the mean of each
    // block of texels of the file.
    paint_layer(&mut state, rain, 10.0, -40.0);
    assert_eq!(state.globe.raster(), Some(rain));
    assert!(state.globe.raster_map(height).is_none());
    let reduced = state.globe.display_map(height).unwrap();
    assert_eq!(reduced.face_size(), 2048);
    assert!(texels(reduced) == reduced_texels(&whole, 2048));
    assert!(same_tiles(&stored_map(&state, height), &whole));
    // A tile of the reduced heightmap has the texels of 4 tiles of the
    // whole heightmap.
    let bytes = state.globe.map_bytes(height);
    assert_eq!(bytes, reduced.memory_bytes());
    assert!(
        bytes > 0 && bytes <= whole_bytes / 2,
        "{bytes} of {whole_bytes}"
    );
    assert!(reduced.allocated_tiles() < whole.allocated_tiles());
    // The rain layer is the same after it leaves the brush.
    let rain_whole = state.globe.map.snapshot();
    state.select(Some(LayerRef::Raster(height)));
    assert!(state.globe.raster_map(rain).is_none());
    let reduced = state.globe.display_map(rain).unwrap();
    assert!(texels(reduced) == reduced_texels(&rain_whole, 2048));

    // A layer with a face of 2,048 texels or less stays whole.
    let small = state.add_height();
    assert_eq!(state.globe.map.face_size(), 1024);
    state.select(Some(LayerRef::Raster(rain)));
    assert!(state.globe.raster_map(small).is_some());

    // With no project file, each layer keeps its whole heightmap, and its
    // undo steps.
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    let height = state
        .add_raster(RasterSpec::height("Height", LARGE))
        .unwrap();
    state.globe.map.begin_stroke();
    paint(&mut state.globe.map, 45.0, 35.3, 0.1);
    state.globe.map.end_stroke();
    let rain = RasterSpec::height("Other", LARGE);
    let rain = state.add_raster(rain).unwrap();
    state.pump_layers(true);
    let map = state.globe.raster_map(height).unwrap();
    assert!(map.allocated_tiles() > 0 && map.can_undo());
    state.select(Some(LayerRef::Raster(height)));
    assert_eq!(state.globe.raster(), Some(height));
    assert!(state.globe.raster_map(rain).is_some() && state.globe.can_undo());
}

#[test]
fn the_brush_layer_frees_its_whole_heightmap_outside_the_globe_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, height, _) = large_world(&dir.path().join("project.gpkg"));
    paint_layer(&mut state, height, 45.0, 35.3);
    let mut wanted = state.globe.map.snapshot();
    assert!(state.globe.raster_map(height).is_some());
    assert!(state.globe.has_full_copy());

    // In the Atlas workspace, the brush paints no layer, and the layer
    // shows from its reduced heightmap.
    state.workspace = Workspace::Atlas;
    state.pump_layers(true);
    assert_eq!(state.globe.raster(), None);
    assert!(state.globe.raster_map(height).is_none());
    assert!(!state.globe.has_full_copy());
    assert_eq!(state.globe.display_map(height).unwrap().face_size(), 2048);
    assert!(same_tiles(&stored_map(&state, height), &wanted));
    // A change of the layers in the Atlas does not give the layer back.
    state.sync_globe();
    state.pump_layers(true);
    assert_eq!(state.globe.raster(), None);

    // Back in the globe workspace, the brush paints the layer again, from
    // its saved texels.
    state.workspace = Workspace::Globe;
    state.pump_layers(true);
    assert_eq!(state.globe.raster(), Some(height));
    assert!(state.globe.has_full_copy());
    assert!(state.globe.paintable, "the raster tools are on");
    assert!(same_tiles(&state.globe.map, &wanted));
    paint_layer(&mut state, height, -100.0, 5.0);
    paint(&mut wanted, -100.0, 5.0, 0.1);
    assert!(same_tiles(&stored_map(&state, height), &wanted));
}

#[test]
fn the_expressions_read_the_reduced_heightmap_of_a_large_layer_in_each_workspace() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, height, _) = large_world(&dir.path().join("project.gpkg"));
    let at = vale_terrain::math::lonlat_to_dir(45.0, 35.3);
    let before = state.globe.value_map(height).unwrap().sample_bilinear(at);
    paint_layer(&mut state, height, 45.0, 35.3);
    let in_globe = state.globe.value_map(height).unwrap();
    assert_eq!(in_globe.face_size(), 2048);
    let painted = in_globe.sample_bilinear(at);
    assert!(painted != before, "the reduced heightmap follows the brush");

    state.workspace = Workspace::Atlas;
    state.pump_layers(true);
    let in_atlas = state.globe.value_map(height).unwrap();
    assert_eq!(in_atlas.face_size(), 2048);
    assert_eq!(in_atlas.sample_bilinear(at), painted);
}

#[test]
fn a_whole_heightmap_that_does_not_fit_in_the_memory_does_not_load() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, height, rain) = large_world(&dir.path().join("project.gpkg"));
    paint_layer(&mut state, height, 45.0, 35.3);
    paint_layer(&mut state, rain, 10.0, -40.0);
    assert!(state.globe.raster_map(height).is_none());

    // The height layer needs more memory than the system still gives.
    let short = memory::heightmap_bytes(4096) + memory::RESERVE - 1;
    memory::set_test_available(Some(short));
    state.select(Some(LayerRef::Raster(height)));
    state.pump_layers(true);
    assert_eq!(state.globe.raster(), None);
    assert!(state.globe.raster_map(height).is_none());
    assert!(
        state.globe.raster_map(rain).is_none(),
        "the rain layer is saved and released"
    );
    assert_eq!(state.status, "Not enough memory to paint Height");
    let note = state
        .memory_note
        .as_ref()
        .map(|(id, text)| (*id, text.as_str()));
    assert_eq!(note, Some((height, "Not enough memory to paint Height")));
    assert!(!state.globe.paintable, "the raster tools are off");
    let why = state.blocks().brush(Mode::Raise);
    assert_eq!(
        why.map(Block::text),
        Some("Not enough memory to paint the layer")
    );

    // With enough memory, the layer loads.
    memory::set_test_available(Some(short + 1));
    state.sync_globe();
    state.pump_layers(true);
    assert_eq!(state.globe.raster(), Some(height));
    assert_eq!(state.memory_note, None);
    memory::set_test_available(None);
}

#[test]
fn after_the_atlas_a_heightmap_that_does_not_fit_frees_the_caches_of_the_atlas_first() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, height, _) = large_world(&dir.path().join("project.gpkg"));
    paint_layer(&mut state, height, 45.0, 35.3);
    state.workspace = Workspace::Atlas;
    state.pump_layers(true);

    // The first refusal frees the caches of the Atlas and waits for the
    // GPU. The next one says that the memory is not enough.
    let short = memory::heightmap_bytes(4096) + memory::RESERVE - 1;
    memory::set_test_available(Some(short));
    state.workspace = Workspace::Globe;
    state.pump_layers(true);
    assert_eq!(state.globe.raster(), None);
    assert_eq!(state.memory_note, None);
    state.sync_globe();
    state.pump_layers(true);
    assert!(state.memory_note.is_some());

    // When the memory is there, the layer loads at the next pass.
    memory::set_test_available(None);
    state.sync_globe();
    state.pump_layers(true);
    assert_eq!(state.globe.raster(), Some(height));
    assert_eq!(state.memory_note, None);
}

#[test]
fn the_brush_layer_loads_its_tiles_from_the_working_copy_and_paints_on() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, a, b) = large_world(&dir.path().join("project.gpkg"));
    // The same strokes on heightmaps that stay in the main memory.
    let mut wanted = [a, b].map(|id| whole_map(&state, id));
    let mut stroke = |state: &mut AppState, at: usize, lon: f64, lat: f64| {
        paint_layer(state, [a, b][at], lon, lat);
        paint(&mut wanted[at], lon, lat, 0.1);
        assert!(same_tiles(&state.globe.map, &wanted[at]), "layer {at}");
    };
    stroke(&mut state, 0, 45.0, 35.3);
    stroke(&mut state, 1, 45.0, 30.0);
    // The first layer comes back from the file, and the next stroke goes
    // on from its saved texels.
    stroke(&mut state, 0, 50.0, 35.3);
    stroke(&mut state, 1, -100.0, 5.0);
    stroke(&mut state, 0, 0.0, 90.0);
    for (id, wanted) in [a, b].into_iter().zip(&wanted) {
        assert!(same_tiles(&whole_map(&state, id), wanted));
        assert!(same_tiles(&stored_map(&state, id), wanted));
    }
    assert!(state.globe.raster_map(b).is_none());

    // In a window, a thread reads the tiles, and the brush waits for them.
    state.headless = false;
    state.select(Some(LayerRef::Raster(b)));
    assert_eq!(state.globe.raster(), Some(a));
    assert!(state.globe.busy() && !state.globe.paintable);
    let why = state.blocks().brush(Mode::Raise);
    assert_eq!(why.map(Block::text), Some("The layer is loading"));
    assert!(!state.can_undo());
    state.pump_layers(false);
    assert!(state.loading_layer() && state.globe.raster() == Some(a));
    let start = Instant::now();
    while state.globe.raster() != Some(b) {
        std::thread::sleep(std::time::Duration::from_millis(1));
        state.pump_layers(false);
        assert!(start.elapsed().as_secs() < 60, "the layer did not load");
        assert_eq!(state.loading_layer(), state.globe.raster() != Some(b));
    }
    assert!(state.globe.paintable && !state.loading_layer());
    assert_eq!(state.blocks().brush(Mode::Raise), None);
    assert!(same_tiles(&state.globe.map, &wanted[1]));
    // The layer that the brush left goes out of the main memory.
    state.pump_layers(false);
    assert!(state.globe.raster_map(a).is_none());

    // The same world opens with the reduced heightmap of each layer.
    drop(state);
    let mut doc = Document::empty();
    let session = Session::open(&dir.path().join("project.gpkg"), &mut doc).unwrap();
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.open_rasters(session.load_display_maps().unwrap());
    state.session = Some(session);
    for (id, wanted) in [a, b].into_iter().zip(&wanted) {
        assert!(state.globe.raster_map(id).is_none());
        let reduced = state.globe.display_map(id).unwrap();
        assert!(texels(reduced) == reduced_texels(wanted, 2048));
    }
    state.select(Some(LayerRef::Raster(a)));
    assert!(same_tiles(&state.globe.map, &wanted[0]));
}

#[test]
fn an_undo_on_a_layer_that_is_not_the_brush_layer_updates_its_picture() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, a, b) = large_world(&dir.path().join("project.gpkg"));
    paint_layer(&mut state, a, 45.0, 35.3);
    let first = state.globe.map.snapshot();
    paint_layer(&mut state, a, -100.0, 5.0);
    let second = state.globe.map.snapshot();
    // The brush paints the other layer with no edit.
    state.select(Some(LayerRef::Raster(b)));
    assert!(state.globe.raster_map(a).is_none());
    let picture = |state: &AppState| texels(state.globe.display_map(a).unwrap());
    assert!(picture(&state) == reduced_texels(&second, 2048));

    // The undo and the redo change the tiles of the file. The reduced
    // heightmap of the layer follows, with no whole heightmap in memory.
    state.undo();
    assert!(state.globe.raster_map(a).is_none());
    assert!(same_tiles(&stored_map(&state, a), &first));
    assert!(picture(&state) == reduced_texels(&first, 2048));
    assert!(picture(&state) != reduced_texels(&second, 2048));
    state.redo();
    assert!(picture(&state) == reduced_texels(&second, 2048));
    state.undo();
    state.undo();
    let empty = Heightmap::new(LARGE, first.base());
    assert!(picture(&state) == reduced_texels(&empty, 2048));
    assert_eq!(state.globe.raster(), Some(b));
    // The brush layer gets the texels of the file.
    state.redo();
    state.select(Some(LayerRef::Raster(a)));
    assert!(same_tiles(&state.globe.map, &first));
}

#[test]
fn the_export_of_a_layer_that_is_not_the_brush_layer_has_its_full_detail() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, a, b) = large_world(&dir.path().join("project.gpkg"));
    paint_layer(&mut state, a, 45.0, 35.3);
    paint_layer(&mut state, a, 0.0, 90.0);
    // The file of the layer while the brush paints it.
    let brush = dir.path().join("brush.tif");
    state.export_raster(a, brush.clone());
    assert!(!state.export_note.as_ref().unwrap().warning);

    state.select(Some(LayerRef::Raster(b)));
    assert!(state.globe.raster_map(a).is_none());
    let other = dir.path().join("other.tif");
    state.export_raster(a, other.clone());
    assert!(!state.export_note.as_ref().unwrap().warning);
    assert!(state.globe.raster_map(a).is_none());
    let (brush, other) = (std::fs::read(brush).unwrap(), std::fs::read(other).unwrap());
    assert!(brush.len() > 100_000, "{}", brush.len());
    assert!(brush == other, "the two files are not the same");
}

#[test]
fn each_raster_layer_keeps_its_own_smoothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    let height = state.add_height();
    let rain = RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 128,
        rock_cell: None,
    };
    let rain = state.add_raster(rain).unwrap();
    assert!(state.set_raster_smoothing(height, true));
    assert!(state.set_raster_sea_feature_size(height, 6.0));
    assert!(state.set_raster_blend_depth(height, 500.0));
    assert!(state.set_raster_feature_size(rain, 5.0));
    let on = Smoothing {
        on: true,
        sea_feature_size: 6.0,
        blend_depth: 500.0,
        ..Smoothing::default()
    };
    let five = Smoothing {
        feature_size: 5.0,
        ..Smoothing::default()
    };
    let smoothing = |project: &Project, id| project.raster(id).unwrap().smoothing;
    let check = |project: &Project, step: &str| {
        assert_eq!(smoothing(project, height), on, "{step}");
        assert_eq!(smoothing(project, rain), five, "{step}");
    };

    // The undo of a stroke after a save keeps the smoothing.
    state.save_waiting().unwrap();
    paint_layer(&mut state, rain, -100.0, 5.0);
    state.undo();
    check(&state.doc.project, "the undo of a stroke");
    state.undo();
    assert_eq!(smoothing(&state.doc.project, height), Smoothing::default());
    state.redo();
    check(&state.doc.project, "the redo");

    // A new layer saves the changes that wait, and the file keeps them.
    let next = RasterSpec {
        name: "Heat".to_string(),
        unit: "K".to_string(),
        min: 200.0,
        max: 330.0,
        face_size: 128,
        rock_cell: None,
    };
    state.add_raster(next).unwrap();
    let (_, stored) = ProjectFile::open(&path).unwrap();
    check(&stored, "the file");
    drop(state);
    let mut doc = Document::empty();
    let _session = Session::open(&path, &mut doc).unwrap();
    check(&doc.project, "the next start");
}

#[test]
fn each_raster_layer_keeps_its_own_hillshade() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    let height = state.add_height();
    let rain = RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 128,
        rock_cell: None,
    };
    let rain = state.add_raster(rain).unwrap();
    assert!(state.set_raster_hillshade(height, true));
    assert!(state.set_raster_hillshade_opacity(height, 0.3));
    assert!(state.set_raster_hillshade_opacity(rain, 0.8));
    assert!(state.set_raster_hillshade_highlights(rain, false));
    assert!(state.set_raster_hillshade_azimuth(height, 225.0));
    assert!(state.set_raster_hillshade_altitude(height, 30.0));
    assert!(state.set_raster_hillshade_exaggeration(height, 2.5));
    assert!(state.set_raster_hillshade_color(height, [40, 60, 110]));
    let shaded = Hillshade {
        on: true,
        opacity: 0.3,
        highlights: true,
        azimuth: 225.0,
        altitude: 30.0,
        exaggeration: 2.5,
        color: [40, 60, 110],
    };
    // A layer keeps the opacity and the highlights of its hillshade while
    // the hillshade is off.
    let kept = Hillshade {
        on: false,
        opacity: 0.8,
        highlights: false,
        ..Hillshade::default()
    };
    let hillshade = |project: &Project, id| project.raster(id).unwrap().hillshade;
    let check = |project: &Project, step: &str| {
        assert_eq!(hillshade(project, height), shaded, "{step}");
        assert_eq!(hillshade(project, rain), kept, "{step}");
    };

    // The undo of a stroke after a save keeps the hillshade.
    state.save_waiting().unwrap();
    paint_layer(&mut state, rain, -100.0, 5.0);
    state.undo();
    check(&state.doc.project, "the undo of a stroke");
    state.undo();
    assert_eq!(hillshade(&state.doc.project, height), Hillshade::default());
    state.redo();
    check(&state.doc.project, "the redo");

    // A new layer saves the changes that wait, and the file keeps them.
    let next = RasterSpec {
        name: "Heat".to_string(),
        unit: "K".to_string(),
        min: 200.0,
        max: 330.0,
        face_size: 128,
        rock_cell: None,
    };
    state.add_raster(next).unwrap();
    let (_, stored) = ProjectFile::open(&path).unwrap();
    check(&stored, "the file");
    drop(state);
    let mut doc = Document::empty();
    let _session = Session::open(&path, &mut doc).unwrap();
    check(&doc.project, "the next start");
}

#[test]
fn each_height_layer_keeps_its_own_switches_of_the_rivers_and_the_lines() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    let off = state.add_height();
    let on = state.add_height();
    assert!(state.set_raster_rivers(on, true));
    assert!(state.set_raster_lines(on, false));
    let rivers = |project: &Project, id| project.raster(id).unwrap().rivers;
    let lines = |project: &Project, id| project.raster(id).unwrap().lines;
    state.save_waiting().unwrap();
    drop(state);

    let mut doc = Document::empty();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert!(!rivers(&doc.project, off));
    assert!(rivers(&doc.project, on));
    assert!(lines(&doc.project, off));
    assert!(!lines(&doc.project, on));
}

#[test]
fn each_raster_layer_keeps_its_own_unit_ramp_band_limits_and_display() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    let height = state.add_height();
    let rain = RasterSpec {
        name: "Rain".to_string(),
        unit: "mm".to_string(),
        min: 0.0,
        max: 4000.0,
        face_size: 128,
        rock_cell: None,
    };
    let rain = state.add_raster(rain).unwrap();
    let bands = |state: &AppState, id| state.globe.display_map(id).unwrap().bands.clone();
    let height_bands = bands(&state, height);

    assert!(state.set_raster_display(rain, RasterDisplay::Gradient));
    assert!(state.set_raster_unit(rain, "mm/yr"));
    let map = state.globe.bands_mut(rain).unwrap();
    let index = map.add(1234.0).unwrap();
    map.set_color(1, [1, 2, 3]);
    // The unit of a height layer stays, and no other layer becomes one.
    assert!(!state.set_raster_unit(height, "ft"));
    assert!(!state.set_raster_unit(rain, "m"));
    assert!(state.set_raster_display(height, RasterDisplay::Grey));
    let rain_bands = bands(&state, rain);
    assert_eq!(rain_bands.stops()[index].value, 1234.0);

    // A change of the selection keeps the style of each layer.
    state.select(Some(LayerRef::Raster(height)));
    state.select(Some(LayerRef::Raster(rain)));
    let raster = |state: &AppState, id| state.doc.project.raster(id).unwrap().clone();
    assert_eq!(raster(&state, height).display, RasterDisplay::Grey);
    assert_eq!(raster(&state, height).unit, "m");
    assert_eq!(bands(&state, height), height_bands);
    assert_eq!(raster(&state, rain).display, RasterDisplay::Gradient);
    assert_eq!(raster(&state, rain).unit, "mm/yr");
    assert_eq!(bands(&state, rain), rain_bands);

    // A new layer saves the changes that wait, and the file keeps them.
    let next = RasterSpec {
        name: "Heat".to_string(),
        unit: "K".to_string(),
        min: 200.0,
        max: 330.0,
        face_size: 128,
        rock_cell: None,
    };
    state.add_raster(next).unwrap();
    let (_, stored) = ProjectFile::open(&path).unwrap();
    let (stored_height, stored_rain) =
        (stored.raster(height).unwrap(), stored.raster(rain).unwrap());
    assert_eq!(stored_height.display, RasterDisplay::Grey);
    assert_eq!(stored_height.unit, "m");
    assert_eq!(vale_app::session::bands_of(stored_height), height_bands);
    assert_eq!(stored_rain.display, RasterDisplay::Gradient);
    assert_eq!(stored_rain.unit, "mm/yr");
    assert_eq!(vale_app::session::bands_of(stored_rain), rain_bands);
}

/// A project file with one line layer that has no style.
fn unstyled(path: &std::path::Path) -> vale_store::LayerId {
    let mut project = Project::new(World::default());
    let id = project.add_layer("Roads".into(), GeometryKind::Line, Vec::new());
    ProjectFile::create(path, &project).unwrap();
    id
}

fn stored_style(path: &std::path::Path, id: vale_store::LayerId) -> Option<String> {
    let (_, project) = ProjectFile::open(path).unwrap();
    project.layer(id).unwrap().style.clone()
}

#[test]
fn a_snap_target_change_survives_a_reopen_with_no_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut project = Project::new(World::default());
    let roads = project.add_layer("Roads".into(), GeometryKind::Line, Vec::new());
    let towns = project.add_layer("Towns".into(), GeometryKind::Point, Vec::new());
    ProjectFile::create(&path, &project).unwrap();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    assert!(!state.can_undo());
    let types = vale_store::SnapTypes {
        vertices: true,
        edges: false,
        stops: false,
    };
    state.set_snap_target(roads, towns, types);
    assert!(!state.can_undo());
    state.save_waiting().unwrap();
    assert!(!state.can_undo());
    let want = state.doc.project.snap_targets(roads);
    assert_eq!(want.len(), 2);
    assert_eq!(want[1], (towns, types));
    drop(state);

    let mut doc = Document::empty();
    let session = Session::open(&path, &mut doc).unwrap();
    assert!(!session.can_undo());
    assert_eq!(doc.project.snap_targets(roads), want);
}

#[test]
fn opening_a_file_with_no_styles_stores_them_with_no_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.vale");
    let roads = unstyled(&path);
    let mut doc = Document::empty();
    let session = Session::open(&path, &mut doc).unwrap();
    assert!(!session.can_undo());
    let style = doc.entry(roads).unwrap().style.clone();
    assert_eq!(style, LayerStyle::default_for(GeometryKind::Line, 0, &[]));
    assert_eq!(doc.changed_styles(), []);
    drop(session);
    assert_eq!(stored_style(&path, roads), Some(style.to_json()));
}

#[test]
fn a_style_survives_a_save_and_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("styled.vale");
    let roads = unstyled(&path);
    let mut style = LayerStyle::default_for(GeometryKind::Line, 0, &[]);
    style.style.rules.push(style.style.rules[0].clone());
    style.style.rules[1].filter = Filter::new("kind = 'major'");
    style.style.rules[1].max_scale = Some(5.0e6);
    let (mut file, _) = ProjectFile::open(&path).unwrap();
    file.set_styles(&[(roads, style.to_json())]).unwrap();
    drop(file);

    // A save of another change keeps the style.
    let mut doc = Document::empty();
    let mut session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.entry(roads).unwrap().style, style);
    assert!(doc.rename_layer(roads, "Streets"));
    session.flush(&mut doc.project, &mut []).unwrap();
    assert!(session.can_undo());
    drop(session);

    let mut doc = Document::empty();
    Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.layer(roads).unwrap().name, "Streets");
    assert_eq!(doc.entry(roads).unwrap().style, style);
}

#[test]
fn a_marker_shape_and_hatch_survive_a_save_and_an_open() {
    use vale_store::FillKind;
    use vale_style::MarkerShape;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("towns.vale");
    let mut project = Project::new(World::default());
    let towns = project.add_layer("Towns".into(), GeometryKind::Point, Vec::new());
    ProjectFile::create(&path, &project).unwrap();

    let mut doc = Document::empty();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut style = doc.entry(towns).unwrap().style.clone();
    let rule = &mut style.style.rules[0];
    assert_eq!(rule.marker_shape(), Some(MarkerShape::Circle));
    assert_eq!(rule.marker_fill_kind(), Some(FillKind::Solid));
    rule.set_marker_shape(MarkerShape::Square);
    rule.set_marker_fill_kind(FillKind::Hatch);
    let mut hatch = rule.marker_hatch().unwrap();
    hatch.angle = 30.0;
    hatch.spacing = 3.5;
    rule.set_marker_hatch(Some(hatch));
    doc.entry_mut(towns).unwrap().style = style.clone();
    doc.store_styles();
    session.flush(&mut doc.project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::empty();
    Session::open(&path, &mut doc).unwrap();
    let rule = &doc.entry(towns).unwrap().style.style.rules[0];
    assert_eq!(rule.marker_shape(), Some(MarkerShape::Square));
    assert_eq!(rule.marker_hatch(), Some(hatch));
    assert_eq!(doc.entry(towns).unwrap().style, style);
}

#[test]
fn a_style_edit_is_an_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("edit.vale");
    let roads = unstyled(&path);
    let mut doc = Document::empty();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let before = doc.entry(roads).unwrap().style.clone();
    let mut after = before.clone();
    after.set_stroke(Some(vale_style::Stroke::solid(
        vale_style::Color::rgb(200, 0, 0),
        3.0,
    )));
    doc.entry_mut(roads).unwrap().style = after.clone();
    doc.store_styles();
    assert_eq!(doc.changed_styles(), []);
    session.flush(&mut doc.project, &mut []).unwrap();
    assert!(session.can_undo());
    assert_eq!(stored_style(&path, roads), Some(after.to_json()));

    assert!(session.undo(&mut doc, &mut []).unwrap());
    assert_eq!(doc.entry(roads).unwrap().style, before);
}

#[test]
fn the_opacity_and_the_blend_mode_of_a_vector_layer_survive_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mix.vale");
    let roads = unstyled(&path);
    let mut doc = Document::empty();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let style = &mut doc.entry_mut(roads).unwrap().style;
    style.opacity = 0.5;
    style.blend = BlendMode::Multiply;
    doc.store_styles();
    session.flush(&mut doc.project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::empty();
    Session::open(&path, &mut doc).unwrap();
    let style = &doc.entry(roads).unwrap().style;
    assert_eq!((style.opacity, style.blend), (0.5, BlendMode::Multiply));
}

#[test]
fn a_change_of_the_opacity_or_the_blend_mode_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mix.vale");
    let roads = unstyled(&path);
    let mut doc = Document::empty();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mix = |doc: &Document| {
        let style = &doc.entry(roads).unwrap().style;
        (style.opacity, style.blend)
    };
    doc.entry_mut(roads).unwrap().style.opacity = 0.25;
    doc.store_styles();
    session.flush(&mut doc.project, &mut []).unwrap();
    doc.entry_mut(roads).unwrap().style.blend = BlendMode::Screen;
    doc.store_styles();
    session.flush(&mut doc.project, &mut []).unwrap();
    assert_eq!(mix(&doc), (0.25, BlendMode::Screen));

    assert!(session.undo(&mut doc, &mut []).unwrap());
    assert_eq!(mix(&doc), (0.25, BlendMode::Normal));
    assert!(session.undo(&mut doc, &mut []).unwrap());
    assert_eq!(mix(&doc), (1.0, BlendMode::Normal));
}

#[test]
fn a_map_sets_the_opacity_and_the_blend_mode_of_a_vector_layer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mix.vale");
    let roads = unstyled(&path);
    let mut doc = Document::empty();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let map = doc.project.atlas.add_map();
    let mut style = doc.map_style(map, roads).unwrap();
    style.opacity = 0.75;
    style.blend = BlendMode::Darken;
    assert!(doc.set_map_style(map, roads, &style));
    session.flush(&mut doc.project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::empty();
    Session::open(&path, &mut doc).unwrap();
    let in_map = doc.map_style(map, roads).unwrap();
    assert_eq!((in_map.opacity, in_map.blend), (0.75, BlendMode::Darken));
    let globe = doc.layer_style(roads).unwrap();
    assert_eq!((globe.opacity, globe.blend), (1.0, BlendMode::Normal));
}

/// The raster symbolizer of the style of the layer of a raster.
fn raster_colors(project: &Project, id: RasterId) -> vale_style::RasterSymbolizer {
    let style = project.raster_layer(id).unwrap().style.as_deref().unwrap();
    let style = LayerStyle::from_json(style).unwrap();
    style.raster_symbolizer().unwrap().clone()
}

/// An older project file with no styles and one undo step: a height layer
/// with no stops, and a rain layer with its own colors. Returns the IDs
/// and the bands of the two layers.
fn old_rasters(path: &std::path::Path) -> ([RasterId; 2], [Bands; 2]) {
    let mut project = Project::new(World::default());
    let (m, mm) = ("m".to_string(), "mm/yr".to_string());
    let height = project.add_raster("Height".into(), 256, m, -6000.0, 6000.0);
    let rain = project.add_raster("Rain".into(), 256, mm, 0.0, 4000.0);
    let mut map = Heightmap::new(256, 0);
    map.bands = Bands::with_range(0.0, 4000.0, false).unwrap();
    map.bands.set_color(1, [9, 8, 7]);
    vale_app::session::sync_record(project.raster_mut(rain).unwrap(), &map);
    project.set_raster_display(rain, RasterDisplay::Gradient);
    project.set_raster_opacity(rain, 0.4);
    assert!(project.raster(height).unwrap().stops.is_empty());
    let bands = [height, rain].map(|id| vale_app::session::bands_of(record(&project, id)));
    let mut file = ProjectFile::create(path, &project).unwrap();
    project.world.name = "Old".into();
    file.save(&project).unwrap();
    assert!(file.can_undo());
    ([height, rain], bands)
}

#[test]
fn an_older_file_keeps_the_look_of_its_raster_layers() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.gpkg");
    let (ids, bands) = old_rasters(&path);
    let mut doc = Document::empty();
    let session = Session::open(&path, &mut doc).unwrap();
    assert!(!session.can_undo());
    let maps = session.load_maps().unwrap();
    for (i, id) in ids.into_iter().enumerate() {
        let raster = record(&doc.project, id);
        assert!(!raster.stops.is_empty());
        let colors = raster_colors(&doc.project, id);
        assert_eq!(colors, vale_app::raster_style::symbolizer_of(raster));
        assert_eq!(maps[i].1.bands, bands[i]);
    }
    let rain = raster_colors(&doc.project, ids[1]);
    assert_eq!((rain.display, rain.opacity), (RasterDisplay::Gradient, 0.4));
    assert_eq!(rain.colors[1], [9, 8, 7]);
    drop(session);
    assert_eq!(ProjectFile::open(&path).unwrap().1, doc.project);

    // A second open does not save.
    let bytes = std::fs::read(&path).unwrap();
    let session = Session::open(&path, &mut Document::empty()).unwrap();
    drop(session);
    assert!(std::fs::read(&path).unwrap() == bytes, "the file changed");
}

#[test]
fn the_style_of_a_raster_layer_wins_over_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.gpkg");
    let ([_, rain], _) = old_rasters(&path);
    drop(Session::open(&path, &mut Document::empty()).unwrap());
    let (mut file, project) = ProjectFile::open(&path).unwrap();
    let layer = project.raster_layer(rain).unwrap().id;
    let mut colors = raster_colors(&project, rain);
    colors.colors[0] = [1, 1, 1];
    colors.opacity = 0.7;
    let mut style = LayerStyle::from_json(
        project
            .raster_layer(rain)
            .unwrap()
            .style
            .as_deref()
            .unwrap(),
    )
    .unwrap();
    style.set_raster_symbolizer(colors);
    file.set_styles(&[(layer, style.to_json())]).unwrap();
    drop(file);

    let mut doc = Document::empty();
    let session = Session::open(&path, &mut doc).unwrap();
    let raster = record(&doc.project, rain);
    assert_eq!((raster.colors[0], raster.opacity), ([1, 1, 1], 0.7));
    let map = &session.load_maps().unwrap()[1].1;
    assert_eq!(map.bands.colors()[0], [1, 1, 1]);
    drop(session);
    let stored = ProjectFile::open(&path).unwrap().1;
    assert_eq!(record(&stored, rain).colors[0], [1, 1, 1]);
}

#[test]
fn a_new_height_layer_has_the_default_stops_in_its_style() {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    let height = state.add_height();
    let colors = raster_colors(&state.doc.project, height);
    let bands = state.globe.raster_map(height).unwrap().bands.clone();
    let raster = record(&state.doc.project, height);
    assert!(!colors.stops.is_empty());
    assert_eq!(colors, vale_app::raster_style::symbolizer_of(raster));
    assert_eq!(colors.colors, bands.colors());
    assert_eq!(
        colors.stops.iter().map(|s| s.value).collect::<Vec<_>>(),
        bands.stops().iter().map(|s| s.value).collect::<Vec<_>>()
    );
}

#[test]
fn undo_of_a_stop_move_goes_through_the_style() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    paint(&mut map, 45.0, 35.3, 0.2);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let before = map.bands.clone();
    let value = map.bands.stops()[2].value;
    let moved = map.bands.move_to(2, value + 10.0);
    assert_ne!(moved, value);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let stop = |path: &std::path::Path| {
        let project = ProjectFile::open(path).unwrap().1;
        raster_colors(&project, HEIGHT).stops[2].value
    };
    assert_eq!(stop(&path), moved);

    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.bands, before);
    assert_eq!(stop(&path), value);
    assert_eq!(raster_colors(&doc.project, HEIGHT).stops[2].value, value);
    assert!(session.redo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.bands.stops()[2].value, moved);
    assert_eq!(stop(&path), moved);
}

#[test]
fn a_raster_layer_from_an_image_and_its_levels_are_one_undo_step() {
    use vale_app::globe::import::{Mapping, Source};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    let levels = (0..32).map(|i| if i % 8 < 4 { 0 } else { 65535 }).collect();
    let image = vale_import::Greyscale {
        width: 8,
        height: 4,
        levels,
        bits: 16,
    };
    let spec = RasterSpec {
        name: "Rain".into(),
        unit: "mm".into(),
        min: 0.0,
        max: 4000.0,
        face_size: 16,
        rock_cell: None,
    };
    let source = Source::Image {
        name: "rain.png".into(),
        image,
        mapping: Mapping {
            levels: (0, 65535),
            values: (0.0, 4000.0),
            range: (0.0, 4000.0),
        },
    };
    let id = state.add_raster_from(spec, source).unwrap();
    let texels = layer_texels(&state, id);
    assert!(texels.contains(&0) && texels.contains(&65535));

    // The next frame saves the layer and its levels.
    state.save_tick(false, Instant::now());
    assert!(state.can_undo());
    state.undo();
    assert!(state.doc.project.rasters().is_empty() && !state.can_undo());
    state.redo();
    assert_eq!(state.doc.project.rasters()[0].id, id);
    assert!(layer_texels(&state, id) == texels);
}

#[test]
fn an_added_svg_is_saved_in_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::empty();
    let session = Session::open(&path, &mut doc).unwrap();
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.session = Some(session);

    let svg = dir.path().join("oak.svg");
    std::fs::write(
        &svg,
        r##"<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 10 10"><circle cx="5" cy="5" r="4" fill="#8040c0"/></svg>"##,
    )
    .unwrap();
    state.run_action(Action::AddSymbol(svg.clone()));
    let note = state.symbol_note.clone().unwrap();
    assert_eq!(note.text, "Added symbol oak");
    assert!(!note.warning);
    assert!(state.doc.symbols().get("oak").is_some());
    // A second file with the name gets a free name.
    state.run_action(Action::AddSymbol(svg.clone()));
    assert_eq!(
        state.symbol_note.clone().unwrap().text,
        "Added symbol oak 2"
    );

    // A file that is not an SVG file, and a file over 1 MB, give a warning.
    let bad = dir.path().join("bad.svg");
    std::fs::write(&bad, "not svg").unwrap();
    state.run_action(Action::AddSymbol(bad));
    assert!(state.symbol_note.clone().unwrap().warning);
    let big = dir.path().join("big.svg");
    std::fs::write(&big, vec![b' '; 1 << 21]).unwrap();
    state.run_action(Action::AddSymbol(big));
    let note = state.symbol_note.clone().unwrap();
    assert!(note.warning && note.text.contains("1 MB"), "{}", note.text);
    // A new project has no symbols, so any name is free.
    let tree = dir.path().join("tree.svg");
    std::fs::copy(&svg, &tree).unwrap();
    state.run_action(Action::AddSymbol(tree));
    assert_eq!(state.symbol_note.clone().unwrap().text, "Added symbol tree");
    drop(state);

    // The reopened project has the symbols, and a style can use them.
    let mut doc = Document::empty();
    drop(Session::open(&path, &mut doc).unwrap());
    let names: Vec<_> = doc
        .project
        .symbols()
        .iter()
        .map(|s| s.name.as_str())
        .collect();
    assert_eq!(names, ["oak", "oak 2", "tree"]);
    let points = vale_import::geojson::read_str(
        "pts",
        r#"{"type":"FeatureCollection","features":[{"type":"Feature","properties":{},"geometry":{"type":"Point","coordinates":[0,0]}}]}"#,
    )
    .unwrap();
    let id = doc.add_imported(points)[0];
    doc.frame.labels = false;
    doc.entry_mut(id).unwrap().style.style = Style {
        mask: None,
        rules: vec![Rule::new(
            "Oak",
            vec![Symbolizer::Symbol(PointSymbolizer::constant("oak", 20.0))],
        )],
    };
    let mut fonts = vale_app::pipeline::fonts().unwrap();
    let c = vale_app::pipeline::Pipeline::new()
        .compose(&doc, (800.0, 600.0), &mut fonts, Quality::Final)
        .unwrap();
    assert_eq!(c.symbols.len(), 1);
    let purple = c.list.items.iter().any(|i| {
        matches!(i, vale_render::Item::Fill { color, .. } if (color.r, color.g, color.b) == (0x80, 0x40, 0xc0))
    });
    assert!(purple, "the symbol of the file does not draw");
}

/// Level 0 of an image of the file, row by row, in straight RGBA8.
fn image_pixels(session: &Session, id: vale_store::ImageId, width: u32, height: u32) -> Vec<u8> {
    let mut out = vec![0; (width * height * 4) as usize];
    let tile = vale_store::IMAGE_TILE_SIZE;
    for row in 0..height.div_ceil(tile) {
        for column in 0..width.div_ceil(tile) {
            let png = session
                .load_image_tile(id, 0, column, row)
                .unwrap()
                .unwrap();
            let (w, h, rgba) = vale_store::decode_tile(&png).unwrap();
            for y in 0..h {
                let from = (y * w * 4) as usize;
                let to = (((row * tile + y) * width + column * tile) * 4) as usize;
                out[to..to + (w * 4) as usize]
                    .copy_from_slice(&rgba[from..from + (w * 4) as usize]);
            }
        }
    }
    out
}

/// A project file in `dir` with an image layer of 600 by 300 pixels, an
/// opacity of 0.4, and the blend mode Screen. Gives the path, the image,
/// the pixels, and the record of the image.
fn image_project(
    dir: &std::path::Path,
) -> (
    std::path::PathBuf,
    vale_store::ImageId,
    image::RgbaImage,
    vale_store::Image,
) {
    use vale_store::BlendMode;
    let path = dir.join("project.gpkg");
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    state.add_height();
    // An image of 600 by 300 pixels has edge tiles and two levels.
    let picture = image::RgbaImage::from_fn(600, 300, |x, y| {
        image::Rgba([(x % 256) as u8, (y % 256) as u8, 40, ((x + y) % 256) as u8])
    });
    let file = images::write_png(&dir.join("plates.png"), &picture);
    state.run_action(vale_app::ui::Action::ImportImageLayer(file));
    let id = state.doc.project.images()[0].id;
    assert_eq!(state.selected_layer, Some(LayerRef::Image(id)));
    assert!(state.set_image_opacity(id, 0.4));
    assert!(state.set_image_blend(id, BlendMode::Screen));
    let layer = state.doc.project.image_layer(id).unwrap().id;
    state.move_layer(layer, 0);
    assert!(state.save_now());
    let record = state.doc.project.image(id).unwrap().clone();
    drop(state);
    (path, id, picture, record)
}

#[test]
fn an_image_layer_is_the_same_after_a_close_and_an_open() {
    use vale_store::BlendMode;
    let dir = tempfile::tempdir().unwrap();
    let (path, id, picture, record) = image_project(dir.path());

    let mut doc = Document::empty();
    let session = Session::open(&path, &mut doc).unwrap();
    let image = doc.project.image(id).unwrap();
    assert_eq!(image, &record);
    assert_eq!((image.width, image.height, image.levels), (600, 300, 3));
    assert_eq!((image.opacity, image.blend), (0.4, BlendMode::Screen));
    let layers = doc.project.layers();
    assert_eq!(layers[0].image(), Some(id));
    assert_eq!(layers[0].name, "plates");
    let style = LayerStyle::from_json(layers[0].style.as_deref().unwrap()).unwrap();
    let look = style.image_symbolizer().unwrap();
    assert_eq!((look.opacity, look.blend), (0.4, BlendMode::Screen));
    assert!(image_pixels(&session, id, 600, 300) == picture.into_raw());
}

#[test]
#[ignore = "gpu"]
fn the_globe_loads_the_tiles_of_an_image_layer_from_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let (path, id, _, _) = image_project(dir.path());
    let mut doc = Document::empty();
    let session = Session::open(&path, &mut doc).unwrap();

    // The globe gets the tiles of the copy of the image from the file.
    let mut state = AppState::new(doc).unwrap();
    state.headless = true;
    state.session = Some(session);
    state.sync_globe();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = vale_app::headless::ui_harness(state, (320.0, 240.0), 1.0, setup);
    for _ in 0..20 {
        h.step();
        if !h.state().globe.loading() {
            break;
        }
    }
    let globe = &h.state().globe;
    assert_eq!(globe.image_level(id), Some(0));
    assert!(!globe.loading());
    assert_eq!(globe.image_bytes(), (600 * 300 + 300 * 150 + 150 * 75) * 4);
}

#[test]
fn the_removal_of_an_image_layer_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    let file = images::write_png(&dir.path().join("plates.png"), &images::half_red(512, 256));
    state.run_action(vale_app::ui::Action::ImportImageLayer(file));
    let id = state.doc.project.images()[0].id;
    let layer = state.doc.project.image_layer(id).unwrap().id;
    assert!(state.remove_layer(layer));
    assert!(state.doc.project.images().is_empty());
    assert!(!state.globe.holds_image(id));
    state.undo();
    assert_eq!(state.doc.project.images()[0].id, id);
    assert!(state.globe.holds_image(id));
    let session = state.session.as_ref().unwrap();
    assert!(session.load_image_tile(id, 0, 1, 0).unwrap().is_some());
    // The step before it adds the layer.
    state.undo();
    assert!(state.doc.project.images().is_empty() && !state.can_undo());
    state.redo();
    assert_eq!(state.doc.project.images()[0].id, id);
}

#[test]
fn a_raster_style_of_version_2_takes_the_lines_the_smoothing_and_the_hillshade_of_its_record() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("old.gpkg");
    let (ids, _) = old_rasters(&path);
    // The first open gives each raster layer a style.
    drop(Session::open(&path, &mut Document::empty()).unwrap());
    let (mut file, mut project) = ProjectFile::open(&path).unwrap();
    let height = ids[0];
    let layer = project.raster_layer(height).unwrap().id;
    let old = project.raster_mut(height).unwrap();
    old.lines = false;
    old.hillshade.on = true;
    old.hillshade.azimuth = 90.0;
    old.smoothing.on = false;
    // A style of version 2 has no lines, smoothing, or hillshade.
    let text = project.layer(layer).unwrap().style.clone().unwrap();
    let mut root: serde_json::Value = serde_json::from_str(&text).unwrap();
    root["version"] = 2.into();
    let raster = root["rules"][0]["symbolizers"][0].as_object_mut().unwrap();
    for key in ["lines", "smoothing", "hillshade"] {
        raster.remove(key);
    }
    project.set_layer_style(layer, Some(root.to_string()));
    file.save_base(&project).unwrap();
    drop(file);

    let mut doc = Document::empty();
    drop(Session::open(&path, &mut doc).unwrap());
    let colors = raster_colors(&doc.project, height);
    assert!(!colors.lines && colors.hillshade.on && !colors.smoothing.on);
    assert_eq!(colors.hillshade.azimuth, 90.0);
    let text = doc
        .project
        .raster_layer(height)
        .unwrap()
        .style
        .clone()
        .unwrap();
    assert_eq!(
        vale_style::style_version(&text),
        Some(vale_style::STYLE_VERSION)
    );
    assert!(record(&doc.project, height).hillshade.on);
}

#[test]
fn a_saved_draft_adds_a_custom_ramp() {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    let climate = RasterSpec {
        name: "Climate".to_string(),
        unit: "class".to_string(),
        min: 0.0,
        max: 300.0,
        face_size: 128,
        rock_cell: None,
    };
    let climate = state.add_raster(climate).unwrap();
    let count = state.ramps.custom().len();

    state.run_action(Action::NewRamp(Some(climate), RampSource::Bands(climate)));
    let colors = state.globe.bands_mut(climate).unwrap().colors().to_vec();
    let draft = state.ramp_draft.as_mut().unwrap();
    assert_eq!(draft.name, "Climate");
    assert_eq!(draft.colors, colors);
    assert_eq!(draft.from, DraftFrom::Stops);
    draft.qualitative = true;
    draft.labels[0] = "Low".to_string();
    state.save_ramp_draft().unwrap();
    assert!(state.ramp_draft.is_none());
    let ramp = state.ramps.list().last().unwrap();
    assert_eq!(ramp.name, "Climate");
    assert_eq!(ramp.colors, colors);
    assert_eq!(ramp.labels[0], "Low");
    assert!(ramp.qualitative && !ramp.built_in);
    assert_eq!(state.ramps.custom().len(), count + 1);
    let note = state.ramp_note.as_ref().unwrap();
    let text = format!("Added Climate ({} colors)", colors.len());
    assert_eq!((note.text.as_str(), note.warning), (text.as_str(), false));
    assert_eq!(note.layer, Some(climate));

    // A second draft of the layer gets a free name. A taken name does not
    // save, and the draft stays open.
    state.run_action(Action::NewRamp(Some(climate), RampSource::Bands(climate)));
    let draft = state.ramp_draft.as_mut().unwrap();
    assert_eq!(draft.name, "Climate 2");
    draft.name = "Viridis".to_string();
    assert!(state.save_ramp_draft().is_err());
    assert!(state.ramp_draft.is_some());

    // A copy of a built-in ramp, and a blank ramp with no layer.
    state.run_action(Action::NewRamp(None, RampSource::Copy(0)));
    let draft = state.ramp_draft.as_ref().unwrap();
    assert_eq!(draft.name, "Viridis copy");
    assert_eq!(draft.layer, None);
    state.run_action(Action::NewRamp(None, RampSource::Blank));
    let draft = state.ramp_draft.as_mut().unwrap();
    assert_eq!(draft.colors.len(), 2);
    draft.name = "Mine".to_string();
    state.save_ramp_draft().unwrap();
    assert_eq!(state.ramps.list().last().unwrap().name, "Mine");
    assert_eq!(state.ramps.custom().len(), count + 2);
}

#[test]
fn the_reference_scale_is_an_undo_step_and_survives_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("reference.vale");
    let roads = unstyled(&path);
    let mut doc = Document::empty();
    let mut session = Session::open(&path, &mut doc).unwrap();
    doc.entry_mut(roads).unwrap().style.reference_scale = Some(2_000_000.0);
    doc.store_styles();
    session.flush(&mut doc.project, &mut []).unwrap();
    assert!(session.can_undo());
    drop(session);

    let mut doc = Document::empty();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let reference = |doc: &Document| doc.entry(roads).unwrap().style.reference_scale;
    assert_eq!(reference(&doc), Some(2_000_000.0));
    assert!(session.undo(&mut doc, &mut []).unwrap());
    assert_eq!(reference(&doc), None);
}

/// A world with a project file and a height layer from -11,000 m to
/// 9,000 m with a peak of 8,500 m.
fn peak_world(path: &std::path::Path) -> (AppState, RasterId) {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(path, &mut state.doc).unwrap());
    let range = Elevation::new(-11000.0, 9000.0).unwrap();
    let id = state
        .add_raster(RasterSpec::height_in("Height", 256, range))
        .unwrap();
    state.select(Some(LayerRef::Raster(id)));
    let map = &mut state.globe.map;
    map.begin_stroke();
    for x in 100..110 {
        map.set(0, x, 100, range.level(8500.0));
        map.set(0, x, 101, range.level(-9000.0));
        map.set(0, x, 102, range.level(1234.0));
    }
    assert!(map.end_stroke());
    state.save_waiting().unwrap();
    (state, id)
}

/// The range of the record of a raster layer.
fn record_range(state: &AppState, id: RasterId) -> (f64, f64) {
    let raster = state.doc.project.raster(id).unwrap();
    (raster.value_min, raster.value_max)
}

#[test]
fn a_new_height_layer_has_its_range_and_the_stops_of_the_range() {
    let dir = tempfile::tempdir().unwrap();
    let (state, id) = peak_world(&dir.path().join("project.gpkg"));
    assert_eq!(record_range(&state, id), (-11000.0, 9000.0));
    let map = state.globe.raster_map(id).unwrap();
    let range = map.elevation();
    assert_eq!((range.min, range.max), (-11000.0, 9000.0));
    // The sea is below sea level.
    assert!(range.meters(map.base()) < 0.0);
    let stops = map.bands.stops();
    assert!(stops.iter().any(|s| s.value == 0.0));
    // A range with no sea starts as land at sea level, with no sea stop.
    let mut state = state;
    let land = Elevation {
        min: 0.0,
        max: 100.0,
    };
    let id = state
        .add_raster(RasterSpec::height_in("Land", 64, land))
        .unwrap();
    let map = state.globe.raster_map(id).unwrap();
    assert_eq!(map.base(), 0);
    assert_eq!(map.elevation().meters(map.base()), 0.0);
    assert!(map.bands.sea().is_none());
    // An end under 1 m from 0 m is refused.
    let bad = Elevation {
        min: 0.5,
        max: 100.0,
    };
    assert!(
        state
            .add_raster(RasterSpec::height_in("Bad", 64, bad))
            .is_none()
    );
}

#[test]
fn a_range_change_is_one_undo_step_with_the_tiles_and_the_stops() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, id) = peak_world(&dir.path().join("project.gpkg"));
    let old_range = state.globe.map.elevation();
    let old_texels = layer_texels(&state, id);
    let old_stops = state.doc.project.raster(id).unwrap().stops.clone();
    let new = Elevation::default();
    assert!(!state.range_change_too_large(id, Elevation::default(), RangeMode::Keep));

    // Keep elevations: the peak stops at 6,000 m, and each other texel
    // keeps its meters.
    let changed = state.set_raster_range(id, new, vale_terrain::RangeMode::Keep);
    assert_eq!(changed, Ok(true));
    assert_eq!(record_range(&state, id), (-6000.0, 6000.0));
    let map = state.globe.raster_map(id).unwrap();
    assert_eq!(map.elevation(), new);
    assert_eq!(map.get(0, 100, 100), u16::MAX);
    assert_eq!(map.get(0, 100, 101), 0);
    let kept = new.meters(map.get(0, 100, 102));
    assert!((kept - 1234.0).abs() <= new.meters_per_level() / 2.0 + 1e-9);
    let base = new.meters(map.base());
    assert!((base - old_range.meters(old_texels[0])).abs() <= new.meters_per_level());
    let stops = state.doc.project.raster(id).unwrap().stops.clone();
    assert!(stops.iter().all(|s| (-6000.0..=6000.0).contains(&s.value)));
    assert!(stops.iter().any(|s| s.value == 0.0));
    let after = layer_texels(&state, id);
    assert_eq!(texels(&stored_map(&state, id)), after);
    // The brush follows the range.
    state.globe.sync_maps();
    assert_eq!(state.globe.brush.value_range, (-6000.0, 6000.0));

    // One undo puts back the range, the tiles, and the stops.
    assert!(state.can_undo());
    state.undo();
    assert_eq!(record_range(&state, id), (-11000.0, 9000.0));
    assert_eq!(state.globe.raster_map(id).unwrap().elevation(), old_range);
    assert_eq!(layer_texels(&state, id), old_texels);
    assert_eq!(state.doc.project.raster(id).unwrap().stops, old_stops);
    state.globe.sync_maps();
    assert_eq!(state.globe.brush.value_range, (-11000.0, 9000.0));
    state.redo();
    assert_eq!(record_range(&state, id), (-6000.0, 6000.0));
    assert_eq!(layer_texels(&state, id), after);
    assert_eq!(state.doc.project.raster(id).unwrap().stops, stops);
    state.undo();

    // Stretch terrain: the levels change, the coast stays at 0 m, and a
    // stop is at 0 m.
    let stretch = vale_terrain::RangeMode::Stretch;
    assert_eq!(state.set_raster_range(id, new, stretch), Ok(true));
    assert_eq!(record_range(&state, id), (-6000.0, 6000.0));
    let stretched = layer_texels(&state, id);
    assert_ne!(stretched, old_texels);
    for (&a, &b) in old_texels.iter().zip(&stretched) {
        assert_eq!(old_range.meters(a) < 0.0, new.meters(b) < 0.0);
    }
    let stops = &state.doc.project.raster(id).unwrap().stops;
    assert!(stops.iter().any(|s| s.value == 0.0));
    state.undo();
    assert_eq!(record_range(&state, id), (-11000.0, 9000.0));
    assert_eq!(layer_texels(&state, id), old_texels);
    assert_eq!(state.doc.project.raster(id).unwrap().stops, old_stops);

    // An invalid range changes nothing.
    let bad = Elevation {
        min: 0.5,
        max: 6000.0,
    };
    assert!(state.set_raster_range(id, bad, stretch).is_err());
    assert_eq!(record_range(&state, id), (-11000.0, 9000.0));
}

#[test]
fn a_range_change_larger_than_the_undo_limit_has_no_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, id) = peak_world(&dir.path().join("project.gpkg"));
    assert!(state.can_undo());
    state.session.as_mut().unwrap().set_undo_limit(10);
    assert!(state.range_change_too_large(id, Elevation::default(), RangeMode::Keep));
    let keep = vale_terrain::RangeMode::Keep;
    assert_eq!(
        state.set_raster_range(id, Elevation::default(), keep),
        Ok(true)
    );
    assert_eq!(record_range(&state, id), (-6000.0, 6000.0));
    assert!(!state.can_undo());
}

#[test]
fn the_range_of_a_height_layer_survives_a_save_and_a_reload() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut state, id) = peak_world(&path);
    let keep = vale_terrain::RangeMode::Keep;
    let range = Elevation::new(-8000.0, 7000.0).unwrap();
    assert_eq!(state.set_raster_range(id, range, keep), Ok(true));
    let levels = layer_texels(&state, id);
    let stops = state.doc.project.raster(id).unwrap().stops.clone();
    state.save_waiting().unwrap();
    drop(state);

    let mut doc = Document::empty();
    let session = Session::open(&path, &mut doc).unwrap();
    let raster = doc.project.raster(id).unwrap();
    assert_eq!((raster.value_min, raster.value_max), (-8000.0, 7000.0));
    assert_eq!(raster.stops, stops);
    let map = session.load_map(raster).unwrap();
    assert_eq!(map.elevation(), range);
    assert_eq!(texels(&map), levels);
}

#[test]
fn a_layer_with_only_its_reduced_heightmap_changes_its_range() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, height, rain) = large_world(&dir.path().join("project.gpkg"));
    paint_layer(&mut state, height, 45.0, 35.3);
    let before = stored_map(&state, height);
    paint_layer(&mut state, rain, 10.0, -40.0);
    assert!(state.globe.raster_map(height).is_none());

    let range = Elevation::new(-3000.0, 3000.0).unwrap();
    let keep = vale_terrain::RangeMode::Keep;
    assert_eq!(state.set_raster_range(height, range, keep), Ok(true));
    let after = stored_map(&state, height);
    assert_eq!(after.elevation(), range);
    let old = before.elevation();
    let place = lonlat_to_dir(45.0, 35.3);
    let (was, now) = (
        old.meters(before.sample(place)),
        range.meters(after.sample(place)),
    );
    assert!(
        (now - was.clamp(-3000.0, 3000.0)).abs() <= old.meters_per_level(),
        "{was} {now}"
    );
    // The reduced heightmap follows the file, and a save keeps the range.
    state.save_waiting().unwrap();
    assert_eq!(record_range(&state, height), (-3000.0, 3000.0));
    state.undo();
    assert_eq!(record_range(&state, height), (old.min, old.max));
    assert!(same_tiles(&stored_map(&state, height), &before));
}

/// The sample world with a project file and a height layer, after its
/// first save.
fn saved_sample(path: &std::path::Path) -> AppState {
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(path, &mut state.doc).unwrap());
    state
        .add_raster(RasterSpec::height("Height", 1024))
        .unwrap();
    state.save_tick(false, Instant::now() + SAVE_DELAY * 4);
    state
}

/// The UI of a saved sample world in a layout, after some frames.
fn idle_ui(state: AppState, layout: Layout) -> egui_kittest::Harness<'static, AppState> {
    let mut state = state;
    state.set_layout(layout);
    // The state of the app in the trace of an iPad.
    state.globe.debug = true;
    let mut h = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1194.0, 834.0))
        .build_ui_state(
            |ui, state: &mut AppState| vale_app::ui::draw(ui, state),
            state,
        );
    let now = Instant::now() + SAVE_DELAY * 8;
    for _ in 0..3 {
        h.step();
        h.state_mut().save_tick(false, now);
    }
    h
}

#[test]
fn a_frame_with_no_change_does_not_check_the_project() {
    for layout in [Layout::Plain, Layout::Pad] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = idle_ui(saved_sample(&dir.path().join("project.gpkg")), layout);
        let now = Instant::now() + SAVE_DELAY * 8;
        let checks = h.state().session.as_ref().unwrap().checks();
        let revision = h.state().doc.project.revision();
        for _ in 0..3 {
            h.step();
            h.state_mut().save_tick(false, now);
        }
        assert_eq!(h.state().doc.project.revision(), revision, "{layout:?}");
        let session = h.state().session.as_ref().unwrap();
        assert_eq!(session.checks(), checks, "{layout:?}");
    }
}

#[test]
fn an_edit_after_frames_with_no_change_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut state = saved_sample(&path);
    let start = Instant::now() + SAVE_DELAY * 8;
    state.save_tick(false, start);
    let saves = state.session.as_ref().unwrap().saves();

    state.doc.project.world.name = "Edited".to_string();
    assert!(state.save_tick(false, start).is_some());
    assert_eq!(state.session.as_ref().unwrap().saves(), saves);
    state.save_tick(false, start + SAVE_DELAY);
    assert_eq!(state.session.as_ref().unwrap().saves(), saves + 1);
    state.session.as_ref().unwrap().wait_for_save();
    assert_eq!(ProjectFile::open(&path).unwrap().1.world.name, "Edited");
}

#[test]
fn a_change_of_the_bands_after_a_tick_with_no_change_is_saved() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    paint(&mut map, 45.0, 35.3, 0.2);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let now = Instant::now();
    for _ in 0..2 {
        let tick = session.tick(&mut doc.project, &mut maps(&mut map), false, now);
        assert_eq!(tick.unwrap(), None);
    }

    assert!(map.bands.set_color(2, [1, 2, 3]));
    let tick = session.tick(&mut doc.project, &mut maps(&mut map), false, now);
    assert_eq!(tick.unwrap(), Some(SAVE_DELAY));
    let tick = session.tick(
        &mut doc.project,
        &mut maps(&mut map),
        false,
        now + SAVE_DELAY,
    );
    assert_eq!(tick.unwrap(), None);
    session.wait_for_save();
    let project = ProjectFile::open(&path).unwrap().1;
    assert_eq!(project.rasters()[0].colors[2], [1, 2, 3]);
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_ne!(map.bands.colors()[2], [1, 2, 3]);
}

/// Prints the time of `save_tick` in a frame with no change.
#[test]
fn manual_save_tick_times() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = saved_sample(&dir.path().join("project.gpkg"));
    let now = Instant::now() + SAVE_DELAY * 8;
    state.save_tick(false, now);
    let frames = 1000;
    let start = Instant::now();
    for _ in 0..frames {
        state.save_tick(false, now);
    }
    println!("save_tick with no change: {:?}", start.elapsed() / frames);
}

/// Prints the time of `save_tick` in frames of the UI with no change.
#[test]
fn manual_save_tick_times_of_the_ui() {
    for layout in [Layout::Plain, Layout::Pad] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = idle_ui(saved_sample(&dir.path().join("project.gpkg")), layout);
        let now = Instant::now() + SAVE_DELAY * 8;
        let frames = 200;
        let mut time = std::time::Duration::ZERO;
        for _ in 0..frames {
            h.step();
            let start = Instant::now();
            h.state_mut().save_tick(false, now);
            time += start.elapsed();
        }
        println!(
            "{layout:?}: save_tick in a frame with no change: {:?}",
            time / frames
        );
    }
}

/// Two strokes in the file, and the texels after each one.
fn two_strokes(path: &std::path::Path) -> (Session, Document, Heightmap, [Vec<u16>; 2]) {
    let (mut session, mut doc, mut map) = start(path);
    paint(&mut map, 45.0, 35.3, 0.2);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let first = texels(&map);
    paint(&mut map, -100.0, 5.0, 0.05);
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    let second = texels(&map);
    (session, doc, map, [first, second])
}

#[test]
fn an_undo_during_a_running_save_takes_away_the_saved_stroke() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map, [_, second]) = two_strokes(&path);
    paint(&mut map, 10.0, -20.0, 0.1);
    let third = texels(&map);
    session
        .start_save(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    session
        .start_step(&mut doc.project, &mut maps(&mut map), false)
        .unwrap();
    assert_eq!(session.stepping(), Some(false));
    assert!(!session.can_undo() && !session.can_redo());
    let done = session.finish_step(&mut doc, &mut maps(&mut map), true);
    assert!(done.unwrap().unwrap());
    assert_eq!(session.stepping(), None);
    assert!(texels(&map) == second, "the texels are not the same");
    // The file has the third stroke as its redo step.
    assert!(session.can_undo() && session.can_redo());
    assert!(session.redo(&mut doc, &mut maps(&mut map)).unwrap());
    assert!(texels(&map) == third, "the texels are not the same");
}

#[test]
fn an_undo_saves_a_change_that_waits_and_takes_it_away() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map, [_, second]) = two_strokes(&path);
    paint(&mut map, 10.0, -20.0, 0.1);
    let third = texels(&map);
    session
        .start_step(&mut doc.project, &mut maps(&mut map), false)
        .unwrap();
    let done = session.finish_step(&mut doc, &mut maps(&mut map), true);
    assert!(done.unwrap().unwrap());
    assert!(texels(&map) == second, "the texels are not the same");
    assert!(session.redo(&mut doc, &mut maps(&mut map)).unwrap());
    assert!(texels(&map) == third, "the texels are not the same");
}

#[test]
fn a_second_undo_or_a_redo_during_a_running_undo_does_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map, [first, _]) = two_strokes(&path);
    session
        .start_step(&mut doc.project, &mut maps(&mut map), false)
        .unwrap();
    for redo in [false, true] {
        session
            .start_step(&mut doc.project, &mut maps(&mut map), redo)
            .unwrap();
        assert_eq!(session.stepping(), Some(false));
    }
    let done = session.finish_step(&mut doc, &mut maps(&mut map), true);
    assert!(done.unwrap().unwrap());
    assert!(texels(&map) == first, "the texels are not the same");
    assert!(session.can_undo() && session.can_redo());
    assert!(
        session
            .finish_step(&mut doc, &mut maps(&mut map), true)
            .is_none()
    );
}

#[test]
fn a_tick_during_a_running_undo_does_not_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map, [first, _]) = two_strokes(&path);
    let saves = session.saves();
    session
        .start_step(&mut doc.project, &mut maps(&mut map), false)
        .unwrap();
    let later = Instant::now() + SAVE_DELAY * 4;
    let tick = session.tick(&mut doc.project, &mut maps(&mut map), false, later);
    assert_eq!(tick.unwrap(), Some(STEP_POLL));
    assert_eq!(session.saves(), saves);
    let done = session.finish_step(&mut doc, &mut maps(&mut map), true);
    assert!(done.unwrap().unwrap());
    assert!(texels(&map) == first, "the texels are not the same");
}

#[test]
fn an_undo_in_the_window_ends_in_a_later_frame() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut state = saved_sample(&path);
    state.wait_steps = false;
    let name = state.doc.project.world.name.clone();
    state.doc.project.world.name = "Edited".to_string();
    let mut now = Instant::now() + SAVE_DELAY * 8;
    state.save_tick(false, now);
    now += SAVE_DELAY;
    state.save_tick(false, now);
    assert!(state.can_undo());
    state.undo();
    // While the step runs, the buttons are off and a frame waits for it.
    while state.stepping() {
        assert!(!state.can_undo() && !state.can_redo());
        let wait = state.save_tick(false, now);
        if state.stepping() {
            assert_eq!(wait, Some(STEP_POLL));
        }
        std::thread::sleep(STEP_POLL);
    }
    assert_eq!(state.doc.project.world.name, name);
    assert!(state.can_redo());
}

#[test]
fn a_height_layer_gets_its_sea_level_back_after_a_range_with_no_sea() {
    let modes = [
        vale_terrain::RangeMode::Keep,
        vale_terrain::RangeMode::Stretch,
    ];
    for (first, mode) in [0.0, 200.0].into_iter().flat_map(|f| modes.map(|m| (f, m))) {
        let dir = tempfile::tempdir().unwrap();
        let (mut state, id) = peak_world(&dir.path().join("project.gpkg"));
        let land = Elevation::new(first, 3000.0).unwrap();
        assert_eq!(state.set_raster_range(id, land, mode), Ok(true));
        let sea = Elevation::new(-1000.0, 3000.0).unwrap();
        assert_eq!(state.set_raster_range(id, sea, mode), Ok(true));
        let bands = &state.globe.raster_map(id).unwrap().bands;
        let at = bands.sea().expect("a sea stop");
        assert_eq!(bands.stops()[at].value, 0.0, "{first} {mode:?}");
        let raster = state.doc.project.raster(id).unwrap();
        assert!(raster.stops.iter().any(|s| s.value == 0.0));
    }
}

#[test]
fn a_raster_layer_that_the_device_cannot_show_turns_the_brush_off() {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    let id = state.add_raster(RasterSpec::height("Height", 256)).unwrap();
    state.globe.limit_face_size(128);
    state.open_rasters(vec![(id, Heightmap::new(256, BASE))]);
    state.select(Some(LayerRef::Raster(id)));
    assert!(!state.globe.holds(id));
    let why = state.blocks().brush(Mode::Raise);
    assert_eq!(
        why.map(Block::text),
        Some("This device cannot show the layer")
    );
    assert!(!state.globe.paintable);
}

/// One stroke that makes flat land of this height near a place, with new rock
/// layers.
fn raise_land(map: &mut Heightmap, lon: f64, lat: f64, meters: f64) {
    let (center, level) = (lonlat_to_dir(lon, lat), map.elevation().level(meters));
    let n = map.face_size();
    map.begin_stroke_with(RockRule::New, 5, 0.003);
    for (face, i) in (0..FACES).flat_map(|f| (0..n * n).map(move |i| (f, i))) {
        let (x, y) = (i % n, i / n);
        let dir = map.texel_dir(face, x, y);
        if (0..3).map(|k| (dir[k] - center[k]).powi(2)).sum::<f64>() < 0.01 {
            map.set(face, x, y, level);
        }
    }
    assert!(map.end_stroke());
}

/// The thickness of the rock layers at a place, in meters.
fn thickness(map: &Heightmap, lon: f64, lat: f64) -> u32 {
    let pieces = map.rock().unwrap().pieces_at(lonlat_to_dir(lon, lat));
    pieces.iter().map(|p| u32::from(p.1)).sum()
}

/// The rock of a raster layer of the app that has its whole heightmap.
fn rock_of(state: &AppState, id: RasterId) -> Option<RockMap> {
    state.globe.raster_map(id).unwrap().rock().cloned()
}

/// A world with a project file and one height layer.
fn rock_world(
    path: &std::path::Path,
    face_size: usize,
    rock_cell: Option<usize>,
) -> (AppState, RasterId) {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(path, &mut state.doc).unwrap());
    let spec = RasterSpec {
        rock_cell,
        ..RasterSpec::height("Height", face_size)
    };
    let id = state.add_raster(spec).unwrap();
    state.select(Some(LayerRef::Raster(id)));
    state.save_waiting().unwrap();
    (state, id)
}

fn open_world(path: &std::path::Path) -> AppState {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.run_action(Action::OpenWorld(path.to_path_buf()));
    state
}

#[test]
fn the_rock_of_each_cell_size_is_the_same_after_a_close_and_an_open() {
    for rock_cell in vale_terrain::ROCK_CELLS {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.gpkg");
        let (mut state, id) = rock_world(&path, 256, Some(rock_cell));
        raise_land(&mut state.globe.map, 45.0, 35.3, 900.0);
        raise_land(&mut state.globe.map, -100.0, 5.0, 4000.0);
        let rock = rock_of(&state, id);
        assert_eq!(rock.as_ref().unwrap().cell_size(), rock_cell);
        state.save_waiting().unwrap();
        drop(state);

        let state = open_world(&path);
        let record = &state.doc.project.raster(id).unwrap().rock;
        assert_eq!(record.as_ref().unwrap().cell as usize, rock_cell);
        let map = state.globe.raster_map(id).unwrap();
        assert_eq!(map.rock(), rock.as_ref());
        assert!(thickness(map, -100.0, 5.0).abs_diff(4000) <= 1);
        assert!(!map.has_changes());
        assert_eq!(stored_map(&state, id).rock(), rock.as_ref());
    }
}

/// Paints one belt of folds to the east with the ready set.
fn fold_belt(map: &mut Heightmap) {
    fold_belt_with(map, 0.0, vale_terrain::RockSet::default());
}

/// Paints one belt of folds to the east at a latitude, with a set of layers.
fn fold_belt_with(map: &mut Heightmap, lat: f64, rock: vale_terrain::RockSet) {
    let spec = FoldsSpec {
        radius: 0.1,
        intensity: 0.6,
        length: 0.7,
        skew: 0.0,
        asymmetry: 0.6,
        height_m: 900.0,
        fold_m: 600.0,
        erosion: 0.3,
        taper: vale_terrain::Taper::ROUND,
        rock,
        seed: 3,
        limits: Default::default(),
        rain: Default::default(),
        channel: Default::default(),
    };
    map.begin_stroke_with(Mode::Folds.rock_rule(), 1, 0.003);
    let mut stroke = FoldsStroke::new(spec, map.snapshot(), CoarseHeights::new(map));
    (0..=40).for_each(|k| stroke.push(lonlat_to_dir(f64::from(k), lat)));
    stroke.end();
    while let Some(parts) = stroke.step() {
        for (face, rect, levels) in parts {
            map.store_rect(face, rect, &levels);
        }
    }
    map.set_rock(stroke.rock());
    assert!(map.end_stroke());
}

/// The drops of an Erode step across the middle of the belt.
fn erode_belt(map: &Heightmap) -> Vec<u16> {
    let center = lonlat_to_dir(20.0, 0.0);
    let window = Window::centered(center, map.face_size(), 1, 256);
    let mut erosion = Erosion::window_alone(&WindowHeights::new(map, window));
    erosion.set_rock(map.rock().cloned());
    let brush = ErodeBrush {
        center,
        radius: 0.1,
        hardness: 0.4,
        flow: 1.0,
    };
    erosion.steps(&[brush], 2.0, 2).drops().to_vec()
}

#[test]
fn erode_reads_the_rock_of_a_belt_of_folds_after_a_close_and_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut state, id) = rock_world(&path, 512, Some(1));
    raise_land(&mut state.globe.map, 20.0, 0.0, 400.0);
    state.globe.map.clear_rock();
    fold_belt(&mut state.globe.map);
    let rock = rock_of(&state, id);
    let before = erode_belt(&state.globe.map);
    let mut plain = state.globe.map.snapshot();
    plain.clear_rock();
    assert!(erode_belt(&plain) != before);
    state.save_waiting().unwrap();
    drop(state);

    let state = open_world(&path);
    let map = state.globe.raster_map(id).unwrap();
    assert!(!rock.as_ref().unwrap().is_empty() && map.rock() == rock.as_ref());
    assert!(erode_belt(map) == before);
}

#[test]
fn a_change_of_a_rock_set_keeps_the_rock_of_earlier_strokes() {
    use vale_app::rock_sets::{self, RockSetRef};
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut state, id) = rock_world(&path, 512, Some(1));
    raise_land(&mut state.globe.map, 20.0, 0.0, 400.0);
    state.globe.map.clear_rock();
    let own = rock_sets::copy(&mut state.doc.project, RockSetRef::Ready("hard-cap"));
    let set = RockSetRef::User(own);
    let layers = rock_sets::resolve(&state.doc.project, set);
    fold_belt_with(&mut state.globe.map, 0.0, layers);
    let first = rock_of(&state, id);
    state.save_waiting().unwrap();

    let change = state.doc.project.rock_set_mut(own).unwrap();
    change
        .layers
        .iter_mut()
        .for_each(|layer| layer.hardness = 0.37);
    state.save_waiting().unwrap();
    assert!(rock_of(&state, id) == first);
    drop(state);

    let state = open_world(&path);
    assert!(state.globe.raster_map(id).unwrap().rock() == first.as_ref());
    let changed = rock_sets::resolve(&state.doc.project, set);
    assert!(changed != layers && changed.layers().iter().all(|l| l.hardness == 0.37));
}

#[test]
fn a_set_that_takes_the_place_of_old_types_keeps_the_rock_of_the_undo_steps() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut state, id) = rock_world(&path, 512, Some(1));
    raise_land(&mut state.globe.map, 20.0, 0.0, 400.0);
    // A full list of types that no cell has.
    let types = (1..=u8::MAX).map(|k| (k, f64::from(k) / 1000.0 + 0.0005));
    state
        .globe
        .map
        .set_rock(RockMap::with_types(512, 1, types.collect()));
    state.save_waiting().unwrap();
    let mut seen = vec![rock_of(&state, id).unwrap()];
    assert_eq!(seen[0].types().len(), 255);
    for hardness in [0.71, 0.33] {
        let layer = vale_terrain::RockLayer {
            thickness_m: 500.0,
            hardness,
        };
        let set = vale_terrain::RockSet::new(&[layer]).unwrap();
        fold_belt_with(&mut state.globe.map, 0.0, set);
        state.save_waiting().unwrap();
        let rock = rock_of(&state, id).unwrap();
        assert!(rock.types().len() < 255 && rock.types().values().any(|&h| h == hardness));
        seen.push(rock);
    }
    drop(state);
    let mut state = open_world(&path);
    assert!(rock_of(&state, id).as_ref() == seen.last());
    for rock in seen[..2].iter().rev() {
        state.undo();
        assert!(rock_of(&state, id).as_ref() == Some(rock));
    }
    for rock in &seen[1..] {
        state.redo();
        assert!(rock_of(&state, id).as_ref() == Some(rock));
    }
}

#[test]
fn a_new_layer_with_rock_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut state, id) = rock_world(&path, 256, Some(4));
    let rock = rock_of(&state, id);
    assert!(rock.as_ref().unwrap().is_empty());
    state.undo();
    assert!(state.doc.project.raster(id).is_none());
    assert!(!state.can_undo());
    state.redo();
    assert_eq!(rock_of(&state, id), rock);
    // Without the choice, the rock layers are off.
    let plain = state.add_raster(RasterSpec::height("Plain", 256)).unwrap();
    assert!(state.doc.project.raster(plain).unwrap().rock.is_none());
    assert!(rock_of(&state, plain).is_none());
}

#[test]
fn a_stroke_and_its_rock_are_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    // The rock of a file can have other types than the app gives. The first
    // stroke adds its types to them.
    let types = std::collections::BTreeMap::from([(1, 0.123)]);
    map.load_rock(RockMap::with_types(1024, 2, types));
    let mut seen = Vec::new();
    for meters in [None, Some(900.0), Some(1500.0), Some(-100.0)] {
        if let Some(meters) = meters {
            raise_land(&mut map, 45.0, 35.3, meters);
        }
        session
            .flush(&mut doc.project, &mut maps(&mut map))
            .unwrap();
        let rock = map.rock().cloned();
        assert_eq!(rock.as_ref().unwrap().is_empty(), meters <= Some(0.0));
        seen.push((texels(&map), rock));
    }
    let types = |k: usize| seen[k].1.as_ref().unwrap().types();
    assert!(types(0).len() == 1 && types(1).len() > 1 && types(1)[&1] == 0.123);
    let check = |map: &Heightmap, k: usize| {
        assert!(texels(map) == seen[k].0, "the ground of step {k}");
        assert_eq!(map.rock(), seen[k].1.as_ref(), "the rock of step {k}");
        assert!(!map.has_changes());
    };

    // The steps are in the file, and not in the memory.
    assert!(!map.can_undo());
    for reopens in [false, true] {
        let steps = (0..3).rev().map(|k| (k, false));
        for (k, redo) in steps.chain((1..4).map(|k| (k, true))) {
            if reopens {
                drop(session);
                (session, doc, map) = reopen(&path);
            }
            let maps = &mut maps(&mut map);
            let stepped = match redo {
                true => session.redo(&mut doc, maps),
                false => session.undo(&mut doc, maps),
            };
            assert!(stepped.unwrap());
            check(&map, k);
        }
    }
}

#[test]
fn a_stroke_during_a_running_save_keeps_its_rock_for_the_next_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut session, mut doc, mut map) = start(&path);
    map.load_rock(Some(RockMap::new(1024, 1)));
    raise_land(&mut map, 45.0, 35.3, 900.0);
    let first = map.rock().cloned();
    session
        .start_save(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    raise_land(&mut map, 45.0, 35.3, 1500.0);
    let second = map.rock().cloned();
    assert!(first != second && map.has_changes());
    session
        .flush(&mut doc.project, &mut maps(&mut map))
        .unwrap();
    assert!(session.last_save().rock_written > 0);
    assert!(session.undo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.rock(), first.as_ref());
    assert!(session.redo(&mut doc, &mut maps(&mut map)).unwrap());
    assert_eq!(map.rock(), second.as_ref());
    drop(session);
    assert_eq!(reopen(&path).2.rock(), second.as_ref());
}

#[test]
fn a_stroke_and_an_import_change_only_the_rock_of_their_layer() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut state, one) = rock_world(&path, 256, Some(2));
    raise_land(&mut state.globe.map, 45.0, 35.3, 900.0);
    state.save_waiting().unwrap();
    let rock = rock_of(&state, one);
    let spec = RasterSpec {
        rock_cell: Some(2),
        ..RasterSpec::height("Other", 256)
    };
    let other = state.add_raster(spec).unwrap();
    assert_eq!(state.globe.raster(), Some(other));
    raise_land(&mut state.globe.map, 45.0, 35.3, 1500.0);
    state.save_waiting().unwrap();
    assert!(rock_of(&state, other) != rock);
    state.globe.start_import_into(Some(other), hills());
    state.globe.wait_import();
    state.save_waiting().unwrap();
    assert!(rock_of(&state, other).unwrap().is_empty());
    for _ in 0..2 {
        assert_eq!(rock_of(&state, one), rock);
        assert_eq!(stored_map(&state, one).rock(), rock.as_ref());
        state.undo();
    }
}

#[test]
fn a_layer_with_the_rock_layers_off_gets_no_rock() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut state, id) = rock_world(&path, 256, None);
    raise_land(&mut state.globe.map, 45.0, 35.3, 900.0);
    state.save_waiting().unwrap();
    assert!(rock_of(&state, id).is_none());
    assert!(state.doc.project.raster(id).unwrap().rock.is_none());
    let session = state.session.as_mut().unwrap();
    assert_eq!(session.rock_tile_bytes(id).unwrap(), 0);
    let saved = session.last_save();
    assert_eq!((saved.rock_written, saved.rock_deleted), (0, 0));
}

/// One stroke with a steep mountain and new rock layers on a raster layer of the
/// app, and its save.
fn paint_mountain(state: &mut AppState, id: RasterId) {
    state.select(Some(LayerRef::Raster(id)));
    assert_eq!(state.globe.raster(), Some(id));
    let map = &mut state.globe.map;
    map.begin_stroke_with(RockRule::New, 5, 0.003);
    for (x, y) in (0..160).flat_map(|x| (0..160).map(move |y| (x, y))) {
        let edge = x.min(y).min(159 - x).min(159 - y);
        let level = Elevation::default().level(60.0 * edge as f64);
        map.set(0, 200 + x, 200 + y, level);
    }
    assert!(map.end_stroke());
    state.save_waiting().unwrap();
}

/// Changes rock layers with cells of 2 texels to a finer detail, to a coarser
/// detail, to off, and to on. Each change is one undo step: `rock` gives the
/// rock of the layer after it, and `reopen` closes the world and opens it
/// again.
fn check_rock_steps(
    mut state: AppState,
    id: RasterId,
    rock: impl Fn(&AppState) -> Option<RockMap>,
    reopen: impl Fn(AppState) -> AppState,
) {
    let mut seen = vec![rock(&state)];
    assert!(!seen[0].as_ref().unwrap().is_empty());
    for (cell, plain) in [
        (Some(1), false),
        (Some(4), false),
        (None, true),
        (Some(2), true),
    ] {
        assert_eq!(state.set_rock_detail(id, cell), Ok(true));
        assert_eq!(state.set_rock_detail(id, cell), Ok(false));
        assert_eq!(state.rock_detail(id), cell);
        let now = rock(&state);
        assert_eq!(now.as_ref().map(RockMap::cell_size), cell);
        // A new detail keeps the layers. Rock that turns on is plain.
        assert_eq!(now.as_ref().is_none_or(RockMap::is_empty), plain);
        seen.push(now);
    }
    for again in [false, true] {
        if again {
            state = reopen(state);
        }
        for want in seen.iter().rev().skip(1) {
            state.undo();
            assert_eq!(rock(&state), *want);
        }
        if again {
            state = reopen(state);
        }
        for want in &seen[1..] {
            state.redo();
            assert_eq!(rock(&state), *want);
        }
    }
}

#[test]
fn each_change_of_the_rock_layers_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut state, id) = rock_world(&path, 512, Some(2));
    paint_mountain(&mut state, id);
    let ground = layer_texels(&state, id);
    let rock = |state: &AppState| {
        let map = state.globe.raster_map(id).unwrap();
        assert!(texels(map) == ground && !map.has_changes());
        // The file has the same rock.
        assert_eq!(stored_map(state, id).rock(), map.rock());
        map.rock().cloned()
    };
    check_rock_steps(state, id, rock, |state| {
        drop(state);
        open_world(&path)
    });
}

/// `large_world` with a mountain and rock cells of 2 texels on the first layer,
/// and the second layer under the brush. The main memory has no whole heightmap of the first layer.
fn mountain_beside_the_brush(path: &std::path::Path) -> (AppState, RasterId, RasterId) {
    let (mut state, height, rain) = large_world(path);
    assert_eq!(state.set_rock_detail(height, Some(2)), Ok(true));
    paint_mountain(&mut state, height);
    state.select(Some(LayerRef::Raster(rain)));
    state.pump_layers(true);
    state.save_waiting().unwrap();
    state.pump_layers(true);
    assert!(state.globe.raster_map(height).is_none());
    (state, height, rain)
}

#[test]
fn each_change_of_the_rock_layers_is_one_undo_step_in_a_layer_with_no_brush() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (state, height, rain) = mountain_beside_the_brush(&path);
    let rock = |state: &AppState| {
        assert!(state.globe.raster_map(height).is_none());
        stored_map(state, height).rock().cloned()
    };
    check_rock_steps(state, height, rock, |state| {
        drop(state);
        let mut state = open_world(&path);
        state.select(Some(LayerRef::Raster(rain)));
        state.pump_layers(true);
        state.save_waiting().unwrap();
        state.pump_layers(true);
        state
    });
}

#[test]
fn an_undo_restores_the_rock_of_a_layer_that_is_not_the_brush_layer() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, height, _) = mountain_beside_the_brush(&dir.path().join("project.gpkg"));
    let rock = stored_map(&state, height).rock().cloned();
    assert!(!rock.as_ref().unwrap().is_empty());
    state.undo();
    assert!(stored_map(&state, height).rock().unwrap().is_empty());
    state.redo();
    state.select(Some(LayerRef::Raster(height)));
    state.pump_layers(true);
    assert_eq!(rock_of(&state, height), rock);
}

#[test]
fn a_read_of_a_layer_from_before_an_undo_is_not_used() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, height, _) = mountain_beside_the_brush(&dir.path().join("project.gpkg"));
    let rock = stored_map(&state, height).rock().cloned();
    assert_eq!(state.set_rock_detail(height, Some(4)), Ok(true));
    // The brush asks for the layer while the undo runs on its thread, so the
    // read starts with the record from before the undo.
    state.wait_steps = false;
    state.undo();
    assert!(state.stepping());
    state.headless = false;
    state.select(Some(LayerRef::Raster(height)));
    state.pump_layers(false);
    assert!(state.loading_layer());
    while state.stepping() {
        state.save_tick(false, Instant::now());
    }
    state.pump_layers(true);
    assert_eq!(rock_of(&state, height), rock);
    assert_eq!(state.rock_detail(height), Some(2));
}

/// A layer keeps its heightmap while its save runs, because the save can fail.
/// No frame of the switch to another layer waits for the save.
#[test]
fn a_layer_switch_during_a_save_that_fails_keeps_the_stroke() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (mut state, height, rain) = large_world(&path);
    paint_layer(&mut state, height, 45.0, 35.3);
    paint(&mut state.globe.map, -100.0, 5.0, 0.1);
    let painted = layer_texels(&state, height);

    // Another connection has the lock, so the save waits and then fails.
    let lock = rusqlite::Connection::open(&path).unwrap();
    lock.execute_batch("BEGIN IMMEDIATE").unwrap();
    let project = &mut state.doc.project;
    let session = state.session.as_mut().unwrap();
    session
        .start_save(project, &mut state.globe.raster_maps())
        .unwrap();
    state.headless = false;
    // During an import, the app does not start the save of an edit.
    state.globe.start_import_into(Some(rain), hills());
    state.select(Some(LayerRef::Raster(rain)));
    while state.globe.raster() != Some(rain) {
        // The lock holds the save for 5 seconds.
        let frame = Instant::now();
        state.pump_layers(false);
        assert!(frame.elapsed() < Duration::from_secs(2));
        std::thread::sleep(Duration::from_millis(1));
    }
    state.pump_layers(false);
    assert!(state.globe.busy());
    assert!(state.globe.raster_map(height).is_some());
    state.globe.wait_import();
    let session = state.session.as_mut().unwrap();
    session.wait_for_save();
    let now = Instant::now();
    state.save_tick(false, now);
    assert!(state.status.starts_with("Could not save project"));

    // The next saves write the stroke, and then the heightmap goes.
    lock.execute_batch("ROLLBACK").unwrap();
    for k in 1..5 {
        state.pump_layers(false);
        state.save_tick(false, now + SAVE_DELAY * k);
        state.session.as_ref().unwrap().wait_for_save();
    }
    state.pump_layers(false);
    assert!(state.globe.raster_map(height).is_none());
    assert!(texels(&stored_map(&state, height)) == painted);
}

/// While a save fails again and again, only `save_tick` tries it again, and the
/// user can choose another layer.
#[cfg(unix)]
#[test]
fn a_frame_does_not_repeat_a_save_that_failed() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let (mut state, height, rain) = large_world(&dir.path().join("project.gpkg"));
    paint_layer(&mut state, height, 45.0, 35.3);
    state.pump_layers(true);
    paint(&mut state.globe.map, -100.0, 5.0, 0.1);
    // The folder takes no new file, so each save fails.
    let mode = |m| std::fs::Permissions::from_mode(m);
    std::fs::set_permissions(dir.path(), mode(0o555)).unwrap();
    state.headless = false;
    state.select(Some(LayerRef::Raster(rain)));
    while state.globe.raster() != Some(rain) {
        state.pump_layers(false);
        std::thread::sleep(Duration::from_millis(1));
    }
    state.pump_layers(false);
    let saves = |state: &AppState| state.session.as_ref().unwrap().saves();
    let tried = saves(&state);
    let now = Instant::now();
    for _ in 0..5 {
        state.pump_layers(false);
        state.save_tick(false, now);
    }
    assert!(state.session.as_ref().unwrap().has_unsaved());
    assert_eq!(saves(&state), tried);
    state.save_tick(false, now + SAVE_DELAY);
    assert_eq!(saves(&state), tried + 1);
    assert!(state.globe.raster_map(height).is_some());
    std::fs::set_permissions(dir.path(), mode(0o755)).unwrap();
}

#[test]
fn a_layer_whose_rock_does_not_fit_in_the_memory_does_not_load() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, height, _) = mountain_beside_the_brush(&dir.path().join("project.gpkg"));
    let rock = stored_map(&state, height).rock().cloned();

    // The heights fit, but the heights with the rock do not.
    memory::set_test_available(Some(memory::heightmap_bytes(LARGE) + memory::RESERVE));
    state.select(Some(LayerRef::Raster(height)));
    state.pump_layers(true);
    assert!(state.globe.raster_map(height).is_none());
    assert_eq!(state.status, "Not enough memory to paint Height");
    assert_eq!(stored_map(&state, height).rock(), rock.as_ref());
    memory::set_test_available(None);
}

#[test]
fn rock_layers_that_do_not_fit_in_the_memory_do_not_turn_on() {
    let refused = Err(NO_ROCK_MEMORY.to_string());
    let dir = tempfile::tempdir().unwrap();
    let (mut state, id) = rock_world(&dir.path().join("small.gpkg"), 512, None);
    paint_mountain(&mut state, id);
    // The brush layer has its heightmap, so only the rock needs memory.
    let need = |state: &AppState, cell| {
        memory::rock_bytes(state.globe.raster_map(id).unwrap(), cell) + memory::RESERVE
    };
    let medium = need(&state, 2);
    assert!(memory::RESERVE < medium && medium < need(&state, 1));
    memory::set_test_available(Some(medium - 1));
    assert_eq!(state.set_rock_detail(id, Some(2)), refused);
    assert_eq!(state.rock_detail(id), None);
    memory::set_test_available(Some(medium));
    assert_eq!(state.set_rock_detail(id, Some(2)), Ok(true));
    // A finer detail needs more memory. A coarser one and Off need no more.
    raise_land(&mut state.globe.map, 45.0, 35.3, 900.0);
    let fine = need(&state, 1);
    memory::set_test_available(Some(fine - 1));
    assert_eq!(state.set_rock_detail(id, Some(1)), refused);
    assert_eq!(state.rock_detail(id), Some(2));
    memory::set_test_available(Some(memory::RESERVE));
    assert_eq!(state.set_rock_detail(id, Some(4)), Ok(true));
    assert_eq!(state.set_rock_detail(id, None), Ok(true));
    memory::set_test_available(None);

    // For a new detail, a layer that the brush does not paint first reads its
    // heightmap. Off and plain rock need no memory.
    let (mut state, id, _) = mountain_beside_the_brush(&dir.path().join("large.gpkg"));
    let session = state.session.as_ref().unwrap();
    let rock = session.rock_tile_bytes(id).unwrap();
    let whole = memory::heightmap_bytes(LARGE) + rock + memory::RESERVE;
    memory::set_test_available(Some(whole - 1));
    assert_eq!(state.set_rock_detail(id, Some(4)), refused);
    memory::set_test_available(Some(whole));
    assert_eq!(state.set_rock_detail(id, Some(4)), Ok(true));
    memory::set_test_available(Some(0));
    assert_eq!(state.set_rock_detail(id, None), Ok(true));
    assert_eq!(state.set_rock_detail(id, Some(1)), Ok(true));
    memory::set_test_available(None);
}

#[test]
fn a_new_range_keeps_the_rock_or_scales_it_with_the_ground() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, id) = rock_world(&dir.path().join("project.gpkg"), 256, Some(2));
    raise_land(&mut state.globe.map, 45.0, 35.3, 900.0);
    state.save_waiting().unwrap();
    let old = (layer_texels(&state, id), rock_of(&state, id));
    let range = Elevation::new(-11000.0, 12000.0).unwrap();
    for (mode, meters) in [(RangeMode::Keep, 900), (RangeMode::Stretch, 1800)] {
        assert!(!state.range_change_too_large(id, range, mode));
        assert_eq!(state.set_raster_range(id, range, mode), Ok(true));
        let map = state.globe.raster_map(id).unwrap();
        let thick = thickness(map, 45.0, 35.3);
        assert!(thick.abs_diff(meters) <= 1, "{mode:?}: {thick}");
        assert_eq!(stored_map(&state, id).rock(), map.rock());
        state.undo();
        assert!((layer_texels(&state, id), rock_of(&state, id)) == old);
    }

    // The step of each mode has the rock and the levels. A stretch to a range
    // with the same parts of sea and land keeps each level.
    let same_parts = Elevation::new(-12000.0, 12000.0).unwrap();
    let session = state.session.as_mut().unwrap();
    let rock = session.rock_tile_bytes(id).unwrap();
    let levels = session.raster_tile_bytes(id).unwrap();
    session.set_undo_limit(rock + levels - 1);
    for mode in [RangeMode::Keep, RangeMode::Stretch] {
        assert!(state.range_change_too_large(id, range, mode), "{mode:?}");
    }
    assert!(!state.range_change_too_large(id, same_parts, RangeMode::Stretch));
    let session = state.session.as_mut().unwrap();
    session.set_undo_limit(rock - 1);
    assert!(state.range_change_too_large(id, same_parts, RangeMode::Stretch));
    assert!(state.rock_change_too_large(id));
}

/// An image with hills for an import.
fn hills() -> vale_app::globe::import::Source {
    use vale_app::globe::import::{Mapping, Source};
    Source::Image {
        name: "ground.png".into(),
        image: vale_import::Greyscale {
            width: 64,
            height: 32,
            levels: (0..64 * 32).map(|i| (i * 7919 % 60000) as u16).collect(),
            bits: 16,
        },
        mapping: Mapping {
            levels: (0, 65535),
            values: (-6000.0, 6000.0),
            range: (-6000.0, 6000.0),
        },
    }
}

#[test]
fn an_import_makes_the_rock_plain_in_the_same_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, id) = rock_world(&dir.path().join("project.gpkg"), 256, Some(2));
    raise_land(&mut state.globe.map, 45.0, 35.3, 900.0);
    state.save_waiting().unwrap();
    let old = (layer_texels(&state, id), rock_of(&state, id));
    state.globe.start_import_into(Some(id), hills());
    state.globe.wait_import();
    state.save_waiting().unwrap();
    let new = (layer_texels(&state, id), rock_of(&state, id));
    assert!(new.0 != old.0);
    assert!(new.1.as_ref().unwrap().is_empty());
    assert_eq!(stored_map(&state, id).rock(), new.1.as_ref());
    state.undo();
    assert!((layer_texels(&state, id), rock_of(&state, id)) == old);
    state.redo();
    assert!((layer_texels(&state, id), rock_of(&state, id)) == new);
}

#[test]
fn the_rock_is_plain_after_a_fit_of_an_import_and_stays_after_a_cancel() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, id) = rock_world(&dir.path().join("project.gpkg"), 256, Some(2));
    raise_land(&mut state.globe.map, 45.0, 35.3, 900.0);
    state.save_waiting().unwrap();
    let old = (layer_texels(&state, id), rock_of(&state, id));
    let path = dir.path().join("ground.png");
    let level = |x: u32, y: u32| image::Luma([(x * 900 + y * 90) as u16]);
    let image = image::ImageBuffer::<image::Luma<u16>, _>::from_fn(64, 32, level);
    image.save(&path).unwrap();
    let import = |state: &mut AppState| {
        state.globe.start_fit_import(Some(id), path.clone());
        state.globe.wait_import();
        assert_eq!(state.globe.fitting(), Some(id));
    };
    import(&mut state);
    state.globe.cancel_fit();
    assert!((layer_texels(&state, id), rock_of(&state, id)) == old);
    assert!(!state.globe.map.has_changes());

    import(&mut state);
    let table: Vec<u16> = (0..=u16::MAX).collect();
    assert!(state.globe.finish_fit(&table, Elevation::default()));
    state.save_waiting().unwrap();
    assert!(layer_texels(&state, id) != old.0);
    assert!(rock_of(&state, id).unwrap().is_empty());
    assert!(stored_map(&state, id).rock().unwrap().is_empty());
    state.undo();
    assert!((layer_texels(&state, id), rock_of(&state, id)) == old);
}

#[test]
fn a_new_layer_from_an_image_has_plain_rock_in_the_same_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    let path = dir.path().join("project.gpkg");
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    let spec = RasterSpec {
        rock_cell: Some(4),
        ..RasterSpec::height("Height", 256)
    };
    let id = state.add_raster_from(spec, hills()).unwrap();
    state.save_waiting().unwrap();
    let map = state.globe.raster_map(id).unwrap();
    let rock = map.rock().cloned();
    assert!(rock.as_ref().unwrap().is_empty());
    state.undo();
    assert!(state.doc.project.raster(id).is_none());
    assert!(!state.can_undo());
    state.redo();
    assert_eq!(rock_of(&state, id), rock);
}
