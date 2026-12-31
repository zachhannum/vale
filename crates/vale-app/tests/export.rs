use std::path::{Path, PathBuf};

use clap::Parser;
use tiff::decoder::{Decoder, DecodingResult};
use tiff::tags::Tag;
use vale_app::atlas_export::{CaptureJob, ExportStep, PdfExport};
use vale_app::cli::{Args, export_heightmap};
use vale_app::document::Document;
use vale_app::files::ExportEvent;
use vale_app::globe::export::{RasterExport, RasterFormat, ValueRange, data_values};
use vale_app::session::Session;
use vale_app::ui::export_form::{self, ExportForm};
use vale_app::ui::panels::EXPORT_LAYER;
use vale_app::ui::raster_export_form::{self, LayerExportSettings, RasterExportForm};
use vale_app::ui::{Action, AppState, ExportFormat, ExportSpec, LayerRef, Workspace, draw};
use vale_store::PageId;
use vale_terrain::math::lonlat_to_dir;
use vale_terrain::{EquirectGrid, Heightmap, Limits, LonLatBounds, Mode, Stamp};

const FACE_SIZE: usize = 64;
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
        shape: Default::default(),
        profile: None,
        limits: Limits::default(),
    });
    assert!(map.end_stroke());
}

/// The levels of the equirectangular image of a heightmap, row by row.
fn equirect(map: &Heightmap) -> Vec<u16> {
    let grid = EquirectGrid::for_face_size(map.face_size());
    let mut levels = vec![0; grid.width() * grid.height()];
    for (row, out) in levels.chunks_mut(grid.width()).enumerate() {
        map.equirect_row(&grid, row, out);
    }
    levels
}

/// The size and the levels of a TIFF file.
fn read_tiff(path: &Path) -> ((u32, u32), Vec<u16>) {
    let mut decoder = Decoder::new(std::fs::File::open(path).unwrap()).unwrap();
    let size = decoder.dimensions().unwrap();
    match decoder.read_image().unwrap() {
        DecodingResult::U16(levels) => (size, levels),
        _ => panic!("the samples of {} are not 16-bit", path.display()),
    }
}

/// Makes a project file of a world with this radius. With `painted`, the
/// world has a heightmap with three painted places.
fn project(path: &Path, radius_km: f64, painted: bool) {
    let mut doc = Document::sample();
    doc.set_radius_km(radius_km);
    let mut session = Session::open(path, &mut doc).unwrap();
    if painted {
        let mut map = Heightmap::new(FACE_SIZE, BASE);
        paint(&mut map, 45.0, 35.3, 0.4);
        paint(&mut map, -100.0, 5.0, 0.2);
        paint(&mut map, 0.0, 90.0, 0.3);
        let (name, unit) = ("Height".to_string(), "m".to_string());
        let project = &mut doc.project;
        let id = project.add_raster(name, FACE_SIZE as u32, unit, -6000.0, 6000.0);
        session.flush(project, &mut [(id, &mut map)]).unwrap();
    }
}

fn args(project: &Path, out: &Path) -> Args {
    let (project, out) = (project.to_str().unwrap(), out.to_str().unwrap());
    let list = ["vale-app", "--project", project, "--export-heightmap", out];
    Args::try_parse_from(list).unwrap()
}

#[test]
#[ignore = "gpu"]
fn the_command_line_exports_the_atlas_and_one_page() {
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("w.gpkg"), dir.path().join("atlas.pdf"));
    project(&file, 6371.0, false);
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_vale-app"))
        .args(["--project", file.to_str().unwrap(), "--export-atlas"])
        .arg(&out)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(std::fs::read(out).unwrap().starts_with(b"%PDF-"));

    let page = dir.path().join("page.png");
    let output = std::process::Command::new(env!("CARGO_BIN_EXE_vale-app"))
        .args(["--project", file.to_str().unwrap(), "--export-page", "1"])
        .arg(&page)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        std::fs::read(page)
            .unwrap()
            .starts_with(b"\x89PNG\r\n\x1a\n")
    );
}

/// A state with no window, with a small height layer that has a painted
/// place.
fn state() -> AppState {
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    state.globe.set_face_size(FACE_SIZE);
    state.add_height();
    paint(&mut state.globe.map, 20.0, 10.0, 0.4);
    state
}

#[test]
fn the_command_line_exports_the_heightmap_of_a_project() {
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("w.gpkg"), dir.path().join("out/w.tif"));
    project(&file, 3000.0, true);

    let done = export_heightmap(&args(&file, &out)).unwrap().unwrap();
    assert_eq!((done.name.as_str(), &done.path), ("w.tif", &out));
    assert_eq!((done.width, done.height), (4 * FACE_SIZE, 2 * FACE_SIZE));

    let mut doc = Document::sample();
    let session = Session::open(&file, &mut doc).unwrap();
    let (_, map) = session.load_maps().unwrap().remove(0);
    let expected = equirect(&map);
    let (size, levels) = read_tiff(&out);
    assert_eq!(size, (4 * FACE_SIZE as u32, 2 * FACE_SIZE as u32));
    assert!(levels == expected, "the levels differ");
    assert!(levels.iter().any(|&level| level > BASE + 5000));
    assert!(levels.contains(&BASE));

    let mut decoder = Decoder::new(std::fs::File::open(&out).unwrap()).unwrap();
    let metadata = decoder.get_tag_ascii_string(Tag::Unknown(42112)).unwrap();
    assert!(
        metadata.contains("role=\"offset\">-6000</Item>"),
        "{metadata}"
    );
    let tiepoint = decoder.get_tag_f64_vec(Tag::ModelTiepointTag).unwrap();
    assert_eq!(tiepoint, [0.0, 0.0, 0.0, -180.0, 90.0, 0.0]);
    let doubles = decoder.get_tag_f64_vec(Tag::GeoDoubleParamsTag).unwrap();
    assert_eq!(doubles, [3_000_000.0, 3_000_000.0, 0.0]);

    // A run with no flag exports nothing.
    let none = Args::try_parse_from(["vale-app"]).unwrap();
    assert_eq!(export_heightmap(&none).unwrap(), None);
}

#[test]
fn the_command_line_fails_for_a_project_file_that_does_not_exist() {
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("none.gpkg"), dir.path().join("w.tif"));
    let error = export_heightmap(&args(&file, &out)).unwrap_err();
    assert!(error.to_string().ends_with("does not exist"), "{error}");
    assert!(!file.exists() && !out.exists());
}

