//! The layout on an iPhone and on a folding phone.

use crate::*;

#[test]
fn on_a_phone_the_submenu_of_a_section_is_above_the_sections() {
    let mut h = safe_pad((393.0, 852.0), [59.0, 0.0, 34.0, 0.0]);
    let screen = h.state().pad.rects.unwrap().screen;
    choose_mode(&mut h, panels::MOUNTAINS);
    open_modes(&mut h);
    let flyout = h.state().pad.flyouts.rect.unwrap();
    quick_tap(&mut h, "Sea floor modes");
    let sub = h.state().pad.flyouts.sub_rect.unwrap();
    assert!(screen.contains_rect(sub), "{sub:?}");
    assert!(sub.bottom() <= flyout.top(), "{sub:?}");
    let sea_floor = ModeGroup::Terrain.sections()[2].3.clone();
    for (mode, ..) in &ModeGroup::Terrain.modes()[sea_floor] {
        assert!(
            control(&h, mode).is_some_and(|r| sub.contains_rect(r)),
            "{mode}"
        );
    }
    check_controls(&h, "the phone with the Sea floor submenu");
    tap(&mut h, panels::TRENCH);
    assert_eq!(h.state().globe.brush.mode, Mode::Trench);
    assert_eq!(h.state().pad.flyouts.open, None);
}

#[test]
#[ignore = "gpu"]
fn the_screenshot_of_an_iphone_keeps_the_controls_in_the_safe_area() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for ((size, [top, right, bottom, left]), name) in
        IPHONES.into_iter().zip(["portrait", "landscape"])
    {
        for panel in [None, Some(Panel::Layers)] {
            let mut state = state();
            state.globe.set_face_size(64);
            state.add_height();
            if let Some(panel) = panel {
                state.pad.open(panel);
            }
            let insets = egui::epaint::MarginF32 {
                left,
                right,
                top,
                bottom,
            };
            let safe = Some(egui::SafeAreaInsets(insets));
            let (image, state) = headless::ui_png_safe(state, size, 1.0, safe, |_| Ok(())).unwrap();
            let what = format!("{name}, {panel:?}");
            assert_eq!(image.dimensions(), (size.0 as u32, size.1 as u32), "{what}");
            let file = match panel {
                None => format!("../../target/app/test-pad-iphone-{name}.png"),
                Some(_) => format!("../../target/app/test-pad-iphone-{name}-layers.png"),
            };
            image.save(file).unwrap();
            let (width, height) = (size.0 as f32, size.1 as f32);
            let controls = &state.pad.controls;
            assert!(controls.len() >= 7, "{what}: {} controls", controls.len());
            for c in controls {
                let r = c.rect;
                assert!(
                    r.top() >= top
                        && r.bottom() <= height - bottom
                        && r.left() >= left
                        && r.right() <= width - right,
                    "{what}: {} is {r:?}",
                    c.name
                );
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_of_iphone_duo_keep_the_controls_in_the_safe_area() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for (name, size, [top, right, bottom, left]) in DUO {
        let mut state = state();
        state.globe.set_face_size(64);
        state.add_height();
        state.pad.open(Panel::Layers);
        let insets = egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        };
        let safe = Some(egui::SafeAreaInsets(insets));
        let (image, state) = headless::ui_png_safe(state, size, 1.0, safe, |_| Ok(())).unwrap();
        assert_eq!(image.dimensions(), (size.0 as u32, size.1 as u32), "{name}");
        image
            .save(format!("../../target/app/test-pad-duo-{name}.png"))
            .unwrap();
        let (width, height) = (size.0 as f32, size.1 as f32);
        let controls = &state.pad.controls;
        assert!(controls.len() >= 7, "{name}: {} controls", controls.len());
        for c in controls {
            let r = c.rect;
            assert!(
                r.top() >= top
                    && r.bottom() <= height - bottom
                    && r.left() >= left
                    && r.right() <= width - right,
                "{name}: {} is {r:?}",
                c.name
            );
        }
    }
}

/// The screens of the iPhone mockups in portrait, and the change from the
/// drawing screen that each one has.
type PhoneScreen = (&'static str, fn(&mut AppState));

const PHONE_SCREENS: [PhoneScreen; 5] = [
    ("PhoneDraw", |_| {}),
    ("PhoneDrawMenu", |s| s.pad.menu = true),
    ("PhoneDrawLayers", |s| s.pad.open(Panel::Layers)),
    ("PhoneDrawBrush", |s| s.pad.open(Panel::Brush)),
    ("PhoneDrawStyle", |s| {
        let layers = s.doc.project.layers();
        let rivers = layers.iter().find(|l| l.name == "Rivers").unwrap().id;
        s.select(Some(LayerRef::Vector(rivers)));
        s.globe.tool = Tool::Line;
        s.pad.open(Panel::Layers);
        s.pad.layer = Some(LayerRef::Vector(rivers));
        // The style is at the full height.
        s.pad.sheet.offset = -1000.0;
    }),
];

#[test]
#[ignore = "gpu"]
fn the_five_iphone_screens_render_at_393_by_852() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    let (size, [top, right, bottom, left]) = IPHONES[0];
    for (name, change) in PHONE_SCREENS {
        let mut state = state();
        state.globe.set_face_size(64);
        state.add_height();
        state.globe.tool = Tool::Brush;
        state.globe.brush.mode = Mode::Raise;
        let insets = egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        };
        let safe = Some(egui::SafeAreaInsets(insets));
        let prepare = |s: &mut AppState| {
            change(s);
            Ok(())
        };
        let (image, state) = headless::ui_png_safe(state, size, 1.0, safe, prepare).unwrap();
        assert_eq!(image.dimensions(), (393, 852), "{name}");
        image
            .save(format!("../../target/app/test-{name}.png"))
            .unwrap();
        // An open sheet grows out of the card of the tools, which is its
        // footer.
        let rects = state.pad.rects.unwrap();
        if let Some(sheet) = rects.sheet {
            let footer = rects.footer.unwrap();
            assert_eq!(sheet.max.y, footer.max.y, "{name}: the footer of the sheet");
        }
        let (width, height) = (size.0 as f32, size.1 as f32);
        for c in &state.pad.controls {
            let r = c.rect;
            let inside = r.top() >= top
                && r.bottom() <= height - bottom
                && r.left() >= left
                && r.right() <= width - right;
            assert!(inside, "{name}: {} is {r:?}", c.name);
        }
    }
}

/// The top of the bottom band of an iPhone 16 in portrait.
const PHONE_BOTTOM: f32 = 852.0 - 34.0;

/// The bottom of the floating card of the tools of an iPhone 16 in
/// portrait: 16 points from the bottom edge.
const PHONE_CARD_BOTTOM: f32 = 852.0 - 16.0;

