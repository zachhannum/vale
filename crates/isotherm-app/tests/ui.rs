//! The one workspace of a world and the top row, with no GPU.

use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{
    ALL_PLACES, CAPSULE_TEXT, DOCK, PANELS, REDO, RUN_CLIMATE, Screen, VIEW, WORLD_MENU, WORLDS,
};
use isotherm_app::headless::harness;

/// The names of the old workspaces, which no text of a world names.
const OLD_NAMES: [&str; 5] = ["Workspace", "Planet", "Simulate", "Explore", "Export"];

#[test]
fn a_world_opens_in_one_workspace_with_no_switch() {
    for (size, layout) in [
        ((1194.0, 834.0), Layout::Pad),
        ((678.0, 834.0), Layout::Pad),
        ((1440.0, 900.0), Layout::Desktop),
    ] {
        let app = IsothermApp::sample(layout).unwrap();
        let mut h = harness_with(size, app);
        h.run_steps(2);
        assert_eq!(h.state().screen, Screen::World);
        for name in OLD_NAMES {
            assert!(h.query_by_label(name).is_none(), "{name} at {size:?}");
        }
        let cards = &h.state().cards;
        assert!(!cards.iter().any(|(id, _)| id.starts_with("workspace")));
    }
}

#[test]
fn the_start_screen_has_no_rail_and_no_capsule() {
    for (size, layout) in [
        ((1194.0, 834.0), Layout::Pad),
        ((393.0, 852.0), Layout::Pad),
        ((1440.0, 900.0), Layout::Desktop),
    ] {
        let mut app = IsothermApp::sample(layout).unwrap();
        app.screen = Screen::Start;
        let mut harness = harness_with(size, app);
        harness.run_steps(2);
        for name in ["Terrain", "Air", "Presets", RUN_CLIMATE, VIEW] {
            assert!(harness.query_by_label(name).is_none(), "{name} at {size:?}");
        }
        // On the desktop, "All worlds" is the first place of the sidebar.
        let all = harness.query_all_by_label(ALL_PLACES).count();
        let places = usize::from(layout == Layout::Desktop);
        assert_eq!(all, places, "{size:?}");
    }
}

#[test]
fn the_worlds_button_opens_the_start_screen_in_each_layout() {
    for (size, layout) in [
        ((1194.0, 834.0), Layout::Pad),
        ((393.0, 852.0), Layout::Pad),
        ((1440.0, 900.0), Layout::Desktop),
    ] {
        let app = IsothermApp::sample(layout).unwrap();
        let mut harness = harness_with(size, app);
        harness.run_steps(2);
        harness.get_by_label(WORLDS).click();
        harness.run_steps(2);
        assert_eq!(harness.state().screen, Screen::Start, "{size:?}");
    }
}

#[test]
fn the_top_row_holds_the_world_menu_card_the_capsule_and_the_actions() {
    let mut h = harness((1194.0, 834.0));
    h.run_steps(2);
    for name in [WORLDS, RUN_CLIMATE, VIEW, UNDO, REDO, PANELS, DOCK] {
        h.get_by_label(name);
    }
    let card = |id: &str| {
        h.state()
            .cards
            .iter()
            .find(|(n, _)| *n == id)
            .map(|(_, r)| *r)
            .unwrap()
    };
    let (world, capsule, actions) = (card("world-menu-card"), card("capsule"), card("actions"));
    assert!(world.right() < capsule.left() && capsule.right() < actions.left());
    assert_eq!(capsule.center().x, 1194.0 / 2.0);
    assert_eq!(world.top(), capsule.top());
    assert_eq!(actions.top(), capsule.top());
    // The view button is the first button of the actions card.
    let view = h.get_by_label(VIEW).rect();
    assert!(view.left() < h.get_by_label(UNDO).rect().left());
    // The world menu of the sample world is off.
    assert!(h.query_by_label(WORLD_MENU).is_none() || h.state().doc.file.is_none());
}

