//! The Cross section tool.

use eframe::egui::{self, Key, Pos2, vec2};
use egui_kittest::kittest::Queryable;
use vale_app::globe::Tool;
use vale_app::ui::pad::{CLEAR_LINE, SECTION};
use vale_app::ui::section::{HARD, PLAIN, SOFT};

use crate::{Desk, desk, painted_texts, screenshot};

fn mouse_drag(h: &mut Desk, from: Pos2, to: Pos2) {
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    h.event(egui::Event::PointerMoved(from));
    h.step();
    h.event(button(from, true));
    h.step();
    for i in 1..=6 {
        h.event(egui::Event::PointerMoved(from.lerp(to, i as f32 / 6.0)));
        h.step();
    }
    h.event(button(to, false));
    h.run_steps(3);
}

#[test]
fn the_rail_has_the_tool_and_the_mouse_draws_and_moves_the_line() {
    let mut h = desk();
    let state = h.state_mut();
    let id = state.add_height();
    assert_eq!(state.set_rock_detail(id, Some(2)), Ok(true));
    h.run_steps(2);
    assert!(h.query_by_label(SECTION).is_none());
    h.state_mut().globe.preview.rock = true;
    h.run_steps(2);
    let rail = h.state().desk.rail.rect.unwrap();
    let cell = h.get_by_label(SECTION);
    assert!(rail.contains_rect(cell.rect()));
    cell.click();
    h.run_steps(3);
    assert_eq!(h.state().globe.tool, Tool::Section);
    assert!(h.query_by_label(CLEAR_LINE).is_some());

    let mid = h.state().globe.rect.center() + vec2(0.0, 60.0);
    let (a, b) = (mid - vec2(100.0, 0.0), mid + vec2(100.0, 0.0));
    mouse_drag(&mut h, a, b);
    let line = h.state().globe.section.line().unwrap();
    let card = h.state().section_card.unwrap();
    let free = h.state().desk.rects.unwrap().free;
    assert!(free.contains_rect(card) && !card.intersects(rail));
    let texts = painted_texts(&h);
    assert!(
        [SOFT, HARD, PLAIN]
            .iter()
            .all(|name| texts.iter().any(|t| t == name))
    );
    screenshot::save(&mut h, "desk-section");

    mouse_drag(&mut h, b, b + vec2(0.0, 40.0));
    let moved = h.state().globe.section.line().unwrap();
    assert!(moved[0] == line[0] && moved[1] != line[1]);
    mouse_drag(&mut h, mid + vec2(0.0, 20.0), mid + vec2(0.0, 60.0));
    let turned = h.state().globe.section.line().unwrap();
    assert!(turned[0] != moved[0] && turned[1] != moved[1]);

    h.key_press(Key::Escape);
    h.run_steps(2);
    assert!(h.state().globe.section.is_empty());
    assert_eq!(h.state().globe.tool, Tool::Section);
}
