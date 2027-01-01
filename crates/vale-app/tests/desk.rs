//! Tests of the desktop layout. Each part of the layout has its own file in
//! `tests/desk`.

mod desk {
    mod atlas;
    mod compile_cards;
    mod docking;
    mod frame;
    mod frame_editors;
    mod geometry;
    mod keys;
    mod layers;
    mod menus;
    mod panels;
    mod rail;
    mod section;
    mod settings;
    mod start;
    mod tools;
}

use eframe::egui::{self, vec2};
use egui_kittest::Harness;
use vale_app::document::Document;
use vale_app::ui::{AppState, Layout, draw};

mod common;
mod images;
mod screenshot;

pub type Desk = Harness<'static, AppState>;

/// The size of the window of the mockups.
pub const WINDOW: (f32, f32) = (1440.0, 900.0);

/// The state of a sample world in the desktop layout.
pub fn state() -> AppState {
    let mut state = AppState::new(Document::sample()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Desktop);
    state
}

/// The desktop layout of `state` in a window of `size`.
pub fn desk_with(state: AppState, (width, height): (f32, f32)) -> Desk {
    let mut h = Harness::builder()
        .with_size(vec2(width, height))
        .with_pixels_per_point(1.0)
        .build_ui_state(|ui, state: &mut AppState| draw(ui, state), state);
    h.run_steps(3);
    h
}

/// The desktop layout of a sample world in the window of the mockups.
pub fn desk() -> Desk {
    desk_with(state(), WINDOW)
}

/// The texts that the last frame painted.
pub fn painted_texts(h: &Desk) -> Vec<String> {
    fn visit(shape: &egui::Shape, texts: &mut Vec<String>) {
        match shape {
            egui::Shape::Text(text) => texts.push(text.galley.text().to_owned()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, texts)),
            _ => {}
        }
    }
    let mut texts = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut texts);
    }
    texts
}
