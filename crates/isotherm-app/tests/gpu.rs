//! The globe on the GPU.

mod screenshot;
mod zonal;

use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{IsothermApp, Layout, ORBIT_FIGURE, OrbitFigure, Screen};
use isotherm_app::explore::Layer;
use isotherm_app::globe::WorldView;
use isotherm_app::headless::{PIXELS_PER_POINT, gpu_harness, gpu_harness_with};
use isotherm_app::settings::Section;
use isotherm_store::RunStatus;
use vale_shell::pad::theme;
use vale_terrain::math::lonlat_to_dir;

fn render(size: (f32, f32)) -> (image::RgbaImage, isotherm_app::app::IsothermApp) {
    let mut harness = gpu_harness(size, None);
    harness.run_steps(4);
    harness.render().expect("renders");
    harness.step();
    let image = harness.render().expect("renders");
    (image, harness.into_state())
}

/// The pixel at a longitude and a latitude.
fn pixel(
    image: &image::RgbaImage,
    app: &isotherm_app::app::IsothermApp,
    lon: f64,
    lat: f64,
) -> image::Rgba<u8> {
    let globe = &app.globe;
    let at = globe
        .view
        .project(globe.rect, lonlat_to_dir(lon, lat))
        .expect("visible")
        * PIXELS_PER_POINT;
    *image.get_pixel(at.x as u32, at.y as u32)
}

#[test]
#[ignore = "gpu"]
fn the_globe_draws_the_sample_world() {
    let (image, app) = render((1194.0, 834.0));
    let center = app.globe.rect.center() * PIXELS_PER_POINT;
    let middle = image.get_pixel(center.x as u32, center.y as u32);
    let back = theme::CANVAS;
    assert_ne!(middle.0[..3], [back.r(), back.g(), back.b()], "{middle:?}");
}

#[test]
#[ignore = "gpu"]
fn the_sea_is_bluer_than_the_land() {
    let (image, app) = render((1194.0, 834.0));
    // The Atlantic Ocean and the Sahara.
    let sea = pixel(&image, &app, -30.0, 20.0);
    let land = pixel(&image, &app, 10.0, 22.0);
    let blue = |p: image::Rgba<u8>| i32::from(p.0[2]) - i32::from(p.0[0]);
    assert!(blue(sea) > blue(land) + 40, "sea {sea:?}, land {land:?}");
}

#[test]
#[ignore = "gpu"]
fn the_cards_are_glass_with_the_gpu() {
    let mut harness = gpu_harness((1194.0, 834.0), None);
    harness.run_steps(2);
    assert!(vale_shell::pad::widgets::is_glass(&harness.ctx));
}

/// Renders `app` at the size of an iPad.
fn render_app(app: IsothermApp) -> (image::RgbaImage, IsothermApp) {
    let mut harness = gpu_harness_with((1194.0, 834.0), app);
    let image = isotherm_app::headless::render(&mut harness).expect("renders");
    (image, harness.into_state())
}

fn blue(p: image::Rgba<u8>) -> i32 {
    i32::from(p.0[2]) - i32::from(p.0[0])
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

#[test]
#[ignore = "gpu"]
fn the_imported_world_draws_land_and_sea() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("Halves.png");
    write_png(&png);
    let mut app = IsothermApp::sample(Layout::Pad).unwrap();
    app.folders = Some(isotherm_app::worlds::Folders::new(
        dir.path().to_path_buf(),
        dir.path().to_path_buf(),
    ));
    app.replace_heightmap(&png);
    let form = app.new_world.take();
    let Some(image) = form.as_ref().and_then(|form| form.image()) else {
        panic!("no heights step: {:?}", app.status);
    };
    let terrain =
        isotherm_app::document::scale_terrain(&image.samples, isotherm_import::Scale::default())
            .unwrap();
    app.doc.import("Halves", terrain, Some(dir.path())).unwrap();
    app.globe.set_terrain(&app.doc.world.terrain.heights);
    // The globe looks at longitude 0, between the halves.
    app.globe.view = vale_globe::view::GlobeView::centered(0.0, 0.0);
    let (image, app) = render_app(app);
    let west = pixel(&image, &app, -40.0, 0.0);
    let east = pixel(&image, &app, 40.0, 0.0);
    assert!(blue(west) > blue(east) + 40, "west {west:?}, east {east:?}");
}