#[test]
fn the_command_line_exports_the_first_height_layer() {
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("w.gpkg"), dir.path().join("w.tif"));
    let mut doc = Document::sample();
    let mut session = Session::open(&file, &mut doc).unwrap();
    let project = &mut doc.project;
    let size = FACE_SIZE as u32;
    let (name, unit) = ("Rain".to_string(), "mm".to_string());
    let rain = project.add_raster(name, size, unit, 0.0, 4000.0);
    let (name, unit) = ("Height".to_string(), "m".to_string());
    let height = project.add_raster(name, size, unit, -6000.0, 6000.0);
    let (mut wet, mut ground) = (
        Heightmap::new(FACE_SIZE, 0),
        Heightmap::new(FACE_SIZE, BASE),
    );
    wet.bands = vale_terrain::Bands::with_range(0.0, 4000.0, false).unwrap();
    paint(&mut wet, 45.0, 35.3, 0.4);
    paint(&mut ground, -100.0, 5.0, 0.2);
    let mut maps = [(rain, &mut wet), (height, &mut ground)];
    session.flush(project, &mut maps).unwrap();
    drop(session);

    export_heightmap(&args(&file, &out)).unwrap().unwrap();
    assert!(read_tiff(&out).1 == equirect(&ground), "the levels differ");
    assert!(equirect(&ground) != equirect(&wet));
}

#[test]
fn the_command_line_fails_for_a_world_with_no_height_layer() {
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("w.gpkg"), dir.path().join("w.tif"));
    project(&file, 6371.0, false);
    let error = export_heightmap(&args(&file, &out)).unwrap_err();
    let text = format!("the world of {} has no height layer", file.display());
    assert!(error.to_string().starts_with(&text), "{error}");
    assert!(!out.exists());
}

#[test]
fn the_worker_exports_the_heightmap_and_gives_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("Terra.tif");
    let mut state = state();
    state.headless = false;
    assert!(state.can_export());
    assert_eq!(state.globe.export_progress(), None);

    state.run_action(Action::ExportHeightmap(out.clone()));
    assert!(state.globe.exporting() && !state.can_export());
    // An export does not stop the brush or the save.
    assert!(!state.globe.busy());
    let progress = state.globe.export_progress().unwrap();
    assert!(progress.starts_with("Exporting Terra.tif: "), "{progress}");
    assert!(progress.ends_with('%'), "{progress}");
    // The globe asks for frames until the export ends.
    assert!(state.globe.advance(std::time::Instant::now()) || !state.globe.exporting());

    // A second export fails, and the first continues.
    let world = state.doc.project.world.clone();
    let second = dir.path().join("second.tif");
    assert!(!state.globe.start_export(second.clone(), &world, None));
    state.poll_export();
    let note = state.export_note.take().unwrap();
    assert!(note.warning);
    assert_eq!(
        note.text,
        "Cannot export second.tif: Terra.tif is still exporting"
    );

    state.globe.wait_export();
    assert!(!state.globe.exporting());
    state.poll_export();
    let note = state.export_note.clone().unwrap();
    assert_eq!(note.text, "Exported Terra.tif (256 × 128)");
    assert!(!note.warning);
    assert_eq!(state.status, note.text);
    assert!(state.share.is_empty());
    assert!(state.can_export() && !second.exists());
    let (size, levels) = read_tiff(&out);
    assert_eq!(size, (256, 128));
    assert!(levels == equirect(&state.globe.map), "the levels differ");

    // The iOS host gets the path of the file.
    state.share_exports = true;
    state.headless = true;
    state.run_action(Action::ExportHeightmap(out.clone()));
    assert_eq!(state.share, [out]);
}

#[test]
fn the_geotiff_has_the_offset_and_the_scale_of_the_range_of_the_layer() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("Range.tif");
    let mut state = state();
    let id = state.selected_raster().unwrap();
    let range = vale_terrain::Elevation::new(-11000.0, 9000.0).unwrap();
    let keep = vale_terrain::RangeMode::Keep;
    assert_eq!(state.set_raster_range(id, range, keep), Ok(true));
    state.run_action(Action::ExportHeightmap(out.clone()));
    state.globe.wait_export();
    let (_, levels) = read_tiff(&out);
    assert!(levels == equirect(&state.globe.map), "the levels differ");
    let mut decoder = Decoder::new(std::fs::File::open(&out).unwrap()).unwrap();
    let metadata = decoder.get_tag_ascii_string(Tag::Unknown(42112)).unwrap();
    assert!(
        metadata.contains("role=\"offset\">-11000</Item>"),
        "{metadata}"
    );
    let scale = 20000.0 / 65535.0;
    assert!(
        metadata.contains(&format!("role=\"scale\">{scale}</Item>")),
        "{metadata}"
    );
}

#[test]
fn an_export_to_a_path_that_cannot_be_written_gives_a_warning() {
    let dir = tempfile::tempdir().unwrap();
    let blocker = dir.path().join("file");
    std::fs::write(&blocker, "x").unwrap();
    let mut state = state();
    state.share_exports = true;
    state.run_action(Action::ExportHeightmap(blocker.join("w.tif")));
    let note = state.export_note.clone().unwrap();
    assert!(note.warning);
    assert!(note.text.starts_with("cannot write "), "{}", note.text);
    assert_eq!(state.status, note.text);
    assert!(state.share.is_empty());
    assert!(!state.globe.exporting() && state.can_export());
}

#[test]
fn a_world_with_no_raster_layer_cannot_export() {
    let mut state = AppState::new(Document::sample()).unwrap();
    state.globe.set_face_size(FACE_SIZE);
    assert!(!state.has_raster() && !state.can_export());
    // A stroke with no raster layer makes none.
    paint(&mut state.globe.map, 20.0, 10.0, 0.4);
    assert!(!state.has_raster() && !state.can_export());
    let height = state.add_height();
    assert!(state.can_export());
    // The export is that of the selected raster layer.
    state.select(None);
    assert!(!state.can_export());
    state.select(Some(LayerRef::Raster(height)));
    assert!(state.can_export());
}

#[test]
fn a_stroke_after_the_start_of_an_export_does_not_change_the_file() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("w.tif");
    let mut state = state();
    let before = equirect(&state.globe.map);
    let world = state.doc.project.world.clone();
    assert!(state.globe.start_export(out.clone(), &world, None));
    paint(&mut state.globe.map, 20.0, 10.0, 0.6);
    paint(&mut state.globe.map, -120.0, -40.0, 0.5);
    state.globe.wait_export();
    assert!(matches!(state.globe.take_export_result(), Some(Ok(_))));
    assert!(equirect(&state.globe.map) != before);
    assert!(read_tiff(&out).1 == before, "the file has the later stroke");
}

