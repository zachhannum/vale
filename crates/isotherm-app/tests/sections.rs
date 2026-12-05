//! The section rail and its cards with no GPU: the cells, the sliders with
//! the mark of the Earth, and the undo steps.

use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{
    CLOSEST_APPROACH, DOCK, FREE, GRATICULE, HUMIDITY, IsothermApp, LOCKED, Layout, ORBIT_FIGURE,
    OrbitFigure, PANELS, PROJECTION, REDO, TILT_FIGURE, UNDO, VIEW, humidity_name, star_name,
};
use isotherm_app::document::Document;
use isotherm_app::headless::harness_with;
use isotherm_app::settings::{Section, Setting};
use isotherm_store::WorldFile;
use isotherm_world::presets::{AU_M, StarPreset};
use isotherm_world::{Humidity, Planet, World};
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

/// Presses a slider and moves it to the right by a quarter of its width,
/// and calls `held` while the press lasts.
fn hold_slider(h: &mut H, label: &str, mut held: impl FnMut(&mut H)) {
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
    h.step();
    held(h);
    h.event(button(from + by, false));
    h.run_steps(2);
}

fn orbit_figure(h: &H) -> OrbitFigure {
    h.ctx
        .data(|d| d.get_temp::<OrbitFigure>(egui::Id::new(ORBIT_FIGURE)))
        .expect("the orbit figure shows")
}

fn tilt_figure(h: &H) -> f32 {
    h.ctx
        .data(|d| d.get_temp::<f32>(egui::Id::new(TILT_FIGURE)))
        .expect("the tilt figure shows")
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
}

/// A press and a release at `pos`.
fn tap_at(h: &mut H, pos: egui::Pos2) {
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(pos));
    h.event(button(true));
    h.step();
    h.event(button(false));
    h.run_steps(2);
}

#[test]
fn a_press_outside_the_card_closes_it_and_a_press_inside_does_not() {
    let mut h = harness(
        IsothermApp::sample(Layout::Pad).unwrap(),
        Some(Section::Air),
    );
    let air = card(&h, Section::Air.card_id()).expect("the Air card");
    tap_at(&mut h, air.center());
    assert_eq!(h.state().open_section, Some(Section::Air));
    tap_at(&mut h, egui::pos2(PAD.0 / 2.0, PAD.1 / 2.0));
    assert_eq!(h.state().open_section, None);
    assert!(card(&h, Section::Air.card_id()).is_none());
}

#[test]
fn a_section_card_opens_beside_its_cell_and_has_no_close_button() {
    for section in [Section::Terrain, Section::Air, Section::Presets] {
        let h = harness(IsothermApp::sample(Layout::Pad).unwrap(), Some(section));
        let rect = card(&h, section.card_id()).expect("the card");
        let cell = control(&h, section.name()).unwrap();
        assert!(rect.left() > cell.right(), "{section:?}");
        // Beside the cell: the card starts at the cell, or higher where
        // the room below ends.
        assert!(rect.top() <= cell.top() + 0.5, "{section:?}");
        assert!(rect.bottom() >= cell.bottom(), "{section:?}");
        let close = h
            .state()
            .controls
            .iter()
            .any(|c| c.name.contains("Close") && rect.intersects(c.rect));
        assert!(!close, "{section:?}");
    }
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

/// The circles that the rail paints.
fn rail_circles(h: &H) -> usize {
    let layer = egui::LayerId::new(egui::Order::Middle, egui::Id::new("rail"));
    h.ctx.graphics(|g| {
        g.get(layer).map_or(0, |list| {
            list.all_entries()
                .filter(|c| matches!(c.shape, egui::Shape::Circle(_)))
                .count()
        })
    })
}

#[test]
fn no_cell_has_a_dot_when_its_section_differs_from_earth() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_with_file(dir.path()), Some(Section::Rotation));
    h.state_mut().doc.world.terrain.sea_level_m = 200.0;
    drag_slider(&mut h, Setting::Tilt.label());
    assert_ne!(
        planet(&h).rotation.tilt_deg,
        Planet::earth().rotation.tilt_deg
    );
    assert_eq!(rail_circles(&h), 0);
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
fn the_orbit_figure_follows_a_drag_of_the_distance_and_the_eccentricity_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_with_file(dir.path()), Some(Section::Orbit));
    let before = orbit_figure(&h);
    let near = |f: &OrbitFigure| (f.star.x - f.closest.x) / f.scale;
    assert!((near(&before) - 0.9833).abs() < 1e-3);
    for label in [Setting::Distance.label(), Setting::Eccentricity.label()] {
        let mut seen = None;
        hold_slider(&mut h, label, |h| {
            assert_ne!(saved_planet(h), planet(h), "the drag lasts");
            seen = Some((orbit_figure(h), planet(h)));
        });
        let (figure, held) = seen.unwrap();
        assert_ne!(figure, before);
        // The closest approach is a (1 − e) from the star, in AU.
        let a = held.orbit.semi_major_m / AU_M;
        let e = held.orbit.eccentricity;
        assert!((f64::from(near(&figure)) - a * (1.0 - e)).abs() < 1e-3);
    }
}