#[test]
#[ignore = "gpu"]
fn the_coast_moves_with_the_sea_level() {
    let (image, app) = render_app(IsothermApp::sample(Layout::Pad).unwrap());
    // The Sahara is land at 0 m, and sea at 2,000 m.
    let land = pixel(&image, &app, 10.0, 22.0);
    let mut app = app;
    let uploads = app.globe.uploads();
    app.doc.world.terrain.sea_level_m = 2000.0;
    let (image, app) = render_app(app);
    let sea = pixel(&image, &app, 10.0, 22.0);
    assert!(
        blue(sea) > blue(land) + 40,
        "before {land:?}, after {sea:?}"
    );
    assert_eq!(app.globe.uploads(), uploads);
}

#[test]
#[ignore = "gpu"]
fn the_flat_view_draws_the_world() {
    let mut app = IsothermApp::sample(Layout::Pad).unwrap();
    app.globe.world_view = WorldView::Flat;
    let (image, app) = render_app(app);
    let at = |lon: f64, lat: f64| {
        let globe = &app.globe;
        let p = globe
            .flat
            .project(globe.rect, lonlat_to_dir(lon, lat))
            .expect("on the map")
            * PIXELS_PER_POINT;
        *image.get_pixel(p.x as u32, p.y as u32)
    };
    // The Pacific Ocean and the Sahara, on each side of the map.
    let sea = at(-150.0, 0.0);
    let land = at(10.0, 22.0);
    assert!(blue(sea) > blue(land) + 40, "sea {sea:?}, land {land:?}");
}

/// Saves a picture of the world with no card and with the card of each
/// section in the desktop, iPad, and iPhone layouts to `target/isotherm`
/// when `VALE_SCREENSHOTS` is set. The iPhone has no panel open, so the
/// cells are in the row card.
#[test]
#[ignore = "gpu"]
fn manual_screenshots_of_each_section() {
    let phone = egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: 59.0,
        bottom: 34.0,
    });
    let layouts = [
        ("desktop", (1440.0, 900.0), Layout::Desktop, None),
        ("pad", (1194.0, 834.0), Layout::Pad, None),
        ("phone", (393.0, 852.0), Layout::Pad, Some(phone)),
    ];
    for (name, size, layout, safe_area) in layouts {
        let sections = Section::ALL.into_iter().filter(|s| s.visible());
        for section in std::iter::once(None).chain(sections.map(Some)) {
            let mut app = IsothermApp::sample(layout).unwrap();
            if name == "phone" {
                app.dock.close_all();
            }
            app.open_section = section;
            app.safe_area = safe_area;
            let mut harness = gpu_harness_with(size, app);
            harness.run_steps(4);
            harness.render().unwrap();
            harness.step();
            let part = section.map_or("world", Section::name).to_lowercase();
            let file = format!("{name}-{part}");
            screenshot::save(&mut harness, &file);
        }
    }
}

