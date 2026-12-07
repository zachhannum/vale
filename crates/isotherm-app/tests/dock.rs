//! The dock of the pad layout and the month bar with no GPU: the panels
//! Legend, Layers, Point, and Run, the Panels menu, the month bar, the
//! point marker, and the dim globe of a result that is out of date.

mod zonal;

use clap::Parser;
use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{
    ABSORBED, CHART, COASTLINE, CONTOURS, DETAIL, DIM, DOCK, FAILURE_CARD, GLOBAL_MEAN, GRATICULE,
    HEIGHT, IsothermApp, Layout, MARKER, MONTH_BAR, NO_VALUE, OUTGOING, PANELS, PLACE, Panel,
    RIVERS, RUN_CLIMATE, SHOW_REASON, STRIPES, TIMING, VIEW, layer_control, part_seconds_text,
};
use isotherm_app::cli::Args;
use isotherm_app::document::Document;
use isotherm_app::explore::{self, Flow, Layer};
use isotherm_app::headless::harness_with;
use isotherm_app::rivers::{self, MIN_DISCHARGE};
use isotherm_app::run::Simulation;
use isotherm_fields::{Means, Output, Period};
use isotherm_sim::{RunState, STEPS_PER_YEAR};
use isotherm_store::WorldFile;
use isotherm_world::{Planet, World};
use vale_shell::dock::menu::{CLOSE_ALL, RESET_LAYOUT};
use vale_shell::dock::{DOCK_WIDTH, fold_name};
use vale_terrain::math::lonlat_to_dir;
use zonal::{FACE, zonal_means, zonal_means_with_flows, zonal_means_with_ice};

type H = egui_kittest::Harness<'static, IsothermApp>;

const PAD: (f32, f32) = (1194.0, 834.0);

fn harness(app: IsothermApp) -> H {
    let mut h = harness_with(PAD, app);
    h.run_steps(30);
    h
}

fn sample(means: Option<Means>) -> IsothermApp {
    let mut app = IsothermApp::sample(Layout::Pad).expect("the sample world reads");
    app.set_means(means);
    app
}

/// The app with only this panel in the dock, open.
fn only(mut app: IsothermApp, panel: Panel) -> IsothermApp {
    app.dock = vale_shell::dock::Dock::new();
    app.dock.open(panel);
    app
}

fn card(h: &H, id: &str) -> Option<egui::Rect> {
    let cards = &h.state().cards;
    cards.iter().find(|(name, _)| *name == id).map(|(_, r)| *r)
}

fn control(h: &H, name: &str) -> Option<egui::Rect> {
    let controls = &h.state().controls;
    controls.iter().find(|c| c.name == name).map(|c| c.rect)
}

fn click(h: &mut H, label: &str) {
    // A row below the end of a panel scrolls into view first.
    h.get_by_label(label).scroll_to_me();
    h.run_steps(3);
    h.get_by_label(label).click();
    h.run_steps(30);
}

/// The texts that the last frame painted.
fn painted(h: &H) -> Vec<String> {
    h.output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::Text(text) => Some(text.galley.text().to_owned()),
            _ => None,
        })
        .collect()
}

