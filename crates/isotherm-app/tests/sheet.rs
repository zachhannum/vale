//! The compact layout below 600 points: the top row, the section cells in
//! a row card or a rail, the month bar, and the panels in the sheet.

mod zonal;

use eframe::egui;
use egui_kittest::kittest::{NodeT, Queryable};
use isotherm_app::app::{
    CAPSULE_TEXT, COMPACT_MONTH_BAR, IsothermApp, Layout, MONTH, MONTH_KNOB, PANELS, Panel,
    RUN_CLIMATE, SECTION_ROW, SHEET, UNDO, VIEW, WORLD_MENU, WORLDS, layer_control,
};
use isotherm_app::explore::{ANNUAL, Layer};
use isotherm_app::headless::harness_with;
use isotherm_app::settings::{Section, Setting};
use isotherm_fields::Period;
use vale_shell::pad::metrics::TOUCH;

type H = egui_kittest::Harness<'static, IsothermApp>;

const PHONE: (f32, f32) = (393.0, 852.0);
/// The outer screen of iPhone Duo in portrait.
const DUO_OUTER: (f32, f32) = (466.0, 678.0);

fn insets(top: f32, right: f32, bottom: f32) -> egui::SafeAreaInsets {
    egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left: 0.0,
        right,
        top,
        bottom,
    })
}

fn phone_app() -> IsothermApp {
    let mut app = IsothermApp::sample(Layout::Pad).expect("the sample world reads");
    app.set_means(Some(zonal::zonal_means()));
    app.safe_area = Some(insets(59.0, 0.0, 34.0));
    app
}

/// The app on the outer screen of iPhone Duo, with the camera at the top
/// right and the column of the status bar at the right.
fn duo_app() -> IsothermApp {
    let mut app = phone_app();
    app.safe_area = Some(insets(0.0, 84.0, 34.0));
    app.camera = Some(camera());
    app
}

fn camera() -> egui::Rect {
    egui::Rect::from_min_size(egui::pos2(409.0, 9.0), egui::vec2(30.0, 30.0))
}

fn run(app: IsothermApp, size: (f32, f32)) -> H {
    let mut h = harness_with(size, app);
    h.run_steps(3);
    h
}

fn phone_with(app: IsothermApp) -> H {
    run(app, PHONE)
}

/// The phone with the Legend in the sheet, as at the first start.
fn phone() -> H {
    phone_with(phone_app())
}

/// The phone with no panel open.
fn bare_phone() -> H {
    let mut app = phone_app();
    app.dock.close_all();
    phone_with(app)
}

fn find_card(h: &H, id: &str) -> Option<egui::Rect> {
    let cards = &h.state().cards;
    cards.iter().find(|(name, _)| *name == id).map(|(_, r)| *r)
}

fn card(h: &H, id: &str) -> egui::Rect {
    find_card(h, id).unwrap_or_else(|| panic!("a card {id}"))
}

fn has_control(h: &H, name: &str) -> bool {
    h.state().controls.iter().any(|c| c.name == name)
}

fn control(h: &H, name: &str) -> egui::Rect {
    let controls = &h.state().controls;
    let control = controls.iter().find(|c| c.name == name);
    control.unwrap_or_else(|| panic!("a control {name}")).rect
}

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

fn tap(h: &mut H, pos: egui::Pos2) {
    touch(h, egui::TouchPhase::Start, pos);
    h.step();
    touch(h, egui::TouchPhase::End, pos);
    // The spring of the sheet settles.
    h.run_steps(60);
}

fn tap_control(h: &mut H, name: &str) {
    let at = control(h, name).center();
    tap(h, at);
}

/// A drag of a finger by `dy` points from `from`.
fn drag(h: &mut H, from: egui::Pos2, dy: f32) {
    touch(h, egui::TouchPhase::Start, from);
    h.step();
    for i in 1..=6 {
        let at = from + egui::vec2(0.0, dy * i as f32 / 6.0);
        touch(h, egui::TouchPhase::Move, at);
        h.step();
    }
    touch(h, egui::TouchPhase::End, from + egui::vec2(0.0, dy));
    h.run_steps(60);
}