/// The Orbit card in the iPad layout draws the star and the habitable zone
/// at the places of the figure.
#[test]
#[ignore = "gpu"]
fn the_orbit_card_shows_the_orbit_and_the_habitable_zone() {
    let mut app = IsothermApp::sample(Layout::Pad).unwrap();
    app.open_section = Some(Section::Orbit);
    let mut harness = gpu_harness_with((1194.0, 834.0), app);
    harness.run_steps(4);
    harness.render().unwrap();
    harness.step();
    let image = harness.render().unwrap();
    screenshot::save(&mut harness, "pad-orbit-card");
    let figure = harness
        .ctx
        .data(|d| d.get_temp::<OrbitFigure>(egui::Id::new(ORBIT_FIGURE)))
        .expect("the orbit figure shows");
    let at = |p: egui::Pos2| {
        *image.get_pixel(
            (p.x * PIXELS_PER_POINT) as u32,
            (p.y * PIXELS_PER_POINT) as u32,
        )
    };
    let star = at(figure.star);
    assert!(star.0[0] > 230 && star.0[1] > 220, "star {star:?}");
    // Above the star: inside the zone, and between the star and the zone.
    let (inner, outer) = figure.zone;
    let up = |r: f32| figure.star - egui::vec2(0.0, r);
    let zone = at(up(outer - 4.0));
    let inside = at(up(inner - 6.0));
    let green = |p: image::Rgba<u8>| i32::from(p.0[1]) - i32::from(p.0[2]);
    assert!(
        green(zone) > green(inside) + 4,
        "zone {zone:?}, inside {inside:?}"
    );
}

/// The app with the zonal field as the result.
fn explore_app(view: WorldView, contours: bool) -> IsothermApp {
    let mut app = IsothermApp::sample(Layout::Pad).unwrap();
    app.set_means(Some(zonal::zonal_means()));
    app.explore.contours = contours;
    app.globe.world_view = view;
    app
}

/// The pixel of a place on the globe or on the flat map.
fn place(image: &image::RgbaImage, app: &IsothermApp, lon: f64, lat: f64) -> image::Rgba<u8> {
    let globe = &app.globe;
    let d = lonlat_to_dir(lon, lat);
    let p = match globe.world_view {
        WorldView::Globe => globe.view.project(globe.rect, d),
        WorldView::Flat => globe.flat.project(globe.rect, d),
    };
    let p = p.expect("visible") * PIXELS_PER_POINT;
    *image.get_pixel(p.x as u32, p.y as u32)
}

/// Red minus blue: larger for a warmer color of the temperature.
fn warmth(p: image::Rgba<u8>) -> i32 {
    i32::from(p.0[0]) - i32::from(p.0[2])
}

#[test]
#[ignore = "gpu"]
fn the_equator_is_warmer_in_color_than_the_pole() {
    for view in [WorldView::Globe, WorldView::Flat] {
        // The coastline is off, so that no stroke covers a sample.
        let mut app = explore_app(view, false);
        app.globe.coastline = false;
        let (image, app) = render_app(app);
        let equator = place(&image, &app, 10.0, 2.0);
        let pole = place(&image, &app, 10.0, 75.0);
        assert!(
            warmth(equator) > warmth(pole) + 80,
            "{view:?}: equator {equator:?}, pole {pole:?}"
        );
    }
}

/// The smallest channel: larger for a whiter color.
fn whiteness(p: image::Rgba<u8>) -> i32 {
    i32::from(p.0[0].min(p.0[1]).min(p.0[2]))
}

#[test]
#[ignore = "gpu"]
fn the_ice_layer_is_whiter_at_the_pole_than_at_the_equator() {
    for view in [WorldView::Globe, WorldView::Flat] {
        let mut app = explore_app(view, false);
        app.set_means(Some(zonal::zonal_means_with_ice()));
        app.explore.layer = Layer::IceAndSnow;
        app.globe.coastline = false;
        let (image, app) = render_app(app);
        let equator = place(&image, &app, 10.0, 2.0);
        let pole = place(&image, &app, 10.0, 75.0);
        assert!(
            whiteness(pole) > whiteness(equator) + 80,
            "{view:?}: equator {equator:?}, pole {pole:?}"
        );
    }
}