fn button(pos: egui::Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

/// A tap of the mouse at `pos`.
fn tap(h: &mut H, pos: egui::Pos2) {
    h.event(egui::Event::PointerMoved(pos));
    h.event(button(pos, true));
    h.step();
    h.event(button(pos, false));
    h.event(egui::Event::PointerGone);
    h.run_steps(3);
}

/// A drag of the mouse from `from` to `to`.
fn drag(h: &mut H, from: egui::Pos2, to: egui::Pos2) {
    h.event(egui::Event::PointerMoved(from));
    h.event(button(from, true));
    h.step();
    for k in 1..=8 {
        let pos = from + (to - from) * (k as f32 / 8.0);
        h.event(egui::Event::PointerMoved(pos));
        h.step();
    }
    h.event(button(to, false));
    h.run_steps(3);
}

/// The place on the screen of the middle of the globe at the start.
fn start_place(h: &H) -> egui::Pos2 {
    let (lon, lat) = isotherm_app::globe::START;
    h.state()
        .globe
        .project(lonlat_to_dir(lon, lat))
        .expect("visible")
}

/// The face size of the runs of the tests.
const RUN_FACE: usize = 4;

/// The state of a run of one year of the flat world, which the first test
/// that needs it makes.
static YEAR: std::sync::OnceLock<RunState> = std::sync::OnceLock::new();

fn world_file(dir: &std::path::Path) -> IsothermApp {
    let path = dir.join("world.gpkg");
    WorldFile::create(&path, &World::flat("Run", Planet::earth(), 16), "").unwrap();
    let mut app = IsothermApp::new(Document::open(&path).unwrap(), Layout::Pad);
    app.grid = RUN_FACE;
    app
}

/// An app with a world file in `dir` and a paused run of one year.
fn run_app(dir: &std::path::Path) -> IsothermApp {
    let mut app = world_file(dir);
    let year = YEAR.get_or_init(|| {
        let key = app.doc.settings_key(RUN_FACE);
        let mut sim = Simulation::new(&app.doc.world, RUN_FACE, key, false, None);
        sim.run_steps(u64::from(STEPS_PER_YEAR));
        sim.snapshot().unwrap()
    });
    let sim = Simulation::restore(&app.doc.world, year.clone(), false, None).unwrap();
    app.run.borrow_mut().sim = Some(sim);
    app.update_run();
    app
}

#[test]
fn the_dock_holds_the_four_panels_in_order_with_a_header_each() {
    let h = harness(sample(Some(zonal_means())));
    let tops: Vec<f32> = ["legend", "layers", "point", "run"]
        .iter()
        .map(|id| card(&h, id).unwrap_or_else(|| panic!("no pane {id}")).top())
        .collect();
    assert!(tops.windows(2).all(|w| w[0] < w[1]), "{tops:?}");
    for panel in Panel::ALL {
        let folded = h.state().dock.folded(panel);
        h.get_by_label(&fold_name(panel.name(), folded));
    }
    let texts = painted(&h);
    for panel in Panel::ALL {
        assert!(texts.iter().any(|t| t == panel.name()), "{texts:?}");
    }
}

#[test]
fn a_closed_header_shows_a_summary() {
    let mut app = sample(Some(zonal_means()));
    app.explore.pin = Some(lonlat_to_dir(10.0, 20.0));
    let h = harness(app);
    let app = h.state();
    // The Legend is open, and the other panels are closed.
    assert!(!app.dock.folded(Panel::Legend));
    assert_eq!(app.summary(Panel::Legend), "Temperature · July");
    assert_eq!(app.summary(Panel::Layers), "Temperature");
    let point = app.summary(Panel::Point);
    assert!(point.ends_with(" °C"), "{point}");
    let texts = painted(&h);
    for panel in [Panel::Layers, Panel::Point, Panel::Run] {
        let summary = app.summary(panel);
        assert!(texts.contains(&summary), "{summary}: {texts:?}");
    }
}

#[test]
fn the_dock_button_shows_and_hides_the_dock() {
    let mut h = harness(sample(None));
    assert!(card(&h, "legend").is_some());
    click(&mut h, DOCK);
    assert!(!h.state().dock_open);
    assert!(h.state().dock.collapsed);
    assert!(card(&h, "legend").is_none());
    click(&mut h, DOCK);
    assert!(h.state().dock_open);
    assert!(card(&h, "legend").is_some());
}

#[test]
fn the_width_handle_makes_the_dock_wider() {
    let mut h = harness(sample(None));
    let width = h.state().dock.width;
    let handle = control(&h, DOCK_WIDTH).expect("the width handle");
    drag(
        &mut h,
        handle.center(),
        handle.center() - egui::vec2(60.0, 0.0),
    );
    let wider = h.state().dock.width;
    assert!(wider > width + 30.0, "{width} -> {wider}");
}

#[test]
fn the_panels_menu_has_a_tile_for_each_panel_close_all_and_reset_layout() {
    let mut h = harness(sample(None));
    h.state_mut().dock_open = false;
    h.state_mut().panels_menu = true;
    h.run_steps(30);
    for panel in Panel::ALL {
        h.get_by_label(panel.name());
    }
    h.get_by_label(RESET_LAYOUT);
    click(&mut h, CLOSE_ALL);
    assert!(!h.state().panels_menu);
    assert!(h.state().dock.panes.is_empty());
    click(&mut h, PANELS);
    click(&mut h, "Point");
    assert!(h.state().dock.shows(Panel::Point) && h.state().dock_open);
    click(&mut h, PANELS);
    click(&mut h, RESET_LAYOUT);
    let tabs = h.state().dock.all_tabs();
    assert_eq!(tabs, Panel::ALL.to_vec());
}

#[test]
fn the_panel_flag_opens_a_panel() {
    for panel in Panel::ALL {
        let name = panel.name().to_lowercase();
        let args =
            Args::try_parse_from(["isotherm-app", "--layout", "pad", "--panel", &name]).unwrap();
        let files = Box::new(vale_shell::files::PlainFiles);
        let app = IsothermApp::from_args_with(&args, None, None, files, false).unwrap();
        assert!(app.dock.shows(panel) && !app.dock.folded(panel), "{name}");
        assert!(app.dock_open);
    }
}

#[test]
fn the_month_bar_picks_one_of_thirteen_maps_and_starts_at_july() {
    let mut h = harness(sample(Some(zonal_means())));
    assert_eq!(h.state().explore.period, Period::Month(6));
    for name in explore::MONTHS.iter().chain([&explore::ANNUAL]) {
        h.get_by_label(name);
    }
    let july = h.state().globe.overlay().expect("an overlay").clone();
    click(&mut h, "Jan");
    assert_eq!(h.state().explore.period, Period::Month(0));
    let january = h.state().globe.overlay().expect("an overlay");
    let sum = |l: &[u16]| l.iter().map(|&v| u64::from(v)).sum::<u64>();
    assert!(sum(&january.levels) < sum(&july.levels));
    click(&mut h, explore::ANNUAL);
    assert_eq!(h.state().explore.period, Period::Year);
}

#[test]
fn the_terrain_detail_switch_shows_the_values_of_the_cells() {
    let mut h = harness(only(sample(Some(zonal_means())), Panel::Point));
    let terrain = h.state().doc.world.terrain.heights.face_size();
    assert_eq!(h.state().globe.overlay().unwrap().face_size, terrain);
    let pos = start_place(&h);
    tap(&mut h, pos);
    click(&mut h, VIEW);
    click(&mut h, DETAIL);
    assert!(!h.state().explore.detail);
    assert_eq!(h.state().globe.overlay().unwrap().face_size, FACE);
    let app = h.state();
    let pin = app.explore.pin.expect("a point");
    let field = app.maps().unwrap().field(Output::Temperature).unwrap();
    let cell = field.get(Period::Month(6)).unwrap()[explore::cell_of(FACE, pin)];
    assert_eq!(app.value_at(pin), Some(cell));
    assert!(painted(&h).contains(&explore::celsius_text(cell)));
    click(&mut h, DETAIL);
    assert_eq!(h.state().globe.overlay().unwrap().face_size, terrain);
}

#[test]
fn the_overlay_has_the_resolution_of_the_terrain() {
    let h = harness(sample(Some(zonal_means())));
    let overlay = h.state().globe.overlay().expect("an overlay");
    let terrain = h.state().doc.world.terrain.heights.face_size();
    assert!(terrain > FACE);
    assert_eq!(overlay.face_size, terrain);
    assert_eq!(overlay.levels.len(), 6 * terrain * terrain);
}

#[test]
fn the_month_bar_works_during_a_run() {
    let mut app = sample(None);
    app.grid = RUN_FACE;
    let mut h = harness(app);
    click(&mut h, RUN_CLIMATE);
    assert!(h.state().running());
    click(&mut h, "Mar");
    assert_eq!(h.state().explore.period, Period::Month(2));
    assert!(h.state().running());
}

#[test]
fn the_globe_and_the_month_bar_stay_at_the_middle_when_the_dock_opens_and_closes() {
    let mut h = harness(sample(Some(zonal_means())));
    let middle = egui::pos2(PAD.0 / 2.0, PAD.1 / 2.0);
    let check = |h: &H| {
        assert_eq!(h.state().globe.rect.center(), middle);
        let bar = card(h, MONTH_BAR).expect("the month bar");
        assert!((bar.center().x - middle.x).abs() < 0.5, "{bar:?}");
    };
    check(&h);
    click(&mut h, DOCK);
    assert!(!h.state().dock_open);
    check(&h);
    click(&mut h, DOCK);
    assert!(h.state().dock_open);
    check(&h);
    click(&mut h, "Rotation");
    check(&h);
}

#[test]
fn the_legend_shows_the_layer_the_month_and_the_ramp_with_its_unit() {
    let h = harness(sample(Some(zonal_means())));
    let texts = painted(&h);
    assert!(texts.iter().any(|t| t == "Temperature · July"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "°C"), "{texts:?}");
    assert!(card(&h, STRIPES).is_none());
}

#[test]
fn during_a_run_the_legend_has_the_year() {
    let dir = tempfile::tempdir().unwrap();
    let h = harness(run_app(dir.path()));
    let name = h.state().legend_name(true);
    assert_eq!(name, "Temperature · July · year 1");
    assert!(painted(&h).contains(&name));
}

#[test]
fn an_out_of_date_result_dims_the_globe_and_puts_stripes_on_the_ramp() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = harness(run_app(dir.path()));
    assert!(!h.state().dimmed());
    assert!(card(&h, DIM).is_none());
    {
        let app = h.state_mut();
        let old = app.doc.world.planet.clone();
        app.doc.world.planet.rotation.tilt_deg = 40.0;
        app.doc.save_planet(&old).unwrap();
    }
    h.run_steps(3);
    assert!(h.state().dimmed());
    assert_eq!(card(&h, DIM), Some(h.state().globe.rect));
    assert!(card(&h, STRIPES).is_some());
}