#[test]
fn the_tilt_figure_follows_a_drag_of_the_tilt_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_with_file(dir.path()), Some(Section::Rotation));
    assert!((tilt_figure(&h) - 23.44).abs() < 1e-3);
    hold_slider(&mut h, Setting::Tilt.label(), |h| {
        assert_ne!(saved_planet(h), planet(h), "the drag lasts");
        let tilt = planet(h).rotation.tilt_deg as f32;
        assert!(tilt > 30.0);
        assert_eq!(tilt_figure(h), tilt);
    });
}

#[test]
fn the_air_card_shows_the_greenhouse_warming() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_with_file(dir.path()), Some(Section::Air));
    let earth = h.state().greenhouse_text();
    // 33 K of Pierrehumbert (2010), within the 2 K of the estimate.
    assert!(
        ["+31 °C", "+32 °C", "+33 °C", "+34 °C", "+35 °C"].contains(&earth.as_str()),
        "{earth}"
    );
    h.get_by_label(&earth);
    drag_slider(&mut h, "CO₂");
    let more = h.state().greenhouse_text();
    assert_ne!(more, earth);
    h.get_by_label(&more);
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

#[test]
fn the_air_card_sets_the_humidity() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(app_with_file(dir.path()), Some(Section::Air));
    let label = h
        .output()
        .shapes
        .iter()
        .any(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => text.galley.text() == HUMIDITY,
            _ => false,
        });
    assert!(label);
    for humidity in Humidity::ALL {
        h.get_by_label(humidity_name(humidity));
    }
    // The row of the humidity is above the sliders, at the height of a
    // touch control.
    let row = control(&h, "Wetter").expect("a control of the humidity");
    assert!(row.bottom() < h.get_by_label("Surface pressure").rect().top());
    assert!(row.height() >= 36.0, "{row:?}");
    click(&mut h, "Wetter");
    assert_eq!(planet(&h).atmosphere.humidity, Humidity::Wetter);
    assert_eq!(saved_planet(&h).atmosphere.humidity, Humidity::Wetter);
    click(&mut h, "Drier");
    assert_eq!(planet(&h).atmosphere.humidity, Humidity::Drier);
    // Each tap is one undo step.
    click(&mut h, UNDO);
    assert_eq!(planet(&h).atmosphere.humidity, Humidity::Wetter);
    click(&mut h, UNDO);
    assert_eq!(planet(&h), Planet::earth());
    assert!(!h.state().doc.can_undo());
    click(&mut h, REDO);
    assert_eq!(planet(&h).atmosphere.humidity, Humidity::Wetter);
}
