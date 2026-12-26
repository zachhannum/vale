//! The open of a large project file.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use eframe::egui::vec2;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use vale_app::document::Document;
use vale_app::headless;
use vale_app::session::Session;
use vale_app::ui::{Action, AppState, LayerRef, Layout, RasterSpec, Screen, draw, panels};
use vale_store::{RasterId, TILE_SIZE};
use vale_terrain::{Elevation, FACES, Heightmap, RangeMode, RockCell, RockMap, TexelRect};

/// Texels along one side of a face of the height layer.
const FACE: usize = 8192;

/// A level of a world with continents, mountains, and fine detail, at a
/// direction on the sphere.
fn world_level(d: [f64; 3]) -> u16 {
    let wave = |f: f64, p: [f64; 3]| (f * (d[0] * p[0] + d[1] * p[1] + d[2] * p[2])).sin();
    let continents = wave(3.0, [0.6, 0.7, 0.4]) + wave(5.0, [-0.3, 0.8, 0.5]) * 0.6;
    let ridges = (wave(40.0, [0.9, -0.2, 0.4]) * wave(37.0, [0.1, 0.5, -0.9])).abs();
    let detail = wave(900.0, [0.4, 0.4, 0.8]) * wave(1100.0, [0.7, -0.6, 0.3]);
    let height = continents * 0.35 + ridges * 0.1 * continents.max(0.0) + detail * 0.004;
    ((0.5 + height).clamp(0.0, 1.0) * f64::from(u16::MAX)) as u16
}

/// A project file with a height layer of `FACE` texels on a face, with
/// data in each tile and with rivers. The file stays for the next run.
fn large_world() -> PathBuf {
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join("open/large-world.gpkg");
    if path.exists() {
        return path;
    }
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    let id = state
        .add_raster(RasterSpec::height("Height", FACE))
        .unwrap();
    state.set_raster_rivers(id, true);
    let map = state.globe.raster_map_mut(id).expect("the brush layer");
    let per_side = FACE / TILE_SIZE;
    for face in 0..FACES {
        for row in 0..per_side {
            let ys: Vec<usize> = (row * TILE_SIZE..(row + 1) * TILE_SIZE).collect();
            let rows = vale_store::parallel_map(&ys, |&y| {
                let texel = |x: usize| world_level(map.texel_dir(face, x, y));
                (0..FACE).map(texel).collect::<Vec<u16>>()
            });
            map.store_rows(face, row * TILE_SIZE, &rows.concat());
        }
    }
    state.save_waiting().unwrap();
    path
}

/// Takes 1 to 4,000 m of the rock list away in each cell with land near a
/// place. A radius of 2 is the whole world.
fn wear_rock(map: &mut Heightmap, center: [f64; 3], radius: f64, crack: u8) {
    let elevation = map.elevation();
    let mut rock = map.rock().expect("the rock layers are on").clone();
    let list = rock.current();
    rock.edit(center, radius, |d, cell| {
        let land = elevation.meters(world_level(d));
        if land < 1.0 {
            return cell;
        }
        RockCell {
            list,
            gone: 1 + (land * 7.0) as u16 % 4000,
            crack,
        }
    });
    map.begin_stroke();
    map.set_rock(Some(rock));
    assert!(map.end_stroke());
}

/// `large_world` with rock gone in each cell of `cell` texels with land, for a
/// check on a device. The file stays for the next run.
fn rock_world(cell: usize) -> PathBuf {
    let name = format!("open/rock-world-{cell}.gpkg");
    let path = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    if path.exists() {
        return path;
    }
    std::fs::copy(large_world(), &path).unwrap();
    let conn = rusqlite::Connection::open(&path).unwrap();
    let name = format!("Rock {cell} px");
    conn.execute("UPDATE vale_world SET name = ?1", [name])
        .unwrap();
    drop(conn);
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.run_action(Action::OpenWorld(path.clone()));
    let id = state.doc.project.rasters()[0].id;
    state.select(Some(LayerRef::Raster(id)));
    state.pump_layers(true);
    assert_eq!(state.set_rock_detail(id, Some(cell)), Ok(true));
    wear_rock(&mut state.globe.map, [1.0, 0.0, 0.0], 2.0, 0);
    state.save_waiting().unwrap();
    path
}

