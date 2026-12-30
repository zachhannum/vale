//! The layout of the screens, the boards, and the safe area.

use crate::*;

#[test]
fn the_canvas_fills_the_screen_and_the_panels_float_over_it() {
    for size in BOARDS {
        let mut h = pad(size);
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        assert_eq!(h.state().globe.rect, screen, "{size:?}");
        open_panel(&mut h, "Layers");
        if h.state().pad.rects.unwrap().class != WidthClass::Compact {
            tap(&mut h, "Brush settings");
        }
        assert!(!h.state().pad.panels.is_empty());
        // The dock floats over the canvas, so the globe stays in place.
        assert_eq!(h.state().globe.rect, screen, "{size:?}");
        for card in cards(&h) {
            assert!(screen.contains_rect(card), "{size:?}: {card:?}");
        }
    }
}

#[test]
fn panel_text_follows_the_text_size_of_the_system() {
    use vale_app::text_size::TextSize;
    use vale_app::ui::pad::theme;
    for size in BOARDS {
        let mut h = painted_pad(size);
        assert_eq!(theme::body().size, 15.0);
        h.state_mut().text_size = TextSize::Accessibility5;
        let pad = &mut h.state_mut().pad;
        pad.close(Panel::Brush);
        pad.open(Panel::Layers);
        h.run_steps(2);
        assert_eq!(theme::body().size, 24.5, "{size:?}");
        for name in ["Layer Land", "Hide Rivers", "Open Places", ADD_LAYER] {
            assert!(control(&h, name).is_some(), "{size:?}: {name}");
        }
        check_controls(&h, &format!("{size:?} with the largest text"));
    }
}

#[test]
fn the_names_fit_on_an_iphone_with_the_largest_text() {
    use vale_app::text_size::TextSize;
    use vale_app::ui::pad::theme;
    let mut h = phone_pad();
    h.state_mut().text_size = TextSize::Accessibility5;
    h.state_mut().pad.close(Panel::Layers);
    h.run_steps(3);
    let width = |h: &Pad, text: &str, font: egui::FontId| {
        h.ctx
            .fonts_mut(|f| f.layout_no_wrap(text.to_owned(), font, egui::Color32::WHITE))
            .size()
    };
    // The capsule of the scale bar holds the bar and its labels.
    let scale = h.state().pad.scale_rect.unwrap();
    assert!(
        scale.height() >= 4.0 + 2.0 + width(&h, "0", theme::small()).y,
        "{scale:?}"
    );
    // Each tile of the Panels menu holds its name.
    h.state_mut().pad.panels_menu = true;
    h.run_steps(3);
    let menu = h.state().pad.panels_menu_rect.unwrap();
    for name in ["Layers", "Attributes", "Toolbox", "Brush"] {
        let tile = control(&h, name).unwrap();
        assert!(menu.contains_rect(tile), "{name}");
        assert!(tile.width() >= width(&h, name, theme::hint()).x, "{name}");
    }
    // Each word of a tile of the Toolbox fits in the tile.
    h.state_mut().pad.panels_menu = false;
    h.state_mut().pad.open(Panel::Toolbox);
    h.run_steps(3);
    let tile = control(&h, "Polygonize").unwrap();
    assert!(
        tile.width() >= width(&h, "Polygonize", theme::body()).x,
        "{tile:?}"
    );
    check_controls(&h, "the Toolbox with the largest text");
}

/// Writes an image of the brush panel in the ocean ridge mode, for a person
/// to look at.
#[test]
#[ignore]
fn screenshot_of_the_ocean_ridge_panel() {
    let mut state = state();
    state.add_height();
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = vale_app::headless::ui_harness(state, (1194.0, 834.0), 2.0, setup);
    h.run_steps(3);
    open_group(&mut h, ModeGroup::Terrain);
    h.render()
        .unwrap()
        .save("../../target/app/ocean-ridge-more.png")
        .unwrap();
    choose_mode(&mut h, "Ocean ridge");
    tap(&mut h, "Brush settings");
    h.render()
        .unwrap()
        .save("../../target/app/ocean-ridge-panel.png")
        .unwrap();
}

/// There is no card at the top center: the World view switch and the page
/// card of the Atlas are gone from the top row.
#[test]
fn the_top_row_has_no_center_card() {
    for size in BOARDS {
        for atlas in [false, true] {
            let mut h = pad(size);
            if atlas {
                h.state_mut().workspace = Workspace::Atlas;
                h.run_steps(3);
            }
            let r = h.state().pad.rects.unwrap();
            let what = format!("{size:?} atlas {atlas}");
            let top = Rect::from_min_max(
                pos2(r.workspace.right() + 1.0, r.workspace.top()),
                pos2(r.actions.left() - 1.0, r.workspace.bottom()),
            );
            for c in &h.state().pad.controls {
                assert!(!top.intersects(c.rect), "{what}: {}", c.name);
            }
            use vale_app::ui::pad::atlas::{NEXT_PAGE, PREVIOUS_PAGE};
            // The page card is below the top row. A compact screen has the
            // View button in the actions card, and a larger screen has it in
            // the readout card.
            for name in [PREVIOUS_PAGE, NEXT_PAGE] {
                if let Some(rect) = control(&h, name) {
                    assert!(rect.top() >= r.column_top, "{what}: {name}");
                }
            }
            if let Some(rect) = control(&h, VIEW) {
                match r.top_overlay() {
                    true => assert!(r.actions.contains_rect(rect), "{what}"),
                    false => assert!(rect.top() > r.column_top, "{what}"),
                }
            }
        }
    }
}

