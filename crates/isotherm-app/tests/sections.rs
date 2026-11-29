//! The section rail and its cards with no GPU: the cells, the sliders with
//! the mark of the Earth, the dots, and the undo steps.

use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{
    CLOSE, CLOSEST_APPROACH, DOCK, FREE, GRATICULE, IsothermApp, LOCKED, Layout, PANELS,
    PROJECTION, REDO, UNDO, VIEW, star_name,
};
use isotherm_app::document::Document;
use isotherm_app::headless::harness_with;
use isotherm_app::settings::{Section, Setting};
use isotherm_store::WorldFile;
use isotherm_world::presets::{AU_M, StarPreset};
use isotherm_world::{Planet, World};
use vale_shell::pad::number::mark_name;

type H = egui_kittest::Harness<'static, IsothermApp>;

const PAD: (f32, f32) = (1194.0, 834.0);

/// The app with a new world file in `dir`, in the pad layout.
fn app_with_file(dir: &std::path::Path) -> IsothermApp {
    let path = dir.join("world.gpkg");
    WorldFile::create(&path, &World::flat("Test", Planet::earth(), 16), "").unwrap();
    IsothermApp::new(Document::open(&path).unwrap(), Layout::Pad)
}

fn harness(app: IsothermApp, section: Option<Section>) -> H {
    let mut app = app;
    app.open_section = section;
    let mut h = harness_with(PAD, app);
    h.run_steps(3);
    h
}

fn click(h: &mut H, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
}

fn control(h: &H, name: &str) -> Option<egui::Rect> {
    h.state()
        .controls
        .iter()
        .find(|c| c.name == name)
        .map(|c| c.rect)
}

fn card(h: &H, id: &str) -> Option<egui::Rect> {
    h.state()
        .cards
        .iter()
        .find(|(n, _)| *n == id)
        .map(|(_, r)| *r)
}

/// Drags a slider to the right by a quarter of its width.
fn drag_slider(h: &mut H, label: &str) {
    let rect = h.get_by_label(label).rect();
    let from = rect.center();
    let by = egui::vec2(rect.width() / 4.0, 0.0);
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(from));
    h.event(button(from, true));
    h.step();
    for i in 1..=6 {
        h.event(egui::Event::PointerMoved(from + by * (i as f32 / 6.0)));
        h.step();
    }
    h.event(button(from + by, false));
    h.run_steps(2);
}

fn planet(h: &H) -> Planet {
    h.state().doc.world.planet.clone()
}

/// The planet in the world file.
fn saved_planet(h: &H) -> Planet {
    let path = h.state().doc.path.clone().unwrap();
    WorldFile::open(&path).unwrap().1.planet
}

#[test]
fn the_rail_has_a_cell_for_each_section_and_moons_is_hidden() {
    let h = harness(IsothermApp::sample(Layout::Pad).unwrap(), None);
    for section in Section::ALL {
        let shown = control(&h, section.name()).is_some();
        assert_eq!(shown, section != Section::Moons, "{section:?}");
    }
    // The cells are in the order of the rail, and Presets is last.
    let y = |s: Section| control(&h, s.name()).unwrap().top();
    assert!(y(Section::Terrain) < y(Section::Star));
    assert!(y(Section::Air) < y(Section::Presets));
}

#[test]
fn a_tap_opens_closes_and_swaps_the_card() {
    let mut h = harness(IsothermApp::sample(Layout::Pad).unwrap(), None);
    click(&mut h, "Star");
    assert_eq!(h.state().open_section, Some(Section::Star));
    let star = card(&h, Section::Star.card_id()).expect("the Star card");
    let rail = card(&h, "rail").unwrap();
    assert!(star.left() > rail.right());
    click(&mut h, "Orbit");
    assert_eq!(h.state().open_section, Some(Section::Orbit));
    assert!(card(&h, Section::Star.card_id()).is_none());
    click(&mut h, "Orbit");
    assert_eq!(h.state().open_section, None);
    click(&mut h, "Air");
    click(&mut h, CLOSE);
    assert_eq!(h.state().open_section, None);
}

#[test]
fn the_globe_stays_at_the_middle_of_the_window() {
    let mut h = harness(IsothermApp::sample(Layout::Pad).unwrap(), None);
    let middle = egui::pos2(PAD.0 / 2.0, PAD.1 / 2.0);
    assert_eq!(h.state().globe.rect.center(), middle);
    click(&mut h, "Rotation");
    assert_eq!(h.state().globe.rect.center(), middle);
    click(&mut h, DOCK);
    assert!(!h.state().dock_open);
    assert_eq!(h.state().globe.rect.center(), middle);
    click(&mut h, DOCK);
    assert!(h.state().dock_open);
    assert_eq!(h.state().globe.rect.center(), middle);
}

#[test]
fn each_slider_shows_the_earth_value_as_a_tick() {
    let mut app = IsothermApp::sample(Layout::Pad).unwrap();
    // A planet far from the Earth, so the marks are not at the thumbs.
    app.doc.world.planet.rotation.tilt_deg = 90.0;
    app.doc.world.planet.atmosphere.co2_ppm = 10_000.0;
    let mut h = harness(app, None);
    for setting in Setting::ALL {
        h.state_mut().open_section = Some(setting.section());
        h.run_steps(2);
        let slider = control(&h, setting.label()).unwrap_or_else(|| panic!("{setting:?}"));
        let mark = control(&h, &mark_name(setting.label())).expect("a mark");
        let (lo, hi, log) = setting.range();
        let place = |v: f64| match log {
            true => (v.ln() - lo.ln()) / (hi.ln() - lo.ln()),
            false => (v - lo) / (hi - lo),
        };
        let x = slider.left() + place(setting.earth()) as f32 * slider.width();
        let half = mark.width() / 2.0;
        let x = x.clamp(slider.left() + half, slider.right() - half);
        assert!(
            (mark.center().x - x).abs() < 16.0,
            "{setting:?}: the mark at {} is not at {x}",
            mark.center().x
        );
    }
}