/// The count of the dark pixels of the contours in the canvas.
fn dark_pixels(image: &image::RgbaImage, app: &IsothermApp) -> usize {
    let r = app.globe.rect * PIXELS_PER_POINT;
    let mut count = 0;
    for y in (r.top() as u32..r.bottom() as u32).step_by(2) {
        for x in (r.left() as u32..r.right() as u32).step_by(2) {
            let p = image.get_pixel(x, y).0;
            if p[0] < 60 && p[1] < 60 && p[2] < 70 && p != [0, 0, 0, 255] {
                count += 1;
            }
        }
    }
    count
}

#[test]
#[ignore = "gpu"]
fn the_contours_draw_lines_on_the_globe_and_the_flat_map() {
    for view in [WorldView::Globe, WorldView::Flat] {
        let (on, app) = render_app(explore_app(view, true));
        let (off, _) = render_app(explore_app(view, false));
        let (lines, none) = (dark_pixels(&on, &app), dark_pixels(&off, &app));
        assert!(
            lines > none + 200,
            "{view:?}: {lines} with lines, {none} without"
        );
    }
}

/// The count of the pixels near the color of the coastline in the canvas.
fn coast_pixels(image: &image::RgbaImage, app: &IsothermApp) -> usize {
    let r = app.globe.rect * PIXELS_PER_POINT;
    let [cr, cg, cb] = isotherm_app::globe::COAST_COLOR.map(i32::from);
    let mut count = 0;
    for y in r.top() as u32..r.bottom() as u32 {
        for x in r.left() as u32..r.right() as u32 {
            let p = image.get_pixel(x, y).0.map(i32::from);
            if (p[0] - cr).abs() < 30 && (p[1] - cg).abs() < 30 && (p[2] - cb).abs() < 40 {
                count += 1;
            }
        }
    }
    count
}

#[test]
#[ignore = "gpu"]
fn the_coastline_draws_in_blue_over_the_temperature() {
    for view in [WorldView::Globe, WorldView::Flat] {
        let (on, app) = render_app(explore_app(view, false));
        let mut off = explore_app(view, false);
        off.globe.coastline = false;
        let (off, _) = render_app(off);
        let (lines, none) = (coast_pixels(&on, &app), coast_pixels(&off, &app));
        assert!(
            lines > none + 500,
            "{view:?}: {lines} with the coastline, {none} without"
        );
    }
}

/// The count of the pixels that differ between two pictures in the canvas.
fn changed_pixels(a: &image::RgbaImage, b: &image::RgbaImage, app: &IsothermApp) -> usize {
    let r = app.globe.rect * PIXELS_PER_POINT;
    let mut count = 0;
    for y in (r.top() as u32..r.bottom() as u32).step_by(2) {
        for x in (r.left() as u32..r.right() as u32).step_by(2) {
            let (p, q) = (a.get_pixel(x, y).0, b.get_pixel(x, y).0);
            if p.iter().zip(q).any(|(&p, q)| p.abs_diff(q) > 8) {
                count += 1;
            }
        }
    }
    count
}

#[test]
#[ignore = "gpu"]
fn the_graticule_draws_lines_on_the_globe_and_the_flat_map() {
    for view in [WorldView::Globe, WorldView::Flat] {
        let (on, app) = render_app(explore_app(view, false));
        let mut off = explore_app(view, false);
        off.globe.graticule = false;
        let (off, _) = render_app(off);
        let changed = changed_pixels(&on, &off, &app);
        assert!(changed > 300, "{view:?}: {changed} pixels of the graticule");
    }
}

/// Saves a picture of each panel of the dock open in the iPad layout, with
/// a run of one year and a point, to `target/isotherm` when
/// `VALE_SCREENSHOTS` is set.
#[test]
#[ignore = "gpu"]
fn manual_screenshots_of_each_panel() {
    use isotherm_app::app::Panel;
    for panel in Panel::ALL {
        let mut app = explore_app(WorldView::Globe, true);
        app.explore.pin = Some(lonlat_to_dir(10.0, 20.0));
        app.dock = vale_shell::dock::Dock::new();
        for other in Panel::ALL {
            app.dock.open(other);
        }
        for pane in &mut app.dock.panes {
            pane.folded = pane.panel() != panel;
        }
        let mut harness = gpu_harness_with((1194.0, 834.0), app);
        harness.run_steps(30);
        harness.render().unwrap();
        harness.step();
        let file = format!("pad-panel-{}", panel.name().to_lowercase());
        screenshot::save(&mut harness, &file);
    }
}