#[test]
fn a_tap_on_the_text_of_the_capsule_opens_the_run_panel() {
    let mut h = harness((1194.0, 834.0));
    h.run_steps(2);
    h.get_by_label(RUN_CLIMATE).click();
    h.run_steps(2);
    assert!(h.state().running());
    assert!(!h.state().run_panel);
    let text = h
        .state()
        .cards
        .iter()
        .find(|(id, _)| *id == CAPSULE_TEXT)
        .map(|(_, r)| *r)
        .expect("the text of the capsule");
    h.get_by_label(&h.state().capsule().text()).click();
    h.run_steps(2);
    assert!(h.state().run_panel, "{text:?}");
}

#[test]
fn a_tap_on_terrain_opens_the_terrain_card() {
    let mut harness = harness((1194.0, 834.0));
    harness.run_steps(2);
    harness.get_by_label("Terrain").click();
    harness.run_steps(2);
    assert_eq!(harness.state().open_section, Some(Section::Terrain));
    harness.get_by_label(REPLACE_HEIGHTMAP);
}

#[test]
fn the_start_screen_shows_the_build() {
    let mut harness = harness((1194.0, 834.0));
    harness.run_steps(2);
    harness.get_by_label(WORLDS).click();
    harness.run_steps(2);
    harness.get_by_label(&isotherm_app::build::label());
}

type H = egui_kittest::Harness<'static, isotherm_app::app::IsothermApp>;

fn touch(h: &mut H, phase: egui::TouchPhase, pos: egui::Pos2) {
    h.event(egui::Event::Touch {
        device_id: egui::TouchDeviceId(0),
        id: egui::TouchId(1),
        phase,
        pos,
        force: None,
    });
    h.event(egui::Event::PointerMoved(pos));
    if phase != egui::TouchPhase::Move {
        h.event(egui::Event::PointerButton {
            pos,
            button: egui::PointerButton::Primary,
            pressed: phase == egui::TouchPhase::Start,
            modifiers: egui::Modifiers::NONE,
        });
    }
    if phase == egui::TouchPhase::End {
        h.event(egui::Event::PointerGone);
    }
}

/// Drags from the middle of the globe to the right, with a finger or with the mouse.
fn drag_globe(finger: bool) -> bool {
    let mut h = harness((1194.0, 834.0));
    h.run_steps(2);
    let before = h.state().globe.view.rot.0;
    let from = h.state().globe.rect.center();
    let to = from + egui::vec2(150.0, 0.0);
    if finger {
        touch(&mut h, egui::TouchPhase::Start, from);
    } else {
        h.event(egui::Event::PointerMoved(from));
        h.event(egui::Event::PointerButton {
            pos: from,
            button: egui::PointerButton::Primary,
            pressed: true,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.step();
    for i in 1..=6 {
        let pos = from.lerp(to, i as f32 / 6.0);
        if finger {
            touch(&mut h, egui::TouchPhase::Move, pos);
        } else {
            h.event(egui::Event::PointerMoved(pos));
        }
        h.step();
    }
    if finger {
        touch(&mut h, egui::TouchPhase::End, to);
    } else {
        h.event(egui::Event::PointerButton {
            pos: to,
            button: egui::PointerButton::Primary,
            pressed: false,
            modifiers: egui::Modifiers::NONE,
        });
    }
    h.run_steps(3);
    h.state().globe.view.rot.0 != before
}

#[test]
fn one_finger_turns_the_globe() {
    assert!(drag_globe(true));
}

#[test]
fn the_mouse_turns_the_globe() {
    assert!(drag_globe(false));
}

#[test]
fn the_cards_are_plain_with_no_gpu() {
    let mut harness = harness((1194.0, 834.0));
    harness.run_steps(2);
    assert!(!vale_shell::pad::widgets::is_glass(&harness.ctx));
}

#[test]
fn the_globe_fills_the_bands_outside_the_safe_area() {
    // The outer screen of iPhone Duo in portrait, with the column of the
    // status bar at the right and the band of the home indicator at the bottom.
    let mut h = harness((466.0, 678.0));
    // egui gets the safe area from the system, as on the device.
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left: 0.0,
        right: 84.0,
        top: 0.0,
        bottom: 34.0,
    }));
    h.run_steps(2);
    let screen = h.ctx.viewport_rect();
    assert_eq!(h.state().globe.rect, screen);
    // The canvas covers the whole screen, with no clip to the safe area.
    let canvas = vale_shell::pad::theme::CANVAS;
    let covers = h.output().shapes.iter().any(|clipped| {
        let egui::Shape::Rect(rect) = &clipped.shape else {
            return false;
        };
        rect.fill == canvas && rect.rect == screen && clipped.clip_rect.contains_rect(screen)
    });
    assert!(covers, "no canvas over the whole screen");
    // The cards stay in the safe area.
    let actions = h.get_by_label(VIEW).rect();
    assert!(actions.right() <= screen.right() - 84.0);
}

