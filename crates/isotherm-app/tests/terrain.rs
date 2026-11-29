//! The Terrain card: the sea level, the histogram, and "Replace heightmap…".

use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{
    EIGHT_BIT, IsothermApp, LOWEST, Layout, NEXT, Purpose, REPLACE, REPLACE_HEIGHTMAP, SEA_LEVEL,
    Source, Step, UNDO, land_text, meters_text,
};
use isotherm_app::document::Document;
use isotherm_app::headless::harness_with;
use isotherm_app::settings::Section;
use vale_shell::pad::number::plus_name;

type H = egui_kittest::Harness<'static, IsothermApp>;

const PAD: (f32, f32) = (1194.0, 834.0);

/// The sample world in the pad layout, with `dir` as the folder of the
/// worlds, and no world file.
fn sample_in(dir: &std::path::Path) -> IsothermApp {
    let mut app = IsothermApp::sample(Layout::Pad).unwrap();
    app.folders = Some(isotherm_app::worlds::Folders::new(
        dir.to_path_buf(),
        dir.to_path_buf(),
    ));
    app.state_dir = Some(dir.to_path_buf());
    app.open_section = Some(Section::Terrain);
    app
}

/// The sample world in a new world file in `dir`, with the Terrain card
/// open.
fn file_world(dir: &std::path::Path) -> IsothermApp {
    let mut app = IsothermApp::new(Document::new_earth(dir).unwrap(), Layout::Pad);
    app.quality = 8;
    app.open_section = Some(Section::Terrain);
    app
}

/// Writes an 8-bit grey PNG: black in the west half, white in the east half.
fn write_png(path: &std::path::Path) {
    let (w, h) = (64u32, 32u32);
    let pixels: Vec<u8> = (0..w * h)
        .map(|i| if i % w < w / 2 { 0 } else { 255 })
        .collect();
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
}

/// Writes a Vale project with `count` height layers.
fn write_project(path: &std::path::Path, count: usize) {
    use vale_store::{HEIGHT_UNIT, Project, ProjectFile, World};
    let mut project = Project::new(World::default());
    for i in 0..count {
        let name = format!("Height {}", i + 1);
        project.add_raster(name, 256, HEIGHT_UNIT.into(), -6000.0, 6000.0);
    }
    ProjectFile::create(path, &project).unwrap();
}

fn press(h: &mut H, pos: egui::Pos2, pressed: bool) {
    h.event(egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    });
}

/// Drags the sea level slider to the right. Returns the sea level before
/// the release.
fn drag_sea(h: &mut H) -> f64 {
    let rect = h.get_by_label(SEA_LEVEL).rect();
    let (from, by) = (rect.center(), egui::vec2(rect.width() / 4.0, 0.0));
    h.event(egui::Event::PointerMoved(from));
    press(h, from, true);
    h.step();
    for i in 1..=6 {
        h.event(egui::Event::PointerMoved(from + by * (i as f32 / 6.0)));
        h.step();
    }
    let held = h.state().doc.world.terrain.sea_level_m;
    press(h, from + by, false);
    h.run_steps(2);
    held
}

#[test]
fn one_drag_of_the_sea_is_one_undo_step_and_moves_the_coast_while_it_lasts() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness_with(PAD, file_world(dir.path()));
    h.run_steps(3);
    assert!(!h.state().doc.can_undo());
    let uploads = h.state().globe.uploads();
    let before = h.state().doc.world.terrain.sea_level_m;
    let held = drag_sea(&mut h);
    let after = h.state().doc.world.terrain.sea_level_m;
    // The world has the new sea level while the finger is down, so the
    // globe draws the coast there.
    assert!(held > before + 100.0, "{before} -> {held}");
    assert_eq!(held, after);
    assert_eq!(h.state().globe.uploads(), uploads);
    h.get_by_label(UNDO).click();
    h.run_steps(2);
    assert_eq!(h.state().doc.world.terrain.sea_level_m, before);
    assert!(!h.state().doc.can_undo());
    // The file has the old sea level too.
    let path = h.state().doc.path.clone().unwrap();
    let (_, world) = isotherm_store::WorldFile::open(&path).unwrap();
    assert_eq!(world.terrain.sea_level_m, before);
}

#[test]
fn the_card_shows_the_land_share_the_source_and_the_heights_of_black_and_white() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("Vale world.gpkg");
    write_project(&project, 1);
    let worlds = dir.path().join("worlds");
    let mut h = harness_with(PAD, file_world(&worlds));
    h.run_steps(2);
    h.state_mut().replace_heightmap(&project);
    h.run_steps(3);
    let terrain = &h.state().doc.world.terrain;
    let land = land_text(1.0 - terrain.sea_fraction());
    let (black, white) = (meters_text(terrain.low_m), meters_text(terrain.high_m));
    h.get_by_label(&land);
    h.get_by_label("Vale world.gpkg");
    h.get_by_label(&black);
    h.get_by_label(&white);
    h.get_by_label(REPLACE_HEIGHTMAP);
}

