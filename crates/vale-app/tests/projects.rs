use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use eframe::egui;
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use vale_app::cli::Args;
use vale_app::document::Document;
use vale_app::globe::view::GlobeView;
use vale_app::globe::{Tool, WorldView};
use vale_app::pen::PenSwitch;
use vale_app::projects;
use vale_app::projects::Locations;
use vale_app::resume::Resume;
use vale_app::session::{SAVE_DELAY, new_project_path};
use vale_app::ui::browser::Dialog;
use vale_app::ui::pad::browser as pad_browser;
use vale_app::ui::pad::geometry::TOUCH;
use vale_app::ui::pad::{SAVE, SAVING, WORLDS};
use vale_app::ui::panels::{ALL_WORLDS, FILE_MENU};
use vale_app::ui::world_form::{CREATE, NEW_WORLD};
use vale_app::ui::{Action, AppState, Layout, SAVE_MARK_TIME, SaveMark, Screen, Workspace, draw};
use vale_sphere::{ProjectionKind, ProjectionSpec};
use vale_store::{Project, ProjectFile, World};
use vale_terrain::math::lonlat_to_dir;
use vale_terrain::{Heightmap, Limits, Mode, Stamp};

type App = Harness<'static, AppState>;

/// The app on the start screen of a projects folder.
fn app(dir: &Path, layout: Layout) -> App {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(layout);
    state.globe.set_face_size(256);
    state.projects = Locations::single(dir);
    state.show_projects();
    let mut h = Harness::builder()
        .with_size(egui::vec2(1194.0, 834.0))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(2);
    h
}

/// Runs frames, and runs the actions of the UI as the window does.
fn run(h: &mut App) {
    for _ in 0..3 {
        h.run_steps(2);
        for action in std::mem::take(&mut h.state_mut().actions) {
            h.state_mut().run_action(action);
        }
    }
    h.run_steps(2);
}

fn click(h: &mut App, label: &str) {
    h.get_by_label(label).click();
    run(h);
}

/// Makes a project file of an empty world with this name.
fn create(dir: &Path, name: &str) -> PathBuf {
    let path = new_project_path(dir, name);
    let world = World {
        name: name.to_string(),
        ..World::default()
    };
    ProjectFile::create(&path, &Project::new(world)).unwrap();
    path
}

/// The first text field of the screen.
fn field(h: &App) -> egui_kittest::Node<'_> {
    let mut fields = h.get_all_by_role(egui::accesskit::Role::TextInput);
    fields.next().unwrap()
}

/// Puts this text in the first text field, in place of its text.
fn type_name(h: &mut App, text: &str) {
    field(h).focus();
    h.run_steps(2);
    h.key_press_modifiers(egui::Modifiers::COMMAND, egui::Key::A);
    h.run_steps(2);
    field(h).type_text(text);
    run(h);
}

/// Makes a world of this name with the form of a new world.
fn new_world(h: &mut App, name: &str) {
    click(h, NEW_WORLD);
    type_name(h, name);
    click(h, CREATE);
    assert_eq!(h.state().screen, Screen::Editor);
    assert_eq!(h.state().doc.project.world.name, name);
}

/// Clicks the button with this label in the card of the project at `index`.
fn click_in_card(h: &mut App, label: &str, index: usize) {
    let mut buttons: Vec<_> = h.get_all_by_label(label).collect();
    assert_eq!(buttons.len(), h.state().browser.entries.len());
    // The cards are in one row, in the order of the entries.
    buttons.sort_by(|a, b| a.rect().left().total_cmp(&b.rect().left()));
    buttons[index].click();
    run(h);
}

/// An action on a project of the start screen.
#[derive(Clone, Copy)]
enum CardAction {
    Rename,
    Copy,
    Delete,
}

/// Starts an action on the project with this name. The desktop layout has a
/// button for each action. The iPad layout has a menu of the actions.
fn card_action(h: &mut App, world: &str, action: CardAction) {
    let (desktop, pad) = match action {
        CardAction::Rename => ("Rename", pad_browser::RENAME),
        CardAction::Copy => ("Duplicate", pad_browser::COPY),
        CardAction::Delete => ("Delete", pad_browser::DELETE),
    };
    match h.state().layout {
        Layout::Plain | Layout::Desktop => {
            let entries = &h.state().browser.entries;
            let index = entries.iter().position(|e| e.name == world).unwrap();
            click_in_card(h, desktop, index);
        }
        Layout::Pad => {
            click(h, &pad_browser::actions_name(world));
            assert!(h.state().browser.menu.is_some());
            click(h, pad);
            assert_eq!(h.state().browser.menu, None);
        }
    }
}

/// Goes from the editor to the start screen with the control of the layout.
fn all_worlds(h: &mut App) {
    match h.state().layout {
        Layout::Plain | Layout::Desktop => click(h, FILE_MENU),
        Layout::Pad => click(h, WORLDS),
    }
    click(h, ALL_WORLDS);
    assert_eq!(h.state().screen, Screen::Browser);
    assert!(h.state().session.is_none());
}