/// The names of the cells of the tool strip.
const STRIP: [&str; 6] = [SCULPT, TERRAIN, VECTOR, select::TOOL, "Pan", MEASURE];

#[test]
fn on_an_iphone_the_tool_strip_is_a_row_above_the_home_indicator() {
    let mut h = phone_pad();
    // The cells that the selected layer enables are in one row, in their
    // order.
    let row = |h: &Pad| {
        let cells: Vec<Rect> = STRIP.iter().filter_map(|n| control(h, n)).collect();
        for pair in cells.windows(2) {
            assert_eq!(pair[0].center().y, pair[1].center().y);
            assert!(pair[0].right() <= pair[1].left());
        }
        cells.len()
    };
    // The cells follow the selected layer, as in the iPad layout.
    assert!(disabled(&h, VECTOR));
    assert_eq!(row(&h), 5);
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    assert!(!disabled(&h, VECTOR) && disabled(&h, SCULPT));
    assert_eq!(row(&h), 4);
    let strip = h.state().pad.rects.unwrap().tools;
    // The cells end on the line of the bottom band.
    assert_eq!(strip.bottom() - 4.0, PHONE_BOTTOM);
    assert_eq!(strip.center().x, 393.0 / 2.0);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Line);
}

#[test]
fn on_an_iphone_the_sliders_and_the_brush_button_are_a_row_above_the_strip() {
    let mut h = phone_pad();
    quick_tap(&mut h, SCULPT);
    let rects = h.state().pad.rects.unwrap();
    let (strip, grid) = (rects.tools, rects.grid.unwrap());
    let size = control(&h, STRIP_SIZE).unwrap();
    let flow = control(&h, STRIP_STRENGTH).unwrap();
    let brush = control(&h, "Brush settings").unwrap();
    for c in [size, flow, brush] {
        assert!(c.bottom() <= strip.top() + 8.0, "{c:?}");
        assert!(c.height() >= 44.0 && c.width() >= 44.0, "{c:?}");
    }
    assert!(size.right() <= flow.left() && flow.right() <= brush.left());
    // The sliders and the button are on the columns of the strip: the
    // sliders span three columns and two columns, and the Brush button is
    // on the last column.
    assert_eq!(rects.row_grid, rects.grid);
    assert_eq!(rects.slider_spans, [3, 2]);
    assert!((size.left() - grid.cell_left(0)).abs() <= 2.0, "{size:?}");
    assert!((flow.left() - grid.cell_left(3)).abs() <= 2.0, "{flow:?}");
    assert_eq!(brush.center().x, grid.center(5));
    // Each cell is an icon alone, 44 points wide.
    for name in STRIP.iter().chain(&["Brush settings"]) {
        if let Some(cell) = control(&h, name) {
            assert_eq!(cell.size(), vec2(44.0, 44.0), "{name}");
        }
    }
    // The line tool has the Smoothing slider and the Snap button in their
    // places.
    let rivers = vector(&h, "Rivers");
    h.state_mut().select(Some(LayerRef::Vector(rivers)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    let smoothing = control(&h, SMOOTHING).unwrap();
    let snap = control(&h, SNAP).unwrap();
    assert_eq!(smoothing.left(), size.left());
    assert!(smoothing.right() <= snap.left());
    assert_eq!(snap.center().y, brush.center().y);
    assert!(control(&h, STRIP_SIZE).is_none());
}

#[test]
fn on_an_iphone_the_rows_are_one_card_and_the_scale_is_on_the_canvas() {
    let h = phone_pad();
    let rects = h.state().pad.rects.unwrap();
    // The control row and the strip are in one card at the margins, 16
    // points from the bottom edge.
    let bar = rects.bar.unwrap();
    assert_eq!(
        (bar.left(), bar.right(), bar.bottom()),
        (16.0, 377.0, PHONE_CARD_BOTTOM)
    );
    let card = rects.brush.unwrap();
    assert!(card.bottom() <= rects.tools.top() + 8.0);
    for name in [STRIP_SIZE, "Brush settings", SCULPT, MEASURE] {
        let cell = control(&h, name).unwrap();
        assert!(bar.contains_rect(cell), "{name}: {cell:?}");
    }
    // There is no readout card. The scale bar is an overlay.
    assert_eq!(rects.readout, None);
    assert!(h.state().pad.readout_scale.is_some());
}

#[test]
fn on_an_iphone_the_view_button_is_in_the_top_row_and_the_popover_fits() {
    let mut h = phone_pad();
    let rects = h.state().pad.rects.unwrap();
    let view = h.state().pad.view_rect.unwrap();
    // The View button is the first button of the actions card.
    assert!(rects.actions.contains_rect(view));
    assert!(view.left() - rects.actions.left() <= 8.0);
    assert!(view.contains_rect(control(&h, VIEW).unwrap()));
    // The menu does not hold the views.
    tap(&mut h, "Workspace");
    assert!(control(&h, VIEWS[0]).is_none());
    h.state_mut().pad.menu = false;
    h.run_steps(2);
    tap_in_view(&mut h, "Flat");
    assert_eq!(h.state().globe.world_view, WorldView::Flat);
    // The popover is below the top row, at the right end of the actions,
    // and it fits in the width of the phone.
    let menu = h.state().pad.view_menu_rect.unwrap();
    assert_eq!(menu.right(), rects.actions.right());
    assert!(menu.top() >= rects.actions.bottom());
    assert!(menu.left() >= 16.0);
    for name in [PROJECTION, "Flat", GRATICULE] {
        assert!(menu.contains_rect(control(&h, name).unwrap()), "{name}");
    }
    check_safe(&h, (393.0, 852.0), [59.0, 0.0, 34.0, 0.0], "phone flat");
}

#[test]
fn on_an_iphone_the_mode_list_opens_above_the_strip() {
    let mut h = phone_pad();
    // A tap chooses the brush, and a tap on the chosen brush opens the list.
    quick_tap(&mut h, SCULPT);
    if h.state().pad.flyouts.open.is_none() {
        quick_tap(&mut h, SCULPT);
    }
    let list = h.state().pad.flyouts.rect.unwrap();
    let strip = h.state().pad.rects.unwrap().tools;
    assert!(list.bottom() <= strip.top());
    assert!(list.left() >= 0.0 && list.right() <= 393.0);
    assert!(list.top() >= 59.0);
}

/// Drags the bar of the open sheet from its top by `by` points.
fn pull_sheet(h: &mut Pad, panel_kind: Panel, by: f32) {
    let top = panel(h, panel_kind).unwrap().top();
    let bar = pos2(150.0, top + 26.0);
    drag(h, bar, bar + vec2(0.0, by), None);
}

#[test]
fn on_an_iphone_you_pull_the_layers_sheet_to_the_full_height_and_back() {
    let mut h = phone_pad();
    let rows = h.state().pad.rects.unwrap();
    open_panel(&mut h, "Layers");
    // The sheet opens at half height. It is the card of the rows, grown up,
    // and the rows stay in their place below its panel.
    let half = panel(&h, Panel::Layers).unwrap();
    assert_eq!(half.top(), 400.0);
    let rects = h.state().pad.rects.unwrap();
    let footer = rects.footer.unwrap();
    assert_eq!(half.bottom(), footer.top() - 1.0);
    assert_eq!(rects.sheet.unwrap().bottom(), PHONE_CARD_BOTTOM);
    assert_eq!((rects.tools, rects.brush), (rows.tools, rows.brush));
    assert!(control(&h, SCULPT).unwrap().top() >= half.bottom());
    assert!(rects.readout.is_none());
    pull_sheet(&mut h, Panel::Layers, -200.0);
    let full = panel(&h, Panel::Layers).unwrap();
    assert_eq!(full.top(), 127.0);
    let rects = h.state().pad.rects.unwrap();
    assert_eq!((rects.tools, rects.brush), (rows.tools, rows.brush));
    pull_sheet(&mut h, Panel::Layers, 200.0);
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), 400.0);
    // A layer style opens in the sheet at the same height.
    tap(&mut h, "Open Rivers");
    assert!(control(&h, "Back to Layers").is_some());
    assert_eq!(panel(&h, Panel::Layers).unwrap().top(), 400.0);
    // Down to the title row, the sheet is its title row above the rows.
    pull_sheet(&mut h, Panel::Layers, 300.0);
    let sheet = panel(&h, Panel::Layers).unwrap();
    let rects = h.state().pad.rects.unwrap();
    let footer = rects.footer.unwrap().top();
    let grabber = if h.state().globe.backdrop().is_some() {
        10.0
    } else {
        0.0
    };
    let title = footer - grabber - 52.0;
    assert_eq!((sheet.top(), sheet.bottom()), (title, footer - 1.0));
    // The layer of the style is a vector layer, so the tool has no
    // control row, and the strip stays in its place.
    assert_eq!(rects.tools, rows.tools);
    assert!(control(&h, "Pan").unwrap().top() >= sheet.bottom());
    assert!(rects.tools.bottom() <= PHONE_BOTTOM + 8.0);
}

