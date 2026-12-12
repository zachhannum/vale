//! The Atlas workspace of the desktop layout: the page, the Pages panel,
//! the Frame panel, and Fit map.

use egui_kittest::kittest::Queryable;
use vale_app::ui::atlas::FrameTab;
use vale_app::ui::desk::atlas::{self, POSITION};
use vale_app::ui::pad::atlas::{FIT_MAP_TO_FRAME, NEATLINE, SCALE, page_title};
use vale_app::ui::{AppState, Workspace};

use crate::{Desk, WINDOW, desk_with, state};

/// The Atlas workspace of the sample world.
fn atlas_state() -> AppState {
    let mut state = state();
    state.workspace = Workspace::Atlas;
    state
}

/// The Atlas workspace with a new frame selected.
fn with_frame() -> Desk {
    let mut state = atlas_state();
    vale_app::ui::atlas::add_frame(&mut state).expect("a frame");
    desk_with(state, WINDOW)
}

fn top(h: &Desk, label: &str) -> f32 {
    h.get_by_label(label).rect().top()
}

#[test]
fn the_pages_panel_lists_the_pages() {
    let mut state = atlas_state();
    vale_app::ui::atlas::add_page(&mut state);
    let names: Vec<_> = state
        .doc
        .project
        .atlas
        .pages
        .iter()
        .enumerate()
        .map(|(i, p)| page_title(i, &p.name))
        .collect();
    assert!(names.len() >= 2);
    let mut h = desk_with(state, WINDOW);
    for name in &names {
        assert!(h.query_by_label(name).is_some(), "no row for {name}");
    }
    h.get_by_label(&names[0]).click();
    h.run_steps(2);
    let first = h.state().doc.project.atlas.pages[0].id;
    assert_eq!(h.state().atlas.page, first);
}

#[test]
fn the_frame_panel_has_the_map_and_the_scale_first() {
    let h = with_frame();
    let map = top(&h, atlas::MAP);
    let scale = top(&h, SCALE);
    assert!(map < scale, "the map is above the scale");
    for later in [NEATLINE, POSITION] {
        assert!(scale < top(&h, later), "the scale is above {later}");
    }
}

#[test]
fn the_tabs_of_the_frame_panel_are_the_tabs_of_its_dock() {
    let mut h = with_frame();
    assert!(h.state().desk.atlas.sections_in_strip);
    let projection = h.get_by_label("Projection").rect();
    assert!(
        projection.bottom() < top(&h, atlas::MAP),
        "the tabs are above the map"
    );
    assert!(h.query_by_label("Style").is_none());
    h.get_by_label("Projection").click();
    h.run_steps(2);
    assert_eq!(h.state().atlas.tab, FrameTab::Projection);
}

#[test]
fn fit_map_is_dim_without_a_frame() {
    let state = atlas_state();
    assert!(!atlas::fit_map_enabled(&state));
}

#[test]
fn fit_map_fits_the_map_in_the_selected_frame() {
    let mut state = atlas_state();
    let id = vale_app::ui::atlas::add_frame(&mut state).expect("a frame");
    assert!(atlas::fit_map_enabled(&state));
    atlas::fit_map(&mut state);
    let fitted = state.doc.project.atlas.frame(id).unwrap().scale;
    vale_app::ui::atlas::set_scale(&mut state, id, fitted * 3.0);
    atlas::fit_map(&mut state);
    let scale = state.doc.project.atlas.frame(id).unwrap().scale;
    assert!(
        (scale - fitted).abs() < fitted * 1e-6,
        "{scale} != {fitted}"
    );
}

#[test]
fn position_holds_fit_map() {
    // The rail has Fit map too, so only the right dock counts. The row can
    // be below the fold of the panel.
    let in_panel = |h: &Desk| {
        let rects = h.state().desk.rects.expect("the layout ran");
        let dock = rects.right_dock.expect("the right dock");
        h.query_all_by_label(FIT_MAP_TO_FRAME)
            .any(|n| dock.x_range().contains(n.rect().center().x))
    };
    let mut h = with_frame();
    assert!(!in_panel(&h));
    h.get_by_label(POSITION).click();
    h.run_steps(2);
    assert!(in_panel(&h));
}