/// Saves a picture of each panel in the sheet of the iPhone layout, with a
/// result and a point, of the sheet at its title row and at its full
/// height, and of the outer screen of iPhone Duo with the Layers panel and
/// with the Air card, to `target/isotherm` when `VALE_SCREENSHOTS` is set.
/// The cards of the sections are in `manual_screenshots_of_each_section`.
#[test]
#[ignore = "gpu"]
fn manual_screenshots_of_each_sheet_panel() {
    use isotherm_app::app::Panel;
    let inset = |top: f32, right: f32| {
        egui::SafeAreaInsets(egui::epaint::MarginF32 {
            left: 0.0,
            right,
            top,
            bottom: 34.0,
        })
    };
    let panels = Panel::ALL.into_iter().map(|panel| (panel, 0.0, ""));
    let detents = [
        (Panel::Point, f32::INFINITY, "-title"),
        (Panel::Layers, f32::NEG_INFINITY, "-full"),
    ];
    for (panel, offset, detent) in panels.chain(detents) {
        let mut app = explore_app(WorldView::Globe, false);
        app.safe_area = Some(inset(59.0, 0.0));
        app.explore.pin = Some(lonlat_to_dir(10.0, 20.0));
        app.open_panel(panel);
        app.sheet.offset = offset;
        let mut harness = gpu_harness_with((393.0, 852.0), app);
        harness.run_steps(30);
        harness.render().unwrap();
        harness.step();
        let file = format!("phone-sheet-{}{detent}", panel.name().to_lowercase());
        screenshot::save(&mut harness, &file);
    }
    for section in [None, Some(Section::Air)] {
        let mut app = explore_app(WorldView::Globe, false);
        app.safe_area = Some(inset(0.0, 84.0));
        app.camera = Some(egui::Rect::from_min_size(
            egui::pos2(409.0, 9.0),
            egui::vec2(30.0, 30.0),
        ));
        app.open_panel(Panel::Layers);
        app.open_section = section;
        let mut harness = gpu_harness_with((466.0, 678.0), app);
        harness.run_steps(30);
        harness.render().unwrap();
        harness.step();
        let part = section.map_or("layers", Section::name).to_lowercase();
        screenshot::save(&mut harness, &format!("duo-outer-{part}"));
    }
}

/// Saves pictures of the result on an iPad, an iPhone, and the
/// desktop to `target/isotherm` when `VALE_SCREENSHOTS` is set.
#[test]
#[ignore = "gpu"]
fn manual_screenshots_of_the_result() {
    let phone = egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: 59.0,
        bottom: 34.0,
    });
    let layouts = [
        ("pad", (1194.0, 834.0), Layout::Pad, None),
        ("phone", (393.0, 852.0), Layout::Pad, Some(phone)),
        ("desktop", (1440.0, 900.0), Layout::Desktop, None),
    ];
    for (name, size, layout, safe_area) in layouts {
        for view in [WorldView::Globe, WorldView::Flat] {
            let mut app = explore_app(view, true);
            app.layout = layout;
            app.safe_area = safe_area;
            app.explore.pin = Some(lonlat_to_dir(10.0, 20.0));
            let mut harness = gpu_harness_with(size, app);
            harness.run_steps(4);
            harness.render().unwrap();
            harness.step();
            let file = format!("explore-{name}-{}", view.name().to_lowercase());
            screenshot::save(&mut harness, &file);
        }
    }
}

