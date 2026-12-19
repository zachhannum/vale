use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use clap::Parser;
use eframe::egui::{self, Pos2, Vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use vale_app::cli::{Args, apply_globe, apply_import};
use vale_app::document::Document;
use vale_app::globe::import::Imported;
use vale_app::globe::level_fit::{FitInput, MID_GREY};
use vale_app::globe::view::GlobeView;
use vale_app::globe::{Globe, Tool};
use vale_app::headless;
use vale_app::session::Session;
use vale_app::ui::raster_form::RasterForm;
use vale_app::ui::{Action, AppState, LayerRef, Layout, draw};
use vale_import::raster;
use vale_store::{RasterDisplay, RasterId};
use vale_terrain::{Elevation, Equirect, FACES, Heightmap, TexelRect};

const WIDTH: usize = 512;
const HEIGHT: usize = 256;
const FACE_SIZE: usize = 64;

/// The longest time that an import can take.
const LIMIT: Duration = Duration::from_secs(30);

/// Shows each raster layer, and a globe with no layers, with this display.
fn show_as(state: &mut AppState, display: RasterDisplay) {
    state.globe.preview.display = display;
    let ids: Vec<RasterId> = state.doc.project.rasters().iter().map(|r| r.id).collect();
    for id in ids {
        state.set_raster_display(id, display);
    }
}

/// A smooth function of the direction that takes each value from -1 to 1.
fn hills(d: [f64; 3]) -> f64 {
    d[0] + 0.5 * d[1] * d[2]
}

/// The level of `hills` at a direction, over the whole 16-bit range.
fn hill_level(d: [f64; 3]) -> f64 {
    let length = (d[0] * d[0] + d[1] * d[1] + d[2] * d[2]).sqrt();
    (hills(d.map(|v| v / length)) + 1.0) * 0.5 * 65535.0
}

/// The levels of an equirectangular image, from a function of the longitude
/// and the latitude of each pixel center in degrees.
fn image_levels(width: usize, height: usize, level: impl Fn(f64, f64) -> u16) -> Vec<u16> {
    let mut levels = Vec::with_capacity(width * height);
    for j in 0..height {
        let lat = 90.0 - (j as f64 + 0.5) * 180.0 / height as f64;
        for i in 0..width {
            levels.push(level(-180.0 + (i as f64 + 0.5) * 360.0 / width as f64, lat));
        }
    }
    levels
}

/// The levels of `hills` in an equirectangular image.
fn hill_levels(width: usize, height: usize) -> Vec<u16> {
    image_levels(width, height, |lon, lat| {
        let (lon, lat) = (lon.to_radians(), lat.to_radians());
        hill_level([lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()]).round() as u16
    })
}

/// The path of a test file.
fn test_path(name: &str) -> PathBuf {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/app/test-import");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

/// Writes a 16-bit greyscale PNG.
fn save_png(name: &str, width: usize, height: usize, levels: Vec<u16>) -> PathBuf {
    let path = test_path(name);
    let image =
        image::ImageBuffer::<image::Luma<u16>, _>::from_raw(width as u32, height as u32, levels);
    image.unwrap().save(&path).unwrap();
    path
}

/// Writes a 16-bit greyscale TIFF.
fn save_tiff(name: &str, width: usize, height: usize, levels: &[u16]) -> PathBuf {
    use tiff::encoder::{TiffEncoder, colortype::Gray16};
    let path = test_path(name);
    let file = std::fs::File::create(&path).unwrap();
    let mut encoder = TiffEncoder::new(std::io::BufWriter::new(file)).unwrap();
    let (width, height) = (width as u32, height as u32);
    encoder
        .write_image::<Gray16>(width, height, levels)
        .unwrap();
    path
}

/// Writes a 16-bit PNG of `width` by `height` pixels with the levels of
/// `hills`.
fn write_png(name: &str, width: usize, height: usize) -> PathBuf {
    save_png(name, width, height, hill_levels(width, height))
}

/// All texels of a heightmap, face by face.
fn texels(map: &Heightmap) -> Vec<u16> {
    let n = map.face_size();
    let mut out = Vec::new();
    for face in 0..FACES {
        let full = TexelRect {
            x0: 0,
            y0: 0,
            x1: n,
            y1: n,
        };
        map.read_rect(face, full, &mut out);
    }
    out
}

/// The texels of a heightmap that got the file with no worker.
fn plain_import(path: &Path, face_size: usize) -> Vec<u16> {
    let image = raster::read_file(path).unwrap();
    let src = Equirect::new(image.width, image.height, image.levels).unwrap();
    let mut map = Heightmap::new(face_size, 0);
    map.import_equirect(&src.reduced_for(face_size));
    texels(&map)
}

/// Runs frames of a globe with no GPU until the globe is idle.
fn run(globe: &mut Globe) {
    let start = Instant::now();
    while globe.busy() {
        assert!(start.elapsed() < LIMIT, "the import did not end");
        globe.advance(Instant::now());
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_worker_imports_the_image_in_frames() {
    let path = write_png("frames.png", WIDTH, HEIGHT);
    let mut globe = Globe::with_face_size(FACE_SIZE);
    globe.start_import(path.clone());
    assert!(globe.importing() && globe.busy());
    let progress = globe.import_progress().unwrap();
    assert_eq!(progress, "Importing frames.png: reading file");
    // The frames continue while the import runs.
    assert!(globe.advance(Instant::now()));
    assert!(!globe.can_undo());
    run(&mut globe);

    assert!(!globe.importing());
    assert_eq!(globe.import_progress(), None);
    let levels = texels(&globe.map);
    assert!(
        levels == plain_import(&path, FACE_SIZE),
        "the texels differ"
    );
    let (low, high) = (levels.iter().min().unwrap(), levels.iter().max().unwrap());
    assert!(*low < 2000 && *high > 63000, "{low} to {high}");
    let imported = Imported {
        name: "frames.png".to_string(),
        width: WIDTH,
        height: HEIGHT,
        two_to_one: true,
        histogram: vale_app::globe::level_fit::histogram(&hill_levels(WIDTH, HEIGHT)),
    };
    assert_eq!(imported.message(), "Imported frames.png (512 × 256)");
    assert_eq!(globe.take_import_result(), Some(Ok(imported)));
    assert_eq!(globe.take_import_result(), None);

    // The import is one undo entry.
    assert!(globe.undo());
    assert_eq!(globe.map.allocated_tiles(), 0);
    assert!(!globe.can_undo());
}

#[test]
fn a_frame_puts_one_band_of_a_large_face_into_the_heightmap() {
    const LARGE: usize = 4096;
    let path = write_png("large-face.png", WIDTH, HEIGHT);
    let mut globe = Globe::with_face_size(LARGE);
    globe.start_import(path);
    let start = Instant::now();
    let mut frames = 0;
    while globe.importing() {
        assert!(start.elapsed() < LIMIT, "the import did not end");
        globe.advance(Instant::now());
        let texels: usize = (globe.map.take_dirty().iter().flatten())
            .map(|r| (r.x1 - r.x0) * (r.y1 - r.y0))
            .sum();
        // A frame takes a quarter of a face at most.
        assert!(texels <= LARGE * LARGE / 4, "{texels} texels in one frame");
        frames += usize::from(texels > 0);
        std::thread::sleep(Duration::from_millis(1));
    }
    assert_eq!(frames, 4 * FACES);
    assert!(matches!(globe.take_import_result(), Some(Ok(_))));
    // The import is one undo entry.
    assert!(globe.undo());
    assert_eq!(globe.map.allocated_tiles(), 0);
    assert!(!globe.can_undo());
}

#[test]
fn wait_import_gives_the_same_map_in_one_call() {
    let path = write_png("wait.png", WIDTH, HEIGHT);
    let mut globe = Globe::with_face_size(FACE_SIZE);
    globe.start_import(path.clone());
    globe.wait_import();
    assert!(!globe.importing());
    assert!(texels(&globe.map) == plain_import(&path, FACE_SIZE));
    assert!(matches!(globe.take_import_result(), Some(Ok(i)) if i.two_to_one));
    assert!(globe.can_undo());
}

#[test]
fn an_image_that_is_not_two_to_one_covers_the_globe() {
    let path = write_png("square.png", 256, 256);
    let mut globe = Globe::with_face_size(FACE_SIZE);
    globe.start_import(path.clone());
    globe.wait_import();
    assert!(texels(&globe.map) == plain_import(&path, FACE_SIZE));
    let imported = globe.take_import_result().unwrap().unwrap();
    assert!(!imported.two_to_one);
    assert_eq!(
        imported.message(),
        "Imported square.png (256 × 256). The image is not 2:1, so it is stretched to cover the \
         globe."
    );
}

#[test]
fn a_new_face_size_drops_the_import() {
    let path = write_png("drop.png", WIDTH, HEIGHT);
    let mut globe = Globe::with_face_size(FACE_SIZE);
    globe.start_import(path);
    // The import is in the middle of the faces.
    let start = Instant::now();
    while globe.import_progress().unwrap() != "Importing drop.png: face 3 of 6" {
        assert!(start.elapsed() < LIMIT, "the import did not start");
        globe.advance(Instant::now());
    }
    assert!(globe.map.allocated_tiles() > 0);
    globe.set_face_size(32);
    assert!(!globe.busy() && !globe.importing());
    std::thread::sleep(Duration::from_millis(50));
    assert!(!globe.advance(Instant::now()));
    assert_eq!(globe.map.face_size(), 32);
    assert_eq!(globe.map.allocated_tiles(), 0);
    assert!(!globe.can_undo());
    assert_eq!(globe.take_import_result(), None);
}

#[test]
fn a_missing_file_gives_an_error_and_no_undo_entry() {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/app/no-such-file.png");
    let mut globe = Globe::with_face_size(FACE_SIZE);
    globe.start_import(path);
    run(&mut globe);
    let text = globe.take_import_result().unwrap().unwrap_err();
    assert!(text.starts_with("cannot read "), "{text}");
    assert!(text.contains("no-such-file.png"), "{text}");
    assert!(!globe.can_undo());
    assert_eq!(globe.map.allocated_tiles(), 0);
}

#[test]
fn a_second_import_fails_while_the_first_runs() {
    let path = write_png("first.png", WIDTH, HEIGHT);
    let mut globe = Globe::with_face_size(FACE_SIZE);
    globe.start_import(path.clone());
    globe.start_import(PathBuf::from("second.png"));
    let text = globe.take_import_result().unwrap().unwrap_err();
    assert_eq!(
        text,
        "Cannot import second.png: first.png is still importing"
    );
    assert!(globe.importing());
    run(&mut globe);
    assert!(matches!(globe.take_import_result(), Some(Ok(i)) if i.name == "first.png"));
    assert!(texels(&globe.map) == plain_import(&path, FACE_SIZE));
}

/// The face size of the GPU tests.
const GPU_FACE_SIZE: usize = 256;

/// One test at a time makes a wgpu device. Software adapters fail when two
/// threads make devices at the same time.
fn one_gpu_test() -> std::sync::MutexGuard<'static, ()> {
    static LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());
    LOCK.lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A harness with the wgpu renderer and the brush tool. Each step renders,
/// so each step runs the GPU work of the globe.
fn gpu_harness() -> Harness<'static, AppState> {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.globe.set_face_size(GPU_FACE_SIZE);
    state.add_height();
    state.globe.tool = Tool::Brush;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    h
}

/// Runs frames until the globe is idle.
fn settle(h: &mut Harness<'static, AppState>) {
    let start = Instant::now();
    loop {
        h.step();
        if !h.state().globe.busy() {
            return;
        }
        assert!(start.elapsed() < LIMIT, "the globe did not become idle");
    }
}

fn button(h: &mut Harness<'static, AppState>, pos: Pos2, down: bool) {
    h.event(egui::Event::PointerMoved(pos));
    h.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed: down,
        modifiers: egui::Modifiers::NONE,
    });
}

