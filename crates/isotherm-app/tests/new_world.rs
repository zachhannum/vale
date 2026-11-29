//! The new world form of the start screen, with no GPU.

use std::path::{Path, PathBuf};

use egui_kittest::kittest::Queryable;
use isotherm_app::app::{
    BACK, CANCEL, CREATE_WORLD, EIGHT_BIT, FROM_IMAGE, FROM_SAMPLE, FROM_VALE, IsothermApp, LOWEST,
    Layout, NEW_WORLD, NEXT, Pick, STEPS_WARNING, Step, Workspace,
};
use isotherm_app::headless::harness_with;
use isotherm_app::worlds::{Folders, Location};
use vale_shell::pad::metrics::TOUCH;
use vale_shell::pad::number::plus_name;

type H = egui_kittest::Harness<'static, IsothermApp>;

const PAD: (f32, f32) = (1194.0, 834.0);
const PHONE: (f32, f32) = (393.0, 852.0);
const DESKTOP: (f32, f32) = (1440.0, 900.0);

/// The start screen of the sample world, with a local folder in `dir`, and
/// a cloud folder if `cloud` is true.
fn start(dir: &Path, layout: Layout, size: (f32, f32), cloud: bool) -> H {
    let mut app = IsothermApp::sample(layout).unwrap();
    let mut folders = Folders::new(dir.join("local"), dir.join("state"));
    if cloud {
        folders.set_cloud(Some(dir.join("cloud")));
        folders.set_choice(Location::Cloud);
    }
    app.folders = Some(folders);
    app.state_dir = Some(dir.join("state"));
    app.workspace = Workspace::Worlds;
    let mut h = harness_with(size, app);
    h.run_steps(3);
    h
}

/// Opens the form with the New world card.
fn open_form(h: &mut H) {
    h.get_by_label(NEW_WORLD).click();
    h.run_steps(3);
}

fn step(h: &H) -> Step {
    h.state().new_world.as_ref().expect("the form is open").step
}

fn click(h: &mut H, name: &str) {
    h.get_by_label(name).click();
    h.run_steps(3);
}

/// Writes a grey PNG of `bits` bits: black in the west half, white in the
/// east half.
fn write_png(path: &Path, bits: u8) {
    let (w, h) = (64u32, 32u32);
    let mut data = Vec::new();
    for i in 0..w * h {
        let white = i % w >= w / 2;
        match bits {
            8 => data.push(if white { 255 } else { 0 }),
            _ => data.extend(if white { [255, 255] } else { [0, 0] }),
        }
    }
    let file = std::fs::File::create(path).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), w, h);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(match bits {
        8 => png::BitDepth::Eight,
        _ => png::BitDepth::Sixteen,
    });
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&data).unwrap();
}

/// Writes a Vale project named Aurelia, with a radius of 3,000 km and two
/// height layers with different ranges.
fn write_project(path: &Path) {
    use vale_store::{HEIGHT_UNIT, Project, ProjectFile};
    let world = vale_store::World {
        name: "Aurelia".to_owned(),
        radius_km: 3_000.0,
        ..vale_store::World::default()
    };
    let mut project = Project::new(world);
    let unit = || HEIGHT_UNIT.into();
    project.add_raster("Height 1".to_owned(), 64, unit(), -6000.0, 6000.0);
    project.add_raster("Height 2".to_owned(), 64, unit(), -2000.0, 3000.0);
    ProjectFile::create(path, &project).unwrap();
}

/// Checks that each control of the form is at least the touch size.
fn check_touch(h: &H, what: &str) {
    for control in &h.state().controls {
        let size = control.rect.size();
        assert!(
            size.x >= TOUCH - 0.01 && size.y >= TOUCH - 0.01,
            "{what}: {} is {size:?}",
            control.name
        );
    }
}

