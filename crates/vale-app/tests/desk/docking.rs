//! Tests of the drag of a panel tab between the docks.

use eframe::egui::{self, Pos2, vec2};
use vale_app::ui::desk::docking::{self, Drop};
use vale_app::ui::desk::docks::{PanelId, Side};

use crate::{Desk, desk};

fn pointer(h: &mut Desk, event: egui::Event) {
    h.input_mut().events.push(event);
    h.run_steps(2);
}

fn button(pos: Pos2, pressed: bool) -> egui::Event {
    egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn a_drag_shows_the_targets_and_drops_the_panel_in_a_split() {
    let mut h = desk();
    let (_, _, stack, _) = h.state().desk.docking.placed.stacks[0];
    let tab = stack.min + vec2(24.0, 17.0);
    pointer(&mut h, egui::Event::PointerMoved(tab));
    pointer(&mut h, button(tab, true));
    for k in 1..=4 {
        let pos = tab + vec2(20.0 * k as f32, 10.0 * k as f32);
        pointer(&mut h, egui::Event::PointerMoved(pos));
    }
    assert_eq!(h.state().desk.docking.panel(), Some(PanelId::Layers));

    let rects = h.state().desk.rects.unwrap();
    let targets = docking::targets(&h.state().desk.docking.placed, &rects);
    let drops: Vec<Drop> = targets.iter().map(|(d, _)| *d).collect();
    for drop in [
        Drop::Dock(Side::Left),
        Drop::Dock(Side::Bottom),
        Drop::Tabs(Side::Right, 0),
        Drop::Tabs(Side::Right, 1),
        Drop::Split(Side::Right, 2),
    ] {
        assert!(drops.contains(&drop), "{drop:?} is not a target");
    }
    let split = targets
        .iter()
        .find(|(d, _)| *d == Drop::Split(Side::Right, 2))
        .unwrap()
        .1
        .center();
    pointer(&mut h, egui::Event::PointerMoved(split));
    assert_eq!(
        h.state().desk.docking.lit,
        Some(Drop::Split(Side::Right, 2))
    );

    pointer(&mut h, button(split, false));
    let model = &h.state().desk.docks.model;
    assert_eq!(h.state().desk.docking.drag, None);
    assert_eq!(model.find(PanelId::Layers), Some((Side::Right, 2)));
    assert_eq!(model.right[2].tabs, [PanelId::Layers]);
}