/// The frame without the pointer, cut to the canvas of the globe.
fn canvas_image(h: &mut Harness<'static, AppState>) -> image::RgbaImage {
    h.remove_cursor();
    h.run_steps(2);
    let rect = h.state().globe.rect;
    let (x, y) = (rect.min.x.ceil() as u32, rect.min.y.ceil() as u32);
    let (w, h_) = (rect.width().floor() as u32, rect.height().floor() as u32);
    let frame = h.render().unwrap();
    image::imageops::crop_imm(&frame, x, y, w - 1, h_ - 1).to_image()
}

#[test]
#[ignore = "gpu"]
fn an_import_during_a_stroke_waits_for_the_stroke() {
    let _gpu = one_gpu_test();
    let path = write_png("stroke.png", WIDTH, HEIGHT);
    let imported = plain_import(&path, GPU_FACE_SIZE);
    let mut h = gpu_harness();
    let empty = texels(&h.state().globe.map);
    let c = h.state().globe.rect.center();
    let under = h.state().globe.unproject(c).unwrap();
    let base = h.state().globe.map.base();
    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    button(&mut h, from, true);
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        h.step();
        if i == 6 {
            // The button is down, and the stroke is on the GPU only.
            let globe = &mut h.state_mut().globe;
            assert!(globe.busy() && !globe.map.can_undo());
            globe.start_import(path.clone());
            // The call does not wait for the faces while the stroke is open.
            globe.wait_import();
            let progress = globe.import_progress().unwrap();
            assert_eq!(progress, "Importing stroke.png: face 1 of 6");
            assert!(!globe.map.can_undo());
        }
    }
    button(&mut h, to, false);
    settle(&mut h);

    let globe = &mut h.state_mut().globe;
    assert!(matches!(globe.take_import_result(), Some(Ok(_))));
    assert!(texels(&globe.map) == imported, "the texels differ");
    let after_import = canvas_image(&mut h);

    // The first undo takes the import away, and the stroke shows again.
    assert!(h.state_mut().globe.undo());
    let painted = texels(&h.state().globe.map);
    assert!(painted != empty && painted != imported);
    assert!(h.state().globe.map.sample(under) > base);
    settle(&mut h);
    assert!(h.state_mut().globe.undo());
    assert!(texels(&h.state().globe.map) == empty);
    assert!(!h.state().globe.can_undo());
    drop(h);

    let mut plain = gpu_harness();
    plain.state_mut().globe.start_import(path);
    plain.state_mut().globe.wait_import();
    settle(&mut plain);
    assert!(texels(&plain.state().globe.map) == imported);
    let image = canvas_image(&mut plain);
    assert!(
        image.as_raw() == after_import.as_raw(),
        "the render differs"
    );
}

/// Ends the open fit with each grey at its own level.
fn identity_done(state: &mut AppState) {
    state.set_fit_input(FitInput {
        black: 0,
        sea: MID_GREY,
        white: u16::MAX,
        black_m: -6000.0,
        white_m: 6000.0,
    });
    state.finish_height_fit().unwrap();
}

/// A state with no window, on the globe, with a small heightmap.
fn state() -> AppState {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.globe.set_face_size(FACE_SIZE);
    state
}

/// The largest step between two texels that touch: inside the faces, and
/// across the face edges.
fn largest_steps(map: &Heightmap) -> (u16, u16) {
    let n = map.face_size() as i64;
    let (mut inside, mut across) = (0, 0);
    for face in 0..FACES {
        for a in 0..n {
            for b in 0..n - 1 {
                let along_x = map.get(face, b, a).abs_diff(map.get(face, b + 1, a));
                let along_y = map.get(face, a, b).abs_diff(map.get(face, a, b + 1));
                inside = inside.max(along_x).max(along_y);
            }
            // The texel outside the face is on the face next to it.
            for (out, edge) in [(-1, 0), (n, n - 1)] {
                let over_x = map.get(face, out, a).abs_diff(map.get(face, edge, a));
                let over_y = map.get(face, a, out).abs_diff(map.get(face, a, edge));
                across = across.max(over_x).max(over_y);
            }
        }
    }
    (inside, across)
}