#[test]
fn the_export_file_has_the_name_of_the_world() {
    let mut state = AppState::new(Document::sample()).unwrap();
    let mut name = |text: &str| -> String {
        state.doc.project.world.name = text.to_string();
        state.export_name("tif")
    };
    assert_eq!(name("Terra Nova"), "Terra Nova.tif");
    assert_eq!(name(" a/b:c "), "a_b_c.tif");
    assert_eq!(name(""), "raster.tif");
    let dir: PathBuf = vale_app::files::export_dir();
    assert!(dir.ends_with("vale-export"));
}

#[test]
fn the_export_of_pages_keeps_the_name_of_the_world() {
    let mut state = AppState::new(Document::sample()).unwrap();
    let mut stem = |text: &str| -> String {
        state.doc.project.world.name = text.to_string();
        state.export_stem()
    };
    assert_eq!(stem("Earth (sample)"), "Earth (sample)");
    assert_eq!(stem("a/b:c"), "a_b_c");
    assert_eq!(stem(" Terra\\Nova? "), "Terra_Nova_");
    assert_eq!(stem(""), "atlas");
}

#[test]
fn the_end_of_the_hand_off_to_the_files_app_sets_the_note() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("Terra.tif");
    let mut state = state();
    state.share_exports = true;
    let export = |state: &mut AppState| -> Vec<PathBuf> {
        state.run_action(Action::ExportHeightmap(out.clone()));
        assert_eq!(
            state.export_note.as_ref().unwrap().text,
            "Exported Terra.tif (256 × 128)"
        );
        std::mem::take(&mut state.share)
    };

    let paths = export(&mut state);
    state.end_share(ExportEvent::Saved, &paths);
    let note = state.export_note.clone().unwrap();
    assert_eq!(note.text, "Saved Terra.tif to Files");
    assert!(!note.warning);
    assert_eq!(state.status, note.text);

    // A cancelled hand-off leaves no file and no text.
    let paths = export(&mut state);
    assert!(paths[0].is_file());
    state.end_share(ExportEvent::Cancelled, &paths);
    assert!(!paths[0].exists());
    assert_eq!(state.export_note, None);
    assert_eq!(state.status, "");
    assert!(state.can_export());
}

/// Runs the steps of the background until no export can go on there.
fn background(state: &mut AppState) {
    let end = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while state.export_in_background() {
        assert!(std::time::Instant::now() < end, "the export did not end");
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
}

#[test]
fn an_export_of_pages_ends_in_the_background_and_goes_to_the_share_sheet() {
    for format in [ExportFormat::Pdf, ExportFormat::Png] {
        let dir = tempfile::tempdir().unwrap();
        let mut state = AppState::new(Document::sample()).unwrap();
        state.share_exports = true;
        vale_app::ui::atlas::add_page(&mut state);
        let mut form = ExportForm::new(&state);
        form.format = format;
        let spec = form.spec();
        let (path, count) = match spec.is_folder() {
            true => (dir.path().to_path_buf(), 2),
            false => (dir.path().join(spec.file_name()), 1),
        };
        state.run_action(Action::ExportPages(spec, path));
        assert!(state.atlas_export.is_some() && state.share.is_empty());
        background(&mut state);
        assert!(state.atlas_export.is_none(), "{format:?}");
        assert_eq!(state.share.len(), count, "{format:?}");
        assert!(state.share.iter().all(|path| path.is_file()), "{format:?}");
    }
}

#[test]
fn a_page_that_needs_the_gpu_waits_for_the_foreground() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, _) = thumbs_without_gpu();
    let state = h.state_mut();
    state.headless = false;
    state.run_action(Action::ExportAtlas(dir.path().join("atlas.pdf")));
    for _ in 0..3 {
        background(state);
        assert!(state.atlas_export.as_ref().unwrap().needs_gpu());
    }
}

#[test]
fn each_raster_format_ends_in_the_background_and_goes_to_the_share_sheet() {
    use RasterFormat::*;
    for format in [GeoTiff16, GeoTiff32, Png16, Png8, Raw16] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("Terra");
        let mut state = state();
        state.headless = false;
        state.share_exports = true;
        let id = state.doc.project.rasters()[0].id;
        let export = RasterExport {
            format,
            ..state.raster_export(id)
        };
        let name = "Terra".to_string();
        let spec = vale_app::ui::RasterExportSpec { id, export, name };
        state.run_action(Action::ExportRaster(spec, path.clone()));
        background(&mut state);
        state.poll_export();
        assert_eq!(state.share, std::slice::from_ref(&path), "{format:?}");
        assert!(path.is_file(), "{format:?}");
    }
}

fn desktop(mut state: AppState) -> egui_kittest::Harness<'static, AppState> {
    state.workspace = Workspace::Globe;
    let mut h = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1280.0, 800.0))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(2);
    h
}

#[test]
fn the_tool_bar_has_a_button_that_opens_the_layer_export_form() {
    use egui_kittest::kittest::{NodeT, Queryable};
    for file_buttons in [true, false] {
        let mut state = state();
        state.file_buttons = file_buttons;
        let mut h = desktop(state);
        let button = h.get_by_label(EXPORT_LAYER);
        assert!(!button.accesskit_node().is_disabled());
        // The button is after the import button.
        let import = h.get_by_label("Import heightmap…").rect();
        assert!(button.rect().left() > import.right());
        button.click();
        h.run_steps(2);
        let form = h.state().raster_export_form.as_ref();
        let id = h.state().selected_raster();
        assert_eq!(form.map(|f| f.id), id, "{file_buttons}");
        assert!(h.query_by_label(raster_export_form::PREVIEW).is_some());
        assert!(h.state().actions.is_empty());
    }
}

#[test]
fn the_modal_export_asks_for_the_file() {
    use egui_kittest::kittest::Queryable;
    let mut h = desktop(state());
    h.state_mut().doc.project.world.name = "Terra".to_string();
    let id = h.state().selected_raster().unwrap();
    h.state_mut().open_raster_export(id);
    h.run_steps(2);
    let png = raster_export_form::choice_name(raster_export_form::FORMAT, "PNG");
    h.get_by_label(&png).click();
    h.run_steps(2);
    let eight = raster_export_form::choice_name(raster_export_form::DEPTH, "8-bit");
    h.get_by_label(&eight).click();
    h.run_steps(2);
    h.get_by_label(raster_export_form::EXPORT).click();
    h.run_steps(2);
    let spec = match h.state().actions.as_slice() {
        [Action::ExportRasterDialog(spec)] => spec.clone(),
        actions => panic!("{actions:?}"),
    };
    assert_eq!(spec.id, id);
    assert_eq!(spec.name, "Terra Height.png");
    assert_eq!(spec.export.format, RasterFormat::Png8);
    // The form stays open while the host asks for the file.
    assert!(h.state().raster_export_form.is_some());
}