#[test]
fn the_top_row_and_the_panels_match_the_landscape_board() {
    let mut h = pad(BOARDS[0]);
    let r = h.state().pad.rects.unwrap();
    assert_eq!(r.class, WidthClass::Wide);
    assert_eq!(r.workspace.min, pos2(10.0, 28.0));
    assert_eq!(r.workspace.height(), 52.0);
    // The Worlds button and a line are at the left of the workspaces.
    assert_eq!(control(&h, WORLDS).unwrap().min, pos2(14.0, 32.0));
    assert_eq!(control(&h, "World").unwrap().min, pos2(67.0, 32.0));
    assert_eq!(control(&h, "Atlas").unwrap().min, pos2(111.0, 32.0));
    assert_eq!(r.workspace.width(), 149.0);
    assert!(control(&h, "Workspace").is_none());
    // The View button is at the lower left of the canvas, below the tool
    // column.
    let view = h.state().pad.view_rect.unwrap();
    assert_eq!(view.min, pos2(10.0, 754.0));
    assert_eq!(control(&h, VIEW).unwrap().min, pos2(14.0, 758.0));
    assert_eq!(
        r.actions,
        Rect::from_min_size(pos2(975.0, 28.0), vec2(209.0, 52.0))
    );
    // Undo, Redo, a line, the Panels button, and the Dock button.
    assert_eq!(control(&h, PANELS).unwrap().min, pos2(1088.0, 32.0));
    for name in ["Layers", "Toolbox", select::ATTRIBUTES] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    // The tool column: six tools, a divider, two sliders, and the Brush
    // button.
    assert_eq!(
        r.tools,
        Rect::from_min_size(pos2(10.0, 92.0), vec2(56.0, 650.0))
    );
    assert_eq!(r.brush, None);
    assert_eq!(
        control(&h, SCULPT).unwrap(),
        Rect::from_min_size(pos2(16.0, 98.0), vec2(44.0, 44.0))
    );
    assert_eq!(
        control(&h, TERRAIN).unwrap(),
        Rect::from_min_size(pos2(16.0, 142.0), vec2(44.0, 44.0))
    );
    assert_eq!(
        control(&h, "Brush settings").unwrap().min,
        pos2(16.0, 692.0)
    );

    open_panel(&mut h, "Layers");
    tap(&mut h, "Brush settings");
    // The dock is at the right side, below the top row.
    let layers = panel(&h, Panel::Layers).unwrap();
    assert_eq!((layers.min, layers.width()), (pos2(844.0, 92.0), 340.0));
    // The header, and the header row and the layer rows of World.
    assert_eq!(layers.height(), 52.0 + 5.0 * 48.0 + 10.0);
    // The action button is at the right end of the header.
    assert_eq!(control(&h, ADD_LAYER).unwrap().min, pos2(1136.0, 96.0));
    // The Brush panel is a pane below a bar.
    let brush = panel(&h, Panel::Brush).unwrap();
    assert_eq!(
        brush.min,
        pos2(844.0, layers.bottom() + vale_app::ui::pad::panes::BAR)
    );
    assert_eq!(brush.width(), 340.0);
    // The dock has no room for a third pane of five rows, so Toolbox opens
    // as a tab of the Brush pane.
    toolbox(&mut h);
    let toolbox = panel(&h, Panel::Toolbox).unwrap();
    assert_eq!(toolbox.min, brush.min);
    assert!(panel(&h, Panel::Brush).is_none());
    assert!(panel(&h, Panel::Layers).is_some());
}

#[test]
fn the_top_row_and_the_panels_match_the_portrait_board() {
    let mut h = pad(BOARDS[1]);
    let r = h.state().pad.rects.unwrap();
    assert_eq!(r.class, WidthClass::Medium);
    // The workspace buttons are icons, as in the landscape board.
    assert_eq!(control(&h, WORLDS).unwrap().min, pos2(14.0, 32.0));
    assert_eq!(control(&h, "World").unwrap().min, pos2(67.0, 32.0));
    assert!(control(&h, "Workspace").is_none());
    assert_eq!(
        (r.workspace.min, r.workspace.height()),
        (pos2(10.0, 28.0), 52.0)
    );
    assert!(control(&h, VIEW).is_some());
    assert_eq!(r.actions.right(), 824.0);

    toolbox(&mut h);
    let toolbox = panel(&h, Panel::Toolbox).unwrap();
    assert_eq!((toolbox.min, toolbox.width()), (pos2(484.0, 92.0), 340.0));
    tap(&mut h, "Brush settings");
    assert!(h.state().pad.is_open(Panel::Toolbox) && h.state().pad.is_open(Panel::Brush));

    // The workspace buttons change the workspace.
    tap(&mut h, "Atlas");
    assert_eq!(h.state().workspace, Workspace::Atlas);
    tap(&mut h, "World");
    assert_eq!(h.state().workspace, Workspace::Globe);
}