/// The resident memory of this process, in MB.
fn resident_mb() -> u64 {
    let status = std::fs::read_to_string("/proc/self/status").unwrap_or_default();
    let line = status.lines().find_map(|l| l.strip_prefix("VmRSS:"));
    let kb = line.and_then(|l| l.split_whitespace().next()?.parse::<u64>().ok());
    kb.unwrap_or(0) >> 10
}

/// Prints the memory and the times of a world with rock gone in each cell with
/// land, for `VALE_ROCK_CELL` texels on a cell (2 by default). It leaves the
/// project file for a check on a device.
#[test]
#[ignore = "manual"]
fn manual_rock_of_a_whole_world() {
    let cell = std::env::var("VALE_ROCK_CELL").map_or(2, |cell| cell.parse().unwrap());
    let source = rock_world(cell);
    println!(
        "{}: {} MB, without rock {} MB",
        source.display(),
        source.metadata().unwrap().len() >> 20,
        large_world().metadata().unwrap().len() >> 20
    );
    let dir = tempfile::tempdir_in(source.parent().unwrap()).unwrap();
    let path = dir.path().join("project.gpkg");
    std::fs::copy(&source, &path).unwrap();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    let time = |what: &str, state: &mut AppState, run: &dyn Fn(&mut AppState)| {
        let start = Instant::now();
        run(state);
        println!(
            "{what}: {:?}, {} MB resident",
            start.elapsed(),
            resident_mb()
        );
    };
    time("open", &mut state, &|s| {
        s.run_action(Action::OpenWorld(path.clone()));
        let id = s.doc.project.rasters()[0].id;
        s.select(Some(LayerRef::Raster(id)));
        s.pump_layers(true);
    });
    let rock = state.globe.map.rock().unwrap();
    println!("rock: {} MB", rock.memory_bytes() >> 20);
    let before = rock.clone();
    time("stroke on the rock", &mut state, &|s| {
        wear_rock(&mut s.globe.map, [0.0, 1.0, 0.0], 0.05, 99);
    });
    time("save", &mut state, &|s| s.save_waiting().unwrap());
    time("undo", &mut state, &|s| s.undo());
    assert_same_rock(state.globe.map.rock(), Some(&before));
    let other = if cell == 4 { 2 } else { 4 };
    time(&format!("change to {other} px"), &mut state, &|s| {
        let id = s.doc.project.rasters()[0].id;
        assert_eq!(s.set_rock_detail(id, Some(other)), Ok(true));
    });
    time("off", &mut state, &|s| {
        let id = s.doc.project.rasters()[0].id;
        assert_eq!(s.set_rock_detail(id, None), Ok(true));
    });
}

/// Prints the time of each change of the rock layers of a face of `FACE` texels
/// with land everywhere.
#[test]
#[ignore = "manual"]
fn manual_times_of_the_rock_setting() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    let path = dir.path().join("project.gpkg");
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    let id = state
        .add_raster(RasterSpec::height("Height", FACE))
        .unwrap();
    let map = state.globe.raster_map_mut(id).expect("the brush layer");
    for face in 0..FACES {
        for y0 in (0..FACE).step_by(TILE_SIZE) {
            let ys: Vec<usize> = (y0..y0 + TILE_SIZE).collect();
            let rows = vale_store::parallel_map(&ys, |&y| {
                // The levels of the upper half of the range are land.
                let texel = |x: usize| 33_000 + world_level(map.texel_dir(face, x, y)) / 2;
                (0..FACE).map(texel).collect::<Vec<u16>>()
            });
            map.store_rows(face, y0, &rows.concat());
        }
    }
    state.save_waiting().unwrap();
    for cell in [Some(2), Some(4), Some(1), None, Some(1), None] {
        let mut map = state.globe.map.snapshot();
        let start = Instant::now();
        map.set_rock_detail(cell, 1);
        let rock = start.elapsed();
        drop(map);
        let start = Instant::now();
        assert_eq!(state.set_rock_detail(id, cell), Ok(true));
        let all = start.elapsed();
        let map = state.globe.map.rock();
        println!(
            "{cell:?}: {all:?} with the save, {rock:?} for the rock alone, {} MB of rock, {} MB resident",
            map.map_or(0, RockMap::memory_bytes) >> 20,
            resident_mb()
        );
    }
}

