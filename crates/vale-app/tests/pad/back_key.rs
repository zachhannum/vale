//! The back key of Android.

use crate::*;

/// Presses the back key, which is the back gesture of Android.
fn press_back(h: &mut Pad) {
    h.key_press(egui::Key::BrowserBack);
    h.run_steps(2);
}

#[test]
fn the_back_key_closes_the_open_menu_and_then_the_panel() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().pad.open(Panel::Brush);
    h.state_mut().pad.open(Panel::Layers);
    h.state_mut().pad.panels_menu = true;
    h.run_steps(2);
    press_back(&mut h);
    assert!(!h.state().pad.panels_menu);
    assert!(h.state().pad.is_open(Panel::Layers));
    press_back(&mut h);
    assert!(!h.state().pad.is_open(Panel::Layers));
    assert!(h.state().pad.is_open(Panel::Brush));
    press_back(&mut h);
    assert!(!h.state().pad.is_open(Panel::Brush));
}

#[test]
fn the_back_key_goes_back_one_page() {
    let mut h = pad(BOARDS[0]);
    let height = h.state().doc.project.rasters()[0].id;
    let state = h.state_mut();
    state.pad.open(Panel::Layers);
    state.pad.layer = Some(LayerRef::Raster(height));
    state.pad.page = Some(Page::Hillshade);
    h.run_steps(2);
    press_back(&mut h);
    assert_eq!(h.state().pad.page, None);
    assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(height)));
    press_back(&mut h);
    assert_eq!(h.state().pad.layer, None);
    assert!(h.state().pad.is_open(Panel::Layers));
}

#[test]
fn the_back_key_closes_a_form_before_the_panel() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().pad.open(Panel::Layers);
    h.state_mut().world_form = Some(WorldForm::properties(&World::default()));
    h.run_steps(2);
    press_back(&mut h);
    assert!(h.state().world_form.is_none());
    assert!(h.state().pad.is_open(Panel::Layers));
}

#[test]
fn the_back_key_closes_a_form_on_the_start_screen() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().screen = Screen::Browser;
    h.state_mut().world_form = Some(WorldForm::new_world());
    h.run_steps(2);
    press_back(&mut h);
    assert!(h.state().world_form.is_none());
    assert_eq!(h.state().screen, Screen::Browser);
    press_back(&mut h);
    assert_eq!(h.state().screen, Screen::Browser);
}

#[test]
fn the_back_key_does_nothing_on_the_bare_workspace() {
    let mut h = pad(BOARDS[0]);
    let controls = h.state().pad.controls.len();
    press_back(&mut h);
    let state = h.state();
    assert!(state.pad.dock().panes.is_empty());
    assert_eq!(state.screen, Screen::Editor);
    assert_eq!(state.workspace, Workspace::Globe);
    assert_eq!(state.pad.controls.len(), controls);
}