/// The most levels between a texel and the function of the image. One 8-bit
/// grey step is 257 levels.
const ERROR_LIMIT: f64 = 8.0;

#[test]
fn a_16_bit_image_comes_in_with_no_loss_and_no_seam() {
    let levels = hill_levels(WIDTH, HEIGHT);
    let tiff = save_tiff("loss.tiff", WIDTH, HEIGHT, &levels);
    let png = save_png("loss.png", WIDTH, HEIGHT, levels);
    let mut maps = Vec::new();
    for path in [png, tiff] {
        let mut state = state();
        state.run_action(Action::ImportHeightmap(path.clone()));
        assert!(state.status.starts_with("Imported"), "{}", state.status);
        identity_done(&mut state);
        let map = &state.globe.map;
        let mut worst = 0.0f64;
        for face in 0..FACES {
            for y in 0..FACE_SIZE {
                for x in 0..FACE_SIZE {
                    let want = hill_level(map.texel_dir(face, x, y));
                    let got = f64::from(map.get(face, x as i64, y as i64));
                    worst = worst.max((got - want).abs());
                }
            }
        }
        assert!(worst <= ERROR_LIMIT, "{worst}");
        let (inside, across) = largest_steps(map);
        assert!(inside > 0 && across <= inside, "{across} > {inside}");
        maps.push(texels(map));
    }
    assert!(maps[0] == maps[1], "the PNG and the TIFF differ");
}

#[test]
fn an_import_maps_the_levels_to_the_range_of_the_layer() {
    use vale_app::ui::{LayerRef, RasterSpec};
    // The north half is level 0, and the south half is level 65,535.
    let levels = image_levels(WIDTH, HEIGHT, |_, lat| if lat > 0.0 { 0 } else { u16::MAX });
    let png = save_png("range.png", WIDTH, HEIGHT, levels);
    let mut state = state();
    let range = Elevation::new(-11000.0, 9000.0).unwrap();
    let spec = RasterSpec::height_in("Height", FACE_SIZE, range);
    let id = state.add_raster(spec).unwrap();
    state.select(Some(LayerRef::Raster(id)));
    state.run_action(Action::ImportHeightmap(png));
    assert!(state.status.starts_with("Imported"), "{}", state.status);
    // The image has a spike at black, and black is sea level at first.
    state.set_fit_input(FitInput {
        black: 0,
        sea: MID_GREY,
        white: u16::MAX,
        black_m: -11000.0,
        white_m: 9000.0,
    });
    state.finish_height_fit().unwrap();
    assert_eq!(state.doc.project.rasters().len(), 1);
    let map = state.globe.raster_map(id).unwrap();
    assert_eq!(map.elevation(), range);
    let meters = |lat: f64| range.meters(map.sample(lonlat_dir(0.0, lat)));
    assert_eq!(meters(80.0), -11000.0);
    assert_eq!(meters(-80.0), 9000.0);
    let raster = state.doc.project.raster(id).unwrap();
    assert!(!raster.smoothing.on);
}

#[test]
fn the_height_layer_of_a_new_world_shows_its_full_detail() {
    let mut state = state();
    let id = state.add_height();
    let smoothing = state.doc.project.raster(id).unwrap().smoothing;
    assert_eq!(smoothing, vale_store::Smoothing::default());
    assert!(!smoothing.on);
    // The switch turns the smoothing on with the default sizes.
    assert!(state.set_raster_smoothing(id, true));
    let on = vale_store::Smoothing {
        on: true,
        feature_size: vale_store::Smoothing::FEATURE_SIZE_DEFAULT,
        sea_feature_size: vale_store::Smoothing::FEATURE_SIZE_DEFAULT,
        blend_depth: vale_store::Smoothing::BLEND_DEPTH_DEFAULT,
    };
    assert_eq!(state.doc.project.raster(id).unwrap().smoothing, on);
}

/// The direction of a longitude and a latitude in degrees.
fn lonlat_dir(lon: f64, lat: f64) -> [f64; 3] {
    vale_terrain::math::lonlat_to_dir(lon, lat)
}

#[test]
fn an_image_of_one_level_gives_that_level_at_each_texel() {
    const LEVEL: u16 = 12_345;
    let levels = vec![LEVEL; WIDTH * HEIGHT];
    let tiff = save_tiff("level.tiff", WIDTH, HEIGHT, &levels);
    let png = save_png("level.png", WIDTH, HEIGHT, levels);
    for path in [png, tiff] {
        let mut state = state();
        state.run_action(Action::ImportHeightmap(path));
        identity_done(&mut state);
        assert!(texels(&state.globe.map).iter().all(|&l| l == LEVEL));
    }
}

#[test]
#[ignore = "gpu"]
fn no_seam_shows_on_the_globe_after_an_import() {
    const ZOOM: f64 = 15.0;
    let _gpu = one_gpu_test();
    let path = write_png("seam.png", WIDTH, HEIGHT);
    let mut h = gpu_harness();
    h.state_mut().run_action(Action::ImportHeightmap(path));
    identity_done(h.state_mut());
    show_as(h.state_mut(), RasterDisplay::Grey);
    let globe = &mut h.state_mut().globe;
    globe.preview.graticule = false;
    settle(&mut h);
    // The 8 corners and the middles of the 12 edges.
    let mut places = Vec::new();
    for x in [-1.0, 0.0, 1.0f64] {
        for y in [-1.0, 0.0, 1.0f64] {
            for z in [-1.0, 0.0, 1.0f64] {
                if x.abs() + y.abs() + z.abs() >= 2.0 {
                    places.push([x, y, z]);
                }
            }
        }
    }
    assert_eq!(places.len(), 20);
    let mut seen = [u8::MAX, 0];
    for place in places {
        let [x, y, z] = place;
        let lat = z.atan2(x.hypot(y)).to_degrees();
        let lon = y.atan2(x).to_degrees();
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(lon, lat);
        globe.view.zoom = ZOOM;
        let img = canvas_image(&mut h);
        // The image is smooth, so a seam is a jump of more than one grey step
        // in one pixel.
        for py in 0..img.height() - 1 {
            for px in 0..img.width() - 1 {
                let v = img.get_pixel(px, py).0[0];
                for other in [img.get_pixel(px + 1, py), img.get_pixel(px, py + 1)] {
                    let step = v.abs_diff(other.0[0]);
                    assert!(step <= 1, "{step} at {px}, {py}, place {place:?}");
                }
            }
        }
        let rect = h.state().globe.rect;
        let middle = rect.center() - rect.min.ceil();
        let grey = img.get_pixel(middle.x as u32, middle.y as u32).0[0];
        let want = hill_level(place) / 65535.0 * 255.0;
        assert!(
            (f64::from(grey) - want).abs() <= 2.0,
            "{grey}, {want}, {place:?}"
        );
        seen = [seen[0].min(grey), seen[1].max(grey)];
    }
    assert!(seen[1] - seen[0] > 60, "{seen:?}");
}