#[test]
fn the_new_world_card_opens_the_form_with_three_sources() {
    let dir = tempfile::tempdir().unwrap();
    let layouts = [
        (Layout::Pad, PAD),
        (Layout::Pad, PHONE),
        (Layout::Desktop, DESKTOP),
    ];
    for (layout, size) in layouts {
        let mut h = start(dir.path(), layout, size, false);
        assert!(h.state().new_world.is_none());
        h.get_all_by_label(NEW_WORLD).next().unwrap().click();
        h.run_steps(3);
        assert_eq!(step(&h), Step::Source, "{size:?}");
        for source in [FROM_IMAGE, FROM_VALE, FROM_SAMPLE] {
            h.get_by_label(source);
        }
        if layout == Layout::Pad {
            check_touch(&h, &format!("source at {size:?}"));
        }
        click(&mut h, CANCEL);
        assert!(h.state().new_world.is_none(), "{size:?}");
    }
}

#[test]
fn heightmap_image_and_vale_project_ask_for_a_file() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = start(dir.path(), Layout::Pad, PAD, false);
    open_form(&mut h);
    h.get_by_label(FROM_IMAGE).click();
    h.step();
    assert_eq!(h.state().pick, Some(Pick::NewImage));
    h.state_mut().pick = None;
    h.get_by_label(FROM_VALE).click();
    h.step();
    assert_eq!(h.state().pick, Some(Pick::NewVale));
}

#[test]
fn an_image_starts_at_the_default_heights_and_makes_a_world() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("Pangaea.png");
    write_png(&png, 8);
    for (size, phone) in [(PAD, false), (PHONE, true)] {
        let mut h = start(dir.path(), Layout::Pad, size, false);
        open_form(&mut h);
        h.state_mut().picked_file(Pick::NewImage, &png);
        h.run_steps(3);
        assert_eq!(step(&h), Step::Heights);
        let heights = |h: &H| {
            h.state()
                .new_world
                .as_ref()
                .unwrap()
                .image()
                .unwrap()
                .heights()
        };
        assert_eq!(heights(&h), (-8000.0, 8000.0));
        check_touch(&h, &format!("heights at {size:?}"));
        if phone {
            continue;
        }
        // The lowest height goes up from −8,000 m to −7,900 m.
        click(&mut h, &plus_name(LOWEST));
        assert_eq!(heights(&h), (-7900.0, 8000.0));
        click(&mut h, NEXT);
        assert_eq!(step(&h), Step::Name);
        assert_eq!(h.state().new_world.as_ref().unwrap().name, "Pangaea");
        click(&mut h, CREATE_WORLD);
        let app = h.state();
        assert!(app.new_world.is_none(), "{:?}", app.status);
        assert_eq!(app.doc.path, Some(dir.path().join("local/Pangaea.gpkg")));
        assert_eq!(app.doc.world.terrain.low_m, -7900.0);
        assert_eq!(app.doc.world.terrain.high_m, 8000.0);
        assert_eq!(app.workspace, Workspace::Explore);
    }
}

#[test]
fn an_8_bit_image_shows_the_warning_and_a_16_bit_image_does_not() {
    let dir = tempfile::tempdir().unwrap();
    for bits in [8, 16] {
        let png = dir.path().join(format!("Image {bits}.png"));
        write_png(&png, bits);
        let mut h = start(dir.path(), Layout::Pad, PAD, false);
        open_form(&mut h);
        h.state_mut().picked_file(Pick::NewImage, &png);
        h.run_steps(3);
        let warned = bits == 8;
        assert_eq!(h.query_by_label(STEPS_WARNING).is_some(), warned, "{bits}");
        assert_eq!(h.query_by_label(EIGHT_BIT).is_some(), warned, "{bits}");
    }
}