#[test]
fn the_export_of_a_spec_writes_the_file_with_its_options_and_closes_the_form() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = state();
    let id = state.selected_raster().unwrap();
    state.open_raster_export(id);
    let mut form = state.raster_export_form.take().unwrap();
    form.set_format(RasterFormat::Png8);
    form.set_width("40");
    let spec = form.spec();
    state.raster_export_form = Some(form);
    let out = dir.path().join(&spec.name);
    state.run_action(Action::ExportRaster(spec, out.clone()));
    let note = state.export_note.clone().unwrap();
    assert!(!note.warning, "{}", note.text);
    assert!(state.raster_export_form.is_none());
    let image = image::open(&out).unwrap();
    assert_eq!(image.color(), image::ColorType::L8);
    assert_eq!((image.width(), image.height()), (40, 20));

    // A failed export keeps the form open with the error.
    let form = RasterExportForm::open(&state, id).unwrap();
    let spec = form.spec();
    state.raster_export_form = Some(form);
    state.run_action(Action::ExportRaster(spec, dir.path().to_path_buf()));
    let error = state.raster_export_form.as_ref().unwrap().error.clone();
    assert!(error.is_some_and(|e| e.contains("cannot write")));
    assert!(state.export_note.as_ref().unwrap().warning);
}

#[test]
fn the_export_button_is_off_for_a_world_with_no_raster_layer() {
    use egui_kittest::kittest::{NodeT, Queryable};
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    let mut h = desktop(state);
    let button = h.get_by_label(EXPORT_LAYER);
    assert!(button.accesskit_node().is_disabled());
    button.click();
    h.run_steps(1);
    assert!(h.state().raster_export_form.is_none());
    assert!(
        !h.get_by_label("Import heightmap…")
            .accesskit_node()
            .is_disabled()
    );
}

#[test]
fn the_status_bar_shows_the_text_of_an_export() {
    use egui_kittest::kittest::Queryable;
    let dir = tempfile::tempdir().unwrap();
    let mut h = desktop(state());
    let out = dir.path().join("Terra.tif");
    h.state_mut().run_action(Action::ExportHeightmap(out));
    h.run_steps(2);
    assert!(h.query_by_label("Exported Terra.tif (256 × 128)").is_some());
}

#[test]
fn the_command_line_exports_the_heightmap_as_a_png() {
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("w.gpkg"), dir.path().join("out/w.png"));
    project(&file, 3000.0, true);

    let done = export_heightmap(&args(&file, &out)).unwrap().unwrap();
    assert_eq!((done.name.as_str(), &done.path), ("w.png", &out));

    let mut doc = Document::sample();
    let session = Session::open(&file, &mut doc).unwrap();
    let (_, map) = session.load_maps().unwrap().remove(0);
    let image = image::open(&out).unwrap().into_luma16();
    assert_eq!(
        image.dimensions(),
        (4 * FACE_SIZE as u32, 2 * FACE_SIZE as u32)
    );
    assert!(image.into_raw() == equirect(&map), "the levels differ");
}

#[test]
fn a_png_of_a_page_has_the_resolution_of_the_page() {
    let dir = tempfile::tempdir().unwrap();
    let doc = Document::sample();
    let mut page = doc.project.atlas.pages[0].clone();
    page.frames.clear();
    page.furniture.clear();
    (page.width_mm, page.height_mm) = (254.0, 127.0);
    let width = |dpi: u32| {
        let path = dir.path().join(format!("{dpi}.png"));
        let page = vale_store::PageRecord {
            dpi,
            ..page.clone()
        };
        vale_app::atlas_export::export_page(&doc, page, &path).unwrap();
        let bytes = std::fs::read(path).unwrap();
        u32::from_be_bytes(bytes[16..20].try_into().unwrap())
    };
    // 254 mm is 10 inches. The image can have one more pixel for a part of a pixel.
    assert!((720..=721).contains(&width(72)));
    assert!((1500..=1501).contains(&width(150)));
}

/// A state with no window, with three new pages of 100 × 50 mm at 72 dots
/// per inch and no frames after the pages of the sample. Gives the IDs of the new pages.
fn atlas_state() -> (AppState, Vec<PageId>) {
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    let mut pages = Vec::new();
    for _ in 0..3 {
        vale_app::ui::atlas::add_page(&mut state);
        vale_app::ui::atlas::edit_page(&mut state, |p| {
            p.width_mm = 100.0;
            p.height_mm = 50.0;
            p.dpi = 72;
            p.frames.clear();
        });
        pages.push(state.atlas.page);
    }
    (state, pages)
}

fn spec(state: &AppState, format: ExportFormat, pages: Vec<PageId>) -> ExportSpec {
    ExportSpec {
        name: "pages".to_string(),
        ..ExportSpec::new(state, format, pages)
    }
}

/// The page number of each page in the atlas.
fn numbers(state: &AppState, pages: &[PageId]) -> Vec<usize> {
    let atlas = &state.doc.project.atlas.pages;
    let number = |id: &PageId| atlas.iter().position(|p| p.id == *id).unwrap() + 1;
    pages.iter().map(number).collect()
}

#[test]
fn two_png_pages_have_the_resolution_of_each_page() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, pages) = atlas_state();
    for (page, dpi) in [(pages[0], 72), (pages[1], 144)] {
        state.atlas.page = page;
        vale_app::ui::atlas::edit_page(&mut state, |p| p.dpi = dpi);
    }
    let two = vec![pages[0], pages[1]];
    let spec = spec(&state, ExportFormat::Png, two.clone());
    state.run_action(Action::ExportPages(spec, dir.path().to_path_buf()));
    assert!(state.status.starts_with("Exported"), "{}", state.status);
    let numbers = numbers(&state, &two);
    let size =
        |n: usize| image::image_dimensions(dir.path().join(format!("pages-{n}.png"))).unwrap();
    // 100 × 50 mm is 283.5 × 141.7 points. The image can have one more pixel for a part of a pixel.
    let (low, high) = (size(numbers[0]), size(numbers[1]));
    assert!(
        (284..=285).contains(&low.0) && (142..=143).contains(&low.1),
        "{low:?}"
    );
    assert!(
        (567..=568).contains(&high.0) && (284..=285).contains(&high.1),
        "{high:?}"
    );
}