/// Texels along one side of a face of the small layer of `small_world`.
const SMALL_FACE: usize = 1024;

/// A project file at `path` with a height layer of `FACE` texels on a face
/// with rivers, and a height layer of `SMALL_FACE` texels on a face. Each
/// has ground on parts of two faces. Returns each layer and its heightmap.
fn small_world(path: &Path) -> Vec<(RasterId, Heightmap)> {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(path, &mut state.doc).unwrap());
    let mut layers = Vec::new();
    for (name, face_size) in [("Height", FACE), ("Small", SMALL_FACE)] {
        let id = state
            .add_raster(RasterSpec {
                rock_cell: Some(2),
                ..RasterSpec::height(name, face_size)
            })
            .unwrap();
        state.set_raster_rivers(id, true);
        let map = state.globe.raster_map_mut(id).expect("the brush layer");
        let side = face_size / 10;
        for (face, x0, y0) in [
            (1, face_size / 30, face_size / 4),
            (4, face_size * 6 / 7, 5),
        ] {
            let rect = TexelRect {
                x0,
                y0,
                x1: x0 + side,
                y1: y0 + side,
            };
            let texel = |i: usize| world_level(map.texel_dir(face, x0 + i % side, y0 + i / side));
            map.store_rect(
                face,
                rect,
                &(0..side * side).map(texel).collect::<Vec<u16>>(),
            );
        }
        wear_rock(map, [1.0, 0.0, 0.0], 0.05, 0);
        layers.push((id, map.snapshot()));
    }
    state.save_waiting().unwrap();
    layers
}

/// The texels of the picture of each layer of `small_world` in `state`
/// are the texels of its heightmap, or of its reduced heightmap.
fn assert_same_heights(state: &AppState, layers: &[(RasterId, Heightmap)]) {
    for (id, whole) in layers {
        let size = whole.face_size().min(2048);
        let shown = state.globe.display_map(*id).unwrap();
        assert_eq!(shown.face_size(), size);
        assert!(reduced_texels(shown, size) == reduced_texels(whole, size));
        // Only a whole heightmap has the rock.
        if whole.face_size() == size {
            assert_same_rock(shown.rock(), whole.rock());
        }
    }
}

/// The two maps have the same lists and the same cells.
fn assert_same_rock(a: Option<&RockMap>, b: Option<&RockMap>) {
    let (a, b) = (a.unwrap(), b.unwrap());
    assert!(a.same_header(b) && !b.is_empty());
    let keys = b.tiles();
    assert_eq!(a.tiles().len(), keys.len());
    for (face, column, row) in keys {
        let cells = |map: &RockMap| map.tile_bytes(face, column, row);
        assert!(cells(a) == cells(b), "{face}/{column}/{row}");
    }
}

/// The key and the blob of each tile of a project file.
fn tile_rows(path: &Path) -> Vec<(i64, i64, i64, i64, i64, Vec<u8>)> {
    let conn = rusqlite::Connection::open(path).unwrap();
    let mut rows = conn
        .prepare(
            "SELECT raster_id, level, face, tile_column, tile_row, data FROM vale_raster_tile
             ORDER BY raster_id, level, face, tile_row, tile_column",
        )
        .unwrap();
    let rows = rows.query_map([], |r| {
        Ok((
            r.get(0)?,
            r.get(1)?,
            r.get(2)?,
            r.get(3)?,
            r.get(4)?,
            r.get(5)?,
        ))
    });
    rows.unwrap().map(Result::unwrap).collect()
}