/// The name of the tab of a panel in the header of the sheet.
fn tab(panel: Panel) -> String {
    format!("{} tab", panel.name())
}

/// A point of the header of the sheet of the Legend between the tabs and
/// the Close button.
fn header_point(h: &H) -> egui::Pos2 {
    let close = control(h, "Close Legend");
    egui::pos2(close.left() - 30.0, close.center().y)
}

/// The top of the sheet at its full height on the phone: below the top
/// row.
const FULL_TOP: f32 = 59.0 + 4.0 + 52.0 + 12.0;

#[test]
fn the_legend_is_a_panel_in_the_sheet_at_the_first_start() {
    let h = phone();
    let sheet = card(&h, SHEET);
    assert_eq!(h.state().dock.sheet_panel(), Some(Panel::Legend));
    assert!(has_control(&h, "Close Legend"));
    let legend = card(&h, "legend");
    assert!(sheet.contains_rect(legend), "{legend:?} in {sheet:?}");
    // The section cells are the footer of the sheet.
    let air = control(&h, "Air");
    assert!(sheet.contains_rect(air));
    assert!(air.top() > legend.bottom());
}

#[test]
fn the_open_panels_are_the_tabs_of_the_sheet_and_close_closes_one() {
    let mut h = phone();
    for panel in Panel::ALL {
        assert!(has_control(&h, &tab(panel)), "{panel:?}");
    }
    // A tab opens a menu after a long press, so the tap is an action of
    // the system.
    h.get_by_label(&tab(Panel::Layers)).click();
    h.run_steps(3);
    assert_eq!(h.state().dock.sheet_panel(), Some(Panel::Layers));
    assert!(has_control(&h, &layer_control(Layer::Terrain)));
    tap_control(&mut h, "Close Layers");
    assert!(!h.state().dock.is_open(Panel::Layers));
    assert!(!has_control(&h, &tab(Panel::Layers)));
    // The sheet shows another open panel.
    assert!(find_card(&h, SHEET).is_some());
    for panel in [Panel::Legend, Panel::Point, Panel::Model] {
        assert!(h.state().dock.is_open(panel), "{panel:?}");
    }
}

#[test]
fn the_panels_menu_opens_a_panel_in_the_sheet() {
    let mut h = bare_phone();
    assert!(find_card(&h, SHEET).is_none());
    tap_control(&mut h, PANELS);
    assert!(h.state().panels_menu);
    let menu = card(&h, "panels-menu");
    // The menu is below the top row, inside the margins.
    assert!(menu.top() >= FULL_TOP - 0.5, "{menu:?}");
    assert!(menu.right() <= PHONE.0 - 8.0, "{menu:?}");
    for name in [
        "Legend",
        "Layers",
        "Point",
        "Model",
        "Close all",
        "Reset layout",
    ] {
        assert!(has_control(&h, name), "{name}");
    }
    tap_control(&mut h, "Model");
    assert!(!h.state().panels_menu);
    assert_eq!(h.state().dock.sheet_panel(), Some(Panel::Model));
    card(&h, SHEET);
    assert!(has_control(&h, "Close Model"));
    // A tile of the panel of the sheet closes it.
    tap_control(&mut h, PANELS);
    tap_control(&mut h, "Model");
    assert!(find_card(&h, SHEET).is_none());
    // Reset layout opens the Legend.
    tap_control(&mut h, PANELS);
    tap_control(&mut h, "Reset layout");
    assert_eq!(h.state().dock.sheet_panel(), Some(Panel::Legend));
}

#[test]
fn the_sheet_has_a_full_height_a_half_height_and_a_title_row() {
    let mut tops = Vec::new();
    for offset in [f32::NEG_INFINITY, 0.0, f32::INFINITY] {
        let mut app = phone_app();
        app.sheet.offset = offset;
        let h = phone_with(app);
        tops.push(card(&h, SHEET).top());
    }
    assert_eq!(tops[0], FULL_TOP);
    assert_eq!(tops[1], PHONE.1 - vale_shell::compact::SHEET_HEIGHT);
    // At its title row, the sheet shows its header on the row of the cells.
    let h = bare_phone();
    let row = card(&h, SECTION_ROW);
    assert_eq!(tops[2], row.top() - 52.0);
}