#[test]
fn on_an_iphone_the_brush_sheet_has_no_pressure_settings() {
    let mut h = phone_pad();
    quick_tap(&mut h, SCULPT);
    // The list of the modes covers the canvas.
    h.state_mut().pad.flyouts.open = None;
    h.run_steps(2);
    quick_tap(&mut h, "Brush settings");
    pull_sheet(&mut h, Panel::Brush, -300.0);
    assert_eq!(panel(&h, Panel::Brush).unwrap().top(), 127.0);
    let controls = &h.state().pad.controls;
    assert!(controls.iter().any(|c| c.name == "Brush hardness"));
    for c in controls {
        assert!(!c.name.to_lowercase().contains("pressure"), "{}", c.name);
    }
}

#[test]
fn with_paint_with_finger_off_one_finger_turns_the_globe_on_a_phone_and_the_pencil_draws() {
    use vale_app::ui::pad::FINGER_PAINT;
    let (mut h, lines) = phone_with(false, GeometryKind::Line);
    let queue = PenQueue::default();
    h.state_mut().globe.pen.queue = Some(queue.clone());
    open_panel(&mut h, "Brush");
    // The switch is the last row, so the sheet goes up to its full height.
    let sheet = h.state().pad.rects.unwrap().sheet.unwrap();
    let bar = pos2(sheet.center().x, sheet.top() + 26.0);
    drag(&mut h, bar, pos2(bar.x, 0.0), None);
    assert!(h.state().finger_paints());
    tap(&mut h, FINGER_PAINT);
    assert!(!h.state().finger_paints());
    assert_eq!(h.state().tools.finger_paints, Some(false));
    screenshot::save(&mut h, "phone-finger-paint");
    // The sheet can cover the globe.
    lower_sheet(&mut h);
    let view = h.state().globe.view;
    let c = h.state().globe.rect.center();
    let (from, to) = (c - vec2(60.0, 0.0), c + vec2(60.0, 40.0));
    drag(&mut h, from, to, None);
    assert!(line_features(&h, lines).is_empty());
    assert_ne!(h.state().globe.view, view);
    let view = h.state().globe.view;
    pencil_drag(&mut h, &queue, from, to, false);
    assert_eq!(line_features(&h, lines).len(), 1);
    assert_eq!(h.state().globe.view, view);

    // The switch is also in the Brush panel of an iPad, and it is off there.
    let mut h = pad(BOARDS[0]);
    h.state_mut().globe.tool = Tool::Brush;
    open_panel(&mut h, "Brush");
    assert!(control(&h, FINGER_PAINT).is_some());
    assert!(!h.state().finger_paints());
    screenshot::save(&mut h, "pad-finger-paint");
}

#[test]
fn one_finger_draws_a_line_and_places_a_point_on_a_phone() {
    let (mut h, lines) = phone_with(false, GeometryKind::Line);
    assert!(h.state().globe.lining());
    let view = h.state().globe.view;
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 40.0), None);
    assert_eq!(line_features(&h, lines).len(), 1);
    assert_eq!(h.state().globe.view, view);

    let (mut h, points) = phone_with(false, GeometryKind::Point);
    assert!(h.state().globe.placing());
    let c = h.state().globe.rect.center();
    touch(&mut h, egui::TouchPhase::Start, c, None);
    h.step();
    touch(&mut h, egui::TouchPhase::End, c, None);
    h.run_steps(3);
    assert_eq!(line_features(&h, points).len(), 1);
    assert_eq!(h.state().globe.view, view);
}

#[test]
fn two_fingers_zoom_the_globe_on_a_phone_and_do_not_draw() {
    // The second finger comes in the same frame, and while the first can
    // still be a gesture.
    for gap in [0, 1] {
        let (mut h, lines) = phone_with(false, GeometryKind::Line);
        let zoom = h.state().globe.view.zoom;
        pinch(&mut h, gap);
        let after = h.state().globe.view.zoom;
        assert!((after / zoom - 2.0).abs() < 0.05, "gap {gap}: {after}");
        assert!(line_features(&h, lines).is_empty(), "gap {gap}");
        assert!(!h.state().globe.nav.active(), "gap {gap}");
    }
}

