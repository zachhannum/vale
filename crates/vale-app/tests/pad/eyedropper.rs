//! The eyedropper of the color picker.

use crate::*;

const SHADE_EYEDROPPER: &str = "Shade color eyedropper";

#[test]
fn the_eyedropper_picks_the_color_of_the_screen_under_the_finger() {
    let (mut h, id) = eyedropper_page();
    assert!(control(&h, eyedropper::CANCEL).is_none());
    tap(&mut h, SHADE_EYEDROPPER);
    assert!(control(&h, eyedropper::CANCEL).is_some());

    // The pixel at (x, y) of the gradient is (x, y, 128), up to 255.
    let gradient = |at: Pos2| [at.x.min(255.0) as u8, at.y.min(255.0) as u8, 128];
    let from = h.state().globe.rect.center();
    let at = pos2(200.0, 230.0);
    let view = h.state().globe.view;
    drag(&mut h, from, at, None);
    assert_eq!(hillshade_of(&h, id).color, gradient(at));
    assert_eq!(h.state().globe.view, view);
    assert!(control(&h, eyedropper::CANCEL).is_none());
    assert!(control(&h, "Shade color hue").is_some());
}

#[test]
fn a_touch_does_not_go_to_a_control_while_the_eyedropper_is_on() {
    let (mut h, id) = eyedropper_page();
    // A tap on the hex field opens its keypad.
    let field = control(&h, "Shade color hex").unwrap();
    tap(&mut h, SHADE_EYEDROPPER);
    finger_tap(&mut h, field.center());
    assert!(control(&h, "Shade color hue").is_some());
    assert!(control(&h, "Shade color hex 0").is_none());
    let at = field.center();
    let picked = [at.x.min(255.0) as u8, at.y.min(255.0) as u8, 128];
    assert_eq!(hillshade_of(&h, id).color, picked);
}

#[test]
#[ignore = "gpu"]
fn the_eyedropper_picks_a_pixel_of_the_globe() {
    let mut h = gpu_pad(BOARDS[0]);
    let id = open_height(&mut h);
    scroll_to(&mut h, raster::HILLSHADE);
    tap(&mut h, raster::HILLSHADE);
    tap(&mut h, raster::HILLSHADE_ON);
    scroll_to(&mut h, raster::HILLSHADE_COLOR);
    tap(&mut h, raster::HILLSHADE_COLOR);
    scroll_to(&mut h, "Shade color hue");
    settle(&mut h);
    let at = h.state().globe.rect.center() - vec2(60.0, 40.0);
    let pixel = h.render().unwrap().get_pixel(at.x as u32, at.y as u32).0;

    tap(&mut h, SHADE_EYEDROPPER);
    touch(&mut h, egui::TouchPhase::Start, at, None);
    h.run_steps(2);
    screenshot::save(&mut h, "pad-eyedropper");
    touch(&mut h, egui::TouchPhase::End, at, None);
    h.run_steps(3);
    assert_eq!(hillshade_of(&h, id).color, [pixel[0], pixel[1], pixel[2]]);
}

#[test]
fn cancel_ends_the_eyedropper_and_keeps_the_color() {
    let (mut h, id) = eyedropper_page();
    let color = hillshade_of(&h, id).color;
    tap(&mut h, SHADE_EYEDROPPER);
    tap(&mut h, eyedropper::CANCEL);
    assert!(control(&h, eyedropper::CANCEL).is_none());
    assert_eq!(hillshade_of(&h, id).color, color);
    // The next touch goes to the picker again.
    tap(&mut h, SHADE_EYEDROPPER);
    assert!(control(&h, eyedropper::CANCEL).is_some());
}