#[test]
fn the_layers_panel_has_groups_with_one_choice_and_hides_a_group_with_no_output() {
    // With no result, only the terrain shows.
    let h = harness(only(sample(None), Panel::Layers));
    let texts = painted(&h);
    assert!(!texts.iter().any(|t| t == "Climate"), "{texts:?}");
    assert!(texts.iter().any(|t| t == "Surface"), "{texts:?}");
    assert!(
        h.query_by_label(&layer_control(Layer::IceAndSnow))
            .is_none()
    );
    assert_eq!(h.state().shown_layer(), Layer::Terrain);

    let mut h = harness(only(sample(Some(zonal_means_with_ice())), Panel::Layers));
    let texts = painted(&h);
    assert!(texts.iter().any(|t| t == "Climate"), "{texts:?}");
    assert!(h.state().globe.overlay().is_some());
    click(&mut h, &layer_control(Layer::IceAndSnow));
    assert_eq!(h.state().shown_layer(), Layer::IceAndSnow);
    let ice = h.state().globe.overlay().expect("an overlay");
    assert_eq!(ice.bands, explore::ice_bands());
    click(&mut h, &layer_control(Layer::Terrain));
    assert_eq!(h.state().shown_layer(), Layer::Terrain);
    assert!(h.state().globe.overlay().is_none());
    // The run with no ice has no row of the ice.
    let h = harness(only(sample(Some(zonal_means())), Panel::Layers));
    assert!(
        h.query_by_label(&layer_control(Layer::IceAndSnow))
            .is_none()
    );
}