/// Puts this text in the field of the rename dialog and saves it.
fn save_name(h: &mut App, text: &str) {
    let dialog = &h.state().browser.dialog;
    assert!(matches!(dialog, Some(Dialog::Rename { .. })), "{dialog:?}");
    type_name(h, text);
    click(h, "Save name");
    assert_eq!(h.state().browser.dialog, None);
}

fn names(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = projects::list(dir).into_iter().map(|e| e.name).collect();
    names.sort();
    names
}

fn open_path(h: &App) -> PathBuf {
    h.state().session.as_ref().unwrap().path().to_path_buf()
}

/// One stroke on the heightmap, with no GPU.
fn paint(map: &mut Heightmap) {
    map.begin_stroke();
    map.stamp(&Stamp {
        center: lonlat_to_dir(15.0, 25.0),
        radius: 0.4,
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

#[test]
fn the_start_screen_lists_each_project_with_its_picture_name_and_date() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = app(dir.path(), Layout::Plain);
    h.get_by_label_contains("No worlds yet");

    for name in ["Aurelia", "Borea"] {
        let path = create(dir.path(), name);
        h.state_mut().run_action(Action::OpenWorld(path));
        assert_eq!(h.state().screen, Screen::Editor);
    }
    h.state_mut().show_projects();
    run(&mut h);

    let today = projects::date_text(SystemTime::now());
    assert_eq!(h.get_all_by_label(today.as_str()).count(), 2);
    for name in ["Aurelia", "Borea"] {
        h.get_by_label(name);
        h.get_by_label(format!("Open {name}").as_str());
    }
    let browser = &h.state().browser;
    assert!(browser.entries.iter().all(|e| e.thumbnail.is_some()));
    assert_eq!(browser.picture_count(), 2);
}

#[test]
fn the_picture_shows_the_painted_world() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = app(dir.path(), Layout::Plain);
    new_world(&mut h, "Aurelia");
    let path = open_path(&h);
    h.state_mut().show_projects();
    let empty = vale_store::summary(&path).unwrap().thumbnail.unwrap();
    let changed = std::fs::metadata(&path).unwrap().modified().unwrap();

    // A project that opens and closes with no edit keeps its file.
    h.state_mut().run_action(Action::OpenWorld(path.clone()));
    h.state_mut().show_projects();
    let unchanged = std::fs::metadata(&path).unwrap().modified().unwrap();
    assert_eq!(unchanged, changed);

    h.state_mut().run_action(Action::OpenWorld(path.clone()));
    h.state_mut().add_height();
    paint(&mut h.state_mut().globe.map);
    h.state_mut().show_projects();
    let painted = vale_store::summary(&path).unwrap().thumbnail.unwrap();
    assert_ne!(painted, empty);
}

#[test]
fn the_picture_shows_the_visible_vector_layers() {
    use vale_store::{Feature, Geometry, GeometryKind};
    let middle = |path: &std::path::Path| {
        let picture = vale_store::summary(path).unwrap().thumbnail.unwrap();
        let at = ((picture.height / 2 * picture.width + picture.width / 2) * 4) as usize;
        [picture.rgba[at], picture.rgba[at + 1], picture.rgba[at + 2]]
    };
    let dir = tempfile::tempdir().unwrap();
    let mut h = app(dir.path(), Layout::Plain);
    new_world(&mut h, "Aurelia");
    let path = open_path(&h);
    let state = h.state_mut();
    state.add_height();
    state.globe.view = vale_app::globe::view::GlobeView::centered(0.0, 0.0);
    let layers: Vec<_> = state.doc.project.layers().iter().map(|l| l.id).collect();
    for id in layers {
        state.set_layer_visible(id, false);
    }
    state.show_projects();
    let plain = middle(&path);

    // A red polygon covers the middle of the globe.
    h.state_mut().run_action(Action::OpenWorld(path.clone()));
    let state = h.state_mut();
    let polygon = state.doc.add_layer(GeometryKind::Polygon);
    let ring = vec![[-30.0, -30.0], [30.0, -30.0], [30.0, 30.0], [-30.0, 30.0]];
    let feature = Feature::new(Geometry::Polygons(vec![vec![ring]]), Default::default());
    assert!(state.doc.project.add_feature(polygon, feature));
    let style = &mut state.doc.entry_mut(polygon).unwrap().style;
    style.set_fill(Some(vale_style::Color::rgb(255, 0, 0)));
    state.sync_globe();
    state.show_projects();
    let [r, g, b] = middle(&path);
    assert!(r > 150 && g < 30 && b < 30, "{:?}", [r, g, b]);

    // A hidden layer is not in the picture.
    h.state_mut().run_action(Action::OpenWorld(path.clone()));
    let polygon = (h.state().doc.project.layers().iter())
        .find(|l| l.kind == vale_store::LayerKind::Vector(GeometryKind::Polygon))
        .unwrap()
        .id;
    h.state_mut().set_layer_visible(polygon, false);
    h.state_mut().show_projects();
    assert_eq!(middle(&path), plain);
}

#[test]
fn new_open_rename_copy_and_delete_work_in_both_layouts() {
    for layout in [Layout::Plain, Layout::Pad] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = app(dir.path(), layout);

        // New: the app makes two worlds, and each one opens in the editor.
        new_world(&mut h, "Aurelia");
        let first = open_path(&h);
        h.state_mut().add_height();
        paint(&mut h.state_mut().globe.map);
        let painted = h.state().globe.map.allocated_tiles();
        assert!(painted > 0);
        all_worlds(&mut h);
        new_world(&mut h, "Borea");
        assert_ne!(open_path(&h), first);
        assert_eq!(h.state().globe.map.allocated_tiles(), 0, "a new world");
        all_worlds(&mut h);
        assert_eq!(names(dir.path()), ["Aurelia", "Borea"]);

        // Rename.
        card_action(&mut h, "Aurelia", CardAction::Rename);
        save_name(&mut h, "Cassia");
        assert_eq!(names(dir.path()), ["Borea", "Cassia"]);
        assert_eq!(vale_store::summary(&first).unwrap().name, "Cassia");

        // Copy.
        card_action(&mut h, "Cassia", CardAction::Copy);
        assert_eq!(names(dir.path()), ["Borea", "Cassia", "Cassia copy"]);

        // Open: the copy has the name and the heightmap of its source.
        click(&mut h, "Open Cassia copy");
        assert_eq!(h.state().screen, Screen::Editor);
        assert_ne!(open_path(&h), first);
        assert_eq!(h.state().doc.project.world.name, "Cassia copy");
        // The brush paints no layer of a world that opens, so the heightmap
        // of the layer is not the one of the brush.
        let height = h.state().doc.project.rasters()[0].id;
        let map = h.state().globe.raster_map(height).unwrap();
        assert_eq!(map.allocated_tiles(), painted);
        all_worlds(&mut h);

        // Delete.
        card_action(&mut h, "Cassia", CardAction::Delete);
        click(&mut h, "Delete world");
        assert_eq!(names(dir.path()), ["Borea", "Cassia copy"]);
        assert!(!first.exists());
    }
}