#[test]
fn a_drag_on_the_header_moves_the_sheet_between_its_places() {
    let mut h = phone();
    let half = card(&h, SHEET).top();
    let at = header_point(&h);
    drag(&mut h, at, 250.0);
    let low = card(&h, SHEET).top();
    assert!(low > half + 200.0, "{low}");
    assert!(!has_control(&h, &layer_control(Layer::Terrain)));
    let at = header_point(&h);
    drag(&mut h, at, -250.0);
    assert_eq!(card(&h, SHEET).top(), half);
    let at = header_point(&h);
    drag(&mut h, at, -250.0);
    assert_eq!(card(&h, SHEET).top(), FULL_TOP);
    // A tap on the header moves the sheet to its title row.
    let at = header_point(&h);
    tap(&mut h, at);
    assert_eq!(card(&h, SHEET).top(), low);
}

#[test]
fn below_450_points_the_cells_are_a_row_card_at_the_bottom() {
    let h = bare_phone();
    let row = card(&h, SECTION_ROW);
    // The card is concentric with the corners of the display.
    assert_eq!(row.left(), 16.0);
    assert_eq!(row.right(), PHONE.0 - 16.0);
    assert_eq!(row.bottom(), PHONE.1 - 16.0);
    let names = ["Terrain", "Star", "Orbit", "Rotation", "Air", "Presets"];
    let mut last = 0.0;
    for name in names {
        let cell = control(&h, name);
        assert!(row.contains_rect(cell), "{name} {cell:?}");
        assert!(cell.left() > last, "{name} is in order");
        assert!(cell.bottom() <= PHONE.1 - 34.0, "{name} is above the band");
        last = cell.left();
    }
    assert!(!has_control(&h, "Moons"));
}

#[test]
fn the_sheet_grows_up_from_the_row_card_and_the_cells_keep_their_place() {
    let mut h = bare_phone();
    let row = card(&h, SECTION_ROW);
    let air = control(&h, "Air");
    h.state_mut().open_panel(Panel::Layers);
    h.run_steps(60);
    let sheet = card(&h, SHEET);
    assert_eq!(sheet.bottom(), row.bottom());
    assert_eq!((sheet.left(), sheet.right()), (row.left(), row.right()));
    assert_eq!(control(&h, "Air"), air);
    assert!(find_card(&h, SECTION_ROW).is_none());
}

#[test]
fn a_cell_opens_its_card_above_the_row_and_a_press_outside_closes_it() {
    let mut h = bare_phone();
    tap_control(&mut h, "Air");
    assert_eq!(h.state().open_section, Some(Section::Air));
    let air = card(&h, Section::Air.card_id());
    let row = card(&h, SECTION_ROW);
    assert!(air.bottom() <= row.top() - 12.0 + 0.5, "{air:?}");
    assert!(
        air.left() >= 16.0 && air.right() <= PHONE.0 - 16.0,
        "{air:?}"
    );
    h.get_by_label(Setting::Co2.label());
    h.get_by_label(Setting::Pressure.label());
    // Another cell swaps the card, and the same cell closes it.
    tap_control(&mut h, "Star");
    assert_eq!(h.state().open_section, Some(Section::Star));
    tap_control(&mut h, "Star");
    assert_eq!(h.state().open_section, None);
    tap_control(&mut h, "Air");
    tap(&mut h, egui::pos2(196.0, 300.0));
    assert_eq!(h.state().open_section, None);
}

