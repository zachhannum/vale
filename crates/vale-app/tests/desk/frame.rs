//! The frame of the desktop layout: the canvas fills the window, and the
//! window shows only the information that you need.

use egui_kittest::kittest::Queryable;

use vale_app::ui::desk::{Platform, frame};

use crate::{WINDOW, desk, desk_with, painted_texts, state};

#[test]
fn the_canvas_covers_the_window() {
    let h = desk();
    let rects = h.state().desk.rects.expect("the layout ran");
    assert_eq!(rects.canvas.min, eframe::egui::pos2(0.0, 0.0));
    assert_eq!(rects.canvas.size(), eframe::egui::vec2(WINDOW.0, WINDOW.1));
    assert!(rects.left_dock.is_some() && rects.right_dock.is_some());
}

#[test]
fn the_window_shows_no_save_state() {
    let h = desk();
    assert!(h.query_by_label_contains("Saved").is_none());
    let texts = painted_texts(&h);
    assert!(texts.iter().all(|t| !t.contains("Saved")), "{texts:?}");
}

#[test]
fn the_window_shows_no_file_size_and_no_position() {
    let h = desk();
    let texts = painted_texts(&h);
    let sizes = [" KB", " MB", " GB"];
    let size = texts.iter().find(|t| sizes.iter().any(|u| t.ends_with(u)));
    assert!(size.is_none(), "a file size shows {size:?}");
    let places = ["° N", "° S", "° E", "° W", "°N", "°S", "°E", "°W"];
    let place = texts.iter().find(|t| places.iter().any(|p| t.contains(p)));
    assert!(place.is_none(), "a position shows {place:?}");
}

#[test]
fn the_canvas_has_no_zoom_percentage_and_no_scale_bar() {
    let h = desk();
    assert!(h.query_by_label_contains("%").is_none());
    let texts = painted_texts(&h);
    assert!(texts.iter().all(|t| !t.contains('%')), "{texts:?}");
    let units = [" km", " mi", " m", " ft", " lea"];
    let scale = texts.iter().find(|t| units.iter().any(|u| t.ends_with(u)));
    assert!(scale.is_none(), "a scale bar shows {scale:?}");
}

#[test]
fn the_theme_sets_the_palette_and_the_density() {
    use vale_app::ui::desk::Theme;
    use vale_shell::pad::metrics::{Density, density};
    use vale_shell::pad::theme::{Palette, palette};
    let mut state = crate::state();
    state.desk.theme = Theme::Fog;
    let _h = crate::desk_with(state, WINDOW);
    assert_eq!(palette(), Palette::Fog);
    assert_eq!(density(), Density::Desk);
    let _h = desk();
    assert_eq!(palette(), Palette::Stone);
}

mod title_bar {
    use eframe::egui::{Rect, ResizeDirection, pos2};
    use egui_kittest::kittest::Queryable;
    use vale_app::ui::Workspace;
    use vale_app::ui::desk::Platform;
    use vale_app::ui::desk::frame::{
        CLOSE, LEFT_DOCK, MAXIMIZE, MENU, MINIMIZE, RIGHT_DOCK, WORKSPACES, WORLD_MENU,
        resize_direction,
    };

    use crate::{Desk, WINDOW, desk_with, state};

    fn on(platform: Platform) -> Desk {
        let mut state = state();
        state.desk.platform = platform;
        desk_with(state, WINDOW)
    }

    #[test]
    fn the_title_bar_holds_the_dock_buttons_the_world_menu_and_the_switch() {
        for platform in [Platform::Mac, Platform::Win, Platform::Linux] {
            let h = on(platform);
            for name in [
                LEFT_DOCK,
                RIGHT_DOCK,
                WORLD_MENU,
                WORKSPACES[0],
                WORKSPACES[1],
            ] {
                assert!(
                    h.query_by_label(name).is_some(),
                    "{platform:?} has no {name}"
                );
            }
        }
    }