#[test]
fn the_top_row_and_the_panels_match_the_split_view_boards() {
    for size in [BOARDS[2], BOARDS[3]] {
        let mut h = pad(size);
        let r = h.state().pad.rects.unwrap();
        assert_eq!(r.class, WidthClass::Compact);
        assert_eq!(r.workspace.min, pos2(16.0, 28.0));
        assert!(r.workspace.right() < r.actions.left());
        // From 450 points, the tools are a rail at the right margin, 16
        // points from the bottom edge, and the actions card ends 8 points
        // at its left. Below, the control row and the strip are one card
        // at the margins, 16 points from the bottom edge. There is no readout card, and the
        // View button is in the actions card.
        assert_eq!(r.rail, size.0 >= 450.0);
        if r.rail {
            let rail = r.tools;
            assert_eq!(rail.x_range(), (size.0 - 72.0)..=(size.0 - 16.0));
            assert_eq!(rail.bottom(), 818.0);
            assert_eq!(r.actions.right(), rail.left() - 8.0);
            assert!(rail.contains_rect(control(&h, "Brush settings").unwrap()));
            assert!(rail.contains_rect(control(&h, SCULPT).unwrap()));
            assert_eq!(r.bar, None);
        } else {
            assert_eq!(r.actions.right(), size.0 - 16.0);
            let bar = r.bar.unwrap();
            assert_eq!(
                bar,
                Rect::from_min_max(pos2(16.0, bar.top()), pos2(size.0 - 16.0, 818.0))
            );
            assert!(bar.contains_rect(control(&h, "Brush settings").unwrap()));
            assert!(bar.contains_rect(control(&h, SCULPT).unwrap()));
            assert!(r.brush.unwrap().bottom() <= r.tools.top() + 8.0);
        }
        assert_eq!(r.readout, None);
        let view = h.state().pad.view_rect.unwrap();
        assert!(r.actions.contains_rect(view));

        // The menu holds the workspaces, the Worlds row, and the Export row.
        tap(&mut h, "Workspace");
        let menu = h.state().pad.menu_rect.unwrap();
        assert_eq!(
            menu,
            Rect::from_min_size(pos2(16.0, 84.0), vec2(240.0, 243.0))
        );
        let rows = ["World", "Atlas", WORLDS_ROW, EXPORT];
        let tops = rows.map(|name| control(&h, name).unwrap().top());
        assert_eq!(tops, [90.0, 151.0, 212.0, 273.0]);
        assert!(control(&h, "Toolbox").is_none());
        h.state_mut().pad.menu = false;
        h.run_steps(2);
        // The View popover has the views and the list of the projections.
        // The list has no room at the right of the popover, so it takes
        // its place.
        tap_in_view(&mut h, "Flat");
        assert_eq!(h.state().globe.world_view, WorldView::Flat);
        tap(&mut h, PROJECTION);
        let list = h.state().pad.view_list_rect.unwrap();
        assert!(Rect::from_min_size(Pos2::ZERO, size.into()).contains_rect(list));
        assert!(list.left() >= 16.0);
        assert!(h.state().pad.view_menu_rect.is_none());
        check_controls(&h, &format!("{size:?} with the projections"));
        tap(&mut h, "Mercator");
        let kind = h.state().globe.flat.spec().kind;
        assert_eq!(kind, vale_sphere::ProjectionKind::Mercator);
        tap(&mut h, "Globe");
        assert_eq!(h.state().globe.world_view, WorldView::Globe);

        // A panel is a sheet, and one sheet shows at a time. It opens 452
        // points above the bottom, and the tools keep their place. On a
        // phone, the sheet grows up from the card of the rows, and the rows
        // are its footer. Beside the rail, the sheet ends 8 points at the
        // left of the rail, and its panel 8 points above its bottom.
        let rows = r;
        open_panel(&mut h, "Layers");
        let r = h.state().pad.rects.unwrap();
        assert_eq!(
            (r.tools, r.brush, r.bar),
            (rows.tools, rows.brush, rows.bar)
        );
        let sheet = match r.rail {
            true => Rect::from_min_max(
                pos2(16.0, 834.0 - 452.0),
                pos2(r.tools.left() - 8.0, 814.0 - 8.0),
            ),
            false => {
                let footer = r.footer.unwrap();
                assert_eq!(Some(footer), rows.bar);
                Rect::from_min_max(
                    pos2(16.0, 834.0 - 452.0),
                    pos2(size.0 - 16.0, footer.top() - 1.0),
                )
            }
        };
        assert_eq!(panel(&h, Panel::Layers), Some(sheet));
        assert_eq!(r.sheet.unwrap().bottom(), 818.0);
        assert_eq!(r.readout, None);
        toolbox(&mut h);
        assert_eq!(h.state().pad.panels, vec![(Panel::Toolbox, sheet)]);
    }
}

#[test]
fn beside_the_rail_the_tool_cells_keep_their_place_in_each_place_of_the_sheet() {
    let mut h = pad(BOARDS[2]);
    let cells = |h: &Pad| [SCULPT, "Pan"].map(|name| control(h, name).unwrap());
    let r = h.state().pad.rects.unwrap();
    assert!(r.rail, "{r:?}");
    let (rail, before) = (r.tools, cells(&h));
    open_panel(&mut h, "Layers");
    for offset in [0.0, -1.0e4, 1.0e4] {
        h.state_mut().pad.sheet.offset = offset;
        h.run_steps(30);
        let r = h.state().pad.rects.unwrap();
        let sheet = r.sheet.unwrap();
        // The sheet is 8 points at the left of the rail, on its bottom
        // line, and the cells of the rail do not move.
        assert_eq!(sheet.right(), rail.left() - 8.0, "{offset}");
        assert_eq!(sheet.bottom(), rail.bottom(), "{offset}");
        assert_eq!(r.tools.bottom(), rail.bottom(), "{offset}");
        assert_eq!(cells(&h), before, "{offset}");
        check_controls(&h, &format!("sheet at {offset}"));
    }
    // At its title row, the sheet is its title row, 8 points above the
    // bottom band. A test has no glass, so the sheet has no grabber space.
    let r = h.state().pad.rects.unwrap();
    let band = r.screen.bottom() - r.bands.bottom;
    let sheet = r.sheet.unwrap();
    assert_eq!(sheet.top(), sheet.bottom().min(band) - 8.0 - 52.0);
    toolbox(&mut h);
    h.state_mut().pad.close(Panel::Toolbox);
    h.state_mut().pad.close(Panel::Layers);
    h.run_steps(30);
    assert_eq!(h.state().pad.rects.unwrap().sheet, None);
    assert_eq!(cells(&h), before);
}

#[test]
fn you_pull_the_sheet_down_to_its_title_row() {
    let mut h = painted_pad(BOARDS[3]);
    open_panel(&mut h, "Layers");
    // The sheet opens 452 points above the bottom, and the rows of the
    // tools are its footer, below its panel.
    let floor = h.state().pad.rects.unwrap().footer.unwrap().top() - 1.0;
    let open = 834.0 - 452.0;
    let sheet = panel(&h, Panel::Layers).unwrap();
    assert_eq!((sheet.top(), sheet.bottom()), (open, floor));
    assert!(control(&h, "Layer Places").is_some());
    assert!(control(&h, "Brush settings").is_some());
    let bar = pos2(150.0, open + 26.0);
    drag(&mut h, bar, bar + vec2(0.0, 250.0), None);
    let sheet = panel(&h, Panel::Layers).unwrap();
    assert_eq!(sheet.top(), floor + 1.0 - 52.0);
    // The title row shows, above the rows of the tools.
    assert!(control(&h, "Layer Places").is_none());
    assert_eq!(control(&h, "Close Layers").unwrap().bottom(), floor - 3.0);
    assert!(control(&h, "Brush settings").is_some());

    // A short pull does not close the sheet, and a pull up opens it.
    let bar = pos2(150.0, sheet.top() + 28.0);
    drag(
        &mut h,
        bar,
        bar - vec2(0.0, sheet.top() - open - 50.0),
        None,
    );
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), open);
    let bar = pos2(150.0, open + 26.0);
    drag(&mut h, bar, bar + vec2(0.0, 60.0), None);
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), open);
    // A pull up gives the sheet the full height, below the top row.
    drag(&mut h, bar, bar - vec2(0.0, 300.0), None);
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), 92.0);
    let bar = pos2(150.0, 118.0);
    drag(&mut h, bar, bar + vec2(0.0, 200.0), None);
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), open);

    tap(&mut h, "Close Layers");
    assert!(h.state().pad.panels.is_empty());
}