/// Saves a picture of the desktop layout at 1440 by 900, with the Air
/// section, the Point tab of the dock, the legend card, the month bar, and
/// the value under the pointer in the status bar, to `target/isotherm` when
/// `VALE_SCREENSHOTS` is set.
#[test]
#[ignore = "gpu"]
fn manual_screenshot_of_the_desktop_layout() {
    use isotherm_app::app::Panel;
    let mut app = explore_app(WorldView::Globe, true);
    app.layout = Layout::Desktop;
    app.open_section = Some(Section::Air);
    app.open_panel(Panel::Point);
    app.explore.pin = Some(lonlat_to_dir(18.0, 26.5));
    let mut harness = gpu_harness_with((1440.0, 900.0), app);
    harness.run_steps(4);
    let at = harness.state().globe.rect.center() + egui::vec2(40.0, -60.0);
    harness.event(egui::Event::PointerMoved(at));
    harness.run_steps(4);
    harness.render().unwrap();
    harness.step();
    screenshot::save(&mut harness, "desktop-layout");
}

/// The worlds of the start screen: the name, the folder, the center of
/// the picture, and the run state.
const START_WORLDS: [(&str, &str, (f64, f64), RunStatus); 6] = [
    ("Earth test", "local", (20.0, 20.0), RunStatus::Stable),
    ("Kareth", "cloud", (-60.0, 10.0), RunStatus::None),
    ("Thalassa", "local", (170.0, -10.0), RunStatus::Paused),
    ("Dune", "cloud", (100.0, 30.0), RunStatus::Stable),
    ("Umbra", "local", (-150.0, -30.0), RunStatus::OutOfDate),
    ("Sorrel", "cloud", (60.0, -40.0), RunStatus::None),
];

/// An app on the start screen with the worlds of `START_WORLDS`, in a
/// local folder and in iCloud Drive, in `dir`. A paused world has a saved
/// run. The first world is the newest.
fn start_app(dir: &std::path::Path, layout: Layout) -> IsothermApp {
    let mut app = IsothermApp::sample(layout).unwrap();
    let mut folders = isotherm_app::worlds::Folders::new(dir.join("local"), dir.join("state"));
    folders.set_cloud(Some(dir.join("cloud")));
    app.folders = Some(folders);
    app.state_dir = Some(dir.join("state"));
    let now = std::time::SystemTime::now();
    for (i, (name, folder, (lon, lat), run)) in START_WORLDS.into_iter().enumerate() {
        let folder = dir.join(folder);
        std::fs::create_dir_all(&folder).unwrap();
        let mut world = isotherm_app::document::Document::sample().unwrap().world;
        world.name = name.to_owned();
        let view = vale_globe::view::GlobeView::centered(lon, lat);
        let picture = isotherm_app::thumbnail::render(
            &world.terrain,
            &view,
            isotherm_app::thumbnail::SIZE,
            None,
        );
        let path = folder.join(format!("{name}.gpkg"));
        let mut file = isotherm_store::WorldFile::create(&path, &world, "").unwrap();
        file.set_thumbnail(&picture).unwrap();
        if run == RunStatus::Paused {
            let key = file.settings_key(8).unwrap();
            let mut sim = isotherm_app::run::Simulation::new(&world, 8, key, false, None);
            file.save_run(&sim.snapshot().unwrap()).unwrap();
        }
        drop(file);
        let time = now - std::time::Duration::from_secs(60 * i as u64);
        std::fs::File::options()
            .write(true)
            .open(&path)
            .unwrap()
            .set_modified(time)
            .unwrap();
    }
    app.screen = Screen::Start;
    app
}

/// Gives the worlds of the start screen the run states of `START_WORLDS`.
/// A world file has no stable and no out of date state yet.
fn set_run_states(app: &mut IsothermApp) {
    for entry in &mut app.start.entries {
        let world = START_WORLDS.iter().find(|w| w.0 == entry.name).unwrap();
        entry.run = world.3;
    }
}