// The import, the sea level, the views, and the layouts.

use isotherm_app::app::{
    IsothermApp, LAYERS_HINT, LOCKED, LOWEST, Layout, PROJECTION, REPLACE_HEIGHTMAP, SCALE_HINT,
    SEA_LEVEL, UNDO,
};
use isotherm_app::globe::WorldView;
use isotherm_app::headless::harness_with;
use isotherm_app::settings::{Section, Setting};
use vale_shell::pad::metrics::TOUCH;
use vale_shell::pad::number::plus_name;

const PAD: (f32, f32) = (1194.0, 834.0);
const DESKTOP: (f32, f32) = (1440.0, 900.0);
const PHONE: (f32, f32) = (390.0, 844.0);

/// The safe area of an iPhone in portrait.
fn phone_safe_area() -> egui::SafeAreaInsets {
    egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: 59.0,
        bottom: 34.0,
    })
}

/// The sample world in the pad layout, with `dir` as the folder of the
/// worlds.
fn app_in(dir: &std::path::Path, section: Option<Section>) -> IsothermApp {
    let mut app = IsothermApp::sample(Layout::Pad).unwrap();
    app.folders = Some(isotherm_app::worlds::Folders::new(
        dir.to_path_buf(),
        dir.to_path_buf(),
    ));
    app.state_dir = Some(dir.to_path_buf());
    app.open_section = section;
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

/// Drags the mouse from `from` by `by`.
fn mouse_drag(h: &mut H, from: egui::Pos2, by: egui::Vec2) {
    h.event(egui::Event::PointerMoved(from));
    h.event(egui::Event::PointerButton {
        pos: from,
        button: egui::PointerButton::Primary,
        pressed: true,
        modifiers: egui::Modifiers::NONE,
    });
    h.step();
    for i in 1..=6 {
        h.event(egui::Event::PointerMoved(from + by * (i as f32 / 6.0)));
        h.step();
    }
    h.event(egui::Event::PointerButton {
        pos: from + by,
        button: egui::PointerButton::Primary,
        pressed: false,
        modifiers: egui::Modifiers::NONE,
    });
    h.run_steps(2);
}

/// Drags the sea level slider to the right.
fn drag_sea(h: &mut H) {
    let rect = h.get_by_label(SEA_LEVEL).rect();
    mouse_drag(h, rect.center(), egui::vec2(rect.width() / 4.0, 0.0));
}

#[test]
fn a_drag_of_the_sea_slider_moves_the_sea_and_uploads_no_texels() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness_with(PAD, app_in(dir.path(), Some(Section::Terrain)));
    h.run_steps(3);
    let uploads = h.state().globe.uploads();
    let before = h.state().doc.world.terrain.sea_level_m;
    drag_sea(&mut h);
    let after = h.state().doc.world.terrain.sea_level_m;
    assert!(after > before + 100.0, "{before} -> {after}");
    assert_eq!(h.state().globe.uploads(), uploads);
}

#[test]
fn an_8_bit_png_asks_for_black_and_white_and_makes_a_world_file() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("Pangaea.png");
    write_png(&png);
    let mut h = harness_with(PAD, app_in(dir.path(), Some(Section::Terrain)));
    h.run_steps(2);
    h.state_mut().import_path(&png);
    h.run_steps(3);
    h.get_by_label(SCALE_HINT);
    // Black goes up from −8,000 m to −7,900 m.
    h.get_by_label(&plus_name(LOWEST)).click();
    h.run_steps(2);
    h.get_by_label("Import").click();
    h.run_steps(2);
    let app = h.state();
    assert!(app.pending.is_none(), "{:?}", app.status);
    let path = app.doc.path.clone().expect("a world file");
    assert_eq!(path, dir.path().join("Pangaea.gpkg"));
    assert!(path.is_file());
    assert_eq!(app.doc.world.terrain.low_m, -7900.0);
    assert_eq!(app.doc.world.terrain.high_m, 8000.0);
    assert_eq!(app.globe.uploads(), 2);
    // The next start opens this world.
    let last = isotherm_app::worlds::last_world(dir.path()).map(|(path, _)| path);
    assert_eq!(last, Some(path));
    h.get_by_label(REPLACE_HEIGHTMAP);
}

