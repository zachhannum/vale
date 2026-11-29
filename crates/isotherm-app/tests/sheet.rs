//! The compact layout of an iPhone: the top row, the slim legend card, the
//! month bar, and the bottom sheet with its tabs.

mod zonal;

use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{
    BACK, CAPSULE_TEXT, COMPACT_LEGEND, COMPACT_MONTH_BAR, IsothermApp, Layout, PANELS,
    RUN_CLIMATE, SHEET, SheetTab, UNDO, VIEW, WORLDS,
};
use isotherm_app::explore::{self, ANNUAL};
use isotherm_app::headless::harness_with;
use isotherm_app::settings::{Section, Setting};
use isotherm_fields::Period;
use vale_shell::pad::metrics::TOUCH;

type H = egui_kittest::Harness<'static, IsothermApp>;

const PHONE: (f32, f32) = (393.0, 852.0);

fn safe_area() -> egui::SafeAreaInsets {
    egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: 59.0,
        bottom: 34.0,
    })
}

fn phone_app() -> IsothermApp {
    let mut app = IsothermApp::sample(Layout::Pad).expect("the sample world reads");
    app.set_means(Some(zonal::zonal_means()));
    app.safe_area = Some(safe_area());
    app
}

fn phone_with(app: IsothermApp) -> H {
    let mut h = harness_with(PHONE, app);
    h.run_steps(3);
    h
}

fn phone(page: Option<Section>) -> H {
    let mut app = phone_app();
    app.sheet_page = page;
    phone_with(app)
}

fn card(h: &H, id: &str) -> egui::Rect {
    let cards = &h.state().cards;
    let card = cards.iter().find(|(name, _)| *name == id);
    card.unwrap_or_else(|| panic!("a card {id}")).1
}

fn sheet(h: &H) -> egui::Rect {
    card(h, SHEET)
}

fn has_control(h: &H, name: &str) -> bool {
    h.state().controls.iter().any(|c| c.name == name)
}

fn control(h: &H, name: &str) -> egui::Rect {
    let controls = &h.state().controls;
    let control = controls.iter().find(|c| c.name == name);
    control.unwrap_or_else(|| panic!("a control {name}")).rect
}

/// The header of the sheet, from its control.
fn header(h: &H) -> egui::Rect {
    let controls = &h.state().controls;
    let names = ["Collapse sheet", "Expand sheet"];
    let control = controls.iter().find(|c| names.contains(&c.name.as_str()));
    control.expect("a sheet header").rect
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
        touch(
            h,
            egui::TouchPhase::Move,
            from + egui::vec2(0.0, dy * i as f32 / 6.0),
        );
        h.step();
    }
    touch(h, egui::TouchPhase::End, from + egui::vec2(0.0, dy));
    h.run_steps(60);
}

/// A tap on the grabber of the sheet, above the tabs.
fn tap_grabber(h: &mut H) {
    let header = header(h);
    tap(h, egui::pos2(header.center().x, header.top() + 6.0));
}

fn drag_header(h: &mut H, dy: f32) {
    let at = header(h).center();
    drag(h, at, dy);
}

#[test]
fn the_sheet_has_the_tabs_planet_layers_point_and_run() {
    let mut h = phone(None);
    for tab in SheetTab::ALL {
        assert!(has_control(&h, tab.name()), "{tab:?}");
    }
    assert_eq!(h.state().sheet_tab, SheetTab::Planet);
    assert!(has_control(&h, "Terrain"));
    tap_control(&mut h, "Layers");
    assert_eq!(h.state().sheet_tab, SheetTab::Layers);
    assert!(!has_control(&h, "Terrain"), "the Planet rows hide");
    assert!(has_control(
        &h,
        &isotherm_app::app::layer_control(explore::Layer::Temperature)
    ));
    tap_control(&mut h, "Run");
    assert_eq!(h.state().sheet_tab, SheetTab::Run);
    tap_control(&mut h, "Point");
    assert_eq!(h.state().sheet_tab, SheetTab::Point);
    tap_control(&mut h, "Planet");
    assert!(has_control(&h, "Terrain"));
}

#[test]
fn the_tabs_show_the_bodies_of_the_panels() {
    for tab in [SheetTab::Layers, SheetTab::Point, SheetTab::Run] {
        let mut app = phone_app();
        app.explore.pin = Some(vale_terrain::math::lonlat_to_dir(10.0, 20.0));
        app.sheet_tab = tab;
        let h = phone_with(app);
        match tab {
            SheetTab::Layers => assert!(has_control(
                &h,
                &isotherm_app::app::layer_control(isotherm_app::explore::Layer::Terrain)
            )),
            SheetTab::Point => assert!(painted_text(&h, isotherm_app::app::PLACE)),
            _ => assert!(painted_text(&h, isotherm_app::app::QUALITY)),
        }
    }
}