#[test]
fn back_goes_to_the_step_before() {
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("Pangaea.png");
    write_png(&png, 8);
    let mut h = start(dir.path(), Layout::Pad, PAD, false);
    open_form(&mut h);
    h.state_mut().picked_file(Pick::NewImage, &png);
    h.run_steps(3);
    click(&mut h, NEXT);
    click(&mut h, BACK);
    assert_eq!(step(&h), Step::Heights);
    click(&mut h, BACK);
    assert_eq!(step(&h), Step::Source);
    click(&mut h, FROM_SAMPLE);
    assert_eq!(step(&h), Step::Name);
    click(&mut h, BACK);
    assert_eq!(step(&h), Step::Source);
}

#[test]
fn the_sample_world_makes_an_earth_world_while_a_world_is_open() {
    let dir = tempfile::tempdir().unwrap();
    let local = dir.path().join("local");
    std::fs::create_dir_all(&local).unwrap();
    let borea = local.join("Borea.gpkg");
    let world = isotherm_world::World::flat("Borea", isotherm_world::Planet::earth(), 16);
    isotherm_store::WorldFile::create(&borea, &world).unwrap();
    let mut h = start(dir.path(), Layout::Pad, PAD, false);
    h.state_mut().open_world(&borea);
    h.state_mut().workspace = Workspace::Worlds;
    h.run_steps(3);
    open_form(&mut h);
    click(&mut h, FROM_SAMPLE);
    assert_eq!(h.state().new_world.as_ref().unwrap().name, "Earth");
    check_touch(&h, "name");
    click(&mut h, CREATE_WORLD);
    let app = h.state();
    let earth = local.join("Earth.gpkg");
    assert_eq!(app.doc.path, Some(earth.clone()));
    assert_eq!(app.doc.world.name, "Earth");
    assert!(isotherm_store::summary(&earth).unwrap().thumbnail.is_some());
    assert!(isotherm_store::summary(&borea).unwrap().thumbnail.is_some());
}

#[test]
fn a_vale_project_with_two_height_layers_asks_for_one() {
    let dir = tempfile::tempdir().unwrap();
    let vale = dir.path().join("Project.gpkg");
    write_project(&vale);
    let before = std::fs::read(&vale).unwrap();
    let mut h = start(dir.path(), Layout::Pad, PAD, false);
    open_form(&mut h);
    h.state_mut().picked_file(Pick::NewVale, &vale);
    h.run_steps(3);
    assert_eq!(step(&h), Step::Layer);
    h.get_by_label("Height 1");
    check_touch(&h, "layer");
    click(&mut h, "Height 2");
    click(&mut h, NEXT);
    assert_eq!(step(&h), Step::Name);
    assert_eq!(h.state().new_world.as_ref().unwrap().name, "Aurelia");
    click(&mut h, CREATE_WORLD);
    let app = h.state();
    assert!(app.new_world.is_none(), "{:?}", app.status);
    assert_eq!(app.doc.path, Some(dir.path().join("local/Aurelia.gpkg")));
    assert_eq!(app.doc.world.name, "Aurelia");
    assert_eq!(app.doc.world.planet.radius_m, 3_000_000.0);
    assert_eq!(app.doc.world.terrain.low_m, -2000.0);
    assert_eq!(app.doc.world.terrain.high_m, 3000.0);
    assert_eq!(std::fs::read(&vale).unwrap(), before);
}

#[test]
fn the_location_row_shows_only_with_a_cloud_folder() {
    let dir = tempfile::tempdir().unwrap();
    for cloud in [false, true] {
        let mut h = start(dir.path(), Layout::Pad, PAD, cloud);
        open_form(&mut h);
        click(&mut h, FROM_SAMPLE);
        let icloud = Location::Cloud.label(false);
        assert_eq!(h.query_by_label(icloud).is_some(), cloud);
        if cloud {
            click(&mut h, Location::Local.label(false));
            click(&mut h, CREATE_WORLD);
            let path: Option<PathBuf> = h.state().doc.path.clone();
            assert_eq!(path, Some(dir.path().join("local/Earth.gpkg")));
            let folders = h.state().folders.as_ref().unwrap();
            assert_eq!(folders.choice(), Location::Local);
        }
    }
}