/// The texels of each face of a heightmap, as a copy with a face of `size`
/// texels has them.
fn reduced_texels(map: &Heightmap, size: usize) -> Vec<u16> {
    let all = TexelRect {
        x0: 0,
        y0: 0,
        x1: size,
        y1: size,
    };
    let mut out = Vec::new();
    let factor = map.face_size() / size;
    (0..FACES).for_each(|face| map.read_reduced(face, all, factor, &mut out));
    out
}

#[test]
fn a_world_opens_with_the_same_heights_and_the_same_file() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let layers = small_world(&path);
    let tiles = tile_rows(&path);
    assert!(tiles.len() > 20, "{}", tiles.len());

    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.run_action(Action::OpenWorld(path.clone()));
    assert!(!state.globe.streaming());
    assert_same_heights(&state, &layers);
    state.save_waiting().unwrap();
    drop(state);
    assert!(tile_rows(&path) == tiles);
}

/// Runs the open of a world with a window until its layers are loaded.
fn load(state: &mut AppState) {
    let started = Instant::now();
    while state.poll_open() || state.pump_stream(false) {
        std::thread::sleep(Duration::from_millis(1));
        assert!(started.elapsed().as_secs() < 60, "the world did not load");
    }
}

#[test]
fn a_thread_streams_the_layers_with_the_same_heights() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let layers = small_world(&path);
    let tiles = tile_rows(&path);
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = false;
    state.run_action(Action::OpenWorld(path.clone()));
    assert!(state.session.is_none());
    load(&mut state);
    assert!(state.session.is_some());
    assert!(!state.globe.streaming());
    assert_same_heights(&state, &layers);
    assert!(state.open_times.as_ref().unwrap().loaded.is_some());
    state.save_waiting().unwrap();
    drop(state);
    assert!(tile_rows(&path) == tiles);
}

#[test]
fn the_editor_shows_while_the_layers_load_in_both_layouts() {
    for layout in [Layout::Pad, Layout::Desktop] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("project.gpkg");
        let layers = small_world(&path);
        let tiles = tile_rows(&path);
        let mut state = AppState::new(Document::empty()).unwrap();
        state.set_layout(layout);
        state.headless = false;
        state.stream_paused = true;
        let mut h = Harness::builder()
            .with_size(vec2(1194.0, 834.0))
            .with_pixels_per_point(1.0)
            .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
        h.run_steps(2);
        h.state_mut().run_action(Action::OpenWorld(path.clone()));
        let started = Instant::now();
        while h.state().session.is_none() {
            h.step();
            std::thread::sleep(Duration::from_millis(1));
            assert!(started.elapsed().as_secs() < 60, "the world did not open");
        }
        h.run_steps(2);
        assert_eq!(h.state().screen, Screen::Editor);
        h.get_by_label(panels::LOADING_LAYERS);
        let (id, _) = layers[0];
        let state = h.state_mut();
        assert!(state.globe.loading_raster(id));
        assert!(state.globe.value_map(id).is_none());
        assert!(!state.can_undo());
        let range = Elevation::new(-3000.0, 3000.0).unwrap();
        let refused = state.set_raster_range(id, range, RangeMode::Stretch);
        assert_eq!(refused, Err("The layer is loading.".to_string()));
        // A save during the load writes no tile.
        assert!(state.save_now());
        assert!(tile_rows(&path) == tiles);

        h.state_mut().stream_paused = false;
        let started = Instant::now();
        while h.state().globe.streaming() {
            h.step();
            assert!(started.elapsed().as_secs() < 60, "the layers did not load");
        }
        h.run_steps(2);
        assert!(h.query_by_label(panels::LOADING_LAYERS).is_none());
        assert_same_heights(h.state(), &layers);
    }
}