#[test]
fn the_highlight_marks_the_layer_on_the_globe() {
    let mut h = harness(only(sample(Some(zonal_means())), Panel::Layers));
    let selected = |h: &H, name: &str| {
        use egui_kittest::kittest::NodeT;
        let node = h.get_by_label(name);
        let node = node.accesskit_node();
        node.is_selected() == Some(true) || node.toggled() == Some(egui::accesskit::Toggled::True)
    };
    assert!(selected(&h, &layer_control(Layer::Temperature)));
    assert!(!selected(&h, &layer_control(Layer::Terrain)));
    click(&mut h, &layer_control(Layer::Terrain));
    assert!(selected(&h, &layer_control(Layer::Terrain)));
    assert!(!selected(&h, &layer_control(Layer::Temperature)));
}

#[test]
fn the_overlay_switches_are_in_the_view_popover_and_not_in_the_layers_panel() {
    let mut h = harness(only(sample(Some(zonal_means_with_flows())), Panel::Layers));
    h.get_by_label(&layer_control(Layer::Temperature));
    for name in [CONTOURS, COASTLINE, GRATICULE] {
        assert!(h.query_by_label(name).is_none(), "{name}");
    }
    for flow in Flow::ALL {
        h.get_by_label(flow.name());
    }
    assert!(h.state().globe.contours && h.state().globe.coastline && h.state().globe.graticule);
    click(&mut h, VIEW);
    click(&mut h, CONTOURS);
    click(&mut h, COASTLINE);
    click(&mut h, GRATICULE);
    let globe = &h.state().globe;
    assert!(!globe.contours && !globe.coastline && !globe.graticule);
    // The View popover has no switch of the arrows.
    let mut h = harness(only(sample(Some(zonal_means_with_flows())), Panel::Legend));
    click(&mut h, VIEW);
    h.get_by_label(CONTOURS);
    for flow in Flow::ALL {
        assert!(h.query_by_label(flow.name()).is_none(), "{}", flow.name());
    }
}