#[test]
fn a_tap_on_the_grabber_collapses_and_expands_the_sheet() {
    let mut h = phone(None);
    let open = sheet(&h);
    tap_grabber(&mut h);
    assert!(h.state().sheet_collapsed);
    assert!(!has_control(&h, "Terrain"), "the rows hide");
    let collapsed = sheet(&h);
    assert!(collapsed.height() < open.height() - 100.0, "{collapsed:?}");
    assert_eq!(collapsed.bottom(), open.bottom());
    // The collapsed sheet shows its tabs.
    for tab in SheetTab::ALL {
        assert!(has_control(&h, tab.name()), "{tab:?}");
    }
    tap_grabber(&mut h);
    assert!(!h.state().sheet_collapsed);
    assert!(has_control(&h, "Terrain"));
    assert_eq!(sheet(&h).height(), open.height());
}

#[test]
fn a_tap_on_a_tab_of_the_collapsed_sheet_expands_it() {
    let mut h = phone(None);
    tap_grabber(&mut h);
    assert!(h.state().sheet_collapsed);
    tap_control(&mut h, "Run");
    assert!(!h.state().sheet_collapsed);
    assert_eq!(h.state().sheet_tab, SheetTab::Run);
}

#[test]
fn a_drag_down_collapses_the_sheet_and_a_drag_up_expands_it() {
    let mut h = phone(None);
    drag_header(&mut h, 160.0);
    assert!(h.state().sheet_collapsed);
    assert!(!has_control(&h, "Terrain"));
    drag_header(&mut h, -160.0);
    assert!(!h.state().sheet_collapsed);
    assert!(has_control(&h, "Terrain"));
}

#[test]
fn a_short_drag_keeps_the_sheet_open() {
    let mut h = phone(None);
    let open = sheet(&h);
    drag_header(&mut h, 20.0);
    assert!(!h.state().sheet_collapsed);
    assert_eq!(sheet(&h).height(), open.height());
}

#[test]
fn the_panels_button_collapses_and_expands_the_sheet() {
    let mut h = phone(None);
    tap_control(&mut h, PANELS);
    assert!(h.state().sheet_collapsed);
    tap_control(&mut h, PANELS);
    assert!(!h.state().sheet_collapsed);
}

#[test]
fn the_planet_tab_lists_the_sections_with_a_value() {
    let h = phone(None);
    let sections: Vec<Section> = Section::ALL.into_iter().filter(|s| s.visible()).collect();
    let mut last = 0.0;
    for section in &sections {
        let row = control(&h, section.name());
        assert!(row.top() >= last, "{section:?} is in the order of the rail");
        assert!(row.height() >= TOUCH, "{section:?}");
        last = row.bottom();
    }
    // The rows show the values of the planet.
    let earth = isotherm_world::Planet::earth();
    let co2 = Setting::Co2.text(Setting::Co2.get(&earth));
    let distance = Setting::Distance.text(Setting::Distance.get(&earth));
    for value in [co2, distance, "Earth-like".to_owned()] {
        assert!(painted_text(&h, &value), "{value}");
    }
}

/// True if a frame painted `text`.
fn painted_text(h: &H, text: &str) -> bool {
    let shapes = h.output().shapes.clone();
    shapes.iter().any(|clipped| has_text(&clipped.shape, text))
}

fn has_text(shape: &egui::Shape, text: &str) -> bool {
    match shape {
        egui::Shape::Text(t) => t.galley.text() == text,
        egui::Shape::Vec(shapes) => shapes.iter().any(|s| has_text(s, text)),
        _ => false,
    }
}

#[test]
fn a_planet_row_pushes_the_page_of_its_section_and_back_returns() {
    let mut h = phone(None);
    tap_control(&mut h, "Air");
    assert_eq!(h.state().sheet_page, Some(Section::Air));
    h.get_by_label(Setting::Co2.label());
    h.get_by_label(Setting::Pressure.label());
    assert!(!has_control(&h, "Terrain"));
    assert!(has_control(&h, BACK));
    tap_control(&mut h, BACK);
    assert_eq!(h.state().sheet_page, None);
    assert!(has_control(&h, "Terrain"));
    // Presets is a row too.
    tap_control(&mut h, "Presets");
    assert_eq!(h.state().sheet_page, Some(Section::Presets));
    h.get_by_label("Hot house");
}