/// The editor shows the globe before the layers have their tiles, and the
/// rivers wait for the end of the load.
#[test]
#[ignore = "gpu"]
fn a_world_shows_before_its_layers_are_loaded() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let layers = small_world(&path);
    let state = AppState::new(Document::empty()).unwrap();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (800.0, 600.0), 1.0, setup);
    // The app reads the file on a thread, and its rivers come from a worker.
    h.state_mut().headless = false;
    h.state_mut().stream_paused = true;
    h.state_mut().globe.set_rivers_sync(false);
    h.run_steps(2);
    h.state_mut().run_action(Action::OpenWorld(path));
    let started = Instant::now();
    while h.state().session.is_none() {
        h.step();
        assert!(started.elapsed().as_secs() < 60, "the world did not open");
    }
    h.run_steps(3);
    let globe = &h.state().globe;
    assert!(globe.shown() && globe.streaming() && globe.loading());
    assert!(!globe.has_layer_rivers(layers[0].0));

    h.state_mut().stream_paused = false;
    while h.state().globe.loading() || h.state().globe.rivers_pending() {
        h.step();
        assert!(started.elapsed().as_secs() < 60, "the layers did not load");
    }
    assert_eq!(h.state().globe.display_face_size(layers[0].0), Some(2048));
    assert!(h.state().globe.has_layer_rivers(layers[0].0));
    assert_same_heights(h.state(), &layers);
}

/// A setup of wgpu that prefers a GPU of the machine to a software
/// renderer, as the app does.
fn hardware_setup() -> eframe::egui_wgpu::WgpuSetup {
    use eframe::egui_wgpu::{WgpuSetup, WgpuSetupCreateNew, wgpu::DeviceType};
    let mut setup = WgpuSetupCreateNew::without_display_handle();
    setup.native_adapter_selector = Some(std::sync::Arc::new(|adapters, _surface| {
        let rank = |a: &&_| match eframe::egui_wgpu::wgpu::Adapter::get_info(a).device_type {
            DeviceType::DiscreteGpu => 0,
            DeviceType::IntegratedGpu => 1,
            DeviceType::Cpu => 3,
            _ => 2,
        };
        let best = adapters.iter().min_by_key(rank);
        best.cloned().ok_or_else(|| "No adapter found".to_owned())
    }));
    WgpuSetup::CreateNew(setup)
}

/// Prints the time of each step of the open of a project file with a
/// height layer of 8,192 texels on a face, as in the app, on the GPU of the
/// machine. With `VALE_OPEN_PROJECT`, it opens that project file.
#[test]
#[ignore = "manual"]
fn manual_open_times_of_a_large_world() {
    vale_app::trace::install();
    if let Some(dir) = std::env::var_os("VALE_TRACE_DIR") {
        vale_app::trace::start(Path::new(&dir)).unwrap();
    }
    let path = std::env::var_os("VALE_OPEN_PROJECT").map_or_else(large_world, PathBuf::from);
    for run in 0..3 {
        let state = AppState::new(Document::empty()).unwrap();
        let mut h = headless::ui_harness(state, (1440.0, 900.0), 1.0, hardware_setup());
        // The app reads the file on a thread, and its rivers come from a
        // worker.
        h.state_mut().headless = false;
        h.state_mut().globe.set_rivers_sync(false);
        h.set_render_every_step(true);
        h.run_steps(3);
        let started = Instant::now();
        h.state_mut().run_action(Action::OpenWorld(path.clone()));
        while h.state().open_times.as_ref().is_none_or(|t| !t.done()) {
            h.step();
            std::thread::sleep(Duration::from_millis(1));
            assert!(started.elapsed().as_secs() < 600, "the world did not open");
        }
        println!("run {run}: {}", h.state().open_times.as_ref().unwrap());
    }
}
