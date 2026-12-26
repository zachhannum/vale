//! The smoothing page and the effects of a raster layer.

use crate::*;

#[test]
fn the_smoothing_page_has_the_switch_and_the_minimum_feature_sizes() {
    use vale_app::ui::pad::raster::{BLEND_DEPTH, FEATURE_SIZE, LAND_SIZE, SEA_SIZE, SMOOTHING};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let height = open_height(&mut h);
        let smoothing = |h: &Pad| h.state().doc.project.raster(height).unwrap().smoothing;
        assert!(!smoothing(&h).on, "{what}");
        open_effect(&mut h, SMOOTHING, Page::Smoothing);
        let stepper = format!("Increase {BLEND_DEPTH}");
        for name in [LAND_SIZE, SEA_SIZE, &stepper] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        // The switch turns the smoothing on with the default sizes.
        tap(&mut h, SMOOTHING);
        let on = vale_store::Smoothing {
            on: true,
            feature_size: vale_store::Smoothing::FEATURE_SIZE_DEFAULT,
            sea_feature_size: vale_store::Smoothing::FEATURE_SIZE_DEFAULT,
            blend_depth: vale_store::Smoothing::BLEND_DEPTH_DEFAULT,
        };
        assert_eq!(smoothing(&h), on, "{what}");
        for name in [SMOOTHING, LAND_SIZE, SEA_SIZE, &stepper] {
            scroll_to(&mut h, name);
            let card = panel(&h, Panel::Layers).unwrap();
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
        }
        assert!(control(&h, FEATURE_SIZE).is_none(), "{what}");
        check_controls(&h, &format!("{what} with the smoothing"));
        screenshot::save(&mut h, &format!("pad-smoothing-{}", size.0));

        set_number(&mut h, LAND_SIZE, "0");
        assert_eq!(smoothing(&h).feature_size, 0.0, "{what}");
        set_number(&mut h, SEA_SIZE, "6");
        assert_eq!(smoothing(&h).sea_feature_size, 6.0, "{what}");
        assert_eq!(smoothing(&h).feature_size, 0.0, "{what}");
        scrolled_step(&mut h, BLEND_DEPTH, true);
        assert_eq!(smoothing(&h).blend_depth, 210.0, "{what}");
        set_number(&mut h, BLEND_DEPTH, "1500");
        assert_eq!(smoothing(&h).blend_depth, 1500.0, "{what}");
        scroll_to_control(&mut h, SMOOTHING);

        tap(&mut h, SMOOTHING);
        assert!(!smoothing(&h).on, "{what}");
        for name in [LAND_SIZE, SEA_SIZE, &stepper] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        tap(&mut h, SMOOTHING);
        assert!(smoothing(&h).on, "{what}");
    }
}

#[test]
fn the_smoothing_page_of_another_raster_layer_has_one_feature_size() {
    use vale_app::ui::pad::raster::{BLEND_DEPTH, FEATURE_SIZE, LAND_SIZE, SEA_SIZE, SMOOTHING};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let spec = vale_app::ui::RasterSpec {
            name: "Rain".to_string(),
            unit: "mm".to_string(),
            min: 0.0,
            max: 4000.0,
            face_size: 128,
            rock_cell: vale_terrain::ROCK_CELL,
        };
        let rain = h.state_mut().add_raster(spec).unwrap();
        h.run_steps(2);
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Rain");
        open_effect(&mut h, SMOOTHING, Page::Smoothing);
        tap(&mut h, SMOOTHING);
        scroll_to(&mut h, FEATURE_SIZE);
        let card = panel(&h, Panel::Layers).unwrap();
        let rect = control(&h, FEATURE_SIZE).unwrap_or_else(|| panic!("{what}: no slider"));
        assert!(card.contains_rect(rect), "{what}: {rect:?}");
        let stepper = format!("Increase {BLEND_DEPTH}");
        for name in [LAND_SIZE, SEA_SIZE, &stepper] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        set_number(&mut h, FEATURE_SIZE, "3");
        let smoothing = h.state().doc.project.raster(rain).unwrap().smoothing;
        assert_eq!(smoothing.feature_size, 3.0, "{what}");
    }
}

#[test]
fn the_effects_of_another_raster_layer_have_the_smoothing_alone() {
    use vale_app::ui::pad::raster::{HILLSHADE, RIVERS, SMOOTHING};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let spec = vale_app::ui::RasterSpec {
            name: "Rain".to_string(),
            unit: "mm".to_string(),
            min: 0.0,
            max: 4000.0,
            face_size: 64,
            rock_cell: vale_terrain::ROCK_CELL,
        };
        h.state_mut().add_raster(spec).unwrap();
        h.run_steps(2);
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Rain");
        // The Effects section ends above the File section, so a row between
        // the Smoothing row and the export row would show.
        scroll_to(&mut h, SMOOTHING);
        scroll_to(&mut h, EXPORT_LAYER);
        assert!(control(&h, SMOOTHING).is_some(), "{what}");
        for name in [HILLSHADE, RIVERS] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        open_effect(&mut h, SMOOTHING, Page::Smoothing);
    }
}

#[test]
fn the_context_strip_of_split_has_smoothing_and_snap() {
    use vale_app::ui::pad::{RESHAPE, SPLIT};
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    choose_split(&mut h);
    for name in [SMOOTHING, SNAP] {
        assert!(control(&h, name).is_some(), "{name}");
    }
    for name in [RESHAPE, vale_app::ui::pad::POLYGON_MODE] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    check_controls(&h, SPLIT);
}