#[test]
#[ignore = "gpu"]
fn a_stroke_paints_on_the_imported_map() {
    let _gpu = one_gpu_test();
    let path = write_png("paint.png", WIDTH, HEIGHT);
    let mut h = gpu_harness();
    let empty = texels(&h.state().globe.map);
    h.state_mut().run_action(Action::ImportHeightmap(path));
    h.state_mut().globe.wait_import();
    h.state_mut().poll_import();
    identity_done(h.state_mut());
    settle(&mut h);
    let imported = texels(&h.state().globe.map);
    assert!(imported != empty);
    let c = h.state().globe.rect.center();
    let under = h.state().globe.unproject(c).unwrap();
    let before = h.state().globe.map.sample(under);
    assert!(before < u16::MAX);

    let (from, to) = (c - Vec2::new(40.0, 0.0), c + Vec2::new(40.0, 0.0));
    button(&mut h, from, true);
    h.step();
    for i in 1..=8 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 8.0)));
        h.step();
    }
    button(&mut h, to, false);
    settle(&mut h);
    assert!(h.state().globe.map.sample(under) > before);

    assert!(h.state_mut().globe.undo());
    assert!(texels(&h.state().globe.map) == imported);
    settle(&mut h);
    assert!(h.state_mut().globe.undo());
    assert!(texels(&h.state().globe.map) == empty);
    assert!(!h.state().globe.can_undo());
}

fn desktop(state: AppState) -> Harness<'static, AppState> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(1280.0, 800.0))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(2);
    h
}

#[test]
fn a_wrong_aspect_ratio_gives_a_warning() {
    let mut h = desktop(state());
    let path = write_png("ratio.png", 300, 200);
    h.state_mut().run_action(Action::ImportHeightmap(path));
    h.run_steps(2);
    let s = h.state();
    assert!(s.status.contains("not 2:1"), "{}", s.status);
    assert!(s.status.contains("300 × 200"), "{}", s.status);
    assert!(s.import_note.as_ref().unwrap().warning);
    assert!(s.globe.map.allocated_tiles() > 0);
    assert!(h.query_by_label_contains("not 2:1").is_some());
    h.state_mut().finish_height_fit().unwrap();

    let path = write_png("ratio-good.png", WIDTH, HEIGHT);
    h.state_mut().run_action(Action::ImportHeightmap(path));
    h.run_steps(2);
    let s = h.state();
    assert_eq!(s.status, "Imported ratio-good.png (512 × 256)");
    assert!(!s.import_note.as_ref().unwrap().warning);
    assert!(h.query_by_label_contains("not 2:1").is_none());
    assert!(
        h.query_by_label_contains("Imported ratio-good.png")
            .is_some()
    );
}

#[test]
fn a_file_that_is_not_an_image_gives_a_warning_and_no_change() {
    let mut h = desktop(state());
    let path = write_png("before-text.png", WIDTH, HEIGHT);
    h.state_mut().run_action(Action::ImportHeightmap(path));
    h.state_mut().finish_height_fit().unwrap();
    let before = texels(&h.state().globe.map);
    assert!(h.state_mut().globe.undo());
    assert!(!h.state().globe.can_undo());
    let empty = texels(&h.state().globe.map);
    assert!(empty != before);

    let path = test_path("text.png");
    std::fs::write(&path, "This file has no image.").unwrap();
    h.state_mut().run_action(Action::ImportHeightmap(path));
    h.run_steps(2);
    let s = h.state();
    assert!(
        s.status.contains("is not a PNG or TIFF image"),
        "{}",
        s.status
    );
    assert!(s.import_note.as_ref().unwrap().warning);
    assert!(texels(&s.globe.map) == empty);
    assert!(!s.globe.can_undo());
    assert!(
        h.query_by_label_contains("is not a PNG or TIFF image")
            .is_some()
    );
}

fn args(list: &[&str]) -> Args {
    let mut all = vec!["vale-app"];
    all.extend_from_slice(list);
    Args::try_parse_from(all).unwrap()
}

#[test]
fn the_command_line_imports_a_heightmap() {
    let path = write_png("cli.png", WIDTH, HEIGHT);
    let args = args(&[
        "--import-heightmap",
        path.to_str().unwrap(),
        "--face-size",
        "64",
    ]);
    let mut state = AppState::new(Document::sample()).unwrap();
    apply_globe(&args, &mut state.globe, 1024).unwrap();
    apply_import(&args, &mut state, true).unwrap();
    assert_eq!(state.globe.map.face_size(), 64);
    assert!(state.globe.map.allocated_tiles() > 0);
    assert_eq!(state.status, "Imported cli.png (512 × 256)");
    assert!(!state.globe.busy());

    // The window starts the import at its first frame.
    let mut state = AppState::new(Document::sample()).unwrap();
    apply_import(&args, &mut state, false).unwrap();
    assert_eq!(state.actions, [Action::ImportHeightmap(path)]);
    assert!(!state.globe.importing());
}

#[test]
fn the_command_line_fails_for_a_missing_heightmap() {
    let path = test_path("no-such-file.png");
    let args = args(&["--import-heightmap", path.to_str().unwrap()]);
    let mut state = state();
    let error = apply_import(&args, &mut state, true).unwrap_err();
    assert!(error.to_string().starts_with("cannot read "), "{error}");
    assert!(!state.globe.can_undo());

    let mut state = self::state();
    apply_import(&self::args(&[]), &mut state, true).unwrap();
    assert!(state.actions.is_empty() && state.status.is_empty());
}

#[test]
#[ignore = "gpu"]
fn the_screenshot_shows_the_imported_heightmap() {
    const DARK: u16 = 8_000;
    const BRIGHT: u16 = 56_000;
    let _gpu = one_gpu_test();
    let west_east = |lon: f64, _| if lon < 0.0 { DARK } else { BRIGHT };
    let levels = image_levels(WIDTH, HEIGHT, west_east);
    let path = save_png("west-east.png", WIDTH, HEIGHT, levels);
    let args = args(&[
        "--import-heightmap",
        path.to_str().unwrap(),
        "--look-at",
        "0,0",
    ]);
    let mut state = state();
    apply_globe(&args, &mut state.globe, FACE_SIZE).unwrap();
    show_as(&mut state, RasterDisplay::Grey);
    state.globe.preview.graticule = false;
    let import = |state: &mut AppState| {
        let result = apply_import(&args, state, true);
        show_as(state, RasterDisplay::Grey);
        result
    };
    let (img, state) = headless::ui_png_with(state, (1280.0, 800.0), 1.0, import).unwrap();
    assert!(state.status.starts_with("Imported west-east.png"));
    let center = state.globe.rect.center();
    let grey = |dx: f32| f64::from(img.get_pixel((center.x + dx) as u32, center.y as u32).0[0]);
    let want = |level: u16| f64::from(level) / 65535.0 * 255.0;
    // The shade toward the limb takes a few grey steps.
    let (west, east) = (grey(-100.0), grey(100.0));
    assert!((west - want(DARK)).abs() <= 4.0, "{west}");
    assert!(
        (want(BRIGHT) - east) >= 0.0 && (want(BRIGHT) - east) <= 12.0,
        "{east}"
    );
}

/// The app with a project file: an import goes to the file after it ends,
/// and the next start shows the same globe.
#[test]
fn an_imported_heightmap_opens_again_from_the_project_file() {
    use vale_app::session::SAVE_DELAY;

    let png = write_png("project.png", WIDTH, HEIGHT);
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&file, &mut doc).unwrap();
    let mut globe = Globe::with_face_size(FACE_SIZE);
    let start = Instant::now();
    let (name, unit) = ("Height".to_string(), "m".to_string());
    let project = &mut doc.project;
    let id = project.add_raster(name, FACE_SIZE as u32, unit, -6000.0, 6000.0);
    session.flush(project, &mut [(id, &mut globe.map)]).unwrap();

    // The file does not get a part of an import.
    globe.start_import(png);
    while globe.importing() && !globe.map.has_changes() {
        globe.advance(Instant::now());
    }
    assert!(globe.busy() && globe.map.has_changes());
    let mut tick = |globe: &mut Globe, now| {
        let busy = globe.busy();
        let maps = &mut [(id, &mut globe.map)];
        let tick = session.tick(&mut doc.project, maps, busy, now);
        (tick.unwrap(), session.last_save().tiles_written)
    };
    assert_eq!(tick(&mut globe, start), (Some(SAVE_DELAY), 0));
    assert!(tick(&mut globe, start + SAVE_DELAY).0.is_some());
    assert!(globe.map.has_changes());
    run(&mut globe);
    assert!(!globe.busy());
    // A face of 64 texels is one tile of 256.
    assert_eq!(tick(&mut globe, start + SAVE_DELAY), (None, FACES));
    drop(session);

    let mut doc = Document::sample();
    let session = Session::open(&file, &mut doc).unwrap();
    let mut next = Globe::with_face_size(1024);
    next.map.bands.add(55.0).unwrap();
    next.set_map(session.load_maps().unwrap().remove(0).1);
    assert_eq!(next.map.face_size(), FACE_SIZE);
    assert_eq!(next.map.bands, globe.map.bands);
    assert!(texels(&next.map) == texels(&globe.map), "the texels differ");
    assert!(!next.busy() && !next.can_undo());
}