/// Saves a picture of the start screen in the desktop, iPad, and iPhone
/// layouts, and of the rename dialog on the iPhone, when `VALE_SCREENSHOTS`
/// is set.
#[test]
#[ignore = "gpu"]
fn manual_screenshots_of_the_start_screen() {
    let phone = egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: 59.0,
        bottom: 34.0,
    });
    let layouts = [
        ("desktop", (1440.0, 900.0), Layout::Desktop, None),
        ("pad", (1194.0, 834.0), Layout::Pad, None),
        ("phone", (393.0, 852.0), Layout::Pad, Some(phone)),
    ];
    for (name, size, layout, safe_area) in layouts {
        let dir = tempfile::tempdir().unwrap();
        let mut app = start_app(dir.path(), layout);
        app.safe_area = safe_area;
        let mut harness = gpu_harness_with(size, app);
        harness.run_steps(2);
        if name == "desktop" {
            // The open world has an outline.
            let path = dir.path().join("local/Earth test.gpkg");
            harness.state_mut().open_world(&path);
            harness.state_mut().screen = Screen::Start;
            harness.run_steps(2);
        }
        set_run_states(harness.state_mut());
        harness.run_steps(4);
        harness.render().unwrap();
        harness.step();
        screenshot::save(&mut harness, &format!("start-{name}"));
        if name == "phone" {
            let path = harness.state().start.entries[0].path.clone();
            let world = harness.state().start.entries[0].name.clone();
            harness.state_mut().start.dialog =
                Some(isotherm_app::app::Dialog::Rename { path, name: world });
            harness.run_steps(20);
            screenshot::save(&mut harness, "start-phone-rename");
        }
    }
}

/// Writes the sample Earth as an 8-bit grey PNG, from its lowest to its
/// highest level.
fn write_earth_8_bit(path: &std::path::Path) {
    let earth = concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/../isotherm-import/data/earth.png"
    );
    let grey = image::open(earth).unwrap().to_luma16();
    let low = grey.pixels().map(|p| p.0[0]).min().unwrap();
    let high = grey.pixels().map(|p| p.0[0]).max().unwrap().max(low + 1);
    let span = f64::from(high - low);
    let small = image::GrayImage::from_fn(grey.width(), grey.height(), |x, y| {
        let level = f64::from(grey.get_pixel(x, y).0[0] - low);
        image::Luma([(level / span * 255.0).round() as u8])
    });
    small.save(path).unwrap();
}