#[test]
fn a_tap_of_two_or_three_fingers_is_undo_or_redo_on_a_phone() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, lines) = phone_with(false, GeometryKind::Line);
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    h.run_steps(2);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 40.0), None);
    for _ in 0..3 {
        step_and_save(&mut h, false);
    }
    let view = h.state().globe.view;
    assert_eq!(line_features(&h, lines).len(), 1);
    tap_fingers(&mut h, 2);
    assert!(line_features(&h, lines).is_empty());
    tap_fingers(&mut h, 3);
    assert_eq!(line_features(&h, lines).len(), 1);
    assert_eq!(h.state().globe.view, view);
}

#[test]
fn one_finger_turns_the_globe_with_move_on_a_phone_and_with_the_line_tool_on_an_ipad() {
    let mut h = phone(false);
    h.state_mut().globe.tool = Tool::Pan;
    h.run_steps(2);
    let view = h.state().globe.view;
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 40.0), None);
    assert_ne!(h.state().globe.view, view);

    let (mut h, lines) = phone_with(false, GeometryKind::Line);
    h.state_mut().globe.nav.no_pen = false;
    let view = h.state().globe.view;
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 40.0), None);
    assert!(line_features(&h, lines).is_empty());
    assert_ne!(h.state().globe.view, view);
    // The pen draws.
    drag(&mut h, c - vec2(60.0, 0.0), c + vec2(60.0, 40.0), Some(0.5));
    assert_eq!(line_features(&h, lines).len(), 1);
}

#[test]
#[ignore = "gpu"]
fn one_finger_paints_with_no_pressure_on_a_phone() {
    let _gpu = one_gpu_test();
    let mut h = phone(true);
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let view = h.state().globe.view;
    let before = middle_level(&h);
    let c = h.state().globe.rect.center();
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), None);
    settle(&mut h);
    let level = middle_level(&h);
    assert!(level > before, "{level} after {before}");
    assert_eq!(h.state().globe.view, view);
    // A finger with a force paints as one with no force.
    tap_fingers(&mut h, 2);
    settle(&mut h);
    assert_eq!(middle_level(&h), before);
    drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.05));
    settle(&mut h);
    assert_eq!(middle_level(&h), level);
    assert_eq!(h.state().globe.pen.stats.force, None);
    assert_eq!(h.state().globe.view, view);
}

#[test]
#[ignore = "gpu"]
fn two_fingers_zoom_the_globe_with_the_brush_on_a_phone_and_do_not_paint() {
    let _gpu = one_gpu_test();
    let mut h = phone(true);
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let before = middle_level(&h);
    assert!(!h.state().globe.can_undo());
    for gap in [0, 1] {
        let zoom = h.state().globe.view.zoom;
        pinch(&mut h, gap);
        settle(&mut h);
        assert!(!h.state().globe.can_undo(), "gap {gap}");
        let after = h.state().globe.view.zoom;
        assert!((after / zoom - 2.0).abs() < 0.05, "gap {gap}: {after}");
        assert_eq!(middle_level(&h), before, "gap {gap}");
    }
}

/// A stroke of the Apple Pencil, as UIKit gives it: the samples in the
/// queue, and the same touch in egui. The touch of a pen on a phone can
/// have a force that is not the force of the queue. With `palm`, a second
/// touch comes down and lifts while the pen is down.
fn pencil_drag(h: &mut Pad, queue: &PenQueue, from: Pos2, to: Pos2, palm: bool) {
    use egui::TouchPhase::{End, Move, Start};
    let sample = |phase, pos: Pos2, i: u32| PenEvent {
        phase,
        pos: [pos.x, pos.y],
        force: 0.8,
        altitude: Some(1.0),
        azimuth: Some(2.0),
        height: None,
        time: 100.0 + f64::from(i) / 120.0,
        touch: 1,
    };
    queue.push([sample(PenPhase::Down, from, 0)]);
    touch(h, Start, from, Some(0.3));
    h.step();
    let away = from + vec2(0.0, 80.0);
    for i in 1..=6 {
        let pos = from.lerp(to, i as f32 / 6.0);
        queue.push([sample(PenPhase::Move, pos, i)]);
        touch(h, Move, pos, Some(0.3));
        match i {
            2 if palm => finger(h, 2, Start, away),
            4 if palm => finger(h, 2, End, away + vec2(30.0, 0.0)),
            _ => {}
        }
        h.step();
    }
    queue.push([sample(PenPhase::Up, to, 7)]);
    touch(h, End, to, Some(0.3));
    h.run_steps(3);
}

#[test]
#[ignore = "gpu"]
fn the_pencil_paints_with_pressure_on_a_phone_and_fingers_still_paint_and_zoom() {
    let _gpu = one_gpu_test();
    let mut h = phone(true);
    let queue = PenQueue::default();
    h.state_mut().globe.pen.queue = Some(queue.clone());
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    let view = h.state().globe.view;
    let before = middle_level(&h);
    let c = h.state().globe.rect.center();
    let (from, to) = (c - vec2(40.0, 0.0), c + vec2(40.0, 0.0));
    pencil_drag(&mut h, &queue, from, to, true);
    settle(&mut h);
    let pencil = middle_level(&h);
    assert!(pencil > before, "{pencil} after {before}");
    assert_eq!(h.state().globe.view, view);
    assert_eq!(h.state().globe.pen.stats.force, Some(0.8));
    // The palm did not end the stroke.
    assert_eq!(h.state().globe.stats.last().unwrap().id, 1);

    // After the pencil, one finger paints and two fingers zoom.
    drag(&mut h, from, to, None);
    settle(&mut h);
    let finger = middle_level(&h);
    assert!(finger > pencil, "{finger} after {pencil}");
    assert_eq!(h.state().globe.view, view);
    let zoom = h.state().globe.view.zoom;
    pinch(&mut h, 0);
    settle(&mut h);
    let after = h.state().globe.view.zoom;
    assert!((after / zoom - 2.0).abs() < 0.05, "{after}");
    assert_eq!(middle_level(&h), finger);
}

