//! The open of a large project file.

use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use vale_app::document::Document;
use vale_app::headless;
use vale_app::session::Session;
use vale_app::ui::{Action, AppState, RasterSpec};
use vale_store::{RasterId, TILE_SIZE};
use vale_terrain::{FACES, Heightmap, TexelRect};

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

/// A project file at `path` with a height layer of `FACE` texels on a face
/// and ground on parts of two faces. Returns the layer and its heightmap.
fn small_world(path: &Path) -> (RasterId, Heightmap) {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.session = Some(Session::open(path, &mut state.doc).unwrap());
    let id = state
        .add_raster(RasterSpec::height("Height", FACE))
        .unwrap();
    let map = state.globe.raster_map_mut(id).expect("the brush layer");
    for (face, x0, y0) in [(1, 300, 2000), (4, 7000, 5)] {
        let rect = TexelRect {
            x0,
            y0,
            x1: x0 + 900,
            y1: y0 + 700,
        };
        let texels =
            (0..900 * 700).map(|i| world_level(map.texel_dir(face, x0 + i % 900, y0 + i / 900)));
        map.store_rect(face, rect, &texels.collect::<Vec<u16>>());
    }
    let whole = map.snapshot();
    state.save_waiting().unwrap();
    (id, whole)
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
    let (id, whole) = small_world(&path);
    let tiles = tile_rows(&path);
    assert!(tiles.len() > 20, "{}", tiles.len());

    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.run_action(Action::OpenWorld(path.clone()));
    let reduced = state.globe.display_map(id).unwrap();
    assert_eq!(reduced.face_size(), 2048);
    assert!(reduced_texels(reduced, 2048) == reduced_texels(&whole, 2048));
    state.save_waiting().unwrap();
    drop(state);
    assert!(tile_rows(&path) == tiles);
}

/// The globe draws a copy of 512 texels on a face, and then the copy of
/// 2,048 texels takes its place.
#[test]
#[ignore = "gpu"]
fn a_world_shows_at_a_reduced_size_before_its_full_size() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let (id, _) = small_world(&path);
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = false;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (800.0, 600.0), 1.0, setup);
    h.state_mut().globe.set_rivers_sync(false);
    h.run_steps(2);
    h.state_mut().run_action(Action::OpenWorld(path));
    let started = Instant::now();
    while !h.state().globe.shown() || h.state().session.is_none() {
        h.step();
        assert!(started.elapsed().as_secs() < 60, "the world did not show");
    }
    assert_eq!(h.state().globe.display_face_size(id), Some(512));
    assert!(h.state().globe.loading());
    while h.state().globe.loading() {
        h.step();
        assert!(h.state().globe.shown());
        assert!(started.elapsed().as_secs() < 60, "the copy did not load");
    }
    assert_eq!(h.state().globe.display_face_size(id), Some(2048));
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
        let mut state = AppState::new(Document::empty()).unwrap();
        state.headless = false;
        let mut h = headless::ui_harness(state, (1440.0, 900.0), 1.0, hardware_setup());
        // The app has no wait, and its rivers come from a worker.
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