#[test]
fn the_air_page_shows_its_sliders_in_the_iphone_layout() {
    let h = phone(Some(Section::Air));
    let sheet = sheet(&h);
    for setting in [Setting::Pressure, Setting::Co2] {
        let rect = h.get_by_label(setting.label()).rect();
        assert!(sheet.contains_rect(rect), "{setting:?} {rect:?}");
    }
}

#[test]
fn each_page_of_the_sheet_collapses_it() {
    for page in [None, Some(Section::Terrain), Some(Section::Air)] {
        let mut h = phone(page);
        let open = sheet(&h);
        tap_grabber(&mut h);
        assert!(sheet(&h).height() < open.height(), "{page:?}");
    }
}

#[test]
fn the_month_bar_stays_above_the_sheet() {
    let mut h = phone(None);
    let bar = card(&h, COMPACT_MONTH_BAR);
    assert!(bar.bottom() <= sheet(&h).top(), "{bar:?}");
    tap_grabber(&mut h);
    let collapsed = card(&h, COMPACT_MONTH_BAR);
    assert!(collapsed.bottom() <= sheet(&h).top(), "{collapsed:?}");
    assert!(
        collapsed.top() > bar.top(),
        "the bar moves down with the sheet"
    );
}

#[test]
fn the_month_bar_picks_a_month_and_annual() {
    let mut h = phone(None);
    let track = control(&h, isotherm_app::app::MONTH);
    // The middle of the first month.
    tap(
        &mut h,
        egui::pos2(track.left() + track.width() / 24.0, track.center().y),
    );
    assert_eq!(h.state().explore.period, Period::Month(0));
    tap(&mut h, egui::pos2(track.right() - 2.0, track.center().y));
    assert_eq!(h.state().explore.period, Period::Month(11));
    tap_control(&mut h, ANNUAL);
    assert_eq!(h.state().explore.period, Period::Year);
}

#[test]
fn the_legend_is_a_slim_card_below_the_top_row() {
    let h = phone(None);
    let legend = card(&h, COMPACT_LEGEND);
    let capsule = card(&h, "capsule");
    assert!(legend.top() > capsule.bottom(), "{legend:?}");
    assert!(legend.height() < 100.0, "{legend:?}");
    assert!(legend.bottom() < card(&h, COMPACT_MONTH_BAR).top());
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
        (WORLDS, world),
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
    let mut h = phone(None);
    h.get_by_label(RUN_CLIMATE);
    check_top_row(&h, "no run");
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
fn the_controls_of_each_tab_are_touch_size() {
    for tab in SheetTab::ALL {
        for page in [None, Some(Section::Air), Some(Section::Presets)] {
            if tab != SheetTab::Planet && page.is_some() {
                continue;
            }
            let mut app = phone_app();
            app.sheet_tab = tab;
            app.sheet_page = page;
            let h = phone_with(app);
            for control in &h.state().controls {
                let r = control.rect;
                assert!(
                    r.width() >= TOUCH - 0.01 && r.height() >= TOUCH - 0.01,
                    "{tab:?} {page:?}: {} is {:?}",
                    control.name,
                    r.size()
                );
            }
        }
    }
}

#[test]
fn a_tap_on_the_capsule_text_opens_the_run_tab() {
    let mut app = phone_app();
    app.sheet_collapsed = true;
    app.start_run();
    app.pause();
    let mut h = phone_with(app);
    let text = card(&h, CAPSULE_TEXT).center();
    tap(&mut h, text);
    assert_eq!(h.state().sheet_tab, SheetTab::Run);
    assert!(!h.state().sheet_collapsed);
}

#[test]
fn the_panel_option_picks_the_tab_and_the_section_option_pushes_the_page() {
    use clap::Parser;
    let args = |extra: &[&str]| {
        let mut all = vec!["isotherm-app", "--layout", "pad", "--size", "393x852"];
        all.extend_from_slice(extra);
        isotherm_app::cli::Args::parse_from(all)
    };
    let app = IsothermApp::from_args(&args(&["--panel", "layers"]), None).unwrap();
    assert_eq!(app.sheet_tab, SheetTab::Layers);
    let app = IsothermApp::from_args(&args(&["--panel", "run", "--section", "air"]), None).unwrap();
    assert_eq!(app.sheet_tab, SheetTab::Planet);
    assert_eq!(app.sheet_page, Some(Section::Air));
}