#[test]
fn the_section_option_opens_its_card_and_the_panel_option_its_panel() {
    use clap::Parser;
    let args = |extra: &[&str]| {
        let mut all = vec!["isotherm-app", "--layout", "pad", "--size", "393x852"];
        all.extend_from_slice(extra);
        isotherm_app::cli::Args::parse_from(all)
    };
    let app = IsothermApp::from_args(&args(&["--panel", "layers"]), None).unwrap();
    assert_eq!(app.dock.sheet_panel(), Some(Panel::Layers));
    let app = IsothermApp::from_args(&args(&["--section", "air"]), None).unwrap();
    assert_eq!(app.open_section, Some(Section::Air));
    let app = IsothermApp::from_args(&args(&["--sheet-detent", "title"]), None).unwrap();
    assert_eq!(app.sheet.offset, f32::INFINITY);
    let mut app = phone_app();
    app.open_section = Some(Section::Air);
    let h = phone_with(app);
    card(&h, Section::Air.card_id());
}

/// The outer screen of iPhone Duo with the Layers panel open.
fn duo() -> H {
    let mut app = duo_app();
    app.open_panel(Panel::Layers);
    run(app, DUO_OUTER)
}

#[test]
fn on_the_outer_screen_of_iphone_duo_the_cells_are_a_rail_beside_the_camera() {
    let h = duo();
    let rail = card(&h, "rail");
    let camera = camera();
    // The rail is in the column of the status bar, below the camera, and
    // concentric with the corner of the display.
    assert_eq!(rail.right(), DUO_OUTER.0 - 22.0);
    assert!(rail.right() > DUO_OUTER.0 - 84.0);
    assert!(rail.top() >= camera.bottom() + 8.0, "{rail:?}");
    assert_eq!(rail.bottom(), DUO_OUTER.1 - 22.0);
    for name in ["Terrain", "Star", "Orbit", "Rotation", "Air", "Presets"] {
        let cell = control(&h, name);
        assert!(rail.contains_rect(cell), "{name} {cell:?}");
        assert!(cell.bottom() <= DUO_OUTER.1 - 34.0, "{name}");
    }
    // No control is under the camera.
    for c in &h.state().controls {
        assert!(!c.rect.intersects(camera), "{} {:?}", c.name, c.rect);
    }
    // The sheet, the month bar, and the actions card reach the rail, so
    // nothing in the right column is left empty.
    let sheet = card(&h, SHEET);
    assert_eq!(sheet.right(), rail.left() - 8.0);
    assert_eq!(sheet.bottom(), rail.bottom());
    let bar = card(&h, COMPACT_MONTH_BAR);
    assert_eq!(bar.right(), rail.left() - 8.0);
    let actions = card(&h, "actions");
    assert_eq!(actions.right(), rail.left() - 8.0);
    assert!(actions.right() <= camera.left() - 8.0);
    let world = card(&h, "world-menu-card");
    let capsule = card(&h, "capsule");
    assert!(world.right() < capsule.left() && capsule.right() < actions.left());
    assert_eq!(capsule.top(), world.top());
}

#[test]
fn a_cell_of_the_rail_opens_its_card_at_the_left_of_the_rail() {
    let mut h = duo();
    tap_control(&mut h, "Air");
    let air = card(&h, Section::Air.card_id());
    let rail = card(&h, "rail");
    assert_eq!(air.right(), rail.left() - 12.0);
    assert!(air.left() >= 22.0 - 0.5, "{air:?}");
    tap(&mut h, egui::pos2(200.0, 200.0));
    assert_eq!(h.state().open_section, None);
}

#[test]
fn the_month_bar_has_a_slot_for_the_year_at_the_end_of_its_track() {
    let mut h = phone();
    let bar = card(&h, COMPACT_MONTH_BAR);
    assert!(bar.bottom() <= card(&h, SHEET).top() - 8.0 + 0.5, "{bar:?}");
    let track = control(&h, MONTH);
    let value = |h: &H| h.get_by_label(MONTH).accesskit_node().value();
    tap(&mut h, egui::pos2(track.left() + 6.0, track.center().y));
    assert_eq!(h.state().explore.period, Period::Month(0));
    assert_eq!(value(&h).as_deref(), Some("Jan"));
    let january = card(&h, MONTH_KNOB).center().x;
    tap(&mut h, egui::pos2(track.right() - 2.0, track.center().y));
    assert_eq!(h.state().explore.period, Period::Year);
    assert_eq!(value(&h).as_deref(), Some(ANNUAL));
    let year = card(&h, MONTH_KNOB).center().x;
    assert!(year > january + 200.0, "the knob moves onto the slot");
    // December is before the gap.
    let step = (year - january) / 12.9;
    tap(
        &mut h,
        egui::pos2(year - 0.9 * step - step, track.center().y),
    );
    assert_eq!(h.state().explore.period, Period::Month(11));
    let december = card(&h, MONTH_KNOB).center().x;
    assert!(year - december > 1.5 * step, "a gap is before the year");
}