/// An image with a flat ocean at grey `sea` in its north half, and `hills`
/// above the ocean in its south half.
fn ocean_levels(sea: u16) -> Vec<u16> {
    let hills = hill_levels(WIDTH, HEIGHT);
    let half = WIDTH * HEIGHT / 2;
    let land = |l: u16| sea + ((u32::from(l) * u32::from(u16::MAX - sea)) / 65535) as u16;
    let mut levels = vec![sea; half];
    levels.extend(hills[half..].iter().map(|&l| land(l).max(sea + 1)));
    levels
}

/// A state with a project file.
fn file_state(dir: &tempfile::TempDir) -> AppState {
    let mut state = state();
    let path = dir.path().join("project.gpkg");
    state.session = Some(Session::open(&path, &mut state.doc).unwrap());
    state
}

#[test]
fn an_import_opens_a_fit_with_the_histogram_of_the_image() {
    let path = write_png("histogram.png", WIDTH, HEIGHT);
    let mut state = state();
    state.run_action(Action::ImportHeightmap(path));
    let fit = state.height_fit.clone().expect("the fit");
    let total: u64 = fit.fit.histogram.iter().map(|&n| u64::from(n)).sum();
    assert_eq!(total, (WIDTH * HEIGHT) as u64);
    assert_eq!(state.globe.fitting(), Some(fit.raster));
    // The world had no height layer.
    assert!(state.globe.busy() && fit.new_layer && !fit.picking);
    assert_eq!(fit.fit.range, Elevation::new(-6000.0, 6000.0).unwrap());
    assert_eq!(state.globe.fit_uniform(), Some(fit.fit.uniform()));
}

#[test]
fn the_first_guess_puts_a_flat_ocean_at_sea_level() {
    let png = save_png("ocean.png", WIDTH, HEIGHT, ocean_levels(9000));
    let mut state = state();
    state.run_action(Action::ImportHeightmap(png));
    let input = state.height_fit.as_ref().unwrap().fit.input;
    assert_eq!((input.black, input.sea), (9000, 9000));
    assert_eq!(input.white, *ocean_levels(9000).iter().max().unwrap());
    assert_eq!((input.black_m, input.white_m), (0.0, 6000.0));

    let png = write_png("no-ocean.png", WIDTH, HEIGHT);
    let mut state = self::state();
    state.run_action(Action::ImportHeightmap(png));
    let input = state.height_fit.as_ref().unwrap().fit.input;
    assert_eq!(
        (input.black, input.sea, input.white),
        (0, MID_GREY, u16::MAX)
    );
    assert_eq!((input.black_m, input.white_m), (-6000.0, 6000.0));
}

#[test]
fn black_at_0_m_goes_into_a_layer_with_a_sea_floor() {
    // The north half is black, and the south half is white.
    let levels = image_levels(WIDTH, HEIGHT, |_, lat| if lat > 0.0 { 0 } else { u16::MAX });
    let png = save_png("black-sea.png", WIDTH, HEIGHT, levels);
    let mut state = state();
    state.run_action(Action::ImportHeightmap(png));
    state.set_fit_input(FitInput {
        black: 0,
        sea: 0,
        white: u16::MAX,
        black_m: 0.0,
        white_m: 4000.0,
    });
    let id = state.height_fit.as_ref().unwrap().raster;
    state.finish_height_fit().unwrap();
    assert!(state.height_fit.is_none() && state.globe.fitting().is_none());
    let range = Elevation::new(-6000.0, 6000.0).unwrap();
    let map = state.globe.raster_map(id).unwrap();
    assert_eq!(map.elevation(), range);
    assert_eq!(map.sample(lonlat_dir(0.0, 80.0)), range.level(0.0));
    assert_eq!(map.sample(lonlat_dir(0.0, -80.0)), range.level(4000.0));
}

#[test]
fn the_pick_makes_the_grey_under_the_press_sea_level() {
    let path = write_png("pick.png", WIDTH, HEIGHT);
    let mut state = state();
    state.run_action(Action::ImportHeightmap(path));
    let dir = lonlat_dir(30.0, 20.0);
    let grey = state.globe.map.sample(dir);
    assert_ne!(grey, MID_GREY);
    // The black and white points are at mid grey, and one of them moves to
    // the grey.
    let input = state.height_fit.as_ref().unwrap().fit.input;
    state.set_fit_input(FitInput {
        black: MID_GREY,
        sea: MID_GREY,
        white: MID_GREY,
        ..input
    });
    state.set_fit_picking(true);
    assert!(state.fit_pick(dir));
    let fit = state.height_fit.as_ref().unwrap();
    let input = fit.fit.input;
    assert_eq!(input.sea, grey);
    assert_eq!(
        (input.black, input.white),
        (grey.min(MID_GREY), grey.max(MID_GREY))
    );
    assert!(!fit.picking);
    assert_eq!(state.globe.fit_uniform(), Some(fit.fit.uniform()));
}

#[test]
fn an_elevation_outside_the_range_clamps_to_the_range() {
    let path = write_png("clamp.png", WIDTH, HEIGHT);
    let mut state = state();
    state.run_action(Action::ImportHeightmap(path));
    state.set_fit_black_m(-9000.0);
    state.set_fit_white_m(8000.0);
    let input = state.height_fit.as_ref().unwrap().fit.input;
    assert_eq!((input.black_m, input.white_m), (-6000.0, 6000.0));
    // An elevation at an end of the range follows that end, and an
    // elevation inside the range stays.
    state.set_fit_range(-1000.0, 2000.0).unwrap();
    let input = state.height_fit.as_ref().unwrap().fit.input;
    assert_eq!((input.black_m, input.white_m), (-1000.0, 2000.0));
    state.set_fit_white_m(1500.0);
    state.set_fit_range(-6000.0, 8000.0).unwrap();
    let input = state.height_fit.as_ref().unwrap().fit.input;
    assert_eq!((input.black_m, input.white_m), (-6000.0, 1500.0));
}

#[test]
fn the_first_guess_spans_the_range_of_the_layer() {
    use vale_app::globe::level_fit::first_guess;
    let mut histogram = vec![0u32; 1 << 16];
    for count in &mut histogram[1000..=60000] {
        *count = 1;
    }
    for (min, max) in [(-6000.0, 6000.0), (-2000.0, 9000.0)] {
        let range = Elevation::new(min, max).unwrap();
        let input = first_guess(&histogram, range);
        assert_eq!((input.black_m, input.white_m), (min, max));
    }
    // A flat ocean at the darkest grey stays at 0 m.
    histogram[1000] = 1_000_000;
    let range = Elevation::new(-2000.0, 9000.0).unwrap();
    let input = first_guess(&histogram, range);
    assert_eq!((input.black_m, input.white_m), (0.0, 9000.0));
}