#[test]
fn a_png_with_transparent_paper_has_clear_corners() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, pages) = atlas_state();
    let mut corner = |transparent: bool| {
        let path = dir.path().join(format!("{transparent}.png"));
        let spec = ExportSpec {
            transparent,
            ..spec(&state, ExportFormat::Png, vec![pages[0]])
        };
        state.run_action(Action::ExportPages(spec, path.clone()));
        image::open(&path).unwrap().into_rgba8().get_pixel(0, 0)[3]
    };
    assert_eq!(corner(true), 0);
    assert_eq!(corner(false), 255);
}

#[test]
fn three_png_pages_go_to_one_file_each_with_the_page_number() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, pages) = atlas_state();
    let spec = spec(&state, ExportFormat::Png, pages.clone());
    state.run_action(Action::ExportPages(spec, dir.path().to_path_buf()));
    assert!(
        state.status.starts_with("Exported 3 pages"),
        "{}",
        state.status
    );
    let mut names: Vec<_> = std::fs::read_dir(dir.path())
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    let mut want: Vec<_> = (numbers(&state, &pages).iter())
        .map(|n| format!("pages-{n}.png"))
        .collect();
    want.sort();
    assert_eq!(names, want);
    for name in names {
        let bytes = std::fs::read(dir.path().join(name)).unwrap();
        assert!(bytes.starts_with(b"\x89PNG\r\n\x1a\n"));
    }
}

#[test]
fn the_files_app_gets_each_png_page_and_a_cancel_removes_them() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, pages) = atlas_state();
    state.share_exports = true;
    let spec = spec(&state, ExportFormat::Png, pages);
    state.run_action(Action::ExportPages(spec, dir.path().to_path_buf()));
    let paths = std::mem::take(&mut state.share);
    assert_eq!(paths.len(), 3);
    assert!(paths.iter().all(|p| p.is_file()));
    state.end_share(ExportEvent::Cancelled, &paths);
    assert!(paths.iter().all(|p| !p.exists()));
}

#[test]
fn several_pdf_pages_go_to_one_pdf() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, pages) = atlas_state();
    let path = dir.path().join("pages.pdf");
    let spec = spec(&state, ExportFormat::Pdf, pages);
    state.run_action(Action::ExportPages(spec, path.clone()));
    let bytes = std::fs::read(&path).unwrap();
    assert!(bytes.starts_with(b"%PDF-"));
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("/Count 3"), "{text}");
    assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 1);
}

/// A document whose atlas has one page of `width` × `height` mm at each
/// of `dpis`, with no frames.
fn details_doc(width: f64, height: f64, dpis: &[u32]) -> (Document, Vec<PageId>) {
    let mut doc = Document::sample();
    let mut base = doc.project.atlas.pages[0].clone();
    base.frames.clear();
    base.furniture.clear();
    (base.width_mm, base.height_mm) = (width, height);
    base.units = vale_store::PageUnits::Mm;
    let pages: Vec<_> = (dpis.iter().enumerate())
        .map(|(i, &dpi)| vale_store::PageRecord {
            id: PageId(100 + i as u32),
            dpi,
            ..base.clone()
        })
        .collect();
    let ids = pages.iter().map(|p| p.id).collect();
    doc.project.atlas.pages = pages;
    (doc, ids)
}

fn details_form(ids: Vec<PageId>, format: ExportFormat) -> ExportForm {
    let options = export_form::Options {
        format,
        transparent: false,
    };
    ExportForm::with_pages(ids, 0, options, "pages".to_string())
}

#[test]
fn the_details_of_an_a4_landscape_page_match_the_png() {
    let (doc, ids) = details_doc(297.0, 210.0, &[300]);
    let details = details_form(ids, ExportFormat::Pdf).details(&doc);
    assert_eq!(details.page_size, "A4 landscape (297 × 210 mm)");
    assert_eq!(details.resolution, "300 dpi");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("a4.png");
    let page = doc.project.atlas.pages[0].clone();
    vale_app::atlas_export::export_page(&doc, page, &path).unwrap();
    let (w, h) = image::image_dimensions(&path).unwrap();
    let group = |n: u32| vale_app::color_key::number_text(f64::from(n));
    assert_eq!(
        details.image_size,
        format!("{} × {} px", group(w), group(h))
    );
    assert_eq!(details.image_size, "3,508 × 2,481 px");
}

#[test]
fn pages_with_different_resolutions_give_mixed_details() {
    let (doc, ids) = details_doc(297.0, 210.0, &[150, 300]);
    let details = details_form(ids, ExportFormat::Pdf).details(&doc);
    assert_eq!(details.page_size, "A4 landscape (297 × 210 mm)");
    assert_eq!(details.resolution, export_form::MIXED);
    assert_eq!(details.image_size, export_form::MIXED);
}

#[test]
fn no_selected_page_gives_no_details() {
    let (doc, ids) = details_doc(100.0, 50.0, &[72, 72, 72]);
    let mut form = details_form(ids, ExportFormat::Png);
    let details = form.details(&doc);
    assert_eq!(details.page_size, "100 × 50 mm");
    form.select_run(0, 2, false);
    let details = form.details(&doc);
    for value in [details.page_size, details.resolution, details.image_size] {
        assert_eq!(value, export_form::NO_VALUE);
    }
}

#[test]
fn a_page_in_inches_shows_its_size_in_inches() {
    let (mut doc, ids) = details_doc(279.4, 215.9, &[300]);
    doc.project.atlas.pages[0].units = vale_store::PageUnits::In;
    let details = details_form(ids, ExportFormat::Png).details(&doc);
    assert_eq!(details.page_size, "Letter landscape (11 × 8.5 in)");
    assert_eq!(details.resolution, "300 dpi");
}

/// The page of the export form with no GPU, with one frame over a height
/// layer.
fn thumbs_without_gpu() -> (
    egui_kittest::Harness<'static, AppState>,
    vale_store::LayerId,
) {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.workspace = Workspace::Atlas;
    vale_app::ui::atlas::add_frame(&mut state).expect("a page takes a frame");
    state.globe.set_face_size(FACE_SIZE);
    let height = state.add_height();
    let layers = state.doc.project.layers();
    let layer = layers
        .iter()
        .find(|l| l.raster() == Some(height))
        .unwrap()
        .id;
    state.export_form = Some(ExportForm::new(&state));
    let h = egui_kittest::Harness::builder()
        .with_size(eframe::egui::vec2(1194.0, 834.0))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    (h, layer)
}