/// The top row at 393 points with the safe area: the cards hold the
/// controls, and the cards do not overlap.
fn check_top_row(h: &H, what: &str) {
    let world = card(h, "world-menu-card");
    let capsule = card(h, "capsule");
    let actions = card(h, "actions");
    assert!(
        world.right() < capsule.left(),
        "{what}: {world:?} {capsule:?}"
    );
    assert!(
        capsule.right() < actions.left(),
        "{what}: {capsule:?} {actions:?}"
    );
    assert_eq!(
        world.top(),
        capsule.top(),
        "{what}: the capsule is in the row"
    );
    assert_eq!(actions.top(), capsule.top(), "{what}");
    assert!(world.top() >= 59.0, "{what}: the row is in the safe area");
    assert!(actions.right() <= PHONE.0, "{what}");
    for (name, card) in [
        (WORLD_MENU, world),
        (VIEW, world),
        (UNDO, actions),
        (PANELS, actions),
    ] {
        let rect = h.get_by_label(name).rect();
        assert!(card.contains_rect(rect), "{what}: {name}");
    }
}

#[test]
fn the_top_row_fits_an_iphone_in_each_state_of_the_run() {
    let mut h = phone();
    h.get_by_label(RUN_CLIMATE);
    check_top_row(&h, "no run");
    h.state_mut().grid = 8;
    h.state_mut().start_run();
    h.run_steps(2);
    check_top_row(&h, "running");
    h.state_mut().pause();
    h.run_steps(2);
    check_top_row(&h, "paused");
    h.state_mut().doc.world.planet.rotation.tilt_deg = 40.0;
    h.run_steps(2);
    check_top_row(&h, "out of date");
}

#[test]
fn the_world_menu_opens_the_start_screen() {
    let mut h = phone();
    tap_control(&mut h, WORLD_MENU);
    tap_control(&mut h, WORLDS);
    assert_eq!(h.state().screen, isotherm_app::app::Screen::Start);
}

#[test]
fn the_controls_of_each_panel_and_card_are_touch_size() {
    let mut opens: Vec<(Option<Panel>, Option<Section>)> =
        Panel::ALL.into_iter().map(|p| (Some(p), None)).collect();
    opens.extend(
        Section::ALL
            .into_iter()
            .filter(|s| s.visible())
            .map(|s| (None, Some(s))),
    );
    for duo in [false, true] {
        for &(panel, section) in &opens {
            let mut app = if duo { duo_app() } else { phone_app() };
            app.explore.pin = Some(vale_terrain::math::lonlat_to_dir(10.0, 20.0));
            if let Some(panel) = panel {
                app.open_panel(panel);
            }
            app.open_section = section;
            let h = run(app, if duo { DUO_OUTER } else { PHONE });
            for control in &h.state().controls {
                let r = control.rect;
                assert!(
                    r.width() >= TOUCH - 0.01 && r.height() >= TOUCH - 0.01,
                    "{panel:?} {section:?} duo {duo}: {} is {:?}",
                    control.name,
                    r.size()
                );
            }
        }
    }
}

#[test]
fn a_tap_on_the_capsule_text_opens_the_run_panel_in_the_sheet() {
    let mut app = phone_app();
    app.dock.close_all();
    app.grid = 8;
    app.start_run();
    app.pause();
    let mut h = phone_with(app);
    assert!(find_card(&h, SHEET).is_none());
    let text = card(&h, CAPSULE_TEXT).center();
    tap(&mut h, text);
    assert_eq!(h.state().dock.sheet_panel(), Some(Panel::Model));
    card(&h, SHEET);
}