#[test]
fn the_atmosphere_and_oceans_groups_list_the_layers_of_tier_two() {
    let atmosphere = [Layer::Pressure, Layer::WindSpeed];
    let oceans = [Layer::CurrentSpeed, Layer::SeaSurfaceTemperature];
    let mut h = harness(only(sample(Some(zonal_means_with_flows())), Panel::Layers));
    let texts = painted(&h);
    for group in ["Climate", "Atmosphere", "Oceans", "Surface"] {
        assert!(texts.iter().any(|t| t == group), "{group} {texts:?}");
    }
    let groups = explore::GROUPS;
    let group = |name: &str| groups.iter().find(|g| g.name == name).unwrap().layers;
    assert_eq!(group("Atmosphere")[..2], atmosphere);
    assert_eq!(group("Oceans"), oceans);
    for layer in atmosphere.into_iter().chain(oceans) {
        click(&mut h, &layer_control(layer));
        assert_eq!(h.state().shown_layer(), layer);
        let overlay = h.state().globe.overlay().expect("an overlay");
        assert_eq!(overlay.bands, layer.bands());
    }
    // A run of tier 1 has no layer of the atmosphere or the oceans.
    let h = harness(only(sample(Some(zonal_means_with_ice())), Panel::Layers));
    let texts = painted(&h);
    assert!(!texts.iter().any(|t| t == "Atmosphere" || t == "Oceans"));
    for layer in atmosphere.into_iter().chain(oceans) {
        assert!(h.query_by_label(&layer_control(layer)).is_none());
    }
}

#[test]
fn the_layers_panel_shows_the_water_layers_in_their_groups() {
    let climate = [Layer::Precipitation, Layer::Snow, Layer::Aridity];
    let atmosphere = [
        Layer::Humidity,
        Layer::DewPoint,
        Layer::WetBulb,
        Layer::CloudCover,
    ];
    let life = [Layer::Vegetation, Layer::SoilWater];
    let groups = explore::GROUPS;
    let names: Vec<&str> = groups.iter().map(|g| g.name).collect();
    assert_eq!(
        names,
        ["Climate", "Atmosphere", "Oceans", "Life", "Surface"]
    );
    let group = |name: &str| groups.iter().find(|g| g.name == name).unwrap().layers;
    assert_eq!(group("Climate")[1..4], climate);
    assert_eq!(group("Climate")[4], Layer::ClimateClass);
    assert_eq!(group("Atmosphere")[2..], atmosphere);
    assert_eq!(group("Life"), life);
    let mut app = sample(Some(zonal_means_with_flows()));
    app.explore.detail = false;
    let mut h = harness(only(app, Panel::Layers));
    assert!(painted(&h).iter().any(|t| t == "Life"));
    let water = || climate.into_iter().chain(atmosphere).chain(life);
    for layer in water() {
        click(&mut h, &layer_control(layer));
        assert_eq!(h.state().shown_layer(), layer);
        let overlay = h.state().globe.overlay().expect("an overlay");
        assert_eq!(overlay.bands, layer.bands(), "{layer:?}");
    }
    // The values at a place of the land and of the sea.
    let land = h
        .state()
        .land_for(FACE)
        .expect("the land of the cells")
        .clone();
    let place = |want: bool| {
        let cells = (0..land.len()).filter(|&c| land[c] == want);
        // A cell near the equator, where July is warm.
        let cell = cells
            .min_by_key(|&c| (explore::cell_center(FACE, c)[2].abs() * 1e6) as i64)
            .unwrap();
        explore::cell_center(FACE, cell)
    };
    let (ground, sea) = (place(true), place(false));
    let value = |h: &mut H, layer: Layer, d| {
        h.state_mut().explore.layer = layer;
        h.run_steps(2);
        h.state().value_at(d)
    };
    let t = value(&mut h, Layer::Temperature, ground).unwrap();
    assert_eq!(value(&mut h, Layer::Precipitation, ground), Some(3.0));
    assert_eq!(value(&mut h, Layer::Snow, sea), Some(0.5));
    assert_eq!(value(&mut h, Layer::CloudCover, sea), Some(0.6));
    let rh = value(&mut h, Layer::Humidity, ground).unwrap();
    assert!(rh > 0.1 && rh < 1.0, "{rh}");
    // Air of 8 g/kg at the pressure of the Earth has a dew point near
    // 10.5 °C.
    let dew = value(&mut h, Layer::DewPoint, ground).unwrap();
    assert!((dew - 10.5).abs() < 0.5, "{dew}");
    let wet = value(&mut h, Layer::WetBulb, ground).unwrap();
    assert!(wet > dew && wet < t, "{dew} {wet} {t}");
    let aridity = value(&mut h, Layer::Aridity, ground).unwrap();
    assert!(aridity > 0.2 && aridity < 2.0, "{aridity}");
    assert_eq!(value(&mut h, Layer::Vegetation, ground), Some(0.5));
    assert_eq!(value(&mut h, Layer::SoilWater, ground), Some(80.0));
    // A layer of the land has no value over the sea.
    assert_eq!(value(&mut h, Layer::Vegetation, sea), None);
    assert_eq!(value(&mut h, Layer::SoilWater, sea), None);
    assert_eq!(Layer::SoilWater.value_text(80.0), "80 mm");
    assert_eq!(Layer::Aridity.value_text(0.32), "0.32 · Semi-arid");
    // A run of tier 1 has none of the layers of the water cycle.
    let h = harness(only(sample(Some(zonal_means_with_ice())), Panel::Layers));
    assert!(!painted(&h).iter().any(|t| t == "Life"));
    for layer in water() {
        assert!(h.query_by_label(&layer_control(layer)).is_none());
    }
    assert!(h.query_by_label(RIVERS).is_none());
}