#[test]
fn a_cell_has_a_dot_when_its_section_differs_from_earth() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_with_file(dir.path()), Some(Section::Rotation));
    for section in Section::ALL {
        assert!(card(&h, section.dot_id()).is_none(), "{section:?}");
    }
    drag_slider(&mut h, Setting::Tilt.label());
    let dot = card(&h, Section::Rotation.dot_id()).expect("the dot of Rotation");
    assert!(control(&h, "Rotation").unwrap().contains(dot.center()));
    assert!(card(&h, Section::Star.dot_id()).is_none());
    click(&mut h, UNDO);
    assert!(card(&h, Section::Rotation.dot_id()).is_none());
}

#[test]
fn the_star_card_sets_the_type_the_temperature_and_the_luminosity() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_with_file(dir.path()), Some(Section::Star));
    for name in ["F", "G", "K", "M"] {
        h.get_by_label(&star_name(name));
    }
    h.get_by_label(Setting::Temperature.label());
    h.get_by_label(Setting::Luminosity.label());
    click(&mut h, &star_name("M"));
    assert!(StarPreset::M.matches(&planet(&h)));
    assert_eq!(planet(&h).orbit, Planet::earth().orbit);
    assert!(StarPreset::M.matches(&saved_planet(&h)));
    drag_slider(&mut h, Setting::Temperature.label());
    assert_eq!(StarPreset::of(&planet(&h)), None);
}

#[test]
fn the_orbit_card_sets_the_distance_the_eccentricity_and_the_closest_approach() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_with_file(dir.path()), Some(Section::Orbit));
    h.get_by_label(Setting::Distance.label());
    h.get_by_label(Setting::Eccentricity.label());
    assert_eq!(isotherm_sim::sun::closest_approach_month(&planet(&h)), 0);
    click(&mut h, CLOSEST_APPROACH);
    h.get_by_label("January");
    click(&mut h, "July");
    assert_eq!(isotherm_sim::sun::closest_approach_month(&planet(&h)), 6);
    assert!(h.state().doc.can_undo());
    click(&mut h, UNDO);
    assert_eq!(planet(&h), Planet::earth());
}

#[test]
fn the_rotation_card_sets_the_tilt_the_day_and_the_lock() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_with_file(dir.path()), Some(Section::Rotation));
    h.get_by_label(Setting::Tilt.label());
    h.get_by_label(Setting::DayLength.label());
    h.get_by_label(FREE);
    click(&mut h, LOCKED);
    assert!(planet(&h).is_locked());
    assert!(h.query_by_label(Setting::DayLength.label()).is_none());
    // A new distance keeps the lock.
    click(&mut h, "Orbit");
    drag_slider(&mut h, Setting::Distance.label());
    assert!(planet(&h).orbit.semi_major_m > AU_M);
    assert!(planet(&h).is_locked());
    click(&mut h, "Rotation");
    click(&mut h, FREE);
    assert!(!planet(&h).is_locked());
    assert!((planet(&h).solar_day_s() - 86_400.0).abs() < 1e-3);
}

#[test]
fn the_air_card_sets_the_surface_pressure_and_the_co2() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_with_file(dir.path()), Some(Section::Air));
    h.get_by_label("Surface pressure");
    drag_slider(&mut h, "CO₂");
    assert!(planet(&h).atmosphere.co2_ppm > 280.0);
    assert_eq!(saved_planet(&h), planet(&h));
}

#[test]
fn a_slider_drag_changes_the_planet_and_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_with_file(dir.path()), Some(Section::Rotation));
    drag_slider(&mut h, Setting::Tilt.label());
    let tilt = planet(&h).rotation.tilt_deg;
    assert!(tilt > 40.0, "{tilt}");
    assert_eq!(saved_planet(&h).rotation.tilt_deg, tilt);
    click(&mut h, UNDO);
    assert_eq!(planet(&h).rotation.tilt_deg, 23.44);
    assert!(!h.state().doc.can_undo());
    click(&mut h, REDO);
    assert_eq!(planet(&h).rotation.tilt_deg, tilt);
}

#[test]
fn the_sample_world_changes_in_memory() {
    let mut h = harness(
        IsothermApp::sample(Layout::Pad).unwrap(),
        Some(Section::Star),
    );
    click(&mut h, &star_name("F"));
    assert!(StarPreset::F.matches(&planet(&h)));
    assert!(!h.state().doc.can_undo());
}

#[test]
fn the_view_button_opens_the_view_popover() {
    let mut h = harness(IsothermApp::sample(Layout::Pad).unwrap(), None);
    assert!(h.query_by_label("Flat").is_none());
    click(&mut h, VIEW);
    h.get_by_label("Globe");
    assert!(h.query_by_label(PROJECTION).is_none());
    assert!(h.state().globe.graticule);
    click(&mut h, GRATICULE);
    assert!(!h.state().globe.graticule);
    click(&mut h, "Flat");
    h.get_by_label(PROJECTION);
    // The popover stays below the actions card, inside the window.
    let menu = card(&h, "view-menu").unwrap();
    let actions = card(&h, "actions").unwrap();
    assert!(menu.top() > actions.bottom());
    assert!(menu.right() <= PAD.0);
}

#[test]
fn the_panels_button_toggles_the_panels_menu() {
    let mut h = harness(IsothermApp::sample(Layout::Pad).unwrap(), None);
    assert!(!h.state().panels_menu);
    click(&mut h, PANELS);
    assert!(h.state().panels_menu);
}