#[test]
fn the_inner_screen_of_iphone_duo_has_the_layout_of_its_width() {
    for (pose, size, safe) in DUO_INNER {
        let [top, right, bottom, left] = safe;
        for atlas in [false, true] {
            let what = format!("{pose}, atlas {atlas}");
            let h = duo_inner(size, safe, atlas);
            check_controls(&h, &what);
            let rects = h.state().pad.rects.unwrap();
            let screen = rects.screen;
            let open = if atlas {
                Panel::Properties
            } else {
                Panel::Layers
            };
            assert!(panel(&h, open).is_some(), "{what}: {open:?}");
            if pose == "split" {
                assert_eq!(rects.class, WidthClass::Compact, "{what}");
                // A screen lower than 834 points opens the sheet at half
                // its height. Split View is 475 points wide, so the tools
                // are the rail at the right margin, and the sheet is at its
                // left, on the same bottom band.
                let sheet = rects.sheet.expect(&what);
                assert!(rects.rail && !rects.row, "{what}");
                let rail = rects.tools;
                assert_eq!(sheet.top(), screen.height() / 2.0, "{what}");
                assert_eq!(sheet.bottom(), screen.bottom() - 22.0, "{what}");
                assert!(rects.tools_content().bottom() <= screen.bottom() - bottom + 6.0);
                assert_eq!(rail.bottom(), sheet.bottom(), "{what}");
                assert_eq!(rail.right(), screen.right() - right - 22.0, "{what}");
                assert_eq!(sheet.right(), rail.left() - 8.0, "{what}");
                assert_eq!((rects.footer, rects.bar), (None, None), "{what}");
                assert!(rail.contains_rect(control(&h, "Pan").unwrap()), "{what}");
            } else {
                assert_eq!(rects.class, WidthClass::Medium, "{what}");
                assert!(!rects.row, "{what}");
                // The top row is at the top, the tool column at the left
                // edge, and the dock at the right edge.
                assert!(rects.workspace.top() < 60.0, "{what}");
                assert!(rects.tools.left() < 20.0, "{what}");
                let dock = h.state().pad.dock_ui.rect.expect(&what);
                assert!(dock.right() > screen.right() - 20.0, "{what}");
                // The tool column ends in the safe area, and it scrolls if
                // its contents are higher.
                assert!(rects.tools.bottom() <= screen.bottom() - bottom, "{what}");
                // Each pane ends in the safe area.
                assert!(dock.bottom() <= screen.bottom() - bottom, "{what}");
                for (p, r) in &h.state().pad.panels {
                    assert!(
                        r.bottom() <= screen.bottom() - bottom,
                        "{what}: {p:?} is {r:?}"
                    );
                }
            }
            for c in &h.state().pad.controls {
                let r = c.rect;
                assert!(
                    r.top() >= top
                        && r.bottom() <= screen.bottom() - bottom
                        && r.left() >= left
                        && r.right() <= screen.right() - right,
                    "{what}: {} is {r:?}",
                    c.name
                );
            }
        }
    }
}

#[test]
fn the_inner_screen_of_iphone_duo_in_landscape_has_the_brush_sliders_in_the_column() {
    let mut h = duo_inner((951.0, 669.0), [0.0, 0.0, 34.0, 0.0], false);
    let r = h.state().pad.rects.unwrap();
    assert_eq!(r.brush_card, BrushCard::Bare(93.0));
    assert_eq!(r.tools.height(), r.column_content);
    for name in [STRIP_SIZE, STRIP_STRENGTH] {
        let rect = control(&h, name).unwrap_or_else(|| panic!("{name}"));
        assert!(r.tools.contains_rect(rect), "{name}");
        assert!(rect.height() > rect.width(), "{name}");
    }
    let slider = control(&h, STRIP_SIZE).unwrap();
    let size = h.state().globe.brush.size_points;
    drag(&mut h, slider.center(), slider.center_bottom(), None);
    assert!(h.state().globe.brush.size_points < size);
    check_controls(&h, "inner landscape");
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_of_the_inner_screen_of_iphone_duo_show_both_workspaces() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for (pose, size, [top, right, bottom, left]) in DUO_INNER {
        for atlas in [false, true] {
            let mut state = state();
            state.globe.set_face_size(64);
            state.add_height();
            if atlas {
                state.workspace = Workspace::Atlas;
                vale_app::ui::atlas::add_frame(&mut state).unwrap();
            } else {
                state.pad.open(Panel::Layers);
            }
            let insets = egui::epaint::MarginF32 {
                left,
                right,
                top,
                bottom,
            };
            let safe = Some(egui::SafeAreaInsets(insets));
            let size64 = (size.0 as f64, size.1 as f64);
            let (image, state) =
                headless::ui_png_safe(state, size64, 1.0, safe, |_| Ok(())).unwrap();
            let workspace = if atlas { "atlas" } else { "globe" };
            let what = format!("{pose}, {workspace}");
            assert_eq!(image.dimensions(), (size.0 as u32, size.1 as u32), "{what}");
            image
                .save(format!(
                    "../../target/app/test-pad-duo-inner-{pose}-{workspace}.png"
                ))
                .unwrap();
            assert!(state.pad.controls.len() >= 7, "{what}");
            for c in &state.pad.controls {
                let r = c.rect;
                assert!(
                    r.top() >= top
                        && r.bottom() <= size.1 - bottom
                        && r.left() >= left
                        && r.right() <= size.0 - right,
                    "{what}: {} is {r:?}",
                    c.name
                );
            }
        }
    }
}

#[test]
fn the_outer_screen_of_iphone_duo_keeps_the_controls_off_the_camera() {
    use vale_app::ui::pad::geometry::ROW_GAP;
    for (pose, size, safe, camera) in DUO_OUTER {
        for atlas in [false, true] {
            let what = format!("{pose}, atlas {atlas}");
            // The layout of the screen with no side band and no camera.
            let [top, _, bottom, _] = safe;
            let plain = duo_inner(size, [top, 0.0, bottom, 0.0], atlas);
            let before = plain.state().pad.rects.unwrap();
            let h = duo_outer(size, safe, camera, atlas);
            check_duo_controls(&h, safe, Some(camera), &what);
            let rects = h.state().pad.rects.unwrap();
            // The column of the status bar is free.
            assert_eq!((rects.bands.left, rects.bands.right), (0.0, 0.0), "{what}");
            if pose == "portrait" {
                assert_eq!(rects.class, WidthClass::Compact, "{what}");
                // The rail stands at the right margin, in the column of the
                // camera, below it. The card of the actions ends at the left
                // of that column.
                let rail = rects.tools;
                assert!(rects.rail, "{what}");
                assert!(rail.left() < camera.right() && rail.right() > camera.left());
                assert!(rail.top() >= camera.bottom() + ROW_GAP, "{what}");
                assert!(!rail.intersects(camera), "{what}");
                assert_eq!(rects.actions.right(), rail.left() - ROW_GAP, "{what}");
                assert!(rects.actions.right() < camera.left(), "{what}");
                assert_eq!(rects.actions, before.actions, "{what}");
                assert_eq!(rects.workspace, before.workspace, "{what}");
                // The camera does not move the bottom of the rail.
                assert_eq!(rail.bottom(), before.tools.bottom(), "{what}");
                assert_eq!(rail.x_range(), before.tools.x_range(), "{what}");
                // A screen lower than 834 points opens the sheet at half
                // its height. The sheet is at the left of the rail, on the
                // bottom band.
                let sheet = rects.sheet.expect(&what);
                assert_eq!(sheet.top(), size.1 / 2.0, "{what}");
                assert_eq!(sheet.bottom(), size.1 - 22.0, "{what}");
                assert_eq!(
                    rects.tools_content().bottom(),
                    size.1 - bottom + 6.0,
                    "{what}"
                );
                assert_eq!(sheet.right(), rail.left() - 8.0, "{what}");
                assert_eq!(rail.bottom(), sheet.bottom(), "{what}");
            } else {
                assert_eq!(rects.class, WidthClass::Medium, "{what}");
                // The card of the world menu starts at the right of the
                // camera.
                assert_eq!(rects.workspace.left(), camera.right() + ROW_GAP, "{what}");
                assert_eq!(rects.actions, before.actions, "{what}");
            }
            // No other part moves. In portrait, the rail ends below the
            // camera.
            if pose != "portrait" {
                assert_eq!(rects.tools, before.tools, "{what}");
            }
            assert_eq!(rects.dock, before.dock, "{what}");
            assert_eq!(rects.sheet, before.sheet, "{what}");
            assert_eq!(rects.readout, before.readout, "{what}");
        }
    }
}