#[test]
fn the_layout_follows_the_turn_of_the_ipad() {
    let mut h = pad(BOARDS[0]);
    open_panel(&mut h, "Layers");
    tap(&mut h, "Brush settings");
    h.state_mut().pad.dock_mut().panes[0].height = Some(320.0);
    h.state_mut().pad.dock_mut().panes[1].folded = true;
    h.run_steps(3);
    let panes = h.state().pad.dock().panes.clone();
    assert_eq!(panes.len(), 2);
    for size in [BOARDS[1], BOARDS[3], BOARDS[2], BOARDS[0]] {
        h.set_size(size.into());
        h.run_steps(3);
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        assert_eq!(h.state().globe.rect, screen);
        check_controls(&h, &format!("turned to {size:?}"));
        // A compact screen does not change the panes: their order, their
        // tabs, their heights, and their folds.
        assert_eq!(h.state().pad.dock().panes, panes, "{size:?}");
        if size.0 < 600.0 {
            let sheet = h.state().pad.dock().sheet().unwrap();
            assert_eq!(sheet.tabs, [Panel::Layers, Panel::Brush], "{size:?}");
            assert_eq!(h.state().pad.panels.len(), 1, "{size:?}");
        }
    }
}

#[test]
fn a_short_window_makes_the_sliders_short_and_then_leaves_them_out() {
    let column = |h: &Pad| h.state().pad.rects.unwrap();
    // The sliders have their full length with room.
    let h = pad((1024.0, 784.0));
    assert_eq!(column(&h).brush_card, BrushCard::Full(120.0));
    check_controls(&h, "784 high");

    // At 744 points high, the sliders are shorter, and they work.
    let mut h = pad((1133.0, 744.0));
    let r = column(&h);
    assert_eq!(r.brush_card, BrushCard::Full(101.5));
    assert_eq!(r.tools.height(), r.column_content);
    let slider = control(&h, STRIP_SIZE).unwrap();
    assert!(slider.height() > slider.width());
    assert!(r.tools.contains_rect(slider));
    let size = h.state().globe.brush.size_points;
    drag(&mut h, slider.center(), slider.center_bottom(), None);
    assert!(h.state().globe.brush.size_points < size);
    slide_to_end(&mut h, STRIP_STRENGTH, false);
    let flow = h.state().globe.brush.strength_m;
    slide_to_end(&mut h, STRIP_STRENGTH, true);
    assert!(h.state().globe.brush.strength_m > flow);
    check_controls(&h, "744 high");

    // With less room, the Brush panel holds the two sliders.
    let mut h = pad((1024.0, 600.0));
    assert_eq!(column(&h).brush_card, BrushCard::Button);
    assert!(control(&h, STRIP_SIZE).is_none() && control(&h, STRIP_STRENGTH).is_none());
    check_controls(&h, "600 high");
    tap(&mut h, "Brush settings");
    assert!(control(&h, "Brush size").is_some() && control(&h, "Brush flow").is_some());
    check_controls(&h, "600 high with the Brush panel");

    // Then the column scrolls.
    let h = pad((1024.0, 360.0));
    let r = column(&h);
    assert!(r.column_content > r.tools.height());
    assert_eq!(r.tools.bottom(), 360.0 - 20.0 - 8.0);
    check_controls(&h, "360 high");
}

#[test]
fn the_cards_stay_out_of_the_safe_area_of_the_device() {
    let mut h = pad(BOARDS[0]);
    let insets = egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: 40.0,
        bottom: 34.0,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    h.run_steps(3);
    let screen = Rect::from_min_size(Pos2::ZERO, BOARDS[0].into());
    assert_eq!(h.state().globe.rect, screen);
    for c in &h.state().pad.controls {
        assert!(
            c.rect.top() >= 40.0 && c.rect.bottom() <= 834.0 - 34.0,
            "{}",
            c.name
        );
    }
}

/// The screen of an Android tablet in landscape, in points, and its safe
/// area: the status bar at the top and the navigation bar at the bottom.
const ANDROID_TABLET: ((f64, f64), [f32; 4]) = ((1280.0, 800.0), [24.0, 0.0, 48.0, 0.0]);

#[test]
#[ignore = "gpu"]
fn the_screenshot_of_an_android_tablet_keeps_the_controls_in_the_safe_area() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    let (size, [top, right, bottom, left]) = ANDROID_TABLET;
    let mut state = state();
    state.globe.set_face_size(64);
    state.add_height();
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    let safe = Some(egui::SafeAreaInsets(insets));
    let (image, state) = headless::ui_png_safe(state, size, 1.0, safe, |_| Ok(())).unwrap();
    assert_eq!(image.dimensions(), (size.0 as u32, size.1 as u32));
    image
        .save("../../target/app/test-pad-android-tablet.png")
        .unwrap();
    let (width, height) = (size.0 as f32, size.1 as f32);
    let controls = &state.pad.controls;
    assert!(controls.len() >= 7, "{} controls", controls.len());
    for c in controls {
        let r = c.rect;
        assert!(
            r.top() >= top
                && r.bottom() <= height - bottom
                && r.left() >= left
                && r.right() <= width - right,
            "{} is {r:?}",
            c.name
        );
    }
}