#[test]
fn the_panel_goes_away_while_the_eyedropper_is_on() {
    use raster::HILLSHADE_COLOR;
    use vale_app::ui::pad::popover;
    let hue = "Shade color hue";
    let gone = |h: &Pad, what: &str| {
        assert!(control(h, eyedropper::CANCEL).is_some(), "{what}");
        assert!(control(h, hue).is_none(), "{what}");
        assert!(control(h, HILLSHADE_COLOR).is_none(), "{what}");
        assert!(panel(h, Panel::Layers).is_none(), "{what}");
        assert!(h.state().pad.dock_ui.rect.is_none(), "{what}");
        assert!(popover::rect(&h.ctx).is_none(), "{what}");
        assert!(h.state().pad.color_page.open.is_some(), "{what}");
    };

    // A wide screen: the dock and the picker card beside it. A pick brings
    // them back.
    let (mut h, id) = eyedropper_page();
    let dock = h.state().pad.dock_ui.rect;
    let layers = panel(&h, Panel::Layers);
    let card = popover::rect(&h.ctx);
    let swatch = control(&h, hue);
    assert!(card.is_some() && swatch.is_some());
    tap(&mut h, SHADE_EYEDROPPER);
    gone(&h, "the card beside the dock");
    let at = layers.unwrap().center();
    finger_tap(&mut h, at);
    let picked = [at.x.min(255.0) as u8, at.y.min(255.0) as u8, 128];
    assert_eq!(hillshade_of(&h, id).color, picked);
    assert!(control(&h, eyedropper::CANCEL).is_none());
    assert_eq!(h.state().pad.dock_ui.rect, dock);
    assert_eq!(panel(&h, Panel::Layers), layers);
    assert_eq!(popover::rect(&h.ctx), card);
    assert_eq!(control(&h, hue), swatch);

    // A compact screen: the sheet with the page in place of the panel.
    // Cancel brings it back.
    let (mut h, id) = gradient_hillshade_page(BOARDS[3]);
    scroll_to(&mut h, HILLSHADE_COLOR);
    tap(&mut h, HILLSHADE_COLOR);
    let color = hillshade_of(&h, id).color;
    let layers = panel(&h, Panel::Layers);
    let swatch = control(&h, hue);
    assert!(layers.is_some() && swatch.is_some());
    tap(&mut h, SHADE_EYEDROPPER);
    gone(&h, "the sheet");
    tap(&mut h, eyedropper::CANCEL);
    assert!(control(&h, eyedropper::CANCEL).is_none());
    assert_eq!(hillshade_of(&h, id).color, color);
    assert_eq!(panel(&h, Panel::Layers), layers);
    assert_eq!(control(&h, hue), swatch);
    check_controls(&h, "the sheet after the eyedropper");

    // The card of a band with the picker page of its fill.
    use raster::FILL_COLOR;
    let mut h = gradient_pad(BOARDS[0]);
    open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    open_fill(&mut h);
    let fill_hue = format!("{FILL_COLOR} hue");
    let band = h.state().pad.style.card;
    let swatch = control(&h, &fill_hue);
    assert!(band.is_some() && swatch.is_some());
    tap(&mut h, &format!("{FILL_COLOR} eyedropper"));
    assert!(control(&h, eyedropper::CANCEL).is_some());
    assert!(h.state().pad.style.card.is_none());
    assert!(control(&h, &fill_hue).is_none());
    assert!(h.state().pad.dock_ui.rect.is_none());
    tap(&mut h, eyedropper::CANCEL);
    assert_eq!(h.state().pad.style.card, band);
    assert_eq!(control(&h, &fill_hue), swatch);
}

#[test]
fn the_eyedropper_arms_the_pick_and_a_tap_on_the_globe_sets_sea_level() {
    use vale_app::ui::pad::height_fit::PICK;
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let (mut h, id) = fit_pad(size);
        fit_tap(&mut h, PICK);
        assert!(h.state().height_fit.as_ref().unwrap().picking, "{what}");
        let at = globe_spot(&h);
        let dir = h.state().globe.unproject(at).unwrap();
        let grey = h.state().globe.raster_map(id).unwrap().sample(dir);
        assert_ne!(grey, fit_input(&h).sea, "{what}");
        touch(&mut h, egui::TouchPhase::Start, at, None);
        h.step();
        touch(&mut h, egui::TouchPhase::End, at, None);
        h.run_steps(3);
        assert_eq!(fit_input(&h).sea, grey, "{what}");
        assert!(!h.state().height_fit.as_ref().unwrap().picking, "{what}");
    }
}