#[test]
fn on_the_outer_screen_of_iphone_duo_the_point_form_fits_with_the_keyboard_up() {
    let (_, size, safe, camera) = DUO_OUTER[0];
    let mut h = duo_outer(size, safe, camera, false);
    h.state_mut().pad.close(Panel::Layers);
    h.run_steps(2);
    let places = vector(&h, "Places");
    h.state_mut().select(Some(LayerRef::Vector(places)));
    h.run_steps(2);
    quick_tap(&mut h, VECTOR);
    assert_eq!(h.state().globe.tool, Tool::Point);
    h.state_mut().globe.snap.on = false;
    open_panel(&mut h, select::ATTRIBUTES);
    h.state_mut().pad.sheet.offset = h.state().pad.rects.unwrap().sheet_travel;
    h.run_steps(2);
    let screen = h.state().pad.rects.unwrap().screen;
    let keyboard = vale_app::ui::new_feature::keyboard_top(screen);
    let fields = h.state().doc.project.layer(places).unwrap().field_names();

    pen_tap_at(&mut h, pos2(screen.center().x, keyboard + 40.0));
    let card = panel(&h, Panel::Attributes).expect("no card");
    tap(&mut h, &fields[0]);
    assert!(!no_keyboard(&h));
    let card = panel(&h, Panel::Attributes).unwrap_or(card);
    assert!(card.bottom() < keyboard, "{card:?}");
    let field = control(&h, &fields[0]).expect("no field");
    assert!(field.bottom() <= keyboard, "{field:?}");
    let pos = last_point(&h, places);
    assert!(pos.y > card.bottom() && pos.y < keyboard, "{pos:?}");
    check_duo_controls(&h, safe, Some(camera), "point card");
}

fn set_safe_area(h: &mut Pad, [top, right, bottom, left]: [f32; 4]) {
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
}

#[test]
fn after_a_fold_or_an_unfold_the_controls_have_their_places() {
    let (_, outer, outer_safe, camera) = DUO_OUTER[0];
    let (_, inner, inner_safe) = DUO_INNER[1];
    for atlas in [false, true] {
        let mut h = duo_outer(outer, outer_safe, camera, atlas);
        let folded = h.state().pad.rects.unwrap();
        // Unfold: the app moves to the inner screen, with no camera region.
        h.state_mut().pad.camera = None;
        set_safe_area(&mut h, inner_safe);
        h.set_size(vec2(inner.0, inner.1));
        h.run_steps(4);
        let what = format!("unfolded, atlas {atlas}");
        check_duo_controls(&h, inner_safe, None, &what);
        let flat = duo_inner(inner, inner_safe, atlas);
        let rects = h.state().pad.rects.unwrap();
        let expected = flat.state().pad.rects.unwrap();
        assert_eq!(rects.workspace, expected.workspace, "{what}");
        assert_eq!(rects.actions, expected.actions, "{what}");
        assert_eq!(rects.tools, expected.tools, "{what}");
        assert_eq!(rects.dock, expected.dock, "{what}");
        assert_eq!(
            h.state().pad.dock_ui.rect,
            flat.state().pad.dock_ui.rect,
            "{what}"
        );
        // Fold: back on the outer screen with the camera.
        h.state_mut().pad.camera = Some(camera);
        set_safe_area(&mut h, outer_safe);
        h.set_size(vec2(outer.0, outer.1));
        h.run_steps(4);
        let what = format!("folded, atlas {atlas}");
        check_duo_controls(&h, outer_safe, Some(camera), &what);
        let rects = h.state().pad.rects.unwrap();
        assert_eq!(rects.workspace, folded.workspace, "{what}");
        assert_eq!(rects.actions, folded.actions, "{what}");
        assert_eq!(rects.tools, folded.tools, "{what}");
        assert_eq!(rects.sheet, folded.sheet, "{what}");
    }
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_of_the_outer_screen_of_iphone_duo_show_both_workspaces() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for (pose, size, [top, right, bottom, left], camera) in DUO_OUTER {
        for atlas in [false, true] {
            let mut state = state();
            state.globe.set_face_size(64);
            state.add_height();
            state.pad.camera = Some(camera);
            if atlas {
                state.workspace = Workspace::Atlas;
                vale_app::ui::atlas::add_frame(&mut state).unwrap();
            } else {
                state.pad.open(Panel::Layers);
            }
            let insets = egui::epaint::MarginF32 {
                left,
                right,
                top,
                bottom,
            };
            let safe = Some(egui::SafeAreaInsets(insets));
            let size64 = (size.0 as f64, size.1 as f64);
            let (image, state) =
                headless::ui_png_safe(state, size64, 1.0, safe, |_| Ok(())).unwrap();
            let workspace = if atlas { "atlas" } else { "globe" };
            let what = format!("{pose}, {workspace}");
            assert_eq!(image.dimensions(), (size.0 as u32, size.1 as u32), "{what}");
            image
                .save(format!(
                    "../../target/app/test-pad-duo-outer-{pose}-{workspace}.png"
                ))
                .unwrap();
            assert!(state.pad.controls.len() >= 7, "{what}");
            for c in &state.pad.controls {
                let r = c.rect;
                assert!(
                    r.top() >= top
                        && r.bottom() <= size.1 - bottom
                        && r.left() >= 0.0
                        && r.right() <= size.0
                        && !camera.intersects(r),
                    "{what}: {} is {r:?}",
                    c.name
                );
            }
        }
    }
}