/// The phone with the screen of a mockup of the atlas, the attribute
/// table, the form of a new point, or the start screen.
fn phone_screen(name: &str, dir: &std::path::Path) -> Pad {
    let ((width, height), [top, right, bottom, left]) = IPHONES[0];
    let mut state = state();
    state.globe.set_face_size(64);
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (width, height), 1.0, setup);
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    h.run_steps(3);
    h.state_mut().add_height();
    h.run_steps(2);
    match name {
        "PhoneAtlas" | "PhoneAtlasFrame" => {
            let state = h.state_mut();
            state.workspace = Workspace::Atlas;
            vale_app::ui::atlas::add_frame(state).unwrap();
            if name == "PhoneAtlas" {
                vale_app::ui::atlas::clear_selection(state);
            }
        }
        "PhoneData" => {
            let places = vector(&h, "Places");
            h.state_mut().open_table(places);
        }
        "PhonePoint" => {
            let places = vector(&h, "Places");
            h.state_mut().select(Some(LayerRef::Vector(places)));
            h.run_steps(2);
            quick_tap(&mut h, VECTOR);
            h.state_mut().globe.snap.on = false;
            open_panel(&mut h, select::ATTRIBUTES);
            h.state_mut().pad.sheet.offset = h.state().pad.rects.unwrap().sheet_travel;
            h.run_steps(2);
            let screen = h.state().pad.rects.unwrap().screen;
            pen_tap_at(&mut h, screen.center());
            let fields = h.state().doc.project.layer(places).unwrap().field_names();
            tap(&mut h, &fields[0]);
        }
        "PhoneStart" => {
            for world in ["Kareth", "Isles of Morrow", "The Sundering", "Tidewater"] {
                let path = vale_app::session::new_project_path(dir, world);
                let world = World {
                    name: world.to_string(),
                    ..World::default()
                };
                let project = vale_store::Project::new(world);
                vale_store::ProjectFile::create(&path, &project).unwrap();
            }
            let state = h.state_mut();
            state.projects = Locations::single(dir);
            state.show_projects();
        }
        _ => unreachable!("{name}"),
    }
    h.run_steps(3);
    h
}

#[test]
#[ignore = "gpu"]
fn the_atlas_the_table_the_point_card_and_the_start_screen_render_at_393_by_852() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    let (_, [top, right, bottom, left]) = IPHONES[0];
    for name in [
        "PhoneAtlas",
        "PhoneAtlasFrame",
        "PhoneData",
        "PhonePoint",
        "PhoneStart",
    ] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = phone_screen(name, dir.path());
        // The globe goes to the GPU in parts. Each render sends one part.
        let mut image = h.render().unwrap();
        for _ in 0..10_000 {
            let globe = &h.state().globe;
            if !globe.busy() && !globe.loading() {
                break;
            }
            h.step();
            image = h.render().unwrap();
        }
        assert_eq!(image.dimensions(), (393, 852), "{name}");
        image
            .save(format!("../../target/app/test-{name}.png"))
            .unwrap();
        if name == "PhoneStart" {
            continue;
        }
        for c in &h.state().pad.controls {
            let r = c.rect;
            let inside = r.top() >= top
                && r.bottom() <= 852.0 - bottom
                && r.left() >= left
                && r.right() <= 393.0 - right;
            assert!(inside, "{name}: {} is {r:?}", c.name);
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_show_the_boards() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    // The name, the size, the open panels, and the state of the menu. The
    // shot "more" has the menu of the More cell in the Weather mode.
    type Shot = (&'static str, (f64, f64), &'static [Panel], bool);
    let shots: [Shot; 6] = [
        ("landscape", (1194.0, 834.0), &[], false),
        ("more", (1194.0, 834.0), &[Panel::Brush], false),
        (
            "open",
            (1194.0, 834.0),
            &[Panel::Brush, Panel::Layers],
            false,
        ),
        ("portrait", (834.0, 1194.0), &[Panel::Toolbox], false),
        ("half", (597.0, 834.0), &[], true),
        ("third", (375.0, 834.0), &[Panel::Layers], false),
    ];
    for (name, size, panels, menu) in shots {
        let mut state = state();
        state.add_height();
        for panel in panels {
            state.pad.docks.world.open_new(*panel);
        }
        state.pad.menu = menu;
        if name == "more" {
            state.pad.flyouts.open = Some(Flyout::Brush(ModeGroup::Terrain));
            state.globe.tool = Tool::Brush;
            state.globe.brush.mode = Mode::Weather;
        }
        let (image, state) = headless::ui_png(state, size, 1.0).unwrap();
        image
            .save(format!("../../target/app/test-pad-{name}.png"))
            .unwrap();
        // The canvas is behind the cards, and a card is not as dark as the canvas.
        let r = state.pad.rects.unwrap();
        let card = image.get_pixel(r.tools.center().x as u32, r.tools.bottom() as u32 - 3);
        // The dock is on the right edge, above the bottom band.
        let y = if r.sheet.is_some() {
            300
        } else {
            size.1 as u32 - 3
        };
        let canvas = image.get_pixel(size.0 as u32 - 3, y);
        assert_eq!(canvas.0, [15, 17, 19, 255], "{name}");
        assert_ne!(card.0, canvas.0, "{name}");
        assert_eq!(state.pad.flyouts.rect.is_some(), name == "more", "{name}");
    }
    // The menu of the new layers, and the panel of a vector layer.
    for (name, size) in [
        ("add", (1194.0, 834.0)),
        ("add-third", (375.0, 834.0)),
        ("layer", (1194.0, 834.0)),
    ] {
        let mut state = state();
        state.pad.open(Panel::Layers);
        if name == "layer" {
            let layers = state.doc.project.layers();
            let rivers = layers.iter().find(|l| l.name == "Rivers").unwrap().id;
            state.pad.layer = Some(LayerRef::Vector(rivers));
        } else {
            state.pad.add = true;
        }
        let (image, state) = headless::ui_png(state, size, 1.0).unwrap();
        image
            .save(format!("../../target/app/test-pad-{name}.png"))
            .unwrap();
        assert_eq!(state.pad.add_rect.is_some(), name != "layer", "{name}");
    }
    // The page of a new field, and the page of a field.
    for (name, page) in [("new-field", Page::NewField), ("field", Page::Field(0))] {
        let mut state = state();
        state.pad.open(Panel::Layers);
        let layers = state.doc.project.layers();
        let rivers = layers.iter().find(|l| l.name == "Rivers").unwrap().id;
        state.pad.layer = Some(LayerRef::Vector(rivers));
        state.pad.page = Some(page);
        let (image, state) = headless::ui_png(state, (1194.0, 834.0), 1.0).unwrap();
        image
            .save(format!("../../target/app/test-pad-{name}.png"))
            .unwrap();
        assert_eq!(state.pad.page, Some(page), "{name}");
    }
}

