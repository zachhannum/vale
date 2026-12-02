//! The desktop layout with no GPU: the title bar, the rail and the section
//! column, the dock with its tabs, the legend card, the month bar, and the
//! status bar.

mod zonal;

use eframe::egui;
use egui_kittest::kittest::Queryable;
use isotherm_app::app::{
    CHART, DOCK, DOCK_COLUMN, DOCK_TABS, DOCK_TABS_PANELS, IsothermApp, LEGEND_CARD, Layout,
    MONTH_BAR, Panel, RAIL_WIDTH, REDO, SECTION_COLUMN, STATUS_BAR, TITLE_BAR, UNDO, VIEW, WORLDS,
    dock_tab,
};
use isotherm_app::headless::harness_with;
use isotherm_app::settings::{Section, Setting};

type H = egui_kittest::Harness<'static, IsothermApp>;

const DESKTOP: (f32, f32) = (1440.0, 900.0);

fn desktop(section: Option<Section>) -> H {
    let mut app = IsothermApp::sample(Layout::Desktop).unwrap();
    app.set_means(Some(zonal::zonal_means()));
    app.open_section = section;
    let mut h = harness_with(DESKTOP, app);
    h.run_steps(6);
    h
}

fn card(h: &H, id: &str) -> egui::Rect {
    let cards = &h.state().cards;
    let found = cards.iter().find(|(name, _)| *name == id);
    found.map(|(_, r)| *r).unwrap_or_else(|| panic!("{id}"))
}

/// The rect of a control, also of a control that is off.
fn control(h: &H, name: &str) -> egui::Rect {
    h.get_by_label(name).rect()
}

#[test]
fn the_parts_of_the_desktop_sit_at_their_places() {
    let h = desktop(Some(Section::Air));
    let screen = h.ctx.viewport_rect();
    let bar = card(&h, TITLE_BAR);
    let status = card(&h, STATUS_BAR);
    assert_eq!(bar.top(), screen.top());
    assert_eq!(status.bottom(), screen.bottom());

    // The title bar: the world name at the left, the capsule at the
    // middle, and the view button, Undo, Redo, and Dock at the right.
    for name in [WORLDS, VIEW, UNDO, REDO, DOCK] {
        let rect = control(&h, name);
        assert!(bar.contains_rect(rect), "{name} {rect:?} is not in {bar:?}");
    }
    let menu = card(&h, "world-menu-card");
    assert!(bar.contains_rect(menu) && menu.right() < screen.width() / 3.0);
    let capsule = card(&h, "capsule");
    assert!((capsule.center().x - screen.center().x).abs() < 1.0);
    assert!(bar.contains_rect(capsule));
    for name in [VIEW, UNDO, REDO, DOCK] {
        assert!(
            control(&h, name).left() > 2.0 * screen.width() / 3.0,
            "{name}"
        );
    }

    // The rail and the section column at the left.
    let rail = card(&h, "rail");
    assert_eq!(rail.left(), screen.left());
    assert!(rail.top() >= bar.bottom());
    let column = card(&h, SECTION_COLUMN);
    assert_eq!(column.left(), RAIL_WIDTH);
    assert_eq!(column.top(), bar.bottom());
    assert!(column.contains_rect(control(&h, Setting::Co2.label())));

    // The dock at the right, with the tabs of its panels.
    let dock = card(&h, DOCK_COLUMN);
    assert_eq!(dock.right(), screen.right());
    assert_eq!(dock.top(), bar.bottom());
    assert_eq!(dock.bottom(), status.top());
    let tabs = card(&h, DOCK_TABS);
    for panel in DOCK_TABS_PANELS {
        assert!(
            tabs.contains_rect(control(&h, &dock_tab(panel))),
            "{panel:?}"
        );
    }

    // The legend card at the top right of the canvas and the month bar at
    // the bottom middle of the canvas.
    let canvas = h.state().globe.rect;
    assert_eq!(canvas.left(), column.right());
    assert_eq!(canvas.right(), dock.left());
    let legend = card(&h, LEGEND_CARD);
    assert!(canvas.contains_rect(legend));
    assert!(legend.top() - canvas.top() < 20.0);
    assert!(canvas.right() - legend.right() < 20.0);
    assert_eq!(h.state().legend_name(true), "Temperature · July · Preview");
    let month = card(&h, MONTH_BAR);
    assert!(canvas.contains_rect(month));
    assert!((month.center().x - canvas.center().x).abs() < 1.0);
    assert!(canvas.bottom() - month.bottom() < 20.0);
}

#[test]
fn a_tab_of_the_dock_shows_its_panel_and_the_dock_button_hides_the_dock() {
    let mut h = desktop(None);
    assert_eq!(h.state().dock_tab, Panel::Layers);
    let chart = |h: &H| h.state().cards.iter().any(|(id, _)| *id == CHART);
    assert!(!chart(&h));
    h.get_by_label(&dock_tab(Panel::Run)).click();
    h.run_steps(3);
    assert!(chart(&h));
    h.get_by_label(DOCK).click();
    h.run_steps(3);
    let cards = &h.state().cards;
    assert!(!cards.iter().any(|(id, _)| *id == DOCK_COLUMN));
    let canvas = h.state().globe.rect;
    assert_eq!(canvas.right(), h.ctx.viewport_rect().right());
}

#[test]
fn the_status_bar_shows_the_value_and_the_place_under_the_pointer() {
    let mut h = desktop(None);
    let status = card(&h, STATUS_BAR);
    assert!(h.state().hover_text().is_none());
    let at = h.state().globe.rect.center();
    h.event(egui::Event::PointerMoved(at));
    h.run_steps(3);
    let (value, place) = h.state().hover_text().expect("the pointer is on the world");
    assert!(value.ends_with("°C"), "{value}");
    let app = h.state();
    let fine = app.value_at(app.explore.hover.unwrap()).unwrap();
    assert_eq!(value, app.shown_layer().value_text(fine));
    assert!(place.contains('°') && place.ends_with(" m"), "{place}");
    for text in [&value, &place] {
        let rect = h.get_by_label(text).rect();
        assert!(status.expand(1.0).contains_rect(rect), "{text} {rect:?}");
    }
    h.event(egui::Event::PointerGone);
    h.run_steps(3);
    assert!(h.query_by_label(&value).is_none());
}