/// The folding region of the inner screen of iPhone Duo when the device is
/// partially folded: 28 points at the middle of the hinge, which is
/// horizontal in portrait and vertical in landscape.
fn duo_fold((width, height): (f32, f32)) -> Rect {
    if width < height {
        Rect::from_min_size(pos2(0.0, height / 2.0 - 14.0), vec2(width, 28.0))
    } else {
        Rect::from_min_size(pos2(width / 2.0 - 14.0, 0.0), vec2(28.0, height))
    }
}

/// The inner screen of iPhone Duo in this pose, partially folded. The
/// globe workspace has the brush and the Layers panel and the Brush panel
/// open, and the Atlas workspace has a map frame selected.
fn duo_folded(size: (f32, f32), safe: [f32; 4], atlas: bool) -> Pad {
    let mut h = duo_inner(size, safe, atlas);
    if !atlas {
        h.state_mut().globe.tool = Tool::Brush;
        h.state_mut().pad.open(Panel::Brush);
    }
    h.state_mut().pad.fold = Some(duo_fold(size));
    h.run_steps(3);
    h
}

/// Asserts that no control, pane, or menu crosses the fold.
fn check_off_fold(h: &Pad, fold: Rect, what: &str) {
    let pad = &h.state().pad;
    for c in &pad.controls {
        assert!(
            !fold.intersects(c.rect),
            "{what}: {} is {:?}",
            c.name,
            c.rect
        );
    }
    for (p, r) in &pad.panels {
        assert!(!fold.intersects(*r), "{what}: {p:?} is {r:?}");
    }
    let menus = [
        pad.menu_rect,
        pad.worlds_rect,
        pad.panels_menu_rect,
        pad.add_rect,
        pad.flyouts.rect,
        pad.view_menu_rect,
    ];
    for menu in menus.into_iter().flatten() {
        assert!(!fold.intersects(menu), "{what}: a menu is {menu:?}");
    }
}

#[test]
fn on_a_partially_folded_iphone_duo_no_control_crosses_the_fold() {
    for (pose, size, safe) in &DUO_INNER[..2] {
        let (pose, size, safe) = (*pose, *size, *safe);
        let fold = duo_fold(size);
        for atlas in [false, true] {
            let what = format!("{pose}, atlas {atlas}");
            let mut h = duo_folded(size, safe, atlas);
            check_duo_controls(&h, safe, None, &what);
            check_off_fold(&h, fold, &what);
            let rects = h.state().pad.rects.unwrap();
            assert_eq!(rects.class, WidthClass::Medium, "{what}");
            let dock = h.state().pad.dock_ui.rect.expect(&what);
            let controls = &h.state().pad.controls;
            if pose == "landscape" {
                // The dock is at the right of the fold.
                assert!(dock.left() > fold.right(), "{what}: {dock:?}");
            } else {
                // The top row is above the fold.
                assert!(rects.actions.bottom() < fold.top(), "{what}");
                assert!(rects.workspace.bottom() < fold.top(), "{what}");
                // The tool column crosses the fold and has controls above
                // it and below it.
                if rects.tools.bottom() > fold.bottom() {
                    let column = |c: &&vale_app::ui::pad::widgets::Control| {
                        c.rect.right() <= rects.tools.right() && c.rect.top() >= rects.tools.top()
                    };
                    let column: Vec<_> = controls.iter().filter(column).collect();
                    assert!(
                        column.iter().any(|c| c.rect.bottom() < fold.top()),
                        "{what}"
                    );
                    assert!(
                        column.iter().any(|c| c.rect.top() > fold.bottom()),
                        "{what}"
                    );
                    // The upper part of the card ends at its last control,
                    // and the lower part starts below the fold.
                    use vale_app::ui::pad::geometry::COLUMN_INSET;
                    let last = (column.iter())
                        .map(|c| c.rect.bottom())
                        .filter(|&b| b < fold.top())
                        .fold(0.0, f32::max);
                    let first = (column.iter())
                        .map(|c| c.rect.top())
                        .filter(|&t| t > fold.bottom())
                        .fold(f32::MAX, f32::min);
                    let gap = rects.column_gap.expect(&what);
                    let (upper_end, lower_start) = (gap.min + COLUMN_INSET, gap.max - COLUMN_INSET);
                    assert!(
                        upper_end - last <= COLUMN_INSET + 0.5,
                        "{what}: {last} {upper_end}"
                    );
                    assert!(
                        upper_end < fold.top() && lower_start > fold.bottom(),
                        "{what}"
                    );
                    assert!(first >= lower_start, "{what}");
                }
                // The dock is one card above the fold.
                let dock = h.state().pad.dock_ui.rect.expect(&what);
                assert!(dock.bottom() < fold.top(), "{what}: dock {dock:?}");
                for (p, r) in &h.state().pad.panels {
                    assert!(r.bottom() < fold.top(), "{what}: {p:?} is {r:?}");
                }
            }
            if atlas {
                // The page is in one part of the canvas.
                let page = h.state().atlas.place.expect(&what).rect;
                assert!(!page.intersects(fold), "{what}: page {page:?}");
                if pose == "landscape" {
                    assert!(page.right() < fold.left(), "{what}: page {page:?}");
                } else {
                    assert!(page.bottom() < fold.top(), "{what}: page {page:?}");
                }
            }
            // The Panels menu and the menu of the worlds.
            tap(&mut h, PANELS);
            h.run_steps(2);
            assert!(h.state().pad.panels_menu, "{what}");
            check_off_fold(&h, fold, &format!("{what}, panels"));
            tap(&mut h, PANELS);
            tap(&mut h, WORLDS);
            h.run_steps(2);
            assert!(h.state().pad.worlds.is_some(), "{what}");
            check_off_fold(&h, fold, &format!("{what}, worlds"));
            tap(&mut h, WORLDS);
            if !atlas {
                // The list of the modes of the Terrain cell.
                open_group(&mut h, ModeGroup::Terrain);
                h.run_steps(2);
                assert!(h.state().pad.flyouts.rect.is_some(), "{what}");
                check_off_fold(&h, fold, &format!("{what}, modes"));
            }
        }
    }
}