#[test]
fn delete_asks_before_it_removes_the_project() {
    for layout in [Layout::Pad, Layout::Plain] {
        let dir = tempfile::tempdir().unwrap();
        let path = create(dir.path(), "Aurelia");
        let mut h = app(dir.path(), layout);

        card_action(&mut h, "Aurelia", CardAction::Delete);
        let (question, cancel) = match layout {
            Layout::Plain | Layout::Desktop => ("Delete Aurelia?", "Cancel".to_string()),
            Layout::Pad => (
                "\"Aurelia\" and its undo history",
                pad_browser::close_name(pad_browser::DELETE_TITLE),
            ),
        };
        h.get_by_label_contains(question);
        assert!(path.exists());
        click(&mut h, &cancel);
        assert_eq!(h.state().browser.dialog, None);
        assert!(path.exists());

        card_action(&mut h, "Aurelia", CardAction::Delete);
        assert!(path.exists());
        click(&mut h, "Delete world");
        assert!(!path.exists(), "{layout:?}");
        h.get_by_label_contains("No worlds yet");
    }
}

/// The card of a file that the app cannot read has no room for its error.
/// A tap on the card shows the whole error.
#[test]
fn a_tap_on_a_file_with_an_error_shows_the_whole_error() {
    use vale_app::ui::browser::{TRY_OPEN, problem_text};
    for layout in [Layout::Pad, Layout::Plain] {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("broken.gpkg");
        std::fs::write(&path, "x").unwrap();
        let mut h = app(dir.path(), layout);
        let error = h.state().browser.entries[0].error.clone().unwrap();

        match layout {
            Layout::Pad => click(&mut h, &pad_browser::open_name("broken")),
            Layout::Plain | Layout::Desktop => click(&mut h, "Cannot read file"),
        }
        h.get_by_label(problem_text(&path, &error).as_str());
        click(&mut h, TRY_OPEN);
        assert_eq!(h.state().browser.dialog, None);
        assert_eq!(h.state().screen, Screen::Browser);
        let status = h.state().status.clone();
        assert!(status.contains("Could not open"), "{status}");
        h.get_by_label(status.as_str());
    }
}

/// Makes the file at `path` a file of a development build, or of a newer
/// format.
fn set_format(path: &Path, blocked: projects::Blocked) {
    let conn = rusqlite::Connection::open(path).unwrap();
    let sql = match blocked {
        projects::Blocked::Development => {
            "UPDATE vale_meta SET key = 'format_version', value = '47' WHERE key = 'format'"
        }
        projects::Blocked::Newer => "UPDATE vale_meta SET value = '9999' WHERE key = 'format'",
    };
    conn.execute_batch(sql).unwrap();
}