#[test]
fn the_panel_of_a_raster_layer_fits_the_ipad_layout() {
    use vale_app::ui::pad::raster::{
        COLOR_RAMPS, COLOR_STOPS, FILL_COLOR, LINE, REMOVE_STOP, RESET_STOPS, SAVE_AS_RAMP,
        SHOW_AS, STOP_VALUE, UNIT,
    };
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let height = open_height(&mut h);
        check_controls(&h, &format!("{what} in the panel of a raster layer"));
        let screen = Rect::from_min_size(Pos2::ZERO, size.into());
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(screen.contains_rect(card), "{what}: {card:?}");
        assert!(
            control(&h, UNIT).is_none(),
            "{what}: a height layer has no unit row"
        );
        // The rows that are on the screen are inside the card.
        for name in [LAYER_NAME, OPACITY, SHOW_AS, COLOR_STOPS] {
            if let Some(rect) = control(&h, name) {
                assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
            }
        }
        open_stops(&mut h);
        check_controls(&h, &format!("{what} on the page of the color stops"));
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(screen.contains_rect(card), "{what}: {card:?}");
        let histogram = h.get_by_label(HISTOGRAM).rect();
        assert!(card.contains_rect(histogram), "{what}: {histogram:?}");
        for name in [RESET_STOPS, COLOR_RAMPS, SAVE_AS_RAMP] {
            if let Some(rect) = control(&h, name) {
                assert!(card.contains_rect(rect), "{what}: {name} is {rect:?}");
            }
        }
        show_stop(&mut h, 1);
        tap_handle(&mut h, 1);
        assert_eq!(
            h.state().globe.preview.selected,
            Some((height, 1)),
            "{what}"
        );
        check_controls(&h, &format!("{what} with a selected stop"));
        assert!(control(&h, STOP_VALUE).is_some(), "{what}: no {STOP_VALUE}");
        // Above a sheet, the card has less room and scrolls.
        let shade = format!("{FILL_COLOR} shade");
        if h.state().pad.rects.unwrap().sheet.is_none() {
            open_fill(&mut h);
            assert!(control(&h, &shade).is_some(), "{what}: no {shade}");
            check_controls(&h, &format!("{what} with the picker page of a band"));
            close_picker(&mut h);
            scroll_card_to(&mut h, REMOVE_STOP);
            assert!(
                control(&h, REMOVE_STOP).is_some(),
                "{what}: no {REMOVE_STOP}"
            );
        }
        let stop = h.state().pad.style.card.unwrap();
        assert!(screen.contains_rect(stop), "{what}: {stop:?}");
        if size.0 > size.1 {
            assert!(stop.right() < card.left(), "{what}: {stop:?}");
        }
        // The band above sea level has a line at the coast and no field.
        let sea = h.state().globe.map.bands.sea().unwrap();
        show_stop(&mut h, sea);
        tap_handle(&mut h, sea);
        assert_eq!(h.state().globe.preview.selected, Some((height, sea)));
        check_controls(&h, &format!("{what} with the stop at sea level"));
        scroll_card_to(&mut h, LINE);
        assert!(control(&h, LINE).is_some(), "{what}: no {LINE}");
        for name in [STOP_VALUE, REMOVE_STOP] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(height)));
    }
}

#[test]
fn the_bar_hides_with_the_keyboard_while_the_field_keeps_the_focus() {
    use vale_app::ui::pad::classify::EXPRESSION;
    use vale_app::ui::pad::value::{OPERATORS_TAB, bar_name};
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "pop_max ");
    let tab = bar_name(OPERATORS_TAB);
    assert!(control(&h, &tab).is_some());
    // The user dismisses the on-screen keyboard.
    vale_app::keyboard::set_cover(Some(0.0));
    h.run_steps(2);
    assert!(!no_keyboard(&h));
    assert!(control(&h, &tab).is_none());
    // The keyboard comes back.
    vale_app::keyboard::set_cover(Some(398.0));
    h.run_steps(2);
    assert!(control(&h, &tab).is_some());
    vale_app::keyboard::set_cover(None);
}

#[test]
fn the_value_tray_inserts_a_variable() {
    use vale_app::ui::pad::classify::EXPRESSION;
    use vale_app::ui::pad::value::{SEARCH, insert_name};
    let mut h = pad(BOARDS[0]);
    open_classify(&mut h, "Places");
    scroll_to_control(&mut h, EXPRESSION);
    type_text(&mut h, EXPRESSION, "pop_max * ");
    // The search finds a variable with its `@`.
    scroll_to_control(&mut h, SEARCH[0]);
    type_text(&mut h, SEARCH[0], "@la");
    let lat = insert_name("@lat");
    scroll_to_control(&mut h, &lat);
    assert!(control(&h, &insert_name("@lon")).is_none());
    assert!(control(&h, &insert_name("pop_max")).is_none());
    tap(&mut h, &lat);
    screenshot::save(&mut h, "pad-value-tray-variables");
    let first = classify_first_filter(&mut h);
    assert!(first.contains("pop_max * @lat"), "{first}");
}