#[test]
fn without_a_gpu_a_page_with_a_raster_layer_gets_its_vector_layers_and_is_not_retried() {
    let (mut h, _) = thumbs_without_gpu();
    h.run_steps(6);
    let state = h.state();
    let page = state.doc.project.atlas.pages[0].clone();
    let generation = vale_app::ui::export_thumbs::generation(state);
    let image = state.export_thumbs.image(page.id).expect("a picture");
    assert_eq!(image.size[1], 158);
    assert!(state.export_thumbs.failed(generation, &page));
    assert!(!state.export_thumbs.busy());
    for _ in 0..4 {
        h.run_steps(1);
        assert!(!h.state().export_thumbs.busy(), "the job runs again");
    }
}

#[test]
fn without_a_gpu_a_page_with_vector_layers_only_gets_a_picture() {
    let (mut h, layer) = thumbs_without_gpu();
    let map = h.state().doc.project.atlas.pages[0].frames[0].map;
    assert!(h.state_mut().doc.set_shown(map, layer, false));
    h.state_mut().touch();
    h.run_steps(6);
    let state = h.state();
    let page = &state.doc.project.atlas.pages[0];
    let image = state.export_thumbs.image(page.id).expect("a picture");
    assert_eq!(image.size[1], 158);
}

/// Steps `export` until it asks for a capture.
fn step_to_capture(export: &mut PdfExport) {
    for _ in 0..100 {
        match export.step() {
            ExportStep::Capture(_) => return,
            ExportStep::More => {}
            ExportStep::Done(result) => panic!("the export ended: {:?}", result.err()),
        }
    }
    panic!("no capture");
}

/// Gives `export` a capture that egui dropped before the GPU drew it.
fn drop_capture(export: &mut PdfExport) {
    let (sender, receiver) = std::sync::mpsc::channel();
    drop(sender);
    export.set_capture_receiver(vec![Some(receiver)], Vec::new());
}

#[test]
fn a_dropped_capture_goes_to_the_gpu_again_and_a_picture_falls_back_to_the_vector_layers() {
    let (h, _) = thumbs_without_gpu();
    let doc = h.state().doc.clone();
    let page = doc.project.atlas.pages[0].clone();
    let mut export = PdfExport::images(doc, vec![page.clone()], 0.5).unwrap();
    step_to_capture(&mut export);
    for _ in 0..60 {
        drop_capture(&mut export);
        assert!(matches!(export.step(), ExportStep::Capture(_)));
    }
    assert!(!export.vector_only(page.id));
    // After the sixtieth time, the page has its vector layers only.
    drop_capture(&mut export);
    let mut done = false;
    for _ in 0..100 {
        match export.step() {
            ExportStep::More => {}
            ExportStep::Capture(_) => panic!("a page with the vector layers only has no capture"),
            ExportStep::Done(result) => {
                result.unwrap();
                done = true;
                break;
            }
        }
    }
    assert!(done && export.vector_only(page.id));
    let images = export.take_images();
    assert_eq!(images.len(), 1);
    assert_eq!(images[0].0, page.id);
}

#[test]
fn a_pdf_export_fails_when_egui_drops_each_capture() {
    let (h, _) = thumbs_without_gpu();
    let doc = h.state().doc.clone();
    let dir = tempfile::tempdir().unwrap();
    let pages = doc.project.atlas.pages.clone();
    let path = dir.path().join("atlas.pdf");
    let options = vale_app::atlas_export::ExportOptions::default();
    let mut export = PdfExport::new(doc, path, pages, options).unwrap();
    step_to_capture(&mut export);
    for _ in 0..61 {
        drop_capture(&mut export);
        if let ExportStep::Done(result) = export.step() {
            assert!(result.is_err());
            return;
        }
    }
    panic!("the export goes on");
}

#[test]
fn the_command_line_exports_the_heightmap_at_a_size_and_a_range() {
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("w.gpkg"), dir.path().join("w.tif"));
    project(&file, 3000.0, true);
    let (project, path) = (file.to_str().unwrap(), out.to_str().unwrap());
    let list = [
        "vale-app",
        "--project",
        project,
        "--export-heightmap",
        path,
        "--export-size",
        "100x30",
        "--export-values",
        "-2600,0",
    ];
    let done = export_heightmap(&Args::try_parse_from(list).unwrap())
        .unwrap()
        .unwrap();
    assert_eq!((done.width, done.height), (100, 30));
    let (size, levels) = read_tiff(&out);
    assert_eq!(size, (100, 30));
    // The places that are not painted have the base level.
    let base = -6000.0 + f64::from(BASE) / 65535.0 * 12000.0;
    let base = ((base + 2600.0) / 2600.0 * 65535.0).round() as u16;
    assert!(levels.contains(&base), "{base}");
    assert!(levels.iter().any(|&level| level > base + 1000));
    let mut decoder = Decoder::new(std::fs::File::open(&out).unwrap()).unwrap();
    let metadata = decoder.get_tag_ascii_string(Tag::Unknown(42112)).unwrap();
    assert!(
        metadata.contains("role=\"offset\">-2600</Item>"),
        "{metadata}"
    );
    let scale = 2600.0 / 65535.0;
    assert!(
        metadata.contains(&format!("role=\"scale\">{scale}</Item>")),
        "{metadata}"
    );

    let bad = |flag: &str, value: &str| {
        let list = ["vale-app", "--project", project, "--export-heightmap", path];
        let args = Args::try_parse_from(list.into_iter().chain([flag, value])).unwrap();
        export_heightmap(&args).unwrap_err().to_string()
    };
    assert!(bad("--export-size", "100").contains("not WxH"));
    assert!(bad("--export-size", "0x10").contains("from 1 to"));
    assert!(bad("--export-values", "8000,-10").contains("below the highest"));
}