#[test]
fn the_greys_outside_the_black_and_white_points_are_flat() {
    let path = write_png("flat.png", WIDTH, HEIGHT);
    let mut state = state();
    state.run_action(Action::ImportHeightmap(path));
    let greys = texels(&state.globe.map);
    let (black, white) = (16000, 50000);
    state.set_fit_black(black);
    state.set_fit_white(white);
    state.set_fit_black_m(-3000.0);
    state.set_fit_white_m(4000.0);
    state.finish_height_fit().unwrap();
    let range = Elevation::new(-6000.0, 6000.0).unwrap();
    let levels = texels(&state.globe.map);
    let (low, high) = (range.level(-3000.0), range.level(4000.0));
    for (&g, &l) in greys.iter().zip(&levels) {
        if g <= black {
            assert_eq!(l, low, "{g}");
        } else if g >= white {
            assert_eq!(l, high, "{g}");
        } else {
            assert!(l >= low && l <= high, "{g}: {l}");
        }
    }
    assert!(greys.iter().any(|&g| g < black) && greys.iter().any(|&g| g > white));
}

#[test]
fn the_fit_is_pending_until_the_read_ends() {
    let path = write_png("pending.png", WIDTH, HEIGHT);
    let mut state = state();
    state.headless = false;
    state.run_action(Action::ImportHeightmap(path));
    let id = state.fit_pending().expect("the pending fit");
    assert!(state.height_fit.is_none() && state.globe.busy());
    assert!(state.globe.import_fraction().is_some_and(|f| f < 1.0));
    state.globe.wait_import();
    state.poll_import();
    assert_eq!(state.fit_pending(), None);
    assert_eq!(state.height_fit.as_ref().map(|f| f.raster), Some(id));
}

#[test]
fn a_cancel_during_the_read_closes_the_fit_when_it_ends() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = file_state(&dir);
    state.add_height();
    let path = write_png("pending-cancel.png", WIDTH, HEIGHT);
    // The file opens the form of a new height layer, and Adjust heightmap
    // starts the fit.
    state.form_face_size = Some(64);
    state.import_new_height = true;
    state.run_action(Action::ImportHeightmap(path));
    assert_eq!(state.doc.project.rasters().len(), 1);
    let form = state.raster_form.take().expect("the form");
    assert!(form.fits());
    state.headless = false;
    state.start_form_fit(form, true).unwrap();
    assert!(state.fit_pending().is_some());
    assert_eq!(state.doc.project.rasters().len(), 2);
    state.cancel_height_fit();
    assert_eq!(state.fit_pending(), None);
    state.globe.wait_import();
    state.poll_import();
    assert!(state.height_fit.is_none() && state.globe.fitting().is_none());
    assert_eq!(state.doc.project.rasters().len(), 1);
}

#[test]
fn a_drag_past_the_range_and_back_loses_no_level() {
    let path = write_png("drag.png", WIDTH, HEIGHT);
    let mut direct = state();
    direct.run_action(Action::ImportHeightmap(path.clone()));
    direct.finish_height_fit().unwrap();
    let mut dragged = state();
    dragged.run_action(Action::ImportHeightmap(path));
    let before = texels(&dragged.globe.map);
    for g in [7000, 9000, 12000, 0] {
        dragged.set_fit_black(g);
    }
    dragged.set_fit_range(-1000.0, 1000.0).unwrap();
    dragged.set_fit_range(-6000.0, 6000.0).unwrap();
    dragged.set_fit_black_m(-6000.0);
    dragged.set_fit_white_m(6000.0);
    // The preview changes, and the stored levels do not.
    assert!(texels(&dragged.globe.map) == before);
    dragged.finish_height_fit().unwrap();
    assert!(texels(&dragged.globe.map) == texels(&direct.globe.map));
}

#[test]
fn a_setter_changes_the_preview_and_not_the_tiles() {
    let path = write_png("preview.png", WIDTH, HEIGHT);
    let mut state = state();
    state.run_action(Action::ImportHeightmap(path));
    let tiles = texels(&state.globe.map);
    let uniform = state.globe.fit_uniform().unwrap();
    state.set_fit_white_m(3000.0);
    assert_ne!(state.globe.fit_uniform().unwrap(), uniform);
    state.set_fit_sea(1000);
    assert_eq!(state.globe.fit_uniform().unwrap()[0][1], 1000.0 / 65535.0);
    assert_eq!(
        state.set_fit_range(10.0, 5.0),
        Err(vale_app::ui::HIGHEST_NOT_ABOVE)
    );
    state.set_fit_range(-2000.0, 8000.0).unwrap();
    let map = &state.globe.map;
    assert_eq!(map.elevation(), Elevation::new(-2000.0, 8000.0).unwrap());
    assert!(texels(map) == tiles);
    // The record keeps its range until the fit ends.
    let id = state.height_fit.as_ref().unwrap().raster;
    let record = state.doc.project.raster(id).unwrap();
    assert_eq!((record.value_min, record.value_max), (-6000.0, 6000.0));
}

#[test]
fn done_writes_the_levels_and_the_range_as_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = file_state(&dir);
    let id = state.add_height();
    let old = texels(state.globe.raster_map(id).unwrap());
    let path = write_png("undo.png", WIDTH, HEIGHT);
    state.run_action(Action::ImportHeightmap(path));
    state.set_fit_range(-8000.0, 4000.0).unwrap();
    state.finish_height_fit().unwrap();
    let new = texels(state.globe.raster_map(id).unwrap());
    let range = |state: &AppState| {
        let record = state.doc.project.raster(id).unwrap();
        let map = state.globe.raster_map(id).unwrap().elevation();
        ((record.value_min, record.value_max), (map.min, map.max))
    };
    assert_eq!(range(&state), ((-8000.0, 4000.0), (-8000.0, 4000.0)));
    assert!(new != old);

    state.undo();
    assert_eq!(range(&state), ((-6000.0, 6000.0), (-6000.0, 6000.0)));
    assert!(texels(state.globe.raster_map(id).unwrap()) == old);
    state.redo();
    assert_eq!(range(&state), ((-8000.0, 4000.0), (-8000.0, 4000.0)));
    assert!(texels(state.globe.raster_map(id).unwrap()) == new);
    // The step before the import is the new layer.
    state.undo();
    state.undo();
    assert!(state.doc.project.rasters().is_empty());
}

#[test]
fn cancel_puts_back_the_old_heightmap_and_keeps_the_steps() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = file_state(&dir);
    let id = state.add_height();
    for (name, sea) in [("cancel-a.png", 3000), ("cancel-b.png", 9000)] {
        let path = save_png(name, WIDTH, HEIGHT, ocean_levels(sea));
        state.run_action(Action::ImportHeightmap(path));
        state.finish_height_fit().unwrap();
    }
    state.undo();
    let old = texels(state.globe.raster_map(id).unwrap());
    assert!(state.can_undo() && state.can_redo());
    let saves = state.session.as_ref().unwrap().saves();

    let path = write_png("cancel-c.png", WIDTH, HEIGHT);
    state.run_action(Action::ImportHeightmap(path));
    assert!(texels(state.globe.raster_map(id).unwrap()) != old);
    state.cancel_height_fit();
    assert!(state.height_fit.is_none() && !state.globe.busy());
    assert!(texels(state.globe.raster_map(id).unwrap()) == old);
    assert!(state.can_undo() && state.can_redo());
    assert_eq!(state.session.as_ref().unwrap().saves(), saves);
    assert!(!state.globe.map.has_changes());
    state.redo();
    assert!(texels(state.globe.raster_map(id).unwrap()) != old);
}

/// Opens the form of a new height layer with the file, and Adjust
/// heightmap on it.
fn new_layer_fit(state: &mut AppState, path: std::path::PathBuf) {
    state.form_face_size = Some(64);
    state.import_new_height = true;
    state.run_action(Action::ImportHeightmap(path));
    let form = state.raster_form.take().expect("the form");
    state.start_form_fit(form, true).unwrap();
}

/// The form of a new height layer with the file, with the range
/// -4000 m to 3000 m.
fn height_form(state: &mut AppState, path: std::path::PathBuf) -> RasterForm {
    state.form_face_size = Some(64);
    state.import_new_height = true;
    state.run_action(Action::ImportHeightmap(path));
    let mut form = state.raster_form.take().expect("the form");
    assert!(form.fits());
    (form.min, form.max) = ("-4000".into(), "3000".into());
    form
}