#[test]
fn when_the_fold_ends_the_layout_is_flat_again() {
    for (pose, size, safe) in &DUO_INNER[..2] {
        let (pose, size, safe) = (*pose, *size, *safe);
        for atlas in [false, true] {
            let what = format!("{pose}, atlas {atlas}");
            let mut flat = duo_folded(size, safe, atlas);
            flat.state_mut().pad.fold = None;
            flat.run_steps(3);
            // A wide dock gets narrower during the fold, and it gets its
            // width back.
            let mut h = duo_folded(size, safe, atlas);
            h.state_mut().pad.dock_mut().width = 560.0;
            h.run_steps(3);
            if pose == "landscape" {
                let dock = h.state().pad.dock_ui.rect.expect(&what);
                assert!(dock.left() > duo_fold(size).right(), "{what}: {dock:?}");
            }
            h.state_mut().pad.fold = None;
            h.state_mut().pad.dock_mut().width = flat.state().pad.dock().width;
            h.run_steps(3);
            let (rects, expected) = (
                h.state().pad.rects.unwrap(),
                flat.state().pad.rects.unwrap(),
            );
            assert_eq!(rects, expected, "{what}");
            assert_eq!(
                h.state().pad.dock_ui.rect,
                flat.state().pad.dock_ui.rect,
                "{what}"
            );
            assert_eq!(h.state().pad.panels, flat.state().pad.panels, "{what}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_screenshots_of_a_partially_folded_iphone_duo_show_both_workspaces() {
    let _gpu = one_gpu_test();
    std::fs::create_dir_all("../../target/app").unwrap();
    for (pose, size, [top, right, bottom, left]) in &DUO_INNER[..2] {
        let (pose, size) = (*pose, *size);
        let fold = duo_fold(size);
        for atlas in [false, true] {
            let mut state = state();
            state.globe.set_face_size(64);
            state.add_height();
            state.pad.fold = Some(fold);
            if atlas {
                state.workspace = Workspace::Atlas;
                vale_app::ui::atlas::add_frame(&mut state).unwrap();
            } else {
                state.globe.tool = Tool::Brush;
                state.pad.open(Panel::Layers);
                state.pad.open(Panel::Brush);
            }
            let insets = egui::epaint::MarginF32 {
                left: *left,
                right: *right,
                top: *top,
                bottom: *bottom,
            };
            let safe = Some(egui::SafeAreaInsets(insets));
            let size64 = (size.0 as f64, size.1 as f64);
            let (image, state) =
                headless::ui_png_safe(state, size64, 1.0, safe, |_| Ok(())).unwrap();
            let workspace = if atlas { "atlas" } else { "globe" };
            let what = format!("{pose}, {workspace}");
            assert_eq!(image.dimensions(), (size.0 as u32, size.1 as u32), "{what}");
            image
                .save(format!(
                    "../../target/app/test-pad-duo-fold-{pose}-{workspace}.png"
                ))
                .unwrap();
            assert!(state.pad.controls.len() >= 7, "{what}");
            for c in &state.pad.controls {
                assert!(
                    !fold.intersects(c.rect),
                    "{what}: {} is {:?}",
                    c.name,
                    c.rect
                );
            }
            for (p, r) in &state.pad.panels {
                assert!(!fold.intersects(*r), "{what}: {p:?} is {r:?}");
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_finish_card_of_an_island_chain_fits_an_iphone() {
    let _gpu = one_gpu_test();
    let ((width, height), insets) = IPHONES[0];
    let mut h = island_chain_pad((width as f32, height as f32));
    let [top, right, bottom, left] = insets;
    let insets = egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    };
    h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
    island_chain_waits(&mut h);
    h.run_steps(20);
    let button = control(&h, panels::CANCEL_FINISH).expect("the Cancel button");
    assert!(h.ctx.content_rect().contains_rect(button), "{button:?}");
    screenshot::save(&mut h, "phone-finish-cancel");
}

/// Saves the pictures of the card of a hotspot stroke that works after pen
/// up, on an iPad and on an iPhone, for each state that lasts 2 frames or
/// more.
#[test]
#[ignore = "gpu"]
fn manual_finish_card_pictures() {
    use vale_app::globe::Finish;
    let _gpu = one_gpu_test();
    let ((width, height), [top, right, bottom, left]) = IPHONES[0];
    let phone = ((width as f32, height as f32), [top, right, bottom, left]);
    for (name, (size, [top, right, bottom, left])) in
        [("pad", ((1194.0, 834.0), [0.0; 4])), ("phone", phone)]
    {
        let mut h = hotspot_pad_at(size, 2048, 2.0);
        let insets = egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        };
        h.input_mut().safe_area_insets = Some(egui::SafeAreaInsets(insets));
        hotspot_pen_line(&mut h);
        let mut last = None;
        for _ in 0..20000 {
            h.step();
            let finish = h.state().globe.finishing();
            let Some(finish) = finish else {
                break;
            };
            let kind = std::mem::discriminant(&finish);
            let same = last.replace(kind) == Some(kind);
            let state = match finish {
                Finish::Drawing(_) => "drawing",
                Finish::Eroding => "eroding",
                Finish::Finishing => "finishing",
            };
            // The card shows the state of the frame before, and the last
            // picture of a state has the card after it fades in.
            if same {
                screenshot::save(&mut h, &format!("{name}-finish-{state}"));
            }
        }
    }
}

/// Scrolls the brush panel until each row of the Island mode shows in it.
/// A scroll changes no value.
fn island_rows_fit(h: &mut Pad, what: &str) {
    let brush = h.state().globe.brush;
    let panel = h.state().pad.panels[0].1;
    let screen = h.state().pad.rects.unwrap().screen;
    assert!(screen.contains_rect(panel), "{what}: {panel:?}");
    for row in ISLAND_ROWS
        .into_iter()
        .chain(["Brush floor", "Brush ceiling"])
    {
        for _ in 0..6 {
            if row_of(h, row).is_some_and(|rect| panel.contains_rect(rect)) {
                break;
            }
            let from = control(h, "Brush size")
                .or_else(|| control(h, ISLAND_FIDELITY))
                .or_else(|| control(h, "Brush erosion"))
                .unwrap()
                .center();
            drag(h, from, from - vec2(4.0, 120.0), None);
        }
        let rect = row_of(h, row).unwrap_or_else(|| panic!("{what}: no control `{row}`"));
        assert!(
            panel.contains_rect(rect),
            "{what}, {row}: {rect:?} in {panel:?}"
        );
        check_controls(h, &format!("{what} at {row}"));
    }
    assert_eq!(h.state().globe.brush, brush);
}

#[test]
fn the_island_mode_fits_on_the_smallest_ipad_and_on_an_iphone() {
    let mut h = pad((1133.0, 744.0));
    choose_mode(&mut h, "Island");
    assert_eq!(h.state().globe.brush.mode, Mode::Island);
    tap(&mut h, "Brush settings");
    island_rows_fit(&mut h, "744 high with the Island panel");
    let mut h = phone_pad();
    h.state_mut().globe.brush.mode = Mode::Island;
    h.run_steps(2);
    quick_tap(&mut h, "Brush settings");
    pull_sheet(&mut h, Panel::Brush, -300.0);
    island_rows_fit(&mut h, "an iPhone with the Island sheet");
    screenshot::save(&mut h, "pad-island-iphone");
}