#[test]
fn the_export_options_of_a_layer_set_the_size_and_the_range_of_the_png() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = state();
    let id = state.selected_raster().unwrap();
    let mut export = |name: &str, range| {
        let out = dir.path().join(name);
        let options = RasterExport {
            size: Some((40, 20)),
            range,
            ..RasterExport::default()
        };
        state
            .layer_exports
            .insert(id, LayerExportSettings::of(options));
        state.run_action(Action::ExportHeightmap(out.clone()));
        state.globe.wait_export();
        state.poll_export();
        let note = state.export_note.clone().unwrap();
        assert_eq!(note.text, format!("Exported {name} (40 × 20)"));
        let image = image::open(&out).unwrap().into_luma16();
        assert_eq!(image.dimensions(), (40, 20));
        image.pixels().map(|p| p.0[0]).collect::<Vec<u16>>()
    };
    let full = export("Full.png", ValueRange::Layer);
    let ranged = export("Range.png", ValueRange::Custom(-3000.0, 0.0));
    // A level of -6000 to 6000 m is 4 levels of -3000 to 0 m.
    let mut clamped = 0;
    for (&full, &ranged) in full.iter().zip(&ranged) {
        let value = -6000.0 + f64::from(full) / 65535.0 * 12000.0;
        let level = ((value + 3000.0) / 3000.0 * 65535.0).clamp(0.0, 65535.0);
        assert!((level - f64::from(ranged)).abs() <= 3.0, "{full} {ranged}");
        clamped += usize::from(ranged == 0 || ranged == 65535);
    }
    assert!(clamped < full.len());
}

/// The values of a TIFF file of 32-bit floats.
fn read_float_tiff(path: &Path) -> ((u32, u32), Vec<f32>) {
    let mut decoder = Decoder::new(std::fs::File::open(path).unwrap()).unwrap();
    let size = decoder.dimensions().unwrap();
    match decoder.read_image().unwrap() {
        DecodingResult::F32(values) => (size, values),
        _ => panic!("the samples of {} are not 32-bit floats", path.display()),
    }
}

/// The tiepoint and the GDAL metadata of a TIFF file.
fn tiff_tags(path: &Path) -> (Vec<f64>, String) {
    let mut decoder = Decoder::new(std::fs::File::open(path).unwrap()).unwrap();
    let tiepoint = decoder.get_tag_f64_vec(Tag::ModelTiepointTag).unwrap();
    let metadata = decoder.get_tag_ascii_string(Tag::Unknown(42112)).unwrap();
    (tiepoint, metadata)
}

/// Exports the selected layer of `state` to `out` with `options`.
fn export_with(state: &mut AppState, options: RasterExport, out: &Path) {
    let id = state.selected_raster().unwrap();
    state
        .layer_exports
        .insert(id, LayerExportSettings::of(options));
    state.run_action(Action::ExportHeightmap(out.to_path_buf()));
    state.globe.wait_export();
    state.poll_export();
    let note = state.export_note.clone().unwrap();
    assert!(!note.warning, "{}", note.text);
}

/// The value of a map level in -6000 to 6000 m.
fn value(level: u16) -> f64 {
    -6000.0 + f64::from(level) / 65535.0 * 12000.0
}

#[test]
fn a_region_geotiff_is_a_crop_of_the_world_geotiff_with_its_tiepoint() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = state();
    let (world, region) = (dir.path().join("world.tif"), dir.path().join("region.tif"));
    export_with(&mut state, RasterExport::default(), &world);
    let options = RasterExport {
        bounds: LonLatBounds::from_degrees(0.0, 90.0, -45.0, 45.0),
        ..RasterExport::default()
    };
    export_with(&mut state, options, &region);

    let ((width, _), full) = read_tiff(&world);
    let (size, crop) = read_tiff(&region);
    // A pixel is 360 / 256 degrees: the region is columns 128 to 191 and
    // rows 32 to 95 of the world.
    assert_eq!(size, (64, 64));
    for (j, row) in crop.chunks(64).enumerate() {
        let start = (32 + j) * width as usize + 128;
        for (i, &level) in row.iter().enumerate() {
            let expected = full[start + i];
            assert!(level.abs_diff(expected) <= 1, "{i} {j}: {level} {expected}");
        }
    }
    assert!(crop.iter().any(|&level| level > BASE + 5000));
    let (tiepoint, _) = tiff_tags(&region);
    assert_eq!(tiepoint, [0.0, 0.0, 0.0, 0.0, 45.0, 0.0]);
}

#[test]
fn a_float_geotiff_has_the_values_of_the_layer() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("float.tif");
    let mut state = state();
    let options = RasterExport {
        format: RasterFormat::GeoTiff32,
        ..RasterExport::default()
    };
    export_with(&mut state, options, &out);
    let (size, values) = read_float_tiff(&out);
    assert_eq!(size, (4 * FACE_SIZE as u32, 2 * FACE_SIZE as u32));
    let levels = equirect(&state.globe.map);
    for (&got, &level) in values.iter().zip(&levels) {
        assert!(
            (f64::from(got) - value(level)).abs() < 1e-3,
            "{got} {level}"
        );
    }
    assert!(values.iter().any(|&v| f64::from(v) > value(BASE) + 1000.0));
    let (_, metadata) = tiff_tags(&out);
    assert!(!metadata.contains("role=\"offset\""), "{metadata}");
}

#[test]
fn an_8_bit_png_and_a_raw_file_have_the_levels_of_the_range() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = state();
    let levels = equirect(&state.globe.map);
    let range = (-3000.0, 3000.0);
    let expected = |max: f64| {
        let level = move |l: u16| (value(l) - range.0) / (range.1 - range.0) * max;
        levels
            .iter()
            .map(move |&l| level(l).round().clamp(0.0, max))
    };

    let png = dir.path().join("eight.png");
    let options = RasterExport {
        format: RasterFormat::Png8,
        range: ValueRange::Custom(range.0, range.1),
        ..RasterExport::default()
    };
    export_with(&mut state, options, &png);
    let image = image::open(&png).unwrap();
    assert_eq!(image.color(), image::ColorType::L8);
    let image = image.into_luma8();
    assert_eq!(image.dimensions(), (256, 128));
    let got: Vec<u8> = image.pixels().map(|p| p.0[0]).collect();
    for (&got, want) in got.iter().zip(expected(255.0)) {
        assert!((f64::from(got) - want).abs() <= 1.0, "{got} {want}");
    }
    assert!(got.iter().max() > got.iter().min());

    let raw = dir.path().join("raw.r16");
    let options = RasterExport {
        format: RasterFormat::Raw16,
        ..options
    };
    export_with(&mut state, options, &raw);
    let bytes = std::fs::read(&raw).unwrap();
    assert_eq!(bytes.len(), 256 * 128 * 2);
    let got = bytes.chunks(2).map(|b| u16::from_le_bytes([b[0], b[1]]));
    for (got, want) in got.zip(expected(65535.0)) {
        assert!((f64::from(got) - want).abs() <= 1.0, "{got} {want}");
    }
}

