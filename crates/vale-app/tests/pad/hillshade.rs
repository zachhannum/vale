//! The hillshade page of a height layer.

use crate::*;

#[test]
fn the_effects_of_a_height_layer_open_the_smoothing_the_hillshade_and_the_rivers() {
    use vale_app::ui::pad::raster::{HILLSHADE, RIVERS, SMOOTHING};
    let pages = [
        (SMOOTHING, Page::Smoothing),
        (HILLSHADE, Page::Hillshade),
        (RIVERS, Page::Rivers),
    ];
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        open_height(&mut h);
        for (name, page) in pages {
            open_effect(&mut h, name, page);
            tap(&mut h, "Back to Height");
            assert_eq!(h.state().pad.page, None, "{what}: {name}");
        }
    }
}

/// The controls of the page of the hillshade, from the top.
const HILLSHADE_PAGE: [&str; 7] = [
    raster::HILLSHADE_ON,
    raster::HILLSHADE_OPACITY,
    raster::HILLSHADE_HIGHLIGHTS,
    raster::HILLSHADE_AZIMUTH,
    raster::HILLSHADE_ALTITUDE,
    raster::HILLSHADE_RELIEF,
    raster::HILLSHADE_COLOR,
];

#[test]
fn the_hillshade_row_of_a_height_layer_opens_its_page() {
    use raster::{COLOR_STOPS, HILLSHADE};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        open_height(&mut h);
        scroll_to(&mut h, HILLSHADE);
        let card = panel(&h, Panel::Layers).unwrap();
        let rect = control(&h, HILLSHADE).unwrap_or_else(|| panic!("{what}: no row"));
        assert!(card.contains_rect(rect), "{what}: the row is {rect:?}");
        for name in HILLSHADE_PAGE {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        tap(&mut h, HILLSHADE);
        assert_eq!(h.state().pad.page, Some(Page::Hillshade), "{what}");
        tap(&mut h, "Back to Height");
        assert_eq!(h.state().pad.page, None, "{what}");

        // A layer that is not a height layer has no hillshade.
        let spec = vale_app::ui::RasterSpec {
            name: "Rain".to_string(),
            unit: "mm".to_string(),
            min: 0.0,
            max: 4000.0,
            face_size: 128,
            rock_cell: vale_terrain::ROCK_CELL,
        };
        let rain = h.state_mut().add_raster(spec).unwrap();
        h.state_mut().pad.layer = Some(LayerRef::Raster(rain));
        h.run_steps(2);
        scroll_to(&mut h, COLOR_STOPS);
        assert!(control(&h, COLOR_STOPS).is_some(), "{what}");
        assert!(control(&h, HILLSHADE).is_none(), "{what}");
    }
}

#[test]
fn the_hillshade_page_has_each_control_inside_the_card() {
    use raster::{HILLSHADE, HILLSHADE_HIGHLIGHTS, HILLSHADE_ON, HILLSHADE_OPACITY};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let height = open_height(&mut h);
        scroll_to(&mut h, HILLSHADE);
        tap(&mut h, HILLSHADE);
        assert!(!hillshade_of(&h, height).on, "{what}");
        for name in &HILLSHADE_PAGE[1..] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        tap(&mut h, HILLSHADE_ON);
        assert!(hillshade_of(&h, height).on, "{what}");
        for name in HILLSHADE_PAGE {
            scroll_to(&mut h, name);
            let card = panel(&h, Panel::Layers).unwrap();
            let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: no {name}"));
            assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
            check_controls(&h, &format!("{what} at {name}"));
        }
        screenshot::save(&mut h, &format!("pad-hillshade-{}", size.0));

        // The opacity is in whole percents.
        set_number(&mut h, HILLSHADE_OPACITY, "0");
        assert_eq!(hillshade_of(&h, height).opacity, 0.0, "{what}");
        set_number(&mut h, HILLSHADE_OPACITY, "40.4");
        assert_eq!(hillshade_of(&h, height).opacity, 0.4, "{what}");
        let opacity = hillshade_of(&h, height).opacity;
        assert!(opacity > 0.0, "{what}: {opacity}");

        // The highlights start on, and a tap turns them off.
        assert!(hillshade_of(&h, height).highlights, "{what}");
        scroll_to_row(&mut h, HILLSHADE_HIGHLIGHTS);
        tap(&mut h, HILLSHADE_HIGHLIGHTS);
        assert!(!hillshade_of(&h, height).highlights, "{what}");

        // The switch hides the rows, and the layer keeps their values.
        scroll_to_row(&mut h, HILLSHADE_ON);
        tap(&mut h, HILLSHADE_ON);
        let off = Hillshade {
            on: false,
            opacity,
            highlights: false,
            ..Hillshade::default()
        };
        assert_eq!(hillshade_of(&h, height), off, "{what}");
        for name in &HILLSHADE_PAGE[1..] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
    }
}

#[test]
fn a_tap_on_the_compass_dial_sets_the_light_direction() {
    use raster::HILLSHADE_AZIMUTH;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let (mut h, height) = hillshade_page(size);
        scroll_to_row(&mut h, HILLSHADE_AZIMUTH);
        let r = control(&h, HILLSHADE_AZIMUTH).unwrap();
        let center = r.center();
        let azimuth = |h: &Pad| hillshade_of(h, height).azimuth;
        assert_eq!(azimuth(&h), 315.0, "{what}");
        finger_tap(&mut h, pos2(r.right() - 4.0, center.y));
        assert_eq!(azimuth(&h), 90.0, "{what}");
        finger_tap(&mut h, pos2(center.x, r.top() + 4.0));
        assert_eq!(azimuth(&h), 0.0, "{what}");
        drag(
            &mut h,
            pos2(r.right() - 4.0, center.y),
            pos2(center.x, r.bottom() - 4.0),
            None,
        );
        assert_eq!(azimuth(&h), 180.0, "{what}");
        // A tap near a compass point snaps to it.
        let a = 47.0_f32.to_radians();
        finger_tap(&mut h, center + 60.0 * vec2(a.sin(), -a.cos()));
        assert_eq!(azimuth(&h), 45.0, "{what}");
    }
}

#[test]
fn the_hillshade_sliders_set_the_light_height_and_the_relief() {
    use raster::{HILLSHADE_ALTITUDE, HILLSHADE_RELIEF};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let (mut h, height) = hillshade_page(size);
        // The light height is in whole degrees from 5° to 85°.
        set_number(&mut h, HILLSHADE_ALTITUDE, "0");
        assert_eq!(hillshade_of(&h, height).altitude, 5.0, "{what}");
        set_number(&mut h, HILLSHADE_ALTITUDE, "90");
        assert_eq!(hillshade_of(&h, height).altitude, 85.0, "{what}");
        set_number(&mut h, HILLSHADE_ALTITUDE, "30.4");
        assert_eq!(hillshade_of(&h, height).altitude, 30.0, "{what}");

        // The relief is in hundredths from 0.25 to 4, and a drag from the
        // left end stops at 1.
        set_number(&mut h, HILLSHADE_RELIEF, "0");
        assert_eq!(hillshade_of(&h, height).exaggeration, 0.25, "{what}");
        set_number(&mut h, HILLSHADE_RELIEF, "9");
        assert_eq!(hillshade_of(&h, height).exaggeration, 4.0, "{what}");
        set_number(&mut h, HILLSHADE_RELIEF, "1.234");
        assert_eq!(hillshade_of(&h, height).exaggeration, 1.23, "{what}");
    }
}