#[test]
fn a_file_of_another_format_shows_why_it_does_not_open() {
    use vale_app::ui::browser::{BLOCKED_TITLE, TRY_OPEN};
    for blocked in [projects::Blocked::Development, projects::Blocked::Newer] {
        for layout in [Layout::Pad, Layout::Plain] {
            let dir = tempfile::tempdir().unwrap();
            let path = create(dir.path(), "Aurelia");
            set_format(&path, blocked);
            let bytes = std::fs::read(&path).unwrap();
            let mut h = app(dir.path(), layout);
            assert_eq!(h.state().browser.entries[0].blocked, Some(blocked));

            match layout {
                Layout::Pad => {
                    let entry = &h.state().browser.entries[0];
                    let line = vale_app::ui::browser::info_line(entry, true, true);
                    assert_eq!(line, (blocked.line().to_string(), true));
                    click(&mut h, &pad_browser::open_name("Aurelia"));
                }
                Layout::Plain | Layout::Desktop => click(&mut h, blocked.line()),
            }
            let dialog = Dialog::Problem {
                path: path.clone(),
                error: blocked.text().to_string(),
                blocked: true,
            };
            assert_eq!(h.state().browser.dialog, Some(dialog));
            if layout == Layout::Plain {
                h.get_by_label(BLOCKED_TITLE);
            }
            h.get_by_label(blocked.text());
            assert!(h.query_by_label(TRY_OPEN).is_none(), "{layout:?}");
            assert_eq!(h.state().screen, Screen::Browser);
            assert!(std::fs::read(&path).unwrap() == bytes, "the file changed");
        }
    }
}

/// Each control of the start screen of the iPad is large enough for a
/// finger, and it is on the screen.
#[test]
fn the_ipad_start_screen_has_touch_size_controls() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["Aurelia", "Borea", "Cassia"] {
        create(dir.path(), name);
    }
    for size in [(1194.0, 834.0), (744.0, 1133.0), (390.0, 700.0)] {
        let mut h = app(dir.path(), Layout::Pad);
        h.set_size(egui::vec2(size.0, size.1));
        run(&mut h);
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(size.0, size.1));
        let check = |h: &App, expected: &[String]| {
            let controls = &h.state().pad.controls;
            let names: Vec<&str> = controls.iter().map(|c| c.name.as_str()).collect();
            for name in expected {
                assert!(names.contains(&name.as_str()), "{name} in {names:?}");
            }
            for control in controls {
                let rect = control.rect;
                assert!(
                    rect.width() >= TOUCH && rect.height() >= TOUCH,
                    "{control:?}"
                );
                assert!(screen.contains_rect(rect), "{control:?} at {size:?}");
            }
        };
        let mut list = vec![NEW_WORLD.to_string()];
        for name in ["Aurelia", "Borea", "Cassia"] {
            list.push(pad_browser::open_name(name));
            list.push(pad_browser::actions_name(name));
        }
        check(&h, &list);

        click(&mut h, &pad_browser::actions_name("Aurelia"));
        let rows = [pad_browser::RENAME, pad_browser::COPY, pad_browser::DELETE];
        check(&h, &rows.map(str::to_string));
        click(&mut h, pad_browser::RENAME);
        let close = pad_browser::close_name(pad_browser::RENAME_TITLE);
        let names = [pad_browser::NAME, pad_browser::SAVE_NAME, close.as_str()];
        check(&h, &names.map(str::to_string));
        // The keyboard of the system covers the lower half of the screen.
        let save = h
            .state()
            .pad
            .controls
            .iter()
            .find(|c| c.name == pad_browser::SAVE_NAME);
        assert!(save.unwrap().rect.bottom() < size.1 / 2.0, "{size:?}");
    }
}

/// The size of an iPhone 16 in portrait, and its safe area: the top, the
/// right, the bottom, and the left.
const PHONE: (f32, f32) = (393.0, 852.0);
const PHONE_SAFE: [f32; 4] = [59.0, 0.0, 34.0, 0.0];