#[test]
#[ignore = "gpu"]
fn the_sheet_stays_in_its_place_during_a_drag() {
    let _gpu = one_gpu_test();
    let ((w, hgt), [top, right, bottom, left]) = IPHONES[0];
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    // A drag from the grabber, from the title row, and from the list.
    for start in [8.0, 26.0, 120.0] {
        let mut state = state();
        state.globe.set_face_size(64);
        state.add_height();
        state.pad.open(Panel::Layers);
        let setup = egui_kittest::wgpu::default_wgpu_setup();
        let mut h = headless::ui_harness(state, (w, hgt), 1.0, setup);
        h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
        h.run_steps(4);
        let sheet = panel(&h, Panel::Layers).unwrap();
        let gap = control(&h, "Close Layers").unwrap().top() - sheet.top();
        let card_id = egui::Id::new("pad-sheet");
        let bottom = h.ctx.memory(|m| m.area_rect(card_id)).map(|c| c.bottom());
        let from = pos2(150.0, sheet.top() + start);
        let steps = (0..=20).map(|i| -10.0 * i as f32);
        let path: Vec<f32> = steps
            .chain((0..=40).map(|i| -200.0 + 10.0 * i as f32))
            .collect();
        touch(&mut h, egui::TouchPhase::Start, from, None);
        for dy in path {
            // One frame for each move, as on a device. `touch` queues two
            // events, which the harness runs as two frames.
            let pos = from + vec2(0.0, dy);
            let events = &mut h.input_mut().events;
            events.push(egui::Event::Touch {
                device_id: egui::TouchDeviceId(0),
                id: egui::TouchId(1),
                phase: egui::TouchPhase::Move,
                pos,
                force: None,
            });
            events.push(egui::Event::PointerMoved(pos));
            h.step();
            let sheet = h.state().pad.rects.unwrap().sheet.unwrap();
            let close = control(&h, "Close Layers").unwrap();
            let what = format!("from {start}, at {dy}");
            assert_eq!(close.top(), sheet.top() + gap, "{what}");
            let card = h.ctx.memory(|m| m.area_rect(card_id));
            if let Some(card) = card {
                assert_eq!(Some(card.bottom()), bottom, "{what}");
            }
        }
        touch(&mut h, egui::TouchPhase::End, from, None);
    }
}