    #[test]
    fn the_app_draws_the_window_buttons_only_on_windows_and_linux() {
        for (platform, drawn) in [
            (Platform::Mac, false),
            (Platform::Win, true),
            (Platform::Linux, true),
        ] {
            let h = on(platform);
            for name in [MENU, MINIMIZE, MAXIMIZE, CLOSE] {
                assert_eq!(
                    h.query_by_label(name).is_some(),
                    drawn,
                    "{platform:?} {name}"
                );
            }
        }
    }

    #[test]
    fn a_dock_button_hides_and_shows_its_dock() {
        let mut h = on(Platform::Linux);
        h.get_by_label(LEFT_DOCK).click();
        h.run_steps(2);
        let rects = h.state().desk.rects.unwrap();
        assert!(rects.left_dock.is_none() && rects.right_dock.is_some());
        h.get_by_label(RIGHT_DOCK).click();
        h.run_steps(2);
        assert!(h.state().desk.rects.unwrap().right_dock.is_none());
        h.get_by_label(LEFT_DOCK).click();
        h.run_steps(2);
        assert!(h.state().desk.rects.unwrap().left_dock.is_some());
    }

    #[test]
    fn the_switch_opens_the_atlas() {
        let mut h = on(Platform::Mac);
        h.get_by_label(WORKSPACES[1]).click();
        h.run_steps(2);
        assert_eq!(h.state().workspace, Workspace::Atlas);
    }

    #[test]
    fn a_click_on_the_world_menu_sets_its_flag_for_one_frame() {
        let mut h = on(Platform::Win);
        assert!(!h.state().desk.frame.world_menu_clicked);
        h.get_by_label(WORLD_MENU).click();
        h.step();
        assert!(h.state().desk.frame.world_menu_clicked);
        assert!(h.state().desk.frame.world_menu_rect.is_some());
        h.step();
        assert!(!h.state().desk.frame.world_menu_clicked);
    }

    #[test]
    fn the_band_at_the_window_edge_resizes() {
        let screen = Rect::from_min_max(pos2(0.0, 0.0), pos2(1440.0, 900.0));
        let at = |x, y| resize_direction(screen, pos2(x, y));
        assert_eq!(at(2.0, 2.0), Some(ResizeDirection::NorthWest));
        assert_eq!(at(1438.0, 450.0), Some(ResizeDirection::East));
        assert_eq!(at(700.0, 898.0), Some(ResizeDirection::South));
        assert_eq!(at(700.0, 450.0), None);
    }

    #[test]
    #[ignore = "gpu"]
    fn the_corners_of_the_window_are_clear_on_linux() {
        let mut state = state();
        state.desk.platform = Platform::Linux;
        let setup = egui_kittest::wgpu::default_wgpu_setup();
        let mut h = vale_app::headless::ui_harness(state, (640.0, 480.0), 1.0, setup);
        h.run_steps(3);
        let image = h.render().unwrap();
        for (x, y) in [(0, 0), (639, 0), (0, 479), (639, 479)] {
            assert_eq!(image.get_pixel(x, y)[3], 0, "corner {x}, {y}");
        }
        assert_eq!(image.get_pixel(320, 240)[3], 255);
        assert_eq!(image.get_pixel(30, 240)[3], 255);
    }
}

#[test]
fn the_menu_button_opens_the_menus() {
    let mut s = state();
    s.desk.platform = Platform::Linux;
    let mut h = desk_with(s, WINDOW);
    h.get_by_label(frame::MENU).click();
    h.run_steps(2);
    assert!(h.state().desk.menu.open);
    assert!(h.query_by_label("Edit").is_some());
    h.get_by_label(frame::MENU).click();
    h.run_steps(2);
    assert!(!h.state().desk.menu.open);
}

#[test]
fn the_world_menu_opens_under_the_name_of_the_world() {
    let mut h = desk();
    h.get_by_label(frame::WORLD_MENU).click();
    h.run_steps(2);
    assert!(h.state().desk.menu.world);
    let name = h
        .state()
        .desk
        .frame
        .world_menu_rect
        .expect("the world menu");
    let card = h.state().desk.menu.rects[0];
    assert_eq!(card.left(), name.left());
    assert!(card.top() > name.bottom());
    assert!(h.query_by_label("Open world…").is_some());
    assert!(h.query_by_label("Export…").is_some());
}