/// The start screen of the iPad layout on a phone in portrait, with its safe
/// area. The harness gives one event to each frame, so a frame is 1/60 of a
/// second, and a tap is shorter than a long press.
fn phone(dir: &Path) -> App {
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    state.globe.set_face_size(256);
    state.projects = Locations::single(dir);
    state.show_projects();
    let mut h = Harness::builder()
        .with_size(egui::vec2(PHONE.0, PHONE.1))
        .with_pixels_per_point(1.0)
        .with_step_dt(1.0 / 60.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    let [top, right, bottom, left] = PHONE_SAFE;
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    run(&mut h);
    h
}

/// The part of the phone screen inside the safe area.
fn phone_safe() -> egui::Rect {
    let [top, right, bottom, left] = PHONE_SAFE;
    egui::Rect::from_min_max(
        egui::pos2(left, top),
        egui::pos2(PHONE.0 - right, PHONE.1 - bottom),
    )
}

/// The place of the control with this name.
fn control_rect(h: &App, name: &str) -> Option<egui::Rect> {
    let controls = &h.state().pad.controls;
    controls.iter().find(|c| c.name == name).map(|c| c.rect)
}

/// A finger that goes down or up at this place.
fn finger(h: &mut App, phase: egui::TouchPhase, pos: egui::Pos2) {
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
}

/// The count of the different values, with a tolerance of 1 point.
fn distinct(mut values: Vec<f32>) -> usize {
    values.sort_by(f32::total_cmp);
    values.dedup_by(|a, b| (*a - *b).abs() < 1.0);
    values.len()
}

#[test]
fn the_phone_start_screen_shows_the_projects_in_two_columns() {
    let dir = tempfile::tempdir().unwrap();
    let names = ["Aurelia", "Borea", "Cassia", "Dorne"];
    for name in names {
        create(dir.path(), name);
    }
    let h = phone(dir.path());
    let cards: Vec<_> = names
        .iter()
        .map(|name| control_rect(&h, &pad_browser::open_name(name)).unwrap())
        .collect();
    assert_eq!(distinct(cards.iter().map(|c| c.left()).collect()), 2);
    assert_eq!(distinct(cards.iter().map(|c| c.top()).collect()), 2);
    let safe = phone_safe();
    for control in &h.state().pad.controls {
        let rect = control.rect;
        assert!(
            rect.width() >= TOUCH && rect.height() >= TOUCH,
            "{control:?}"
        );
        assert!(safe.contains_rect(rect), "{control:?}");
    }
}

#[test]
fn a_long_press_on_a_card_opens_its_menu_and_a_tap_opens_the_project() {
    let dir = tempfile::tempdir().unwrap();
    let names = ["Aurelia", "Borea", "Cassia", "Dorne"];
    for name in names {
        create(dir.path(), name);
    }
    // A card in the top row and a card in the bottom row.
    for name in ["Aurelia", "Dorne"] {
        let mut h = phone(dir.path());
        let card = control_rect(&h, &pad_browser::open_name(name)).unwrap();
        finger(&mut h, egui::TouchPhase::Start, card.center());
        h.run_steps(10);
        assert_eq!(h.state().browser.menu, None);
        for _ in 0..60 {
            h.step();
            if h.state().browser.menu.is_some() {
                break;
            }
        }
        let menu = h.state().browser.menu.clone().expect("the menu opens");
        let entry = h.state().browser.entries.iter().find(|e| e.name == name);
        assert_eq!(menu.path, entry.unwrap().path);
        // The end of the hold does not open the project.
        finger(&mut h, egui::TouchPhase::End, card.center());
        run(&mut h);
        assert_eq!(h.state().screen, Screen::Browser);
        assert!(h.state().browser.menu.is_some());

        // The menu is below the card, inside the safe area, with touch-size
        // rows.
        let safe = phone_safe();
        for row in [pad_browser::RENAME, pad_browser::COPY, pad_browser::DELETE] {
            let rect = control_rect(&h, row).unwrap();
            assert!(rect.width() >= TOUCH && rect.height() >= TOUCH, "{row}");
            assert!(safe.contains_rect(rect), "{row} at {rect:?}");
            assert!(rect.top() > card.bottom(), "{row} at {rect:?}, {card:?}");
        }
        click(&mut h, pad_browser::RENAME);
        assert_eq!(h.state().browser.menu, None);
        let dialog = &h.state().browser.dialog;
        assert!(matches!(dialog, Some(Dialog::Rename { .. })));
    }

    // A tap opens the project.
    let mut h = phone(dir.path());
    let card = control_rect(&h, &pad_browser::open_name("Borea")).unwrap();
    finger(&mut h, egui::TouchPhase::Start, card.center());
    finger(&mut h, egui::TouchPhase::End, card.center());
    run(&mut h);
    assert_eq!(h.state().browser.menu, None);
    assert_eq!(h.state().screen, Screen::Editor);
    assert_eq!(h.state().doc.project.world.name, "Borea");
}

#[test]
fn the_file_menu_has_the_actions_and_the_recent_list() {
    let dir = tempfile::tempdir().unwrap();
    let other = create(dir.path(), "Borea");
    let mut h = app(dir.path(), Layout::Plain);
    click(&mut h, "Open Borea");
    all_worlds(&mut h);
    new_world(&mut h, "Aurelia");
    let path = open_path(&h);
    assert_eq!(projects::recent(dir.path()), [path.clone(), other.clone()]);

    // Rename: the open project gets the name, and a save writes it.
    click(&mut h, FILE_MENU);
    click(&mut h, "Rename…");
    save_name(&mut h, "Cassia");
    assert_eq!(h.state().doc.project.world.name, "Cassia");
    h.state_mut().save_tick(false, std::time::Instant::now());
    let later = std::time::Instant::now() + vale_app::session::SAVE_DELAY;
    h.state_mut().save_tick(false, later);
    h.state().session.as_ref().unwrap().wait_for_save();
    assert_eq!(vale_store::summary(&path).unwrap().name, "Cassia");

    // Copy: the copy has the changes of the open project.
    click(&mut h, FILE_MENU);
    click(&mut h, "Duplicate");
    assert_eq!(names(dir.path()), ["Borea", "Cassia", "Cassia copy"]);
    assert_eq!(open_path(&h), path);

    // Open recent.
    click(&mut h, FILE_MENU);
    h.get_by_label_contains("Open recent").click();
    run(&mut h);
    click(&mut h, "Borea");
    assert_eq!(open_path(&h), other);
    assert_eq!(h.state().doc.project.world.name, "Borea");

    // Delete: the app asks, removes the open project, and shows the list.
    click(&mut h, FILE_MENU);
    click(&mut h, "Delete…");
    assert!(other.exists());
    click(&mut h, "Delete world");
    assert!(!other.exists());
    assert_eq!(h.state().screen, Screen::Browser);
    assert_eq!(names(dir.path()), ["Cassia", "Cassia copy"]);
}

#[test]
fn the_window_starts_on_the_start_screen_with_no_project() {
    use clap::Parser;
    let args = |flags: &[&str]| Args::parse_from(["vale-app"].iter().chain(flags));
    assert!(args(&[]).starts_on_projects(true));
    assert!(!args(&[]).starts_on_projects(false));
    assert!(!args(&["--project", "a.gpkg"]).starts_on_projects(true));
    assert!(!args(&["land.geojson"]).starts_on_projects(true));
    assert!(args(&["--start-screen"]).starts_on_projects(false));
    let folder = |flags: &[&str]| args(flags).projects_folder(true);
    assert_eq!(folder(&["--projects-dir", "worlds"]), Some("worlds".into()));
    assert_eq!(folder(&["--project", "dir/a.gpkg"]), Some("dir".into()));
    assert_eq!(folder(&["land.geojson"]), None);
}

/// The app as a new start in the projects folder shows it.
fn start(dir: &Path, layout: Layout) -> App {
    let mut h = app(dir, layout);
    h.state_mut().restore();
    run(&mut h);
    h
}

#[test]
fn the_app_opens_at_the_last_project_and_the_last_view() {
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "Aurelia");
    let path = create(dir.path(), "Borea");
    let mut h = start(dir.path(), Layout::Pad);
    assert_eq!(h.state().screen, Screen::Browser, "the first start");

    click(&mut h, "Open Borea");
    let mut view = GlobeView::centered(-120.0, 35.0);
    view.zoom = 6.5;
    let spec = ProjectionSpec::new(ProjectionKind::Mercator, 30.0, 0.0);
    let globe = &mut h.state_mut().globe;
    globe.view = view;
    globe.world_view = WorldView::Flat;
    globe.flat.set_spec(spec);
    globe.flat.zoom = 3.0;
    let center = globe.flat.center;
    // The system stops the app with no exit call.
    h.state_mut().save_tick(false, Instant::now());
    drop(h);

    let mut h = start(dir.path(), Layout::Pad);
    assert_eq!(h.state().screen, Screen::Editor);
    assert_eq!(open_path(&h), path);
    let globe = &h.state().globe;
    assert_eq!(globe.view, view);
    assert_eq!(globe.world_view, WorldView::Flat);
    assert_eq!(globe.flat.spec(), spec);
    assert_eq!((globe.flat.center, globe.flat.zoom), (center, 3.0));

    // The last run ended on the start screen.
    all_worlds(&mut h);
    h.state_mut()
        .save_tick(false, Instant::now() + Duration::from_secs(2));
    drop(h);
    let h = start(dir.path(), Layout::Pad);
    assert_eq!(h.state().screen, Screen::Browser);

    // The file of the last project is not there.
    let mut h = h;
    click(&mut h, "Open Borea");
    h.state_mut().save_tick(false, Instant::now());
    drop(h);
    std::fs::remove_file(&path).unwrap();
    let h = start(dir.path(), Layout::Pad);
    assert_eq!(h.state().screen, Screen::Browser);
}