#[test]
fn the_data_range_gives_the_offset_and_the_scale_of_the_painted_map() {
    let dir = tempfile::tempdir().unwrap();
    let out = dir.path().join("data.tif");
    let mut state = state();
    let options = RasterExport {
        range: ValueRange::Data,
        ..RasterExport::default()
    };
    export_with(&mut state, options, &out);
    let (lo, hi) = state.globe.map.level_range_in(&LonLatBounds::WORLD);
    assert!(lo <= BASE && hi > BASE + 5000);
    let (min, max) = data_values((lo, hi), (-6000.0, 6000.0));
    let (_, metadata) = tiff_tags(&out);
    assert!(
        metadata.contains(&format!("role=\"offset\">{min}</Item>")),
        "{metadata}"
    );
    let scale = (max - min) / 65535.0;
    assert!(
        metadata.contains(&format!("role=\"scale\">{scale}</Item>")),
        "{metadata}"
    );
    let (_, levels) = read_tiff(&out);
    let low = ((value(BASE) - min) / (max - min) * 65535.0).round() as u16;
    assert!(levels.contains(&low), "{low}");
    assert!(levels.iter().any(|&l| l > 50_000));
}

#[test]
fn the_command_line_exports_a_region_at_32_bits() {
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("w.gpkg"), dir.path().join("w.tif"));
    project(&file, 3000.0, true);
    let (project, path) = (file.to_str().unwrap(), out.to_str().unwrap());
    let list = [
        "vale-app",
        "--project",
        project,
        "--export-heightmap",
        path,
        "--export-bits",
        "32",
        "--export-bounds",
        "-120,-80,-10,20",
    ];
    let done = export_heightmap(&Args::try_parse_from(list).unwrap())
        .unwrap()
        .unwrap();
    // 40 by 30 degrees at 256 by 128 pixels for 360 by 180 degrees.
    assert_eq!((done.width, done.height), (28, 21));
    let (size, values) = read_float_tiff(&out);
    assert_eq!(size, (28, 21));
    // The place painted at -100, 5 is in the region.
    assert!(values.iter().any(|&v| f64::from(v) > value(BASE) + 500.0));
    assert!(
        values
            .iter()
            .any(|&v| (f64::from(v) - value(BASE)).abs() < 0.1)
    );
    let (tiepoint, _) = tiff_tags(&out);
    assert_eq!(tiepoint, [0.0, 0.0, 0.0, -120.0, 20.0, 0.0]);

    let bad = |flag: &str, value: &str| {
        let list = ["vale-app", "--project", project, "--export-heightmap", path];
        let args = Args::try_parse_from(list.into_iter().chain([flag, value])).unwrap();
        export_heightmap(&args).unwrap_err().to_string()
    };
    assert!(bad("--export-bounds", "1,2,3").contains("not W,E,S,N"));
    assert!(bad("--export-bounds", "0,10,20,10").contains("south must be below north"));
}

#[test]
fn the_command_line_refuses_8_bits_for_a_geotiff() {
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("w.gpkg"), dir.path().join("w.tif"));
    project(&file, 3000.0, true);
    let (project, path) = (file.to_str().unwrap(), out.to_str().unwrap());
    let list = ["vale-app", "--project", project, "--export-heightmap", path];
    let with = |extra: &[&str]| Args::try_parse_from(list.iter().chain(extra));
    let error = export_heightmap(&with(&["--export-bits", "8"]).unwrap()).unwrap_err();
    assert_eq!(error.to_string(), "8-bit export needs a .png file");
    assert!(!out.exists());
    assert!(with(&["--export-bits", "12"]).is_err());

    // The data range and the range of the layer are words.
    for word in ["data", "layer"] {
        let args = with(&["--export-values", word]).unwrap();
        assert!(export_heightmap(&args).unwrap().is_some(), "{word}");
    }
}

/// A named pipe holds the worker until the test opens the pipe, so the
/// cancel comes before the first row.
#[cfg(unix)]
#[test]
fn cancel_export_removes_the_file_and_keeps_the_form() {
    let dir = tempfile::tempdir().unwrap();
    let mut state = state();
    state.headless = false;
    let id = state.selected_raster().unwrap();
    state.open_raster_export(id);
    let form = state.raster_export_form.as_mut().unwrap();
    form.set_format(RasterFormat::Raw16);
    form.name = "Terra".to_string();
    let spec = form.spec();
    let pipe = dir.path().join(&spec.name);
    let made = std::process::Command::new("mkfifo").arg(&pipe).status();
    assert!(made.unwrap().success());
    state.run_action(Action::ExportRaster(spec, pipe.clone()));
    assert!(state.globe.exporting());
    state.run_action(Action::CancelRasterExport);
    let reader = std::fs::File::open(&pipe).unwrap();
    state.globe.wait_export();
    state.poll_export();
    drop(reader);
    let note = state.export_note.clone().unwrap();
    assert_eq!(note.text, "Canceled export of Terra.r16");
    assert!(!note.warning);
    assert!(!pipe.exists());
    assert!(state.raster_export_form.is_some());
}

#[test]
fn the_command_line_exports_a_projection() {
    use vale_app::cli::color_export;
    use vale_app::globe::export::Content;
    use vale_sphere::ProjectionKind;
    let dir = tempfile::tempdir().unwrap();
    let (file, out) = (dir.path().join("w.gpkg"), dir.path().join("w.tif"));
    project(&file, 3000.0, true);
    let parse = |more: &[&str]| {
        let (file, out) = (file.to_str().unwrap(), out.to_str().unwrap());
        let list = ["vale-app", "--project", file, "--export-heightmap", out];
        Args::try_parse_from(list.iter().chain(more)).unwrap()
    };
    let flags = [
        "--export-projection",
        "lambert-azimuthal",
        "--export-center",
        "45,35",
    ];
    let done = export_heightmap(&parse(&flags)).unwrap().unwrap();
    assert_eq!(done.width, done.height);
    let ((width, _), levels) = read_tiff(&out);
    let at = |x: u32, y: u32| levels[(y * width + x) as usize];
    // The painted place is the center, and level 0 is off the map.
    assert!(at(width / 2, width / 2) > BASE + 5000);
    assert_eq!(at(0, 0), 0);

    // The colors need a GPU, so the run without one exports nothing.
    let colors = parse(&[&flags[..], &["--export-content", "colors"]].concat());
    assert!(export_heightmap(&colors).unwrap().is_none());
    let mut doc = Document::sample();
    let _session = Session::open(&file, &mut doc).unwrap();
    let (_, options) = color_export(&colors, &doc).unwrap().unwrap();
    assert_eq!(options.content, Content::Colors);
    assert_eq!(options.projection.kind, ProjectionKind::LambertAzimuthal);
    assert_eq!(options.projection.lon0, 45.0);
}