/// Saves a picture of the heights step of the new world form on the iPad
/// and the iPhone, and of the world menu on the iPad, when
/// `VALE_SCREENSHOTS` is set.
#[test]
#[ignore = "gpu"]
fn manual_screenshots_of_the_new_world_form() {
    let inset = |top: f32, bottom: f32| {
        Some(egui::SafeAreaInsets(egui::epaint::MarginF32 {
            left: 0.0,
            right: 0.0,
            top,
            bottom,
        }))
    };
    let layouts = [
        ("pad", (1194.0, 834.0), Layout::Pad, None),
        ("phone", (393.0, 852.0), Layout::Pad, inset(59.0, 34.0)),
        (
            "short-phone",
            (360.0, 640.0),
            Layout::Pad,
            inset(40.0, 20.0),
        ),
        ("desktop", (1440.0, 900.0), Layout::Desktop, None),
    ];
    for (name, size, layout, safe_area) in layouts {
        let dir = tempfile::tempdir().unwrap();
        let png = dir.path().join("earth_relief.png");
        write_earth_8_bit(&png);
        let mut app = start_app(dir.path(), layout);
        app.safe_area = safe_area;
        let mut harness = gpu_harness_with(size, app);
        harness.run_steps(2);
        set_run_states(harness.state_mut());
        harness.state_mut().new_world_form();
        let pick = isotherm_app::app::Pick::NewImage;
        harness.state_mut().picked_file(pick, &png);
        harness.run_steps(30);
        screenshot::save(&mut harness, &format!("new-world-{name}"));
        harness.state_mut().new_world = None;
        harness.state_mut().new_world_form();
        harness.run_steps(30);
        screenshot::save(&mut harness, &format!("new-world-source-{name}"));
        if name.ends_with("phone") {
            let error = "Could not read Naos.gpkg: the file is not a PNG, TIFF, or PSD \
                image, and it is not a Vale project. Choose a heightmap image or a Vale \
                project, and try again.";
            harness.state_mut().new_world.as_mut().unwrap().error = Some(error.to_owned());
            harness.run_steps(30);
            screenshot::save(&mut harness, &format!("new-world-error-{name}"));
            harness.state_mut().new_world.as_mut().unwrap().error = None;
        }
        harness.state_mut().new_world_sample();
        harness.run_steps(30);
        screenshot::save(&mut harness, &format!("new-world-name-{name}"));
        if !name.ends_with("phone") {
            // The world menu of an open world.
            harness.state_mut().new_world = None;
            let path = dir.path().join("local/Earth test.gpkg");
            harness.state_mut().open_world(&path);
            harness.run_steps(4);
            let menu = harness.get_by_label(isotherm_app::app::WORLD_MENU).rect();
            harness.state_mut().world_menu.open = Some(menu);
            harness.run_steps(30);
            screenshot::save(&mut harness, &format!("world-menu-{name}"));
            harness.state_mut().world_menu.open = None;
            harness.state_mut().world_menu.info = true;
            harness.run_steps(30);
            screenshot::save(&mut harness, &format!("file-info-{name}"));
        }
    }
}

/// The device of the model, one for all tests.
fn model_gpu() -> &'static isotherm_gpu::Gpu {
    static GPU: std::sync::OnceLock<isotherm_gpu::Gpu> = std::sync::OnceLock::new();
    GPU.get_or_init(|| isotherm_gpu::Gpu::new(true).expect("the GPU tests need a wgpu adapter"))
}

#[test]
#[ignore = "gpu"]
fn the_gpu_step_has_a_measured_time() {
    let gpu = model_gpu();
    let world = isotherm_world::World::flat("Flat", isotherm_world::Planet::earth(), 8);
    let ms = isotherm_app::memory::measure_gpu_ms_per_step(gpu, &world, 32).expect("a time");
    assert!(ms > 0.0 && ms.is_finite(), "{ms}");
}

#[test]
#[ignore = "gpu"]
fn the_gpu_step_runs_a_month_of_a_simulation() {
    use isotherm_app::run::Simulation;
    let gpu = model_gpu();
    let world = isotherm_world::World::flat("Flat", isotherm_world::Planet::earth(), 8);
    let month = u64::from(isotherm_sim::STEPS_PER_MONTH);
    let mut on_gpu = Simulation::new(&world, 32, 0, false, Some(gpu));
    let mut on_cpu = Simulation::new(&world, 32, 0, false, None);
    assert!(on_gpu.on_gpu());
    assert!(!on_cpu.on_gpu());
    on_gpu.run_steps(month);
    on_cpu.run_steps(month);
    assert_eq!(on_gpu.step_count(), month);
    assert_eq!(on_gpu.step_count(), on_cpu.step_count());
    assert_eq!(on_gpu.snapshot().unwrap().step, month);
    // A worker thread steps the GPU model too.
    let mut worker = on_gpu.threaded();
    worker.run_steps(month);
    assert!(worker.on_gpu());
    assert!(
        worker.step_count() >= 2 * month,
        "{} steps, {:?}, {:?}",
        worker.step_count(),
        worker.phase(),
        worker.failure()
    );
    assert_eq!(worker.snapshot().unwrap().step, worker.step_count());
}