#[test]
fn a_thread_opens_the_project_while_the_loading_screen_shows_in_both_layouts() {
    for layout in [Layout::Plain, Layout::Pad] {
        let dir = tempfile::tempdir().unwrap();
        create(dir.path(), "Aurelia");
        let path = create(dir.path(), "Borea");
        let mut h = start(dir.path(), layout);
        click(&mut h, "Open Borea");
        let view = GlobeView::centered(-120.0, 35.0);
        h.state_mut().globe.view = view;
        h.state_mut().save_tick(false, Instant::now());
        drop(h);

        // A lock on the file keeps the thread waiting, so the screen shows.
        let lock = rusqlite::Connection::open(&path).unwrap();
        lock.execute_batch("BEGIN EXCLUSIVE").unwrap();
        // In a window, the start returns before the file opens.
        let mut h = app(dir.path(), layout);
        h.state_mut().headless = false;
        h.state_mut().restore();
        assert_eq!(h.state().opening().as_deref(), Some("Borea"));
        assert!(h.state().session.is_none());
        h.run_steps(2);
        h.get_by_label("Opening Borea…");
        assert!(h.state().session.is_none());
        drop(lock);

        let started = Instant::now();
        while h.state().opening().is_some() {
            std::thread::sleep(Duration::from_millis(1));
            h.step();
            assert!(started.elapsed().as_secs() < 30, "the file did not open");
        }
        assert_eq!(h.state().screen, Screen::Editor);
        assert_eq!(open_path(&h), path);
        assert_eq!(h.state().globe.view, view);
        assert!(h.query_by_label("Opening Borea…").is_none());
    }
}

#[test]
fn a_view_that_moves_goes_to_the_file_one_time_in_a_second() {
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "Borea");
    let mut h = start(dir.path(), Layout::Pad);
    click(&mut h, "Open Borea");
    let now = Instant::now();
    let zoom = |dir: &Path| Resume::read(dir).unwrap().view.unwrap().globe.zoom;
    h.state_mut().save_tick(false, now);
    assert_eq!(zoom(dir.path()), 1.0);

    // A held gesture waits, and a change soon after a write waits.
    h.state_mut().globe.view.zoom = 2.0;
    assert_eq!(h.state_mut().save_tick(true, now), None);
    let wait = h
        .state_mut()
        .save_tick(false, now + Duration::from_millis(400));
    assert_eq!(wait, Some(Duration::from_millis(600)));
    assert_eq!(zoom(dir.path()), 1.0);
    h.state_mut().save_tick(false, now + Duration::from_secs(1));
    assert_eq!(zoom(dir.path()), 2.0);
}