#[test]
fn undo_puts_back_the_sea_level_of_before_the_drag() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("Pangaea.png");
    write_png(&png);
    let mut h = harness_with(PAD, app_in(dir.path(), Some(Section::Terrain)));
    h.run_steps(2);
    h.state_mut().import_path(&png);
    h.run_steps(2);
    h.get_by_label("Import").click();
    h.run_steps(3);
    let before = h.state().doc.world.terrain.sea_level_m;
    drag_sea(&mut h);
    let after = h.state().doc.world.terrain.sea_level_m;
    assert_ne!(before, after);
    h.get_by_label(UNDO).click();
    h.run_steps(2);
    assert_eq!(h.state().doc.world.terrain.sea_level_m, before);
    // The file has the old sea level too.
    let path = h.state().doc.path.clone().unwrap();
    let (_, world) = isotherm_store::WorldFile::open(&path).unwrap();
    assert_eq!(world.terrain.sea_level_m, before);
}

#[test]
fn a_higher_sea_covers_more_of_the_world() {
    let app = IsothermApp::sample(Layout::Pad).unwrap();
    let mut terrain = app.doc.world.terrain;
    let sea = terrain.sea_fraction();
    terrain.sea_level_m = terrain.clamp_sea(5000.0);
    assert_eq!(terrain.sea_level_m, 5000.0);
    assert!(terrain.sea_fraction() > sea + 0.2, "{sea}");
}

#[test]
fn a_vale_project_with_two_height_layers_shows_a_list() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("Vale world.gpkg");
    write_project(&project, 2);
    let worlds = dir.path().join("worlds");
    let mut h = harness_with(PAD, app_in(&worlds, Some(Section::Terrain)));
    h.run_steps(2);
    h.state_mut().import_path(&project);
    h.run_steps(3);
    h.get_by_label(LAYERS_HINT);
    h.get_by_label("Layer Height 1");
    h.get_by_label("Layer Height 2").click();
    h.run_steps(2);
    let app = h.state();
    assert!(app.pending.is_none(), "{:?}", app.status);
    assert_eq!(app.doc.path, Some(worlds.join("Vale world.gpkg")));
    assert_eq!(app.doc.world.terrain.low_m, -6000.0);
}

#[test]
fn a_vale_project_with_one_height_layer_imports_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().join("Vale world.gpkg");
    write_project(&project, 1);
    let worlds = dir.path().join("worlds");
    let mut h = harness_with(PAD, app_in(&worlds, Some(Section::Terrain)));
    h.run_steps(2);
    h.state_mut().import_path(&project);
    h.run_steps(2);
    assert!(h.query_by_label(LAYERS_HINT).is_none());
    let app = h.state();
    assert!(app.pending.is_none(), "{:?}", app.status);
    assert_eq!(app.doc.path, Some(worlds.join("Vale world.gpkg")));
    // A second import replaces the terrain of the open world, as one undo
    // step.
    h.state_mut().import_path(&project);
    h.run_steps(2);
    assert_eq!(h.state().doc.path, Some(worlds.join("Vale world.gpkg")));
    assert!(h.state().doc.can_undo());
    assert_eq!(h.state().globe.uploads(), 3);
    h.get_by_label(UNDO).click();
    h.run_steps(2);
    assert_eq!(h.state().globe.uploads(), 4);
}

#[test]
fn a_file_that_is_not_a_heightmap_shows_an_error() {
    let dir = tempfile::tempdir().unwrap();
    let bad = dir.path().join("notes.png");
    std::fs::write(&bad, b"not an image").unwrap();
    let mut h = harness_with(PAD, app_in(dir.path(), Some(Section::Terrain)));
    h.run_steps(2);
    h.state_mut().import_path(&bad);
    h.run_steps(2);
    let status = h.state().status.clone().expect("an error");
    assert!(status.starts_with("Could not read notes.png"), "{status}");
    h.get_by_label(&status);
}