#[test]
fn the_rivers_overlay_widens_with_discharge() {
    let mut h = harness(only(sample(Some(zonal_means_with_flows())), Panel::Layers));
    assert!(!h.state().explore.rivers);
    assert!(river_widths(&h).is_empty());
    click(&mut h, RIVERS);
    assert!(h.state().explore.rivers);
    let segments = h.state().rivers.segments.clone();
    assert!(segments.len() > 20, "{}", segments.len());
    assert!(segments.iter().all(|s| s.discharge >= MIN_DISCHARGE));
    let lines = h.state().river_lines();
    let widths = river_widths(&h);
    assert!(!lines.is_empty());
    assert_eq!(widths.len(), lines.len());
    // The width follows the discharge: a large river is wider than a
    // small one.
    let most = segments.iter().map(|s| s.discharge).fold(0.0, f32::max);
    assert!(most > 4000.0, "{most}");
    let widest = widths.iter().copied().fold(0.0, f32::max);
    let thinnest = widths.iter().copied().fold(f32::MAX, f32::min);
    assert_eq!(thinnest, 0.6);
    assert!(widest > 1.0, "{widest}");
    // Less runoff gives smaller rivers, and fewer of them reach the least
    // discharge that the overlay draws.
    let mut maps = h.state().maps().unwrap().clone();
    let i = maps
        .outputs
        .iter()
        .position(|&o| o == Output::Runoff)
        .unwrap();
    for month in &mut maps.fields[i].months {
        month.iter_mut().for_each(|v| *v *= 0.01);
    }
    maps.fields[i].update_year();
    h.state_mut().set_maps(Some(maps));
    h.run_steps(3);
    let fewer = h.state().rivers.segments.len();
    assert!(fewer < segments.len() / 2, "{fewer} {}", segments.len());
    assert!((h.state().rivers.segments.iter()).all(|s| s.discharge >= MIN_DISCHARGE));
    click(&mut h, RIVERS);
    assert!(river_widths(&h).is_empty());
}

