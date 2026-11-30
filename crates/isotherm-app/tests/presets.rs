//! The Presets card with no GPU: a tile for each preset, what a preset
//! changes, its undo step, and the highlight.

use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{IsothermApp, Layout, PRESET_HIGHLIGHT, UNDO};
use isotherm_app::document::Document;
use isotherm_app::headless::harness_with;
use isotherm_app::settings::Section;
use isotherm_store::WorldFile;
use isotherm_world::presets::ClimatePreset;
use isotherm_world::{Humidity, Planet, World};

type H = egui_kittest::Harness<'static, IsothermApp>;

fn presets(dir: &std::path::Path) -> H {
    let path = dir.join("world.gpkg");
    let mut world = World::flat("Test", Planet::earth(), 16);
    world.terrain.sea_level_m = world.terrain.clamp_sea(100.0);
    WorldFile::create(&path, &world, "").unwrap();
    let mut app = IsothermApp::new(Document::open(&path).unwrap(), Layout::Pad);
    app.open_section = Some(Section::Presets);
    let mut h = harness_with((1194.0, 834.0), app);
    h.run_steps(3);
    h
}

fn click(h: &mut H, label: &str) {
    h.get_by_label(label).click();
    h.run_steps(2);
}

fn highlights(h: &H) -> Vec<egui::Rect> {
    h.state()
        .cards
        .iter()
        .filter(|(id, _)| *id == PRESET_HIGHLIGHT)
        .map(|(_, r)| *r)
        .collect()
}

#[test]
fn the_card_shows_a_tile_for_each_preset() {
    let dir = tempfile::tempdir().unwrap();
    let h = presets(dir.path());
    for name in [
        "Earth-like",
        "Cold",
        "Hot house",
        "Tidally locked",
        "Arid",
        "Humid",
    ] {
        h.get_by_label(name);
    }
    assert_eq!(ClimatePreset::ALL.len(), 6);
}

#[test]
fn the_presets_card_has_arid_and_humid() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = presets(dir.path());
    // Six tiles in three rows of two, of one size, with no overlap.
    let tiles: Vec<egui::Rect> = (ClimatePreset::ALL.iter())
        .map(|p| h.get_by_label(p.name()).rect())
        .collect();
    for (i, tile) in tiles.iter().enumerate() {
        assert_eq!(tile.size(), tiles[0].size());
        assert!(tile.width() >= 44.0 && tile.height() >= 44.0);
        let (row, column) = (i / 2, i % 2);
        assert_eq!(tile.top(), tiles[2 * row].top(), "{i}");
        assert_eq!(tile.left(), tiles[column].left(), "{i}");
        for other in &tiles[..i] {
            assert!(!tile.intersects(other.shrink(1.0)), "{i}");
        }
    }
    assert_eq!(tiles[4].top(), tiles[5].top());
    assert!(tiles[4].top() > tiles[2].bottom());
    click(&mut h, "Arid");
    let planet = &h.state().doc.world.planet;
    assert!(ClimatePreset::Arid.matches(planet));
    assert_eq!(planet.atmosphere.humidity, Humidity::Drier);
    let lit = highlights(&h);
    assert_eq!(lit.len(), 1);
    assert!(h.get_by_label("Arid").rect().contains(lit[0].center()));
    click(&mut h, "Humid");
    let planet = &h.state().doc.world.planet;
    assert!(ClimatePreset::Humid.matches(planet));
    assert_eq!(planet.atmosphere.humidity, Humidity::Wetter);
    assert_eq!(planet.atmosphere.co2_ppm, 560.0);
    let lit = highlights(&h);
    assert!(h.get_by_label("Humid").rect().contains(lit[0].center()));
}

#[test]
fn a_preset_changes_the_star_the_orbit_the_rotation_and_the_air_only() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = presets(dir.path());
    let before_planet = h.state().doc.world.planet.clone();
    let before_sea = h.state().doc.world.terrain.sea_level_m;
    let revision = h.state().doc.terrain_revision();
    click(&mut h, "Tidally locked");
    let after = &h.state().doc.world;
    assert!(ClimatePreset::TidallyLocked.matches(&after.planet));
    assert_ne!(after.planet.star, before_planet.star);
    assert_ne!(after.planet.orbit, before_planet.orbit);
    assert_ne!(after.planet.rotation, before_planet.rotation);
    click(&mut h, "Hot house");
    let after = &h.state().doc.world;
    assert_ne!(after.planet.atmosphere, before_planet.atmosphere);
    assert_eq!(after.planet.radius_m, before_planet.radius_m);
    assert_eq!(after.planet.gravity, before_planet.gravity);
    assert_eq!(after.terrain.sea_level_m, before_sea);
    assert!(!h.state().doc.can_redo());
    assert_eq!(h.state().doc.terrain_revision(), revision);
}

#[test]
fn a_preset_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = presets(dir.path());
    click(&mut h, "Cold");
    let path = h.state().doc.path.clone().unwrap();
    assert!(ClimatePreset::Cold.matches(&WorldFile::open(&path).unwrap().1.planet));
    click(&mut h, UNDO);
    assert_eq!(h.state().doc.world.planet, Planet::earth());
    assert!(!h.state().doc.can_undo());
}

#[test]
fn only_the_tile_of_the_matching_preset_has_the_highlight() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = presets(dir.path());
    let lit = highlights(&h);
    assert_eq!(lit.len(), 1);
    assert!(
        h.get_by_label("Earth-like")
            .rect()
            .contains(lit[0].center())
    );
    click(&mut h, "Cold");
    let lit = highlights(&h);
    assert_eq!(lit.len(), 1);
    assert!(h.get_by_label("Cold").rect().contains(lit[0].center()));
    // A planet that no preset matches has no highlight.
    h.state_mut().doc.world.planet.rotation.tilt_deg = 50.0;
    h.run_steps(2);
    assert!(highlights(&h).is_empty());
}