#[test]
fn two_fingers_zoom_the_globe() {
    let mut h = harness(PAD);
    h.run_steps(2);
    let before = h.state().globe.view.zoom;
    let c = h.state().globe.rect.center();
    let finger = |h: &mut H, id: u64, phase: egui::TouchPhase, pos: egui::Pos2| {
        h.event(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        });
    };
    let at = |d: f32| (c - egui::vec2(d, 0.0), c + egui::vec2(d, 0.0));
    let (a, b) = at(50.0);
    finger(&mut h, 1, egui::TouchPhase::Start, a);
    finger(&mut h, 2, egui::TouchPhase::Start, b);
    h.step();
    for i in 1..=6 {
        let (a, b) = at(50.0 + 15.0 * i as f32);
        finger(&mut h, 1, egui::TouchPhase::Move, a);
        finger(&mut h, 2, egui::TouchPhase::Move, b);
        h.step();
    }
    let (a, b) = at(140.0);
    finger(&mut h, 1, egui::TouchPhase::End, a);
    finger(&mut h, 2, egui::TouchPhase::End, b);
    h.run_steps(2);
    let after = h.state().globe.view.zoom;
    assert!(after > before * 1.5, "{before} -> {after}");
}

#[test]
fn the_mouse_wheel_zooms_the_globe() {
    let mut h = harness(PAD);
    h.run_steps(2);
    let before = h.state().globe.view.zoom;
    let c = h.state().globe.rect.center();
    h.event(egui::Event::PointerMoved(c));
    h.step();
    for _ in 0..4 {
        h.event(egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: egui::vec2(0.0, 2.0),
            phase: egui::TouchPhase::Move,
            modifiers: egui::Modifiers::NONE,
        });
        h.step();
    }
    h.run_steps(20);
    let after = h.state().globe.view.zoom;
    assert!(after > before, "{before} -> {after}");
}

#[test]
fn the_flat_switch_and_the_projection_list_change_the_view() {
    let app = IsothermApp::sample(Layout::Pad).unwrap();
    let mut h = harness_with(PAD, app);
    h.run_steps(2);
    h.get_by_label(VIEW).click();
    h.run_steps(2);
    assert!(h.query_by_label(PROJECTION).is_none());
    h.get_by_label("Flat").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.world_view, WorldView::Flat);
    h.get_by_label(PROJECTION).click();
    h.run_steps(2);
    assert!(h.state().projections);
    h.get_by_label("Mercator").click();
    h.run_steps(2);
    let kind = h.state().globe.flat.spec().kind;
    assert_eq!(kind, vale_sphere::ProjectionKind::Mercator);
    assert!(!h.state().projections);
    // A drag pans the map.
    let center = h.state().globe.flat.center;
    let from = h.state().globe.rect.center();
    mouse_drag(&mut h, from, egui::vec2(120.0, 0.0));
    assert_ne!(h.state().globe.flat.center, center);
}

/// What `check_layout` opens.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Open {
    Start,
    World(Option<Section>),
}

/// The start screen, the world, and the world with each card.
fn opens() -> Vec<Open> {
    let cards = Section::ALL.into_iter().filter(|s| s.visible());
    [Open::Start, Open::World(None)]
        .into_iter()
        .chain(cards.map(|s| Open::World(Some(s))))
        .collect()
}

