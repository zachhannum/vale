//! The layer Climate class with no GPU: its row in the Layers panel, the
//! class legend, and the class of the point marker.

mod zonal;

use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{ALL_CLASSES, FEWER_CLASSES, IsothermApp, Layout, Panel, layer_control};
use isotherm_app::classes::{class_text, share_text};
use isotherm_app::explore::{self, GROUPS, Layer};
use isotherm_app::headless::harness_with;
use isotherm_fields::{Means, Output, Period};
use vale_shell::dock::fold_name;
use vale_terrain::math::lonlat_to_dir;
use zonal::{FACE, zonal_means, zonal_means_with_flows};

type H = egui_kittest::Harness<'static, IsothermApp>;

const PAD: (f32, f32) = (1194.0, 834.0);

/// A place in the Sahara, on the land of the sample world.
const SAHARA: (f64, f64) = (15.0, 22.0);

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

/// The sample world with the run of the zonal field and its water, on the
/// layer Climate class.
fn classes(panel: Panel) -> IsothermApp {
    let mut app = only(sample(Some(zonal_means_with_flows())), panel);
    app.explore.layer = Layer::ClimateClass;
    app
}

fn click(h: &mut H, label: &str) {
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

#[test]
fn the_climate_class_layer_is_in_the_climate_group_and_ignores_the_month() {
    let climate = GROUPS.iter().find(|g| g.name == "Climate").unwrap();
    assert!(climate.layers.contains(&Layer::ClimateClass));
    assert_eq!(Layer::ClimateClass.name(), "Climate class");
    // A run with no precipitation has no climate class.
    let h = harness(only(sample(Some(zonal_means())), Panel::Layers));
    assert!(
        h.query_by_label(&layer_control(Layer::ClimateClass))
            .is_none()
    );
    let mut h = harness(only(sample(Some(zonal_means_with_flows())), Panel::Layers));
    click(&mut h, &layer_control(Layer::ClimateClass));
    let app = h.state();
    assert_eq!(app.shown_layer(), Layer::ClimateClass);
    assert_eq!(app.legend_name(true), "Climate class · Preview");
    // The globe shows the picture of the classes, at the resolution of the
    // terrain, in place of the overlay.
    assert!(app.globe.shows_classes());
    assert!(app.globe.overlay().is_none());
    let map = app.class_map().expect("the classes").clone();
    let terrain = app.doc.world.terrain.heights.face_size();
    assert_eq!(map.face_size, terrain);
    assert!(terrain > FACE);
    let uploads = app.globe.overlay_uploads();
    // Another month shows the same classes.
    click(&mut h, "Jan");
    assert_eq!(h.state().explore.period, Period::Month(0));
    assert_eq!(h.state().globe.overlay_uploads(), uploads);
    assert_eq!(h.state().class_map(), Some(&map));
    // Another layer takes the picture away.
    click(&mut h, &layer_control(Layer::Temperature));
    assert!(!h.state().globe.shows_classes());
    assert!(h.state().globe.overlay().is_some());
    assert!(h.state().class_map().is_none());
}

#[test]
fn the_legend_lists_the_classes_with_their_share_of_the_land() {
    let mut h = harness(classes(Panel::Legend));
    let shares = h.state().class_map().expect("the classes").shares.clone();
    assert!(shares.len() > 5, "{shares:?}");
    let total: f64 = shares.iter().map(|(_, s)| s).sum();
    assert!((total - 1.0).abs() < 1e-9, "{total}");
    assert!(shares.windows(2).all(|w| w[0].1 >= w[1].1), "{shares:?}");
    let texts = painted(&h);
    assert!(
        texts.iter().any(|t| t == "Climate class · Preview"),
        "{texts:?}"
    );
    // The first five classes show with their code, name, and share.
    for (class, share) in &shares[..5] {
        for text in [class.code(), class.name(), &share_text(*share)] {
            assert!(texts.iter().any(|t| t == text), "{text}: {texts:?}");
        }
    }
    let sixth = shares[5].0.code();
    assert!(!texts.iter().any(|t| t == sixth), "{texts:?}");
    // "All classes" shows the others.
    click(&mut h, ALL_CLASSES);
    assert!(h.state().explore.all_classes);
    let texts = painted(&h);
    for (class, _) in &shares {
        assert!(texts.iter().any(|t| t == class.code()), "{texts:?}");
    }
    click(&mut h, FEWER_CLASSES);
    assert!(!h.state().explore.all_classes);
}

#[test]
fn the_point_panel_shows_the_class_of_the_point() {
    let mut app = only(sample(Some(zonal_means_with_flows())), Panel::Point);
    let pin = lonlat_to_dir(SAHARA.0, SAHARA.1);
    app.explore.pin = Some(pin);
    let mut h = harness(app);
    let app = h.state();
    let class = app.point_class().expect("a class on land");
    // The class comes from the fine values of the twelve months there.
    let maps = app.maps().unwrap();
    let month = |output, m: usize| maps.field(output).unwrap().months[m].clone();
    let t: Vec<Vec<f32>> = (0..12).map(|m| month(Output::Temperature, m)).collect();
    let p: Vec<Vec<f32>> = (0..12).map(|m| month(Output::Precipitation, m)).collect();
    let t: [&[f32]; 12] = std::array::from_fn(|m| &t[m][..]);
    let p: [&[f32]; 12] = std::array::from_fn(|m| &p[m][..]);
    let world = &app.doc.world;
    let lapse = isotherm_sim::Params::earth().lapse(world.planet.gravity);
    let fine = isotherm_sim::Fine::new(world, &isotherm_sim::Grid::new(FACE), lapse);
    let months = fine.months_at(&t, &p, pin).expect("land");
    assert_eq!(class, isotherm_app::classes::class_of(&months));
    let texts = painted(&h);
    for text in ["Climate class".to_owned(), class_text(class)] {
        assert!(texts.contains(&text), "{text}: {texts:?}");
    }
    // The sea has no class.
    h.state_mut().explore.pin = Some(lonlat_to_dir(-30.0, 0.0));
    h.run_steps(3);
    assert!(h.state().point_class().is_none());
    assert_eq!(
        h.state().summary(Panel::Point),
        explore::celsius_text(h.state().value_at(lonlat_to_dir(-30.0, 0.0)).unwrap())
    );
}

#[test]
fn the_closed_point_panel_shows_the_code_of_the_class() {
    let mut app = sample(Some(zonal_means_with_flows()));
    app.explore.pin = Some(lonlat_to_dir(SAHARA.0, SAHARA.1));
    let h = harness(app);
    let app = h.state();
    assert!(app.dock.folded(Panel::Point));
    let class = app.point_class().expect("a class on land");
    assert_eq!(app.summary(Panel::Point), class.code());
    h.get_by_label(&fold_name(Panel::Point.name(), true));
    assert!(painted(&h).iter().any(|t| t == class.code()));
}

#[test]
fn the_layer_shows_the_class_at_the_point_and_in_the_readout() {
    let mut app = classes(Panel::Point);
    let pin = lonlat_to_dir(SAHARA.0, SAHARA.1);
    app.explore.pin = Some(pin);
    let h = harness(app);
    let app = h.state();
    let class = app.point_class().unwrap();
    // The class of the map at the texel of the point is the class of the
    // point.
    let map = app.class_map().unwrap();
    assert_eq!(map.class(explore::cell_of(map.face_size, pin)), Some(class));
    assert_eq!(app.point_value(), Some(class_text(class)));
    let readout = app.readout().unwrap();
    assert!(readout.starts_with(&class_text(class)), "{readout}");
}