#[test]
fn add_on_a_height_layer_from_an_image_applies_the_first_guess() {
    let dir = tempfile::tempdir().unwrap();
    let path = write_png("add-fit.png", WIDTH, HEIGHT);
    // The levels of Done on the first guess.
    let mut adjusted = file_state(&dir);
    let form = height_form(&mut adjusted, path.clone());
    let fitted = adjusted.start_form_fit(form, true).unwrap();
    adjusted.finish_height_fit().unwrap();
    let want = texels(adjusted.globe.raster_map(fitted).unwrap());

    let dir = tempfile::tempdir().unwrap();
    let mut state = file_state(&dir);
    let first = state.add_height();
    let old = texels(state.globe.raster_map(first).unwrap());
    let form = height_form(&mut state, path);
    let id = state.start_form_fit(form, false).unwrap();
    assert!(state.height_fit.is_none() && state.fit_pending().is_none());
    assert!(state.globe.fitting().is_none() && !state.globe.busy());
    assert!(!vale_app::ui::pad::height_fit::shown(&state));
    assert!(state.fit_form.is_none() && state.raster_form.is_none());
    let raster = state.doc.project.raster(id).unwrap();
    assert_eq!((raster.value_min, raster.value_max), (-4000.0, 3000.0));
    assert_eq!(texels(state.globe.raster_map(id).unwrap()), want);
    // The layer and its levels are one undo step.
    state.undo();
    assert_eq!(state.doc.project.rasters().len(), 1);
    assert_eq!(texels(state.globe.raster_map(first).unwrap()), old);
    state.redo();
    assert_eq!(state.doc.project.rasters().len(), 2);
    assert_eq!(texels(state.globe.raster_map(id).unwrap()), want);
}

#[test]
fn cancel_removes_a_new_layer() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = file_state(&dir);
    let id = state.add_height();
    let undo = state.can_undo();
    let path = write_png("new-layer.png", WIDTH, HEIGHT);
    new_layer_fit(&mut state, path);
    let fit = state.height_fit.clone().unwrap();
    assert!(fit.new_layer && fit.raster != id);
    let layer = state.doc.project.raster_layer(fit.raster).unwrap();
    assert_eq!(layer.name, "new-layer");
    assert_eq!(state.doc.project.rasters().len(), 2);
    state.cancel_height_fit();
    assert_eq!(state.doc.project.rasters().len(), 1);
    assert!(state.globe.raster_map(fit.raster).is_none());
    state.save_waiting().unwrap();
    assert_eq!(state.can_undo(), undo);
    assert!(!state.can_redo());
    state.undo();
    assert!(state.doc.project.rasters().is_empty());
}

#[test]
fn a_save_that_leaves_the_world_cancels_the_fit() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = file_state(&dir);
    state.add_height();
    let path = write_png("leave.png", WIDTH, HEIGHT);
    new_layer_fit(&mut state, path);
    assert!(state.height_fit.is_some());
    assert!(state.save_now());
    assert!(state.height_fit.is_none());
    assert!(state.globe.fitting().is_none());
    assert_eq!(state.doc.project.rasters().len(), 1);
}

#[test]
#[ignore = "gpu"]
fn the_preview_of_the_fit_draws_the_picture_of_done() {
    let _gpu = one_gpu_test();
    let path = write_png("fit-preview.png", WIDTH, HEIGHT);
    let mut h = gpu_harness();
    h.state_mut().run_action(Action::ImportHeightmap(path));
    h.state_mut().globe.wait_import();
    h.state_mut().poll_import();
    h.state_mut().set_fit_input(FitInput {
        black: 8000,
        sea: 20000,
        white: 52000,
        black_m: -3000.0,
        white_m: 5000.0,
    });
    // The preview has the default bands. The layer keeps its own, which
    // are the default bands in the default range.
    h.state_mut().globe.preview.graticule = false;
    h.run_steps(4);
    assert!(h.state().globe.fitting().is_some());
    let preview = canvas_image(&mut h);
    h.state_mut().finish_height_fit().unwrap();
    settle(&mut h);
    let done = canvas_image(&mut h);
    assert_eq!(preview.dimensions(), done.dimensions());
    // The window of the fit covers the top left of the preview.
    let (top, left) = (preview.height() * 6 / 10, preview.width() * 6 / 10);
    let diffs: Vec<u8> = (preview.enumerate_pixels().zip(done.pixels()))
        .filter(|((x, y, _), _)| *y >= top || *x >= left)
        .map(|((_, _, a), b)| (a, b))
        .map(|(a, b)| (0..3).map(|i| a.0[i].abs_diff(b.0[i])).max().unwrap())
        .collect();
    let far = diffs.iter().filter(|&&d| d > 3).count();
    let worst = diffs.iter().max().unwrap();
    assert!(
        far * 1000 <= diffs.len(),
        "{far} of {} differ, by {worst}",
        diffs.len()
    );
    // The globe shows the relief, not a plain color.
    let distinct = preview
        .pixels()
        .map(|p| p.0)
        .collect::<std::collections::HashSet<_>>();
    assert!(distinct.len() > 50, "{}", distinct.len());
}

/// A harness of the app with a project file. The app runs as with a
/// window: the reads run on threads, and each frame takes a part.
fn app_harness(state: AppState, size: (f32, f32)) -> Harness<'static, AppState> {
    let mut h = Harness::builder()
        .with_size(egui::vec2(size.0, size.1))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.state_mut().headless = false;
    h.run_steps(2);
    h
}

/// Runs frames, with the save of the app after each, until `done`, for
/// `LIMIT` at most. Returns `done`.
fn run_until(h: &mut Harness<'static, AppState>, done: impl Fn(&AppState) -> bool) -> bool {
    let start = Instant::now();
    while !done(h.state()) {
        if start.elapsed() > LIMIT {
            return false;
        }
        h.step();
        h.state_mut().save_tick(false, Instant::now());
        std::thread::sleep(Duration::from_millis(2));
    }
    true
}

/// A tap of a finger on the pad control `name`.
fn pad_tap(h: &mut Harness<'static, AppState>, name: &str) {
    let controls = &h.state().pad.controls;
    let rect = controls.iter().find(|c| c.name == name).map(|c| c.rect);
    let pos = rect
        .unwrap_or_else(|| panic!("no control `{name}`"))
        .center();
    for phase in [egui::TouchPhase::Start, egui::TouchPhase::End] {
        h.event(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(1),
            phase,
            pos,
            force: None,
        });
        h.event(egui::Event::PointerMoved(pos));
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: phase == egui::TouchPhase::Start,
            modifiers: egui::Modifiers::NONE,
        });
        if phase == egui::TouchPhase::End {
            h.event(egui::Event::PointerGone);
        }
        h.step();
    }
    h.run_steps(2);
}

/// A tap on the control `name` of the form of a new height layer, in a
/// tall window so the control shows with no scroll.
fn tap_form(h: &mut Harness<'static, AppState>, name: &str) {
    if h.state().layout == Layout::Pad {
        pad_tap(h, name);
        return;
    }
    // The modal of the plain layout takes clicks after it fades in.
    h.run_steps(10);
    let pos = h.get_by_label(name).rect().center();
    button(h, pos, true);
    h.step();
    button(h, pos, false);
    h.run_steps(3);
}