/// Opens a screen in a layout and checks its cards and its controls.
fn check_layout(
    size: (f32, f32),
    layout: Layout,
    safe_area: Option<egui::SafeAreaInsets>,
    open: Open,
) {
    let mut app = IsothermApp::sample(layout).unwrap();
    let compact = layout == Layout::Pad && size.0 < 600.0;
    match open {
        Open::Start => app.screen = Screen::Start,
        Open::World(section) if compact => app.sheet_page = section,
        Open::World(section) => app.open_section = section,
    }
    app.safe_area = safe_area;
    // The start screen lists the worlds of a local folder and of iCloud
    // Drive.
    let dir = tempfile::tempdir().unwrap();
    if open == Open::Start {
        let local = dir.path().join("local");
        std::fs::create_dir_all(&local).unwrap();
        std::fs::create_dir_all(dir.path().join("cloud")).unwrap();
        for name in ["Borea", "Austral", "Meridian"] {
            let world = isotherm_world::World::flat(name, isotherm_world::Planet::earth(), 16);
            isotherm_store::WorldFile::create(local.join(format!("{name}.gpkg")), &world, "")
                .unwrap();
        }
        let mut folders = isotherm_app::worlds::Folders::new(local, dir.path().join("state"));
        folders.set_cloud(Some(dir.path().join("cloud")));
        app.folders = Some(folders);
    }
    let mut h = harness_with(size, app);
    h.run_steps(4);
    let what = format!("{open:?} at {size:?} in {layout:?}");
    let screen = h.ctx.viewport_rect();
    let safe = match safe_area {
        Some(insets) => screen - insets.0,
        None => screen,
    };
    let app = h.state();
    for (name, rect) in &app.cards {
        assert!(
            safe.expand(0.5).contains_rect(*rect),
            "{what}: {name} {rect:?} is not in {safe:?}"
        );
    }
    if open == Open::Start {
        for name in ["Borea", "Austral", "Meridian"] {
            h.get_by_label(&isotherm_app::app::open_name(name));
        }
        let new = h.query_all_by_label(isotherm_app::app::NEW_WORLD).count();
        assert_eq!(new, if layout == Layout::Desktop { 2 } else { 1 }, "{what}");
        h.get_by_label(isotherm_app::app::SEARCH);
        h.get_by_label(isotherm_app::app::SORT);
        if layout == Layout::Desktop {
            h.get_by_label(isotherm_app::worlds::Location::Cloud.label(false));
        }
    } else {
        h.get_by_label(VIEW);
        h.get_by_label(RUN_CLIMATE);
    }
    match open {
        Open::World(Some(Section::Terrain)) => {
            h.get_by_label(REPLACE_HEIGHTMAP);
            h.get_by_label(SEA_LEVEL);
        }
        Open::World(Some(Section::Rotation)) => {
            h.get_by_label(Setting::Tilt.label());
            h.get_by_label(LOCKED);
        }
        Open::World(Some(Section::Star)) => {
            h.get_by_label(&isotherm_app::app::star_name("G"));
            h.get_by_label(Setting::Luminosity.label());
        }
        Open::World(Some(Section::Air)) => {
            h.get_by_label(Setting::Co2.label());
        }
        Open::World(Some(Section::Presets)) => {
            h.get_by_label("Hot house");
        }
        _ => {}
    }
    let sheet = app.cards.iter().any(|(name, _)| *name == "sheet");
    assert_eq!(sheet, compact && open != Open::Start, "{what}");
    if layout == Layout::Pad {
        for control in &app.controls {
            let r = control.rect;
            assert!(
                r.width() >= TOUCH - 0.01 && r.height() >= TOUCH - 0.01,
                "{what}: {} is {:?}",
                control.name,
                r.size()
            );
        }
    }
}

#[test]
fn each_screen_draws_in_the_desktop_layout() {
    for open in opens() {
        check_layout(DESKTOP, Layout::Desktop, None, open);
    }
}

#[test]
fn each_screen_draws_in_the_ipad_layout() {
    for open in opens() {
        check_layout(PAD, Layout::Pad, None, open);
    }
}

#[test]
fn each_screen_draws_in_the_iphone_layout() {
    for open in opens() {
        check_layout(PHONE, Layout::Pad, Some(phone_safe_area()), open);
    }
}

#[test]
fn each_screen_draws_in_split_view_on_the_ipad() {
    for open in opens() {
        check_layout((678.0, 834.0), Layout::Pad, None, open);
    }
}

// The world menu.

use egui_kittest::kittest::NodeT;
use isotherm_app::app::{DUPLICATE, EXPORT, FILE_INFO, RENAME};

/// A world file named Borea in the local folder of `dir`, open in `layout`.
fn file_world(dir: &std::path::Path, layout: Layout, size: (f32, f32)) -> H {
    let local = dir.join("local");
    std::fs::create_dir_all(&local).unwrap();
    let path = local.join("Borea.gpkg");
    let world = isotherm_world::World::flat("Borea", isotherm_world::Planet::earth(), 16);
    isotherm_store::WorldFile::create(&path, &world, "").unwrap();
    let mut app = IsothermApp::sample(layout).unwrap();
    app.folders = Some(isotherm_app::worlds::Folders::new(local, dir.join("state")));
    app.state_dir = Some(dir.join("state"));
    app.open_world(&path);
    let mut h = harness_with(size, app);
    h.run_steps(3);
    h
}