#[test]
fn a_change_that_waits_is_in_the_file_when_the_app_goes_to_the_background() {
    let dir = tempfile::tempdir().unwrap();
    let path = create(dir.path(), "Borea");
    let mut h = start(dir.path(), Layout::Pad);
    click(&mut h, "Open Borea");
    let now = Instant::now();

    // A control is held, so its change waits for its save.
    h.state_mut().doc.project.world.name = "Cassia".to_string();
    h.state_mut().globe.view.zoom = 4.0;
    assert!(h.state_mut().save_tick(true, now).is_some());
    assert_eq!(vale_store::summary(&path).unwrap().name, "Borea");

    h.state_mut().save_waiting().unwrap();
    // The system stops the app with no exit call.
    drop(h);
    assert_eq!(vale_store::summary(&path).unwrap().name, "Cassia");
    let h = start(dir.path(), Layout::Pad);
    assert_eq!(open_path(&h), path);
    assert_eq!(h.state().globe.view.zoom, 4.0);
}

#[test]
fn the_save_command_saves_a_change_that_waits_in_both_layouts() {
    for layout in [Layout::Pad, Layout::Plain] {
        let dir = tempfile::tempdir().unwrap();
        let path = create(dir.path(), "Borea");
        let mut h = start(dir.path(), layout);
        assert_eq!(h.state().save_mark(Instant::now()), None, "no open project");
        click(&mut h, "Open Borea");
        assert_eq!(h.state().save_mark(Instant::now()), Some(SaveMark::Saved));

        h.state_mut().doc.project.world.name = "Cassia".to_string();
        let now = Instant::now();
        assert!(h.state_mut().save_tick(false, now).is_some());
        assert_eq!(h.state().save_mark(now), Some(SaveMark::Saving));
        assert_eq!(vale_store::summary(&path).unwrap().name, "Borea");

        match layout {
            Layout::Plain | Layout::Desktop => click(&mut h, FILE_MENU),
            Layout::Pad => click(&mut h, WORLDS),
        }
        // The desktop row also has the text of its shortcut.
        h.get_by_label_contains(SAVE).click();
        run(&mut h);
        assert_eq!(vale_store::summary(&path).unwrap().name, "Cassia");
        assert_eq!(h.state().status, "Saved Cassia");
        // The mark turns for a short time, and then it is a tick.
        let now = Instant::now();
        assert_eq!(h.state().save_mark(now), Some(SaveMark::Saving));
        let later = now + SAVE_MARK_TIME;
        assert_eq!(h.state().save_mark(later), Some(SaveMark::Saved));
    }
}

#[test]
fn the_pad_save_mark_shows_only_while_a_change_waits() {
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "Borea");
    let mut h = start(dir.path(), Layout::Pad);
    click(&mut h, "Open Borea");
    assert!(
        h.query_by_label(SAVING).is_none(),
        "the file holds each change"
    );

    h.state_mut().doc.project.world.name = "Cassia".to_string();
    assert!(h.state_mut().save_tick(false, Instant::now()).is_some());
    run(&mut h);
    assert!(h.query_by_label(SAVING).is_some());
}

#[test]
fn the_save_mark_turns_after_an_automatic_save() {
    let dir = tempfile::tempdir().unwrap();
    let path = create(dir.path(), "Borea");
    let mut h = start(dir.path(), Layout::Pad);
    click(&mut h, "Open Borea");
    let now = Instant::now();
    h.state_mut().doc.project.world.name = "Cassia".to_string();
    h.state_mut().save_tick(false, now);
    let saved = now + SAVE_DELAY;
    // The tick asks for a frame at the end of the turn of the mark.
    assert_eq!(h.state_mut().save_tick(false, saved), Some(SAVE_MARK_TIME));
    h.state().session.as_ref().unwrap().wait_for_save();
    assert_eq!(vale_store::summary(&path).unwrap().name, "Cassia");
    assert_eq!(h.state().save_mark(saved), Some(SaveMark::Saving));
    assert_eq!(
        h.state().save_mark(saved + SAVE_MARK_TIME),
        Some(SaveMark::Saved)
    );
}

/// Sends a double tap of the pen.
fn double_tap(h: &mut App, switch: PenSwitch) {
    let queue = h.state_mut().globe.pen.queue.get_or_insert_default();
    queue.push_switch(switch);
    run(h);
}

/// Chooses a brush mode, as the tool strip does.
fn choose_mode(h: &mut App, mode: Mode) {
    let globe = &mut h.state_mut().globe;
    globe.tool = Tool::Brush;
    globe.brush.mode = mode;
    run(h);
}