#[test]
fn an_8_bit_png_goes_to_the_heights_step_and_replaces_the_terrain() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("Pangaea.png");
    write_png(&png);
    let mut h = harness_with(PAD, file_world(&dir.path().join("worlds")));
    h.run_steps(2);
    h.state_mut().start_run();
    h.state_mut().pause();
    assert!(!h.state().stale());
    let path = h.state().doc.path.clone();
    h.state_mut().replace_heightmap(&png);
    h.run_steps(3);
    let form = h.state().new_world.as_ref().expect("the replace form");
    assert_eq!(form.purpose, Purpose::Replace);
    assert_eq!(form.step, Step::Heights);
    h.get_by_label(EIGHT_BIT);
    assert!(h.query_by_label(NEXT).is_none());
    // Black goes up from −8,000 m to −7,900 m.
    h.get_by_label(&plus_name(LOWEST)).click();
    h.run_steps(2);
    h.get_by_label(REPLACE).click();
    h.run_steps(2);
    let app = h.state();
    assert!(app.new_world.is_none(), "{:?}", app.status);
    assert_eq!(app.doc.path, path);
    assert_eq!(app.doc.world.terrain.low_m, -7900.0);
    assert_eq!(app.doc.world.terrain.high_m, 8000.0);
    assert_eq!(app.doc.terrain_source(), "Pangaea.png");
    assert!(app.stale());
    // The replace is one undo step.
    h.get_by_label(UNDO).click();
    h.run_steps(2);
    assert!(!h.state().doc.can_undo());
    assert!(!h.state().stale());
}

#[test]
fn an_8_bit_png_makes_a_world_file_for_the_sample_world() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("Pangaea.png");
    write_png(&png);
    let mut h = harness_with(PAD, sample_in(dir.path()));
    h.run_steps(2);
    h.state_mut().replace_heightmap(&png);
    h.run_steps(3);
    h.get_by_label(REPLACE).click();
    h.run_steps(2);
    let app = h.state();
    let path = app.doc.path.clone().expect("a world file");
    assert_eq!(path, dir.path().join("Pangaea.gpkg"));
    assert_eq!(app.globe.uploads(), 2);
    // The next start opens this world.
    let last = isotherm_app::worlds::last_world(dir.path()).map(|(path, _)| path);
    assert_eq!(last, Some(path));
}

#[test]
fn a_vale_project_with_two_height_layers_goes_to_the_pick_of_a_layer() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("Vale world.gpkg");
    write_project(&project, 2);
    let mut h = harness_with(PAD, file_world(&dir.path().join("worlds")));
    h.run_steps(2);
    let low = h.state().doc.world.terrain.low_m;
    h.state_mut().replace_heightmap(&project);
    h.run_steps(3);
    assert_eq!(
        h.state().new_world.as_ref().map(|f| f.step),
        Some(Step::Layer)
    );
    h.get_by_label("Height 1");
    h.get_by_label("Height 2").click();
    h.run_steps(2);
    let chosen = h.state().new_world.as_ref().map(|f| &f.source);
    assert!(matches!(chosen, Some(Some(Source::Vale(v))) if v.layer == 1));
    h.get_by_label(REPLACE).click();
    h.run_steps(2);
    let app = h.state();
    assert!(app.new_world.is_none(), "{:?}", app.status);
    assert_eq!(app.doc.world.terrain.low_m, -6000.0);
    h.get_by_label(UNDO).click();
    h.run_steps(2);
    assert_eq!(h.state().doc.world.terrain.low_m, low);
}

#[test]
fn a_vale_project_with_one_height_layer_replaces_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("Vale world.gpkg");
    write_project(&project, 1);
    let mut h = harness_with(PAD, file_world(&dir.path().join("worlds")));
    h.run_steps(2);
    let uploads = h.state().globe.uploads();
    h.state_mut().start_run();
    h.state_mut().pause();
    h.state_mut().replace_heightmap(&project);
    h.run_steps(2);
    let app = h.state();
    assert!(app.new_world.is_none());
    assert!(app.status.is_none(), "{:?}", app.status);
    assert_eq!(app.doc.world.terrain.low_m, -6000.0);
    assert_eq!(app.globe.uploads(), uploads + 1);
    assert!(app.stale());
    h.get_by_label(UNDO).click();
    h.run_steps(2);
    assert_eq!(h.state().globe.uploads(), uploads + 2);
    assert!(!h.state().doc.can_undo());
}

#[test]
fn a_file_that_is_not_a_heightmap_shows_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("notes.png");
    std::fs::write(&bad, b"not an image").unwrap();
    let mut h = harness_with(PAD, sample_in(dir.path()));
    h.run_steps(2);
    h.state_mut().replace_heightmap(&bad);
    h.run_steps(2);
    assert!(h.state().new_world.is_none());
    let status = h.state().status.clone().expect("an error");
    assert!(status.starts_with("Could not read notes.png"), "{status}");
    h.get_by_label(&status);
}

#[test]
fn the_terrain_cell_has_a_dot_when_the_sea_is_not_at_0_m() {
    let dot = |h: &H| {
        let id = Section::Terrain.dot_id();
        h.state().cards.iter().any(|(n, _)| *n == id)
    };
    let mut app = IsothermApp::sample(Layout::Pad).unwrap();
    app.doc.world.terrain.sea_level_m = 0.0;
    let mut h = harness_with(PAD, app);
    h.run_steps(2);
    assert!(!dot(&h));
    h.state_mut().doc.world.terrain.sea_level_m = 200.0;
    h.run_steps(2);
    assert!(dot(&h));
}