#[test]
fn the_world_menu_holds_rename_duplicate_and_world_file_info() {
    for (size, layout) in [
        (PAD, Layout::Pad),
        (PHONE, Layout::Pad),
        (DESKTOP, Layout::Desktop),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = file_world(dir.path(), layout, size);
        h.get_by_label(WORLD_MENU).click();
        h.run_steps(3);
        for item in [RENAME, DUPLICATE, FILE_INFO] {
            assert!(
                !h.get_by_label(item).accesskit_node().is_disabled(),
                "{item} at {size:?}"
            );
        }
        assert!(
            h.get_by_label(EXPORT).accesskit_node().is_disabled(),
            "{size:?}"
        );
    }
}

#[test]
fn the_world_menu_is_off_for_the_sample_world() {
    let mut h = harness(PAD);
    h.run_steps(2);
    assert!(h.get_by_label(WORLD_MENU).accesskit_node().is_disabled());
}

#[test]
fn rename_and_duplicate_of_the_world_menu_change_the_open_world() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = file_world(dir.path(), Layout::Pad, PAD);
    h.get_by_label(WORLD_MENU).click();
    h.run_steps(3);
    h.get_by_label(RENAME).click();
    h.run_steps(3);
    let field = h.get_by_label(isotherm_app::app::NAME);
    field.focus();
    field.type_text("Delta");
    h.run_steps(2);
    h.get_by_label(isotherm_app::app::RENAME_BUTTON).click();
    h.run_steps(3);
    assert_eq!(h.state().doc.world.name, "Delta");
    h.get_by_label(WORLD_MENU).click();
    h.run_steps(3);
    h.get_by_label(DUPLICATE).click();
    h.run_steps(3);
    let copy = dir.path().join("local/Delta copy.gpkg");
    assert_eq!(h.state().doc.path, Some(copy));
    assert_eq!(h.state().doc.world.name, "Delta copy");
}

#[test]
fn world_file_info_shows_the_file_its_folder_size_and_date() {
    for (size, layout) in [(PAD, Layout::Pad), (DESKTOP, Layout::Desktop)] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = file_world(dir.path(), layout, size);
        h.get_by_label(WORLD_MENU).click();
        h.run_steps(3);
        h.get_by_label(FILE_INFO).click();
        h.run_steps(3);
        let path = dir.path().join("local/Borea.gpkg");
        let meta = std::fs::metadata(&path).unwrap();
        h.get_by_label("Borea.gpkg");
        h.get_by_label(isotherm_app::worlds::Location::Local.label(false));
        h.get_by_label(&isotherm_app::app::size_text(meta.len()));
        h.get_by_label(&isotherm_app::worlds::date_text(meta.modified().unwrap()));
        if layout == Layout::Desktop {
            h.get_by_label(&dir.path().join("local").display().to_string());
        }
        h.get_by_label(isotherm_app::app::DONE).click();
        h.run_steps(3);
        assert!(h.query_by_label("Borea.gpkg").is_none());
    }
}

#[test]
fn the_world_menu_card_and_the_capsule_do_not_overlap() {
    for name in ["Earth", "A world with a very long name"] {
        for size in [(678.0, 834.0), PAD, PHONE, DESKTOP] {
            let layout = match size == DESKTOP {
                true => Layout::Desktop,
                false => Layout::Pad,
            };
            let mut app = IsothermApp::sample(layout).unwrap();
            app.doc.world.name = name.to_owned();
            let mut h = harness_with(size, app);
            h.run_steps(3);
            let card = |id: &str| {
                let cards = &h.state().cards;
                cards
                    .iter()
                    .find(|(n, _)| *n == id)
                    .map(|(_, r)| *r)
                    .unwrap()
            };
            let (menu, switch) = (card("world-menu-card"), card("capsule"));
            assert!(
                !menu.intersects(switch),
                "{name} at {size:?}: {menu:?} {switch:?}"
            );
        }
    }
}