/// The widths of the strokes in the color of the rivers in the last frame.
fn river_widths(h: &H) -> Vec<f32> {
    h.output()
        .shapes
        .iter()
        .filter_map(|clipped| match &clipped.shape {
            egui::Shape::LineSegment { stroke, .. } if stroke.color == rivers::COLOR => {
                Some(stroke.width)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn a_layer_of_the_sea_has_no_value_on_land() {
    let mut app = sample(Some(zonal_means_with_flows()));
    app.explore.layer = Layer::SeaSurfaceTemperature;
    app.explore.detail = false;
    let h = harness(only(app, Panel::Layers));
    let app = h.state();
    let land = app.land_for(FACE).expect("the land of the cells");
    let cell = |want: bool| land.iter().position(|&l| l == want).unwrap();
    let sea = explore::cell_center(FACE, cell(false));
    let value = app.value_at(sea).expect("a value over the sea");
    assert!(value > 0.0);
    assert_eq!(app.value_at(explore::cell_center(FACE, cell(true))), None);
}

#[test]
fn the_wind_and_currents_switches_turn_the_arrows_on() {
    let mut h = harness(only(sample(Some(zonal_means_with_flows())), Panel::Layers));
    for flow in Flow::ALL {
        assert!(!h.state().explore.flow_on(flow));
        assert!(arrow_strokes(&h, flow) == 0);
        click(&mut h, flow.name());
        assert!(h.state().explore.flow_on(flow));
        let arrows = h.state().flow_arrows(flow);
        assert!(arrows.len() > 20, "{flow:?} {}", arrows.len());
        assert!(arrow_strokes(&h, flow) >= arrows.len(), "{flow:?}");
    }
    // Both show at once, and each turns off alone.
    click(&mut h, Flow::Wind.name());
    assert!(!h.state().explore.wind && h.state().explore.currents);
    assert_eq!(arrow_strokes(&h, Flow::Wind), 0);
    assert!(arrow_strokes(&h, Flow::Currents) > 0);
}

#[test]
fn the_currents_have_arrows_only_over_the_sea() {
    let mut app = sample(Some(zonal_means_with_flows()));
    app.explore.currents = true;
    let h = harness(only(app, Panel::Layers));
    let app = h.state();
    let land = app.land_for(FACE).expect("the land of the cells");
    assert!(land.iter().any(|&l| l) && land.iter().any(|&l| !l));
    let arrows = app.flow_arrows(Flow::Currents);
    assert!(!arrows.is_empty());
    for arrow in &arrows {
        let mid = arrow.tail + (arrow.tip - arrow.tail) / 2.0;
        let d = app.globe.direction_at(mid).expect("a place on the globe");
        assert!(!land[explore::cell_of(FACE, d)], "{mid:?}");
    }
    // The wind has arrows over the land too.
    let wind = app.flow_arrows(Flow::Wind);
    assert!(wind.iter().any(|arrow| {
        let mid = arrow.tail + (arrow.tip - arrow.tail) / 2.0;
        let d = app.globe.direction_at(mid).unwrap();
        land[explore::cell_of(FACE, d)]
    }));
}

/// The strokes in the color of the arrows of `flow` in the last frame.
fn arrow_strokes(h: &H, flow: Flow) -> usize {
    let color = isotherm_app::arrows::color(flow);
    h.output()
        .shapes
        .iter()
        .filter(|clipped| match &clipped.shape {
            egui::Shape::LineSegment { stroke, .. } => stroke.color == color,
            _ => false,
        })
        .count()
}

#[test]
fn a_tap_on_the_globe_places_the_marker_and_the_point_panel_shows_it() {
    let app = only(sample(Some(zonal_means())), Panel::Point);
    let mut h = harness(app);
    let texts = painted(&h);
    assert!(texts.iter().any(|t| t == NO_VALUE), "{texts:?}");
    let pos = start_place(&h);
    tap(&mut h, pos);
    let app = h.state();
    let pin = app.explore.pin.expect("a point");
    let marker = card(&h, MARKER).expect("the marker");
    assert!(marker.contains(pos));
    // The panel shows the temperature at the height of the terrain there.
    let field = app.maps().unwrap().field(Output::Temperature).unwrap();
    let world = &app.doc.world;
    let lapse = isotherm_sim::Params::earth().lapse(world.planet.gravity);
    let fine = isotherm_sim::Fine::new(world, &isotherm_sim::Grid::new(FACE), lapse);
    let value = fine.temperature_at(field.get(Period::Month(6)).unwrap(), pin);
    let cell = field.get(Period::Month(6)).unwrap()[explore::cell_of(FACE, pin)];
    assert!((value - cell).abs() > 0.05, "{value} {cell}");
    let texts = painted(&h);
    for text in [PLACE, HEIGHT, "Temperature · Jul"] {
        assert!(texts.iter().any(|t| t == text), "{text}: {texts:?}");
    }
    assert!(texts.contains(&explore::place_text(pin)), "{texts:?}");
    let height = explore::height_at(&app.doc.world.terrain, pin);
    assert!(texts.contains(&isotherm_app::app::meters_text(height)));
    assert!(texts.contains(&explore::celsius_text(value)), "{texts:?}");
}

#[test]
fn the_run_panel_has_the_quality_the_global_mean_and_the_energy_balance() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = only(run_app(dir.path()), Panel::Run);
    app.qualities = vec![32, 64];
    let h = harness(app);
    let texts = painted(&h);
    for text in [GLOBAL_MEAN, ABSORBED, OUTGOING] {
        assert!(texts.iter().any(|t| t == text), "{text}: {texts:?}");
    }
    let years = h
        .state()
        .run
        .borrow()
        .sim
        .as_ref()
        .unwrap()
        .years()
        .to_vec();
    let year = years.last().expect("a finished year");
    assert!(texts.contains(&explore::celsius_text(year.mean_c as f32)));
    assert!(texts.contains(&format!("{:.1} W/m²", year.absorbed_w)));
    assert!(texts.contains(&format!("{:.1} W/m²", year.outgoing_w)));
    assert!(card(&h, CHART).is_some());
    // A grid that does not fit in memory is off, and there is no speed.
    assert!(control(&h, "Coarse").is_some());
    assert!(control(&h, "Medium").is_some());
    assert!(control(&h, "Fine").is_none());
    assert!(control(&h, "Finest").is_none());
    for name in ["Speed", "Slow", "Normal", "Fast"] {
        assert!(control(&h, name).is_none(), "{name}");
    }
}

#[test]
fn the_run_panel_lists_the_seconds_of_each_part_of_a_model_year() {
    let dir = tempfile::tempdir().unwrap();
    let app = only(world_file(dir.path()), Panel::Run);
    let key = app.doc.settings_key(RUN_FACE);
    let mut sim = Simulation::new(&app.doc.world, RUN_FACE, key, false, None);
    sim.run_steps(u64::from(isotherm_sim::STEPS_PER_MONTH));
    let timing = sim.parts().expect("the times of the parts").clone();
    app.run.borrow_mut().sim = Some(sim);
    let h = harness(app);
    let texts = painted(&h);
    assert!(texts.iter().any(|t| t == TIMING), "{texts:?}");
    for part in timing.parts() {
        assert!(!part.gpu);
        assert!(
            texts.iter().any(|t| t == part.name),
            "{}: {texts:?}",
            part.name
        );
    }
    assert!(timing.parts().iter().any(|p| p.name == "Ocean currents"));
    let air = timing.parts().iter().find(|p| p.name == "Air").unwrap();
    assert!(texts.contains(&part_seconds_text(air.seconds_per_year())));
}

#[test]
fn a_quality_of_the_run_panel_sets_the_quality() {
    let mut app = only(sample(None), Panel::Run);
    app.qualities = vec![32, 64];
    app.quality = 32;
    let mut h = harness(app);
    click(&mut h, "Medium");
    assert_eq!(h.state().quality, 64);
    assert!(!h.state().stale());
}

#[test]
fn the_quality_setting_has_four_touch_size_segments() {
    let dir = tempfile::tempdir().unwrap();
    let mut app = only(run_app(dir.path()), Panel::Run);
    app.qualities = isotherm_app::memory::QUALITIES.to_vec();
    let h = harness(app);
    for name in ["Coarse", "Medium", "Fine", "Finest"] {
        let rect = control(&h, name).unwrap_or_else(|| panic!("{name}"));
        assert!(
            rect.height() >= vale_shell::pad::metrics::TOUCH,
            "{name}: {rect:?}"
        );
    }
}

/// The sample world with a run that failed: its star has no number for a
/// luminosity.
fn failed_app() -> IsothermApp {
    let mut app = sample(None);
    app.doc.world.planet.star.luminosity_w = f64::NAN;
    app.start_run();
    for _ in 0..1000 {
        if app.phase() == isotherm_app::run::Phase::Failed {
            break;
        }
        app.update_run();
    }
    assert_eq!(app.phase(), isotherm_app::run::Phase::Failed);
    app
}

#[test]
fn a_tap_on_the_warning_sign_opens_the_reason_of_a_failed_run() {
    let reason = "The air temperature went out of range.";
    for size in [PAD, (393.0, 852.0)] {
        let mut h = harness_with(size, failed_app());
        h.run_steps(30);
        assert_eq!(h.state().run_failure().as_deref(), Some(reason));
        assert!(card(&h, FAILURE_CARD).is_none());
        assert!(!painted(&h).iter().any(|t| t == reason));
        click(&mut h, SHOW_REASON);
        let rect = card(&h, FAILURE_CARD).expect("the card of the reason");
        assert!(painted(&h).iter().any(|t| t == reason), "{size:?}");
        assert!(rect.width() >= 300.0 || rect.width() >= size.0 - 16.0);
        // A tap outside the card closes it.
        tap(&mut h, egui::pos2(size.0 / 2.0, size.1 * 0.7));
        assert!(card(&h, FAILURE_CARD).is_none(), "{size:?}");
    }
}

/// Twelve months of a flat temperature at face size `face_size`.
fn flat_means(face_size: usize) -> Means {
    let values = vec![15.0; isotherm_fields::cells(face_size)];
    let mut means = Means::new(face_size, &[Output::Temperature]);
    for month in 0..12 {
        means.add(month, &[&values]);
    }
    means.close();
    means
}

#[test]
fn the_legend_names_the_layer_and_the_month_of_a_result() {
    for n in [32, 64] {
        let h = harness(sample(Some(flat_means(n))));
        let name = h.state().legend_name(true);
        assert_eq!(name, "Temperature · July", "{n}");
        assert!(painted(&h).contains(&name), "{n}");
        assert!(!painted(&h).iter().any(|t| t.contains("Preview")), "{n}");
    }
}