#[test]
fn adjust_heightmap_on_the_form_opens_the_fit_in_the_app() {
    for layout in [Layout::Pad, Layout::Desktop, Layout::Plain] {
        for painted in [false, true] {
            let what = format!("{layout:?}, painted: {painted}");
            let dir = tempfile::tempdir().unwrap();
            let mut state = file_state(&dir);
            state.set_layout(layout);
            if painted {
                let id = state.add_height();
                state
                    .globe
                    .map
                    .set(0, 3, 3, Elevation::default().level(300.0));
                state.select(Some(LayerRef::Raster(id)));
            }
            let mut h = app_harness(state, (1194.0, 1800.0));
            h.state_mut().form_face_size = Some(FACE_SIZE);
            h.state_mut().import_new_height = true;
            let path = write_png(&format!("app-adjust-{painted}.png"), WIDTH, HEIGHT);
            h.state_mut().run_action(Action::ImportHeightmap(path));
            let read = |s: &AppState| s.raster_form.as_ref().is_some_and(|f| f.spec().is_some());
            assert!(run_until(&mut h, read), "{what}: the form read the image");
            h.run_steps(2);
            assert!(h.state().raster_form.as_ref().unwrap().fits(), "{what}");
            tap_form(&mut h, vale_app::ui::raster_form::ADJUST);
            assert!(h.state().raster_form.is_none(), "{what}");
            let fit = |s: &AppState| s.height_fit.is_some();
            assert!(run_until(&mut h, fit), "{what}: the fit opened");
            let layer = h.state().height_fit.as_ref().unwrap().raster;
            assert_eq!(h.state().globe.fitting(), Some(layer), "{what}");
            assert_eq!(
                h.state().doc.project.rasters().len(),
                1 + usize::from(painted)
            );
            h.run_steps(2);
            let done = vale_app::ui::pad::height_fit::DONE;
            assert!(h.query_by_label(done).is_some(), "{what}");
        }
    }
}

#[test]
fn add_on_the_form_imports_the_heightmap_with_no_fit_in_the_app() {
    for layout in [Layout::Pad, Layout::Desktop, Layout::Plain] {
        let what = format!("{layout:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut state = file_state(&dir);
        state.set_layout(layout);
        let mut h = app_harness(state, (1194.0, 1800.0));
        h.state_mut().form_face_size = Some(FACE_SIZE);
        h.state_mut().import_new_height = true;
        let path = write_png(&format!("app-add-{layout:?}.png"), WIDTH, HEIGHT);
        h.state_mut().run_action(Action::ImportHeightmap(path));
        let read = |s: &AppState| s.raster_form.as_ref().is_some_and(|f| f.spec().is_some());
        assert!(run_until(&mut h, read), "{what}: the form read the image");
        h.run_steps(2);
        assert!(h.state().raster_form.as_ref().unwrap().fits(), "{what}");
        tap_form(&mut h, vale_app::ui::raster_form::ADD);
        assert!(h.state().raster_form.is_none(), "{what}");
        let ended = |s: &AppState| !s.globe.importing() && s.globe.fitting().is_none();
        assert!(run_until(&mut h, ended), "{what}: the import ended");
        h.run_steps(2);
        let state = h.state();
        assert!(state.height_fit.is_none() && state.fit_pending().is_none());
        let id = state.doc.project.rasters()[0].id;
        assert_eq!(state.pad.layer, Some(LayerRef::Raster(id)), "{what}");
        assert_eq!(state.selected_raster(), Some(id), "{what}");
        let done = vale_app::ui::pad::height_fit::DONE;
        assert!(h.query_by_label(done).is_none(), "{what}");
    }
}

#[test]
fn adjust_heightmap_is_off_while_another_fit_is_open() {
    use vale_app::ui::raster_form::{self, FIT_OPEN, RasterForm};
    let dir = tempfile::tempdir().unwrap();
    let mut state = file_state(&dir);
    state.set_layout(Layout::Pad);
    state.add_height();
    state.run_action(Action::ImportHeightmap(write_png(
        "open-fit.png",
        WIDTH,
        HEIGHT,
    )));
    assert!(state.height_fit.is_some());
    let mut h = app_harness(state, (1194.0, 1800.0));
    let state = h.state_mut();
    state.form_face_size = Some(FACE_SIZE);
    let mut form = RasterForm::open(state);
    form.set_preset(raster_form::HEIGHT, state);
    state.raster_form = Some(form);
    let path = write_png("second-fit.png", WIDTH, HEIGHT);
    h.state_mut().run_action(Action::RasterImage(path));
    let read = |s: &AppState| s.raster_form.as_ref().is_some_and(|f| f.fits());
    assert!(run_until(&mut h, read));
    h.run_steps(3);
    assert!(h.query_by_label(FIT_OPEN).is_some());
    let form = h.state_mut().raster_form.take().unwrap();
    assert!(h.state_mut().start_form_fit(form, true).is_err());
}

#[test]
fn the_preview_has_the_default_bands_and_the_layer_keeps_its_own() {
    use vale_app::globe::level_fit::preview_bands;
    let mut state = state();
    let id = state.add_height();
    state.globe.map.bands.add(55.0).unwrap();
    let own = state.globe.map.bands.clone();
    for done in [false, true] {
        let path = write_png(&format!("bands-{done}.png"), WIDTH, HEIGHT);
        state.run_action(Action::ImportHeightmap(path));
        let range = state.height_fit.as_ref().unwrap().fit.range;
        assert_eq!(state.globe.map.bands, preview_bands(range));
        // The preview follows the range.
        state.set_fit_range(-3000.0, 2000.0).unwrap();
        let range = Elevation::new(-3000.0, 2000.0).unwrap();
        assert_eq!(state.globe.map.bands, preview_bands(range));
        assert_ne!(state.globe.map.bands, own);
        match done {
            false => {
                state.cancel_height_fit();
                assert_eq!(state.globe.raster_map(id).unwrap().bands, own);
            }
            true => {
                state.finish_height_fit().unwrap();
                let kept = own.with_range_kept(-3000.0, 2000.0).unwrap();
                assert_eq!(state.globe.raster_map(id).unwrap().bands, kept);
            }
        }
    }
}

/// Prints the time of each frame while a large image comes into a layer of
/// face size 8192 in a project file, as in the app. With `VALE_TRACE_DIR`,
/// it also writes a trace.
#[test]
#[ignore = "gpu"]
fn manual_frame_times_of_a_large_import() {
    let _gpu = one_gpu_test();
    vale_app::trace::install();
    if let Some(dir) = std::env::var_os("VALE_TRACE_DIR") {
        vale_app::trace::start(Path::new(&dir)).unwrap();
    }
    let (width, height) = (8192, 4096);
    let path = test_path("large.png");
    if !path.exists() {
        save_png("large.png", width, height, hill_levels(width, height));
    }
    let dir = tempfile::tempdir().unwrap();
    let mut state = AppState::new(Document::empty()).unwrap();
    state.session = Some(Session::open(&dir.path().join("p.gpkg"), &mut state.doc).unwrap());
    state.globe.set_face_size(8192);
    state.add_height();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1440.0, 900.0), 1.0, setup);
    // The app has no wait, and its rivers come from a worker.
    h.state_mut().headless = false;
    h.state_mut().globe.set_rivers_sync(false);
    h.set_render_every_step(true);
    h.run_steps(3);
    let start = Instant::now();
    h.state_mut().run_action(Action::ImportHeightmap(path));
    let mut longest = Duration::ZERO;
    let mut done = None;
    for frame in 0.. {
        let t = Instant::now();
        h.step();
        let took = t.elapsed();
        longest = longest.max(took);
        let s = h.state();
        eprintln!(
            "frame {frame}: {:.0} ms, {:?}",
            took.as_secs_f64() * 1000.0,
            s.globe.import_fraction()
        );
        // The frames go on for a while after the import, for the rivers.
        if s.height_fit.is_some() && !s.globe.importing() {
            let at = *done.get_or_insert(frame);
            if frame > at + 300 {
                break;
            }
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "the import did not end"
        );
    }
    eprintln!(
        "total {:.1} s, longest frame {:.0} ms",
        start.elapsed().as_secs_f64(),
        longest.as_secs_f64() * 1000.0
    );
    vale_app::trace::stop();
}