#[test]
fn the_pencil_switches_tools_and_each_tool_keeps_its_settings_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "Aurelia");
    let mut h = start(dir.path(), Layout::Pad);
    click(&mut h, "Open Aurelia");
    h.state_mut().add_height();
    run(&mut h);
    assert!(h.state().globe.paintable);

    // Raise a range with a large brush, then choose Smooth and make the
    // brush small.
    choose_mode(&mut h, Mode::Raise);
    h.state_mut().globe.brush.size_points = 150.0;
    run(&mut h);
    choose_mode(&mut h, Mode::Smooth);
    assert_eq!(h.state().globe.brush.size_points, 36.0, "a new mode");
    h.state_mut().globe.brush.size_points = 8.0;
    h.state_mut().globe.brush.hardness = 0.9;
    run(&mut h);

    let brush = |h: &App| {
        (
            h.state().globe.brush.mode,
            h.state().globe.brush.size_points,
        )
    };
    double_tap(&mut h, PenSwitch::Last);
    assert_eq!(brush(&h), (Mode::Raise, 150.0));
    double_tap(&mut h, PenSwitch::Last);
    assert_eq!(brush(&h), (Mode::Smooth, 8.0));
    double_tap(&mut h, PenSwitch::Eraser);
    assert_eq!(brush(&h), (Mode::Raise, 150.0));
    double_tap(&mut h, PenSwitch::Eraser);
    assert_eq!(brush(&h), (Mode::Lower, 36.0));

    // The Atlas workspace has no switch.
    h.state_mut().workspace = Workspace::Atlas;
    double_tap(&mut h, PenSwitch::Last);
    assert_eq!(brush(&h), (Mode::Lower, 36.0));
    h.state_mut().workspace = Workspace::Globe;
    run(&mut h);

    // The system stops the app with no exit call.
    h.state_mut().save_tick(false, Instant::now());
    drop(h);

    let mut h = start(dir.path(), Layout::Pad);
    assert_eq!(h.state().screen, Screen::Editor);
    choose_mode(&mut h, Mode::Smooth);
    assert_eq!(brush(&h), (Mode::Smooth, 8.0));
    assert_eq!(h.state().globe.brush.hardness, 0.9);
    choose_mode(&mut h, Mode::Raise);
    assert_eq!(brush(&h), (Mode::Raise, 150.0));
}

#[cfg(unix)]
#[test]
fn a_save_that_failed_shows_a_banner_at_the_top_in_both_workspaces_of_the_ipad_layout() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "Borea");
    let mut h = start(dir.path(), Layout::Pad);
    click(&mut h, "Open Borea");
    assert_eq!(h.state().pad.banner, None);
    // A save that runs shows nothing.
    h.state_mut().doc.project.world.name = "Cassia".to_string();
    let now = Instant::now();
    h.state_mut().save_tick(false, now);
    run(&mut h);
    assert_eq!(h.state().save_mark(now), Some(SaveMark::Saving));
    assert_eq!(h.state().pad.banner, None);
    // The folder takes no new file, so the save fails.
    let mode = |m| std::fs::Permissions::from_mode(m);
    std::fs::set_permissions(dir.path(), mode(0o555)).unwrap();
    h.state_mut().save_tick(false, now + SAVE_DELAY);
    // The save runs on its thread, and the next tick gives its result.
    h.state().session.as_ref().unwrap().wait_for_save();
    std::fs::set_permissions(dir.path(), mode(0o755)).unwrap();
    h.state_mut().save_tick(false, now + SAVE_DELAY);
    assert_eq!(h.state().save_mark(now), Some(SaveMark::Failed));
    for workspace in [Workspace::Globe, Workspace::Atlas] {
        h.state_mut().workspace = workspace;
        run(&mut h);
        let banner = h.state().pad.banner.expect("a banner");
        let rects = h.state().pad.rects.unwrap();
        // The banner is at the top center, below the top row.
        assert_eq!(banner.top(), rects.column_top, "{workspace:?}");
        let middle = rects.screen.center().x;
        assert!((banner.center().x - middle).abs() < 1.0, "{workspace:?}");
    }
}

#[test]
fn the_tool_the_brush_mode_and_each_brush_setting_are_the_same_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    create(dir.path(), "Aurelia");
    let mut h = start(dir.path(), Layout::Pad);
    click(&mut h, "Open Aurelia");
    h.state_mut().add_height();
    run(&mut h);
    choose_mode(&mut h, Mode::Noise);
    let globe = &mut h.state_mut().globe;
    globe.brush.size_points = 90.0;
    globe.brush.shape = 0.7;
    globe.brush.terrace_step_m = 350.0;
    run(&mut h);
    h.state_mut().globe.tool = Tool::Measure;
    run(&mut h);

    // The system stops the app with no exit call.
    h.state_mut().save_tick(false, Instant::now());
    drop(h);

    let h = start(dir.path(), Layout::Pad);
    let globe = &h.state().globe;
    assert_eq!(globe.tool, Tool::Measure);
    assert_eq!(globe.brush.mode, Mode::Noise);
    assert_eq!(globe.brush.size_points, 90.0);
    assert_eq!(globe.brush.shape, 0.7);
    assert_eq!(globe.brush.terrace_step_m, 350.0);
}