#[test]
fn the_debug_controls_show_the_window_and_the_safe_area() {
    let screen = Rect::from_min_size(Pos2::ZERO, egui::vec2(466.0, 678.0));
    let safe = Rect::from_min_max(Pos2::new(0.0, 54.0), Pos2::new(422.0, 644.0));
    let [window, bands] = vale_app::ui::panels::screen_lines(screen, safe, 3.0);
    assert_eq!(window, "Window: 466 × 678 pt at 3x (1398 × 2034 px)");
    assert_eq!(bands, "Safe area: top 54, left 0, bottom 34, right 44");

    let mut h = pad(BOARDS[0]);
    let insets = egui::epaint::MarginF32 {
        left: 0.0,
        right: 0.0,
        top: 24.0,
        bottom: 20.0,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    toolbox(&mut h);
    h.state_mut().globe.debug = true;
    h.run_steps(2);
    let (width, height) = BOARDS[0];
    h.get_by_label(&format!(
        "Window: {width} × {height} pt at 1x ({width} × {height} px)"
    ));
    h.get_by_label("Safe area: top 24, left 0, bottom 20, right 0");
}

/// Asserts that no control is under the camera.
fn check_off_camera(h: &Pad, camera: Rect, what: &str) {
    for c in &h.state().pad.controls {
        assert!(
            !camera.intersects(c.rect),
            "{what}: {} is under the camera",
            c.name
        );
    }
}

#[test]
fn the_menus_of_the_top_row_stay_off_the_outer_camera() {
    for (pose, size, safe, camera) in DUO_OUTER {
        for atlas in [false, true] {
            let what = format!("{pose}, atlas {atlas}");
            let mut h = duo_outer(size, safe, camera, atlas);
            if pose == "portrait" {
                tap(&mut h, "Workspace");
            } else {
                tap(&mut h, WORLDS);
            }
            h.run_steps(2);
            assert!(
                h.state().pad.menu || h.state().pad.worlds.is_some(),
                "{what}"
            );
            if let Some(menu) = h.state().pad.menu_rect {
                assert!(!menu.intersects(camera), "{what}: {menu:?}");
            }
            check_off_camera(&h, camera, &what);
            tap(&mut h, PANELS);
            h.run_steps(2);
            check_off_camera(&h, camera, &format!("{what}, panels"));
        }
    }
}

#[test]
fn the_sheet_rises_on_a_spring_when_a_panel_opens() {
    let mut h = phone(false);
    h.state_mut().headless = false;
    h.run_steps(30);
    h.state_mut().pad.docks.world.open_tabs(&[Panel::Layers]);
    h.step();
    h.step();
    let first = panel(&h, Panel::Layers).unwrap();
    h.run_steps(120);
    let rest = panel(&h, Panel::Layers).unwrap();
    assert!(first.top() > rest.top() + 50.0, "{first:?} {rest:?}");
}

#[test]
fn a_popover_from_the_sheet_stays_in_its_room_on_each_compact_screen() {
    use vale_app::ui::pad::ADD_LAYER;
    use vale_app::ui::pad::collection::{COLLECTION_MENU, NEW_COLLECTION};
    let (_, size, safe, camera) = DUO_OUTER[0];
    for (what, mut h) in [
        ("iphone", phone_pad()),
        ("duo", duo_outer(size, safe, camera, false)),
    ] {
        if !h.state().pad.is_open(Panel::Layers) {
            open_panel(&mut h, "Layers");
        }
        let rects = h.state().pad.rects.unwrap();
        let screen = rects.screen;
        // The room: inside the screen, below the top row, above the card of
        // the rows, and clear of the rail.
        let mut room = screen.shrink(8.0);
        room.min.y = rects.column_top - 12.0 + 8.0;
        if let Some(footer) = rects.footer {
            room.max.y = footer.top() - 8.0;
        }
        if rects.rail {
            room.max.x = rects.tools.left() - 8.0;
        }
        tap(&mut h, COLLECTION_MENU);
        let popover = h.state().pad.collections_rect.expect(what);
        assert!(
            room.expand(0.5).contains_rect(popover),
            "{what}: {popover:?} {room:?}"
        );
        // The popover is not cut by the sheet: its rows reach past the
        // header of the sheet, and each takes a finger.
        let new = control(&h, NEW_COLLECTION).expect(what);
        assert!(popover.contains_rect(new), "{what}: {new:?}");
        check_controls(&h, &format!("{what}: collections"));
        tap(&mut h, COLLECTION_MENU);
        // The menu of a new layer opens from its button, inside the room,
        // with the height of the room on its side.
        tap(&mut h, ADD_LAYER);
        let menu = h.state().pad.add_rect.expect(what);
        let button = control(&h, ADD_LAYER).expect(what);
        assert!(
            room.expand(0.5).contains_rect(menu),
            "{what}: {menu:?} {room:?}"
        );
        assert!(!menu.intersects(button), "{what}: {menu:?} {button:?}");
        check_controls(&h, &format!("{what}: add layer"));
        // Its rows scroll to the last row, and the drag chooses no row.
        let layers = h.state().doc.project.layers().len();
        let inside = |r: &Rect| menu.contains_rect(*r);
        let last = |h: &Pad| control(h, NEW_HEIGHTMAP).filter(inside);
        assert!(last(&h).is_none(), "{what}: the menu fits");
        let (low, high) = (
            menu.center_bottom() - vec2(0.0, 30.0),
            menu.center_top() + vec2(0.0, 30.0),
        );
        for _ in 0..3 {
            drag(&mut h, low, high, None);
            h.run_steps(10);
        }
        assert!(h.state().pad.add, "{what}");
        assert!(last(&h).is_some(), "{what}: no last row");
        assert_eq!(h.state().doc.project.layers().len(), layers, "{what}");
        // A tap still chooses a row.
        for _ in 0..3 {
            drag(&mut h, high, low, None);
            h.run_steps(10);
        }
        tap(&mut h, "Polygons");
        assert_eq!(h.state().doc.project.layers().len(), layers + 1, "{what}");
    }
}

#[test]
fn the_area_cell_chooses_the_area_paint_of_the_mountains_the_island_and_the_basin_on_each_board() {
    use vale_app::ui::pad::{AREA_PAINT, AREA_PAINTS};
    let open = |h: &Pad| h.state().pad.flyouts.open == Some(Flyout::AreaPaint);
    let paint = |h: &Pad| h.state().globe.brush.area_paint;
    for size in BOARDS.into_iter().chain([(1133.0, 744.0)]) {
        let mut h = pad(size);
        // The other modes have no area cell.
        assert_eq!(h.state().globe.brush.mode, Mode::Raise);
        assert!(control(&h, AREA_PAINT).is_none(), "{size:?}");
        for (mode, rows) in [
            (Mode::Basin, 3),
            (Mode::Island, 2),
            (Mode::Mountains, 2),
            (Mode::Compress, 2),
            (Mode::Tilt, 2),
            (Mode::Land, 2),
        ] {
            let what = format!("{size:?} {mode:?}");
            h.state_mut().globe.brush.mode = mode;
            h.state_mut().globe.brush.area_paint = AreaPaint::Add;
            h.run_steps(3);
            assert_eq!(toggled(&h, AREA_PAINT), Some(false), "{what}");
            check_controls(&h, &format!("{what}: the area cell"));
            quick_tap(&mut h, AREA_PAINT);
            assert!(open(&h), "{what}");
            let flyout = h.state().pad.flyouts.rect.unwrap();
            for (i, (name, ..)) in AREA_PAINTS.into_iter().enumerate() {
                let row = control(&h, name).filter(|r| flyout.contains_rect(*r));
                assert_eq!(row.is_some(), i < rows, "{what}: {name}");
            }
            check_controls(&h, &format!("{what}: the flyout of the area paint"));
            if size == BOARDS[0] && mode == Mode::Basin {
                screenshot::save(&mut h, "pad-area-paint");
            }
            let last = AREA_PAINTS[rows - 1];
            let at = control(&h, last.0).unwrap().center();
            finger_tap_at(&mut h, at);
            assert_eq!(paint(&h), last.2, "{what}");
            assert!(!open(&h), "{what}");
            assert_eq!(toggled(&h, AREA_PAINT), Some(true), "{what}");
        }
        // The Mountains mode paints River as Add, and its cell shows Add.
        h.state_mut().globe.brush.area_paint = AreaPaint::River;
        h.run_steps(2);
        assert_eq!(toggled(&h, AREA_PAINT), Some(false), "{size:?}");
        // A change of the mode or of the tool closes the flyout.
        quick_tap(&mut h, AREA_PAINT);
        assert!(open(&h), "{size:?}");
        h.state_mut().globe.brush.mode = Mode::Raise;
        h.run_steps(3);
        assert!(!open(&h), "{size:?}");
        assert!(control(&h, AREA_PAINT).is_none(), "{size:?}");
        h.state_mut().globe.brush.mode = Mode::Basin;
        h.run_steps(3);
        quick_tap(&mut h, AREA_PAINT);
        assert!(open(&h), "{size:?}");
        h.state_mut().globe.tool = Tool::Pan;
        h.run_steps(3);
        assert!(!open(&h), "{size:?}");
        assert!(control(&h, AREA_PAINT).is_none(), "{size:?}");
    }
}

/// The floating chrome with the tallest tool column, the Terrain brush with
/// its sliders, on the two boards.
#[test]
fn manual_screenshots_of_the_floating_chrome() {
    for (size, name) in [(BOARDS[0], "landscape"), (BOARDS[1], "portrait")] {
        let mut h = pad(size);
        quick_tap(&mut h, TERRAIN);
        open_panel(&mut h, "Layers");
        h.run_steps(3);
        screenshot::save(&mut h, &format!("float-brush-{name}"));
        h.state_mut().pad.docks.world.collapsed = true;
        h.run_steps(60);
        screenshot::save(&mut h, &format!("float-hidden-dock-{name}"));
    }
}
