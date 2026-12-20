//! The frame tool and the maps of the frames.

use crate::*;

#[test]
fn the_frame_tool_draws_a_frame_that_shows_the_map_of_the_project() {
    let mut h = pad();
    assert_eq!(h.state().atlas.tool, AtlasTool::Frame);
    let (from, to) = (Point::new(30.0, 40.0), Point::new(150.0, 120.0));
    let (from, to) = (screen(&h, from), screen(&h, to));
    drag(&mut h, from, to, Input::Finger);
    let page = open_page(&h);
    assert_eq!(page.frames.len(), 1);
    let f = &page.frames[0];
    let r = shape_bbox(&f.shape);
    for (got, want) in [(r.x0, 30.0), (r.y0, 40.0), (r.x1, 150.0), (r.y1, 120.0)] {
        assert!((got - want).abs() < 1.0, "{r:?}");
    }
    assert_eq!(f.map, h.state().doc.first_map());
    assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(f.id));
    assert!(h.state().atlas.has_image(f.id));
    let list = &h.state().composed.as_ref().unwrap().list;
    let fills = list.items.iter().filter(|i| matches!(i, Item::Fill { .. }));
    assert!(fills.count() > 10);
}

#[test]
fn a_polygon_frame_moves_and_scales_with_a_finger_a_pen_and_a_mouse() {
    let mut h = inset_pad(BOARDS[0]);
    h.state_mut().atlas.snap = false;
    tap(&mut h, POLYGON);
    tap(&mut h, ADD_HOLE);
    assert_eq!((ring_len(&h, 0), ring_len(&h, 1)), (4, 4));
    let ppm = h.state().atlas.place.unwrap().pts_per_mm;
    for input in INPUTS {
        // A drag on the body, between the outer ring and the hole, moves
        // the shape.
        let before = rings(&h);
        let b = shape_bbox(&frame(&h, 1).shape);
        let body = Point::new(b.x0 + b.width() * 0.3, b.y0 + b.height() * 0.125);
        let from = screen(&h, body);
        drag(&mut h, from, from - vec2(40.0, 30.0), input);
        let moved = rings(&h);
        for (a, b) in before.iter().flatten().zip(moved.iter().flatten()) {
            assert!((b[0] - a[0] + 40.0 / ppm).abs() < 0.1, "{input:?}");
            assert!((b[1] - a[1] + 30.0 / ppm).abs() < 0.1, "{input:?}");
        }

        // The bottom-right handle scales the shape and its hole.
        let b = shape_bbox(&frame(&h, 1).shape);
        let corner = handle(&h, Handle::Resize(4));
        drag(&mut h, corner, corner - vec2(20.0, 10.0), input);
        let scaled = rings(&h);
        let a = shape_bbox(&frame(&h, 1).shape);
        assert_eq!((a.x0, a.y0), (b.x0, b.y0), "{input:?}");
        assert!(
            (b.width() - a.width() - 20.0 / ppm).abs() < 0.1,
            "{input:?}"
        );
        assert!(
            (b.height() - a.height() - 10.0 / ppm).abs() < 0.1,
            "{input:?}"
        );
        let (sx, sy) = (a.width() / b.width(), a.height() / b.height());
        for (p, q) in moved.iter().flatten().zip(scaled.iter().flatten()) {
            assert!(
                (q[0] - (b.x0 + (p[0] - b.x0) * sx)).abs() < 1e-6,
                "{input:?}"
            );
            assert!(
                (q[1] - (b.y0 + (p[1] - b.y0) * sy)).abs() < 1e-6,
                "{input:?}"
            );
        }
        assert_eq!((ring_len(&h, 0), ring_len(&h, 1)), (4, 4), "{input:?}");
    }
    // The main frame stays.
    let main = shape_bbox(&frame(&h, 0).shape);
    assert_eq!((main.x0, main.y0), (10.0, 10.0));
}

#[test]
fn a_globe_edit_composes_each_frame_again() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, "World");
    assert_eq!(h.state().workspace, Workspace::Globe);
    let composes = h.state().atlas.composes;
    // The point tool adds a point as this does.
    let s = h.state_mut();
    let places = s
        .doc
        .project
        .layers()
        .iter()
        .find(|l| l.name == "Places")
        .unwrap()
        .id;
    let point = Feature::new(Geometry::Points(vec![[10.0, 10.0]]), Default::default());
    assert!(s.doc.project.add_feature(places, point));
    s.pipeline.forget(places);
    s.touch();
    h.run_steps(2);
    assert_eq!(h.state().atlas.composes, composes);
    tap(&mut h, "Atlas");
    assert_eq!(h.state().workspace, Workspace::Atlas);
    assert_eq!(h.state().atlas.composes, composes + 2);
}

#[test]
fn the_tabs_of_a_frame_work_with_a_finger() {
    for size in BOARDS {
        let mut h = inset_pad(size);
        merge_frame_tabs(&mut h);
        check_controls(&h, "frame tab");
        // The sheet of a compact screen has the tabs of the pane too.
        assert!(control(&h, &tab_name(FRAME_TABS[3])).is_some());
        if h.state().pad.rects.unwrap().top_overlay() {
            let dock = h.state().pad.dock();
            assert_eq!((dock.panes.len(), dock.panes[0].tabs.len()), (1, 4));
            show_tab(&mut h, FRAME_TABS[0]);
        }
        tap(&mut h, POLYGON);
        check_controls(&h, "polygon");
        scroll_to(&mut h, SCALE);
        tap(&mut h, SCALE);
        for key in ["5", "0", "0", "0", "0", "0", "0", "0"] {
            tap(&mut h, &format!("{SCALE} {key}"));
        }
        check_controls(&h, "keypad");
        tap(&mut h, &format!("{SCALE} Done"));
        assert_eq!(frame(&h, 1).scale, 50_000_000.0, "{size:?}");
        show_tab(&mut h, "Projection");
        check_controls(&h, "projection tab");
        tap(&mut h, PROJECTION);
        check_controls(&h, "projection list");
        tap(&mut h, ProjectionKind::Mercator.name());
        assert_eq!(selected_projection(&h).kind, ProjectionKind::Mercator);
        // A place on the page, outside the frames. A sheet that covers it is
        // pulled down to its title row, and a pull up opens it again after the tap.
        let at = screen(&h, Point::new(4.0, 50.0));
        let covered = h
            .state()
            .pad
            .rects
            .unwrap()
            .sheet
            .filter(|s| s.contains(at));
        if let Some(sheet) = covered {
            let bar = pos2(sheet.center().x, sheet.top() + 26.0);
            drag(&mut h, bar, bar + vec2(0.0, sheet.height()), Input::Finger);
            assert!(!h.state().pad.rects.unwrap().sheet.unwrap().contains(at));
        }
        tap_with(&mut h, at, Input::Finger);
        assert_eq!(h.state().atlas.selection, AtlasSelection::Page, "{size:?}");
        if covered.is_some() {
            let sheet = h.state().pad.rects.unwrap().sheet.unwrap();
            let bar = pos2(sheet.center().x, sheet.top() + 26.0);
            drag(&mut h, bar, bar - vec2(0.0, 300.0), Input::Finger);
            let travel = h.state().pad.rects.unwrap().sheet_travel;
            assert!(h.state().pad.sheet.offset < travel, "{size:?}");
        }
        check_controls(&h, "page panel");
        tap(&mut h, SIZE);
        check_controls(&h, "page sizes");
        let inset = frame(&h, 1).id;
        h.state_mut().atlas.selection = AtlasSelection::Frame(inset);
        h.state_mut().atlas.tab = FrameTab::Frame;
        h.run_steps(3);
        assert!(control(&h, DELETE_SELECTION).is_some(), "{size:?}");
        check_controls(&h, "context strip of the frame");
    }
}

#[test]
fn the_maps_stay_still_during_a_drag_and_compose_after_it() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, "Move");
    let from = middle(&h, 0) - vec2(60.0, 0.0);
    tap_with(&mut h, from, Input::Finger);
    let composes = h.state().atlas.composes;
    let center = frame(&h, 0).center;
    let to = from + vec2(80.0, 40.0);
    drag_steps(&mut h, from, to, Input::Finger, 10);
    assert_eq!(h.state().atlas.composes, composes);
    assert_ne!(frame(&h, 0).center, center);
    release(&mut h, to, Input::Finger);
    assert_eq!(h.state().atlas.composes, composes + 1);
}

#[test]
fn each_tab_of_a_frame_takes_a_finger_and_the_open_tab_shows_its_name() {
    // The sheet of a compact screen has the same tabs.
    for size in BOARDS {
        let mut h = inset_pad(size);
        merge_frame_tabs(&mut h);
        let names = [PROPERTIES, FRAME_TABS[1], FRAME_TABS[2], FRAME_TABS[3]];
        for name in names {
            let rect = h.get_by_label(&tab_name(name)).rect();
            assert!(rect.width() >= 44.0, "{size:?} {name}: {rect:?}");
        }
        let name = PROPERTIES;
        let rect = h.get_by_label(&tab_name(name)).rect();
        let font = vale_app::ui::pad::theme::body();
        let text = h.ctx.fonts_mut(|f| {
            let galley = f.layout_no_wrap(name.to_owned(), font, egui::Color32::WHITE);
            galley.size().x
        });
        assert!(
            rect.width() >= text + 24.0,
            "{size:?} {name}: {rect:?} {text}"
        );
    }
}

/// The names of the maps of the project, in atlas order.
fn map_names(h: &Pad) -> Vec<String> {
    let maps = &h.state().doc.project.atlas.maps;
    maps.iter().map(|m| m.name.clone()).collect()
}

/// The name of the map of a frame of the open page.
fn map_of(h: &Pad, index: usize) -> String {
    let map = frame(h, index).map;
    h.state().doc.project.atlas.map(map).unwrap().name.clone()
}

#[test]
fn each_new_frame_shows_a_map_of_its_own() {
    let h = inset_pad(BOARDS[0]);
    assert_eq!(map_names(&h), ["Map", "Map 2"]);
    assert_eq!(map_of(&h, 0), "Map");
    assert_eq!(map_of(&h, 1), "Map 2");
    assert_ne!(frame(&h, 0).map, frame(&h, 1).map);
}

#[test]
fn the_frame_tab_renames_the_map_of_the_frame() {
    for size in BOARDS {
        let mut h = inset_pad(size);
        check_controls(&h, "frame tab");
        type_text(&mut h, MAP_NAME, "Vesperan");
        assert_eq!(map_names(&h), ["Map", "Vesperan"], "{size:?}");
        assert_eq!(map_of(&h, 1), "Vesperan");
        check_controls(&h, "renamed");
    }
}

#[test]
fn deleting_a_frame_deletes_its_map_but_the_last_map_stays() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, DELETE_SELECTION);
    assert_eq!(map_names(&h), ["Map"]);
    let first = h.state().doc.project.atlas.pages[0].frames[0].id;
    h.state_mut().atlas.selection = AtlasSelection::Frame(first);
    h.run_steps(2);
    tap(&mut h, DELETE_SELECTION);
    assert_eq!(map_names(&h), ["Map"]);
    // The next frame takes the map that no frame shows.
    add_frame(&mut h);
    assert_eq!(map_names(&h), ["Map"]);
}

#[test]
fn many_maps_survive_a_close_and_an_open() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut doc = Document::sample();
    let mut session = Session::open(&path, &mut doc).unwrap();
    let mut s = state();
    s.doc = doc;
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    type_text(&mut h, MAP_NAME, "Vesperan");
    assert_eq!(map_names(&h), ["Map", "Vesperan"]);
    let mut project = h.state().doc.project.clone();
    session.flush(&mut project, &mut []).unwrap();
    drop(session);

    let mut doc = Document::sample();
    let _session = Session::open(&path, &mut doc).unwrap();
    assert_eq!(doc.project.atlas, project.atlas);
    assert_eq!(doc.project.atlas.maps.len(), 2);
}

#[test]
fn the_layers_tab_turns_a_layer_off_in_the_map_of_the_frame_only() {
    for size in BOARDS {
        let mut h = inset_pad(size);
        let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
        show_tab(&mut h, FRAME_TABS[2]);
        assert_eq!(h.state().atlas.tab, FrameTab::Layers);
        check_controls(&h, "layers tab");
        tap(&mut h, &eye_name("Rivers", true));
        assert!(!shows(&h, inset, "Rivers"), "{size:?}");
        assert!(shows(&h, main, "Rivers") && shows(&h, inset, "Land"));
        assert!(control(&h, &eye_name("Rivers", false)).is_some());
        check_controls(&h, "a layer is off");

        // The frame of the other map shows its own switches.
        let first = frame(&h, 0).id;
        h.state_mut().atlas.selection = AtlasSelection::Frame(first);
        h.run_steps(3);
        assert!(control(&h, &eye_name("Rivers", true)).is_some(), "{size:?}");
    }
}

#[test]
fn the_rows_of_the_layers_tab_ignore_swipes_and_holds() {
    let mut h = inset_pad(BOARDS[0]);
    let inset = frame(&h, 1).map;
    show_tab(&mut h, FRAME_TABS[2]);
    let order = |h: &Pad| -> Vec<String> {
        (h.state().doc.project.layers().iter())
            .map(|l| l.name.clone())
            .collect()
    };
    let before = order(&h);
    for dx in [120.0, -120.0] {
        swipe_row(&mut h, "Layer Rivers", dx);
        assert!(control(&h, "Delete Rivers").is_none(), "{dx}");
        assert!(control(&h, "Rename Rivers").is_none(), "{dx}");
        assert_eq!(h.state().atlas.layer, None, "{dx}");
    }
    hold_and_drag(&mut h, "Layer Rivers");
    assert_eq!(order(&h), before);
    assert!(shows(&h, inset, "Rivers"));

    // The eye and a tap still work.
    tap(&mut h, &eye_name("Rivers", true));
    assert!(!shows(&h, inset, "Rivers"));
    h.state_mut().atlas.layer = None;
    h.run_steps(2);
    tap(&mut h, "Layer Rivers");
    let rivers = layer_id(&h, "Rivers");
    assert_eq!(h.state().atlas.layer, Some((frame(&h, 1).id, rivers)));
}

#[test]
fn two_frames_of_one_map_have_their_own_neatline() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).id);
    h.state_mut()
        .doc
        .project
        .atlas
        .frame_mut(inset)
        .unwrap()
        .map = main;
    h.run_steps(2);
    let first = frame(&h, 0).neatline;
    let shade = format!("{NEATLINE_COLOR} shade");
    open_feature(&mut h, NEATLINE);
    scroll_to(&mut h, NEATLINE_COLOR);
    tap(&mut h, NEATLINE_COLOR);
    scroll_to(&mut h, &shade);
    let square = control(&h, &shade).unwrap();
    tap_with(&mut h, square.right_top() + vec2(-4.0, 4.0), Input::Finger);
    let color = frame(&h, 1).neatline.color;
    assert_ne!(color, first.color);
    assert_eq!(frame(&h, 0).neatline, first);
    assert!(strokes(&mut h, 0, first.color, first.width) > 0);
    assert_eq!(strokes(&mut h, 0, color, first.width), 0);
    assert!(strokes(&mut h, 1, color, first.width) > 0);
    close_picker(&mut h);

    scroll_up_to(&mut h, NEATLINE);
    tap(&mut h, NEATLINE);
    assert!(!frame(&h, 1).neatline.on);
    assert_eq!(frame(&h, 0).neatline, first);
    assert_eq!(strokes(&mut h, 1, color, first.width), 0);
    assert!(strokes(&mut h, 0, first.color, first.width) > 0);
}

#[test]
fn the_neatline_controls_work_with_a_finger() {
    let hue = format!("{NEATLINE_COLOR} hue");
    let shade = format!("{NEATLINE_COLOR} shade");
    for size in BOARDS {
        let mut h = feature_pad(size, NEATLINE);
        assert!(frame(&h, 1).neatline.on, "{size:?}");
        check_controls(&h, "neatline");
        tap(&mut h, NEATLINE);
        assert!(!frame(&h, 1).neatline.on, "{size:?}");
        assert!(control(&h, &field(NEATLINE_WIDTH)).is_none(), "{size:?}");
        tap(&mut h, NEATLINE);
        assert!(frame(&h, 1).neatline.on, "{size:?}");

        scroll_to(&mut h, NEATLINE_COLOR);
        tap(&mut h, NEATLINE_COLOR);
        scroll_to(&mut h, &hue);
        nudge_up_to(&mut h, &shade);
        check_controls(&h, "neatline color");
        let before = frame(&h, 1).neatline.color;
        scroll_up_to(&mut h, &shade);
        let square = control(&h, &shade).unwrap();
        tap_with(&mut h, square.right_top() + vec2(-4.0, 4.0), Input::Finger);
        assert_ne!(frame(&h, 1).neatline.color, before, "{size:?}");
        close_picker(&mut h);
        scroll_to(&mut h, &field(NEATLINE_WIDTH));
        type_value(&mut h, NEATLINE_WIDTH, "3.6");
        let width = frame(&h, 1).neatline.width;
        assert_eq!(width, 3.6, "{size:?}");
        check_controls(&h, "neatline width");
    }
}

#[test]
#[ignore = "gpu"]
fn the_glass_of_a_card_shows_the_raster_layers_of_a_frame() {
    let _gpu = one_gpu_test();
    // A black height layer in a frame on a white page.
    let mut state = AppState::new(Document::empty()).unwrap();
    state.headless = true;
    state.set_layout(Layout::Pad);
    atlas::add_frame(&mut state).expect("a page takes a frame");
    state.globe.set_face_size(128);
    let height = state.add_height();
    state.set_raster_display(height, vale_store::RasterDisplay::Grey);
    state.globe.raster_map_mut(height).unwrap().fill(0);
    state.workspace = Workspace::Atlas;
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = vale_app::headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(4);
    // The middle of the frame is below the card of the workspace switch.
    let card = h.state().pad.rects.unwrap().workspace;
    let frame = atlas::open_page(h.state()).frames[0].clone();
    let middle = h
        .state()
        .atlas
        .place
        .unwrap()
        .to_screen(anchor(&frame.shape));
    h.state_mut().atlas.view.offset += card.center() - middle;
    h.run_steps(4);
    let row = |h: &mut Pad| {
        h.remove_cursor();
        h.run_steps(2);
        card_row(&h.render().unwrap(), card)
    };
    let shown = row(&mut h);
    let layer = h.state().doc.project.raster_layer(height).unwrap().id;
    assert!(h.state_mut().doc.set_shown(frame.map, layer, false));
    h.state_mut().touch();
    let hidden = row(&mut h);
    let width = shown.len() as i32;
    let difference: i32 = shown.iter().zip(&hidden).map(|(a, b)| (a - b).abs()).sum();
    assert!(difference > width * 20, "{difference}");
    assert!(shown.iter().zip(&hidden).all(|(s, h)| s <= h));
}

#[test]
fn the_panel_of_a_layer_in_a_frame_changes_only_its_map() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let before = rivers_width(&h, None);
    let main_text = own_rivers(&h, Target::Map(main));
    assert!(main_text.is_some());
    open_rivers_rule(&mut h);
    // The panel has no switch to the style of the layer.
    assert!(control(&h, "All maps").is_none());
    widen(&mut h);
    let width = rivers_width(&h, Some(inset));
    assert_ne!(width, before);
    assert_eq!(rivers_width(&h, None), before);
    assert_eq!(rivers_width(&h, Some(main)), before);
    assert_eq!(own_rivers(&h, Target::Map(main)), main_text);
    assert_ne!(own_rivers(&h, Target::Map(inset)), main_text);
}

#[test]
fn a_change_in_a_frame_shows_in_each_frame_of_its_map_and_not_in_another_map() {
    let mut h = inset_pad(BOARDS[0]);
    add_frame(&mut h);
    // The second frame and the third frame show one map.
    let (main, inset, third) = (frame(&h, 0).map, frame(&h, 1).map, frame(&h, 2).id);
    h.state_mut()
        .doc
        .project
        .atlas
        .frame_mut(third)
        .unwrap()
        .map = inset;
    h.run_steps(2);
    let rgb = rivers_rgb(&h);
    let before = rivers_width(&h, None);
    open_rivers_rule(&mut h);
    let composes = h.state().atlas.composes;
    widen(&mut h);
    let width = rivers_width(&h, Some(inset));
    assert_ne!(width, before);
    assert!(h.state().atlas.composes > composes);
    assert!(strokes(&mut h, 1, rgb, width) > 0);
    assert!(strokes(&mut h, 2, rgb, width) > 0);
    assert_eq!(strokes(&mut h, 0, rgb, width), 0);
    assert!(strokes(&mut h, 0, rgb, before) > 0);
    assert_eq!(rivers_width(&h, Some(main)), before);
    assert!(flat_strokes(&mut h, rgb, before) > 0);
}

#[test]
fn the_style_controls_of_a_frame_work_with_a_finger() {
    use vale_app::ui::pad::rules::{ADD_RULE, DELETE_RULE, MOVE_DOWN, MOVE_UP};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = inset_pad(size);
        let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
        let globe = rivers_rules(&h, None);
        show_tab(&mut h, FRAME_TABS[2]);
        check_controls(&h, &format!("{what}: layers tab"));
        scroll_to(&mut h, "Open Rivers");
        tap(&mut h, "Open Rivers");
        check_controls(&h, &format!("{what}: layer"));
        // A map with no map style has no Reset to map style, and a map with
        // the globe style has nothing to copy.
        scroll_to(&mut h, COPY_GLOBE_STYLE);
        assert!(control(&h, RESET_TO_MAP_STYLE).is_none(), "{what}");
        assert!(control(&h, COPY_GLOBE_STYLE).is_none(), "{what}");

        // Two new rules, and the page of the middle rule.
        for _ in 0..2 {
            scroll_to(&mut h, ADD_RULE);
            check_controls(&h, &format!("{what}: add rule"));
            tap(&mut h, ADD_RULE);
            assert!(h.state().atlas.layer_page.is_some(), "{what}");
            tap(&mut h, "Back to Rivers");
        }
        assert_eq!(rivers_rules(&h, Some(inset)), globe + 2, "{what}");
        let last = h.state().doc.map_style(inset, layer_id(&h, "Rivers"));
        let last = last.unwrap().style.rules.last().unwrap().name.clone();
        scroll_to(&mut h, &last);
        quick_tap(&mut h, &last);
        scroll_to(&mut h, DELETE_RULE);
        assert!(control(&h, DELETE_RULE).is_some(), "{what}");
        check_controls(&h, &format!("{what}: {DELETE_RULE}"));
        for name in [MOVE_UP, MOVE_DOWN] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        assert_eq!(rivers_rules(&h, None), globe, "{what}");
        assert_eq!(rivers_rules(&h, Some(main)), globe, "{what}");

        // Copy globe style brings back the globe style.
        tap(&mut h, "Back to Rivers");
        scroll_to(&mut h, COPY_GLOBE_STYLE);
        check_controls(&h, &format!("{what}: changed"));
        tap(&mut h, COPY_GLOBE_STYLE);
        assert_eq!(rivers_rules(&h, Some(inset)), globe, "{what}");

        // A linked map with a style of its own has Reset to map style.
        let style = h.state_mut().save_as_map_style(main).unwrap();
        h.state_mut().set_map_style_link(inset, Some(style));
        h.run_steps(2);
        scroll_to(&mut h, COPY_GLOBE_STYLE);
        assert!(control(&h, RESET_TO_MAP_STYLE).is_none(), "{what}");
        scroll_up_to(&mut h, "Default");
        quick_tap(&mut h, "Default");
        scroll_to(&mut h, &format!("{STROKE_WIDTH} value"));
        widen(&mut h);
        tap(&mut h, "Back to Rivers");
        scroll_to(&mut h, COPY_GLOBE_STYLE);
        assert!(control(&h, RESET_TO_MAP_STYLE).is_some(), "{what}");
        assert!(control(&h, COPY_GLOBE_STYLE).is_some(), "{what}");
        check_controls(&h, &format!("{what}: own style"));
        if size == BOARDS[0] {
            screenshot::save(&mut h, "pad-atlas-frame-layer-style");
        }
        tap(&mut h, RESET_TO_MAP_STYLE);
        assert_eq!(own_rivers(&h, Target::Map(inset)), None, "{what}");
        assert!(control(&h, RESET_TO_MAP_STYLE).is_none(), "{what}");
    }
}

#[test]
fn the_layers_tab_marks_each_layer_with_a_local_change() {
    let mut h = inset_pad(BOARDS[0]);
    let (main, inset) = (frame(&h, 0).map, frame(&h, 1).map);
    let style = h.state_mut().save_as_map_style(main).unwrap();
    h.state_mut().set_map_style_link(inset, Some(style));
    h.run_steps(2);
    show_tab(&mut h, FRAME_TABS[2]);
    assert_eq!(h.query_all_by_label(EDITED).count(), 0);
    open_rivers_rule(&mut h);
    widen(&mut h);
    tap(&mut h, "Back to Rivers");
    tap(&mut h, "Back to Layers");
    assert!(h.state().atlas.open_layer().is_none());
    assert_eq!(h.query_all_by_label(EDITED).count(), 1);
    // A switch is a local change too.
    tap(&mut h, "Hide Land");
    assert_eq!(h.query_all_by_label(EDITED).count(), 2);
    check_controls(&h, "layers tab with marks");
    let rivers = layer_id(&h, "Rivers");
    let land = layer_id(&h, "Land");
    assert_eq!(h.state().doc.local_changes(inset), [land, rivers].into());
    assert!(h.state().doc.local_changes(main).is_empty());
}

#[test]
fn each_change_in_a_frame_is_one_undo_step() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let map = frame(&h, 0).map;
    let before = rivers_width(&h, Some(map));
    let text = own_rivers(&h, Target::Map(map));
    open_rivers_rule(&mut h);
    widen(&mut h);
    h.state_mut().save_waiting().unwrap();
    assert_ne!(rivers_width(&h, Some(map)), before);
    tap(&mut h, "Undo");
    assert_eq!(rivers_width(&h, Some(map)), before);
    assert_eq!(own_rivers(&h, Target::Map(map)), text);
    assert!(h.state().can_redo());
}

fn close_to(a: f64, b: f64, fraction: f64) -> bool {
    ((a - b) / b).abs() < fraction
}

fn same_place(a: [f64; 2], b: [f64; 2]) -> bool {
    (a[0] - b[0]).abs() < 1e-3 && (a[1] - b[1]).abs() < 1e-3
}

#[test]
fn a_tap_in_a_frame_adds_the_place_under_it_with_the_great_circle_length() {
    for input in INPUTS {
        let mut h = measure_pad(1);
        let mut places = Vec::new();
        for (x, y) in [(0.3, 0.3), (0.7, 0.35), (0.5, 0.7)] {
            let at = in_box(&h, 0, x, y);
            places.push(place_at(&mut h, 0, at));
            tap_with(&mut h, at, input);
        }
        let points = h.state().measure.positions();
        assert_eq!(points.len(), 3, "{input:?}");
        for (a, b) in points.iter().zip(&places) {
            assert!(same_place(*a, *b), "{input:?}: {a:?} {b:?}");
        }
        let radius = h.state().doc.project.world.radius_km;
        let length = h.state().measure.summary(radius).length_km;
        let exact = path_length(&places, false, radius);
        assert!(close_to(length, exact, 1e-4), "{input:?}: {length} {exact}");
        let text = readout_line(h.state());
        assert!(text.starts_with("Length "), "{input:?}: {text}");
        // The overlay draws each segment in the frame.
        let place = place(&h);
        let lines = measure_lines(h.state_mut(), place);
        assert!(lines.iter().all(|l| !l.is_empty()), "{input:?}");
    }
}

#[test]
fn a_path_crosses_two_frames_and_closes_on_its_first_point_in_either_frame() {
    let ring = [[-60.0, 20.0], [100.0, 30.0], [30.0, -10.0]];
    for (closing, radius) in [(1, 6371.0), (0, 1500.0)] {
        let mut h = measure_pad(2);
        h.state_mut().doc.project.world.radius_km = radius;
        // The inset is above the main frame at the bottom right of the page.
        for (place, index) in ring.iter().zip([0, 1, 0]) {
            let at = pos_of(&mut h, index, *place);
            tap_with(&mut h, at, Input::Finger);
        }
        let points = h.state().measure.positions();
        assert_eq!(points.len(), 3);
        for (a, b) in points.iter().zip(&ring) {
            assert!(same_place(*a, *b), "{a:?} {b:?}");
        }
        // The segment into the inset shows in both frames.
        let place = place(&h);
        let lines = measure_lines(h.state_mut(), place);
        let inset = place.rect_to_screen(shape_bbox(&frame(&h, 1).shape));
        let parts = &lines[0];
        assert!(
            parts
                .iter()
                .flatten()
                .any(|p| inset.shrink(1.0).contains(*p))
        );
        assert!(
            parts
                .iter()
                .flatten()
                .any(|p| !inset.expand(1.0).contains(*p))
        );
        let first = pos_of(&mut h, closing, ring[0]);
        tap_with(&mut h, first + vec2(3.0, 2.0), Input::Finger);
        assert!(h.state().measure.closed, "frame {closing}");
        assert_eq!(h.state().measure.points.len(), 3);
        let summary = h.state().measure.summary(radius);
        let exact = ring_area(&ring, radius);
        assert!(
            close_to(summary.area_km2.unwrap(), exact, 1e-3),
            "{summary:?}"
        );
        let text = readout_line(h.state());
        assert!(text.contains(" · Area "), "{text}");
    }
}

/// The value of the field `name` of a feature, as text.
fn attribute(h: &Pad, f: vale_app::globe::select::FeatureRef, name: &str) -> String {
    let layer = h.state().doc.layer(f.layer).unwrap();
    let feature = layer.features.iter().find(|x| x.uuid() == f.uuid).unwrap();
    let value = feature.attributes.get(name).and_then(|v| v.label());
    value.unwrap_or_default()
}

#[test]
fn an_attribute_edit_in_the_atlas_is_one_undo_step_and_redraws_the_frames() {
    let dir = tempfile::tempdir().unwrap();
    let mut s = state();
    s.session = Some(Session::open(&dir.path().join("project.gpkg"), &mut s.doc).unwrap());
    let (mut h, at, town) = towns_pad_with(s, BOARDS[0]);
    h.state_mut().save_waiting().unwrap();
    tap_with(&mut h, at, Input::Finger);
    open_panel(&mut h, vale_app::ui::select::ATTRIBUTES);
    let generation = h.state().map_generation;
    type_text(&mut h, "name", "Avalon");
    h.key_press(egui::Key::Enter);
    h.run_steps(2);
    assert_eq!(attribute(&h, town, "name"), "Avalon");
    assert_ne!(h.state().map_generation, generation);
    h.state_mut().save_waiting().unwrap();
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(attribute(&h, town, "name"), "");
}

#[test]
fn show_in_table_opens_the_table_in_the_layers_tab_of_the_frame() {
    use vale_app::ui::pad::Page;
    use vale_app::ui::table::SHOW_IN_TABLE;
    let (mut h, at, town) = towns_pad(BOARDS[0]);
    let lonlat = place_at(&mut h, 1, at);
    tap_with(&mut h, at, Input::Finger);
    open_panel(&mut h, vale_app::ui::select::ATTRIBUTES);
    tap(&mut h, SHOW_IN_TABLE);
    let s = h.state();
    assert_eq!(s.atlas.tab, FrameTab::Layers);
    assert_eq!(s.atlas.layer_page, Some(Page::Table));
    assert_eq!(s.atlas.open_layer(), Some(town.layer));
    assert_eq!(s.table.as_ref().unwrap().layer, town.layer);
    // The inspector stays beside the pane of the table.
    assert!(s.pad.is_open(vale_app::ui::pad::Panel::Attributes));
    assert!(s.pad.shows(vale_app::ui::pad::Panel::Layers));
    // A tap on the town keeps the table.
    let at = pos_of(&mut h, 1, lonlat);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(h.state().feature_selection, vec![town]);
    assert_eq!(h.state().atlas.layer_page, Some(Page::Table));
    assert!(h.state().table.is_some());
}

#[test]
fn a_slider_drag_redraws_each_frame_of_the_map() {
    let mut h = conic_projection_tab(BOARDS[0]);
    let main = frame(&h, 0);
    let inset = frame(&h, 1);
    // The main frame shows the map of the inset.
    let s = h.state_mut();
    s.doc.project.atlas.frame_mut(main.id).unwrap().map = inset.map;
    h.run_steps(3);
    let content = h.state().atlas.frame_content(main.id);
    let at = hold_slider(&mut h, SECOND_PARALLEL, 60.0);
    h.run_steps(2);
    assert_ne!(h.state().atlas.frame_content(main.id), content);
    release(&mut h, at, Input::Finger);
    let lat2 = h.state().doc.projection(inset.map).lat2;
    assert!(lat2 > 60.0);
    let s = h.state_mut();
    let shown = s.pipeline.projection(&s.doc, inset.map).unwrap().spec();
    assert_eq!(shown.lat2, lat2);
}

/// The middle of the left margin of the pane of a panel, where a touch hits
/// no control.
fn pane_margin(h: &Pad, panel: vale_app::ui::pad::Panel) -> Pos2 {
    let (_, rect) = (h.state().pad.panels.iter())
        .find(|(p, _)| *p == panel)
        .unwrap_or_else(|| panic!("no pane of {panel:?}"));
    pos2(rect.left() + 6.0, rect.center().y)
}

#[test]
fn the_tissot_circles_follow_the_panel_of_the_frame_that_a_finger_touched_last() {
    use vale_app::ui::pad::Panel;
    let mut h = inset_pad(BOARDS[0]);
    let inset = frame(&h, 1);
    let dock = h.state_mut().pad.dock_mut();
    dock.panes.clear();
    dock.open(Panel::Properties);
    dock.open(Panel::Projection);
    h.run_steps(3);
    let dock = h.state().pad.dock();
    assert!(dock.shows(Panel::Properties) && dock.shows(Panel::Projection));

    let at = pane_margin(&h, Panel::Projection);
    quick_tap_at(&mut h, at);
    assert_eq!(atlas::tissot_frame(h.state()), Some(inset.id));
    let at = pane_margin(&h, Panel::Properties);
    quick_tap_at(&mut h, at);
    assert_eq!(atlas::tissot_frame(h.state()), None);
    let at = pane_margin(&h, Panel::Projection);
    quick_tap_at(&mut h, at);
    assert_eq!(atlas::tissot_frame(h.state()), Some(inset.id));

    // A folded pane shows no circles.
    let (pane, _) = h.state().pad.dock().find(Panel::Projection).unwrap();
    h.state_mut().pad.dock_mut().fold(pane);
    h.run_steps(2);
    assert_eq!(atlas::tissot_frame(h.state()), None);
}

/// The fit box of a frame: the outline of the projection and the world
/// outline.
fn outline_of(h: &mut Pad, index: usize) -> kurbo::Rect {
    let f = frame(h, index);
    let s = h.state_mut();
    fit_box(&f, s.pipeline.projection(&s.doc, f.map).unwrap())
}

fn assert_near_mm(a: f64, b: f64) {
    assert!((a - b).abs() < 1e-6, "{a} is not {b}");
}

#[test]
fn the_frame_tab_centers_and_fits_the_map_and_the_frame_in_one_undo_step_each() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    let id = frame(&h, 0).id;
    let scale = frame(&h, 0).scale * 2.0;
    atlas::set_scale(h.state_mut(), id, scale);
    atlas::set_longitude(h.state_mut(), id, 40.0);
    atlas::set_rotation(h.state_mut(), id, 20.0);
    h.state_mut().save_waiting().unwrap();
    let start = frame(&h, 0);

    scroll_to(&mut h, CENTER_MAP);
    tap(&mut h, CENTER_MAP);
    h.state_mut().save_waiting().unwrap();
    let (b, a) = (outline_of(&mut h, 0), anchor(&frame(&h, 0).shape));
    assert_near_mm(b.center().x, a.x);
    assert_near_mm(b.center().y, a.y);
    assert_eq!((frame(&h, 0).scale, frame(&h, 0).rotation), (scale, 20.0));

    scroll_to(&mut h, FIT_MAP_TO_FRAME);
    tap(&mut h, FIT_MAP_TO_FRAME);
    h.state_mut().save_waiting().unwrap();
    let (b, r) = (outline_of(&mut h, 0), shape_bbox(&frame(&h, 0).shape));
    assert!(b.width() <= r.width() + 1e-6 && b.height() <= r.height() + 1e-6);
    assert!((b.width() - r.width()).abs() < 1e-6 || (b.height() - r.height()).abs() < 1e-6);

    let zoomed = frame(&h, 0).scale * 2.0;
    atlas::set_scale(h.state_mut(), id, zoomed);
    h.state_mut().save_waiting().unwrap();
    let before = frame(&h, 0);
    scroll_to(&mut h, FIT_FRAME_TO_MAP);
    tap(&mut h, FIT_FRAME_TO_MAP);
    h.state_mut().save_waiting().unwrap();
    let (b, r) = (outline_of(&mut h, 0), shape_bbox(&frame(&h, 0).shape));
    for (x, y) in [(b.x0, r.x0), (b.y0, r.y0), (b.x1, r.x1), (b.y1, r.y1)] {
        assert_near_mm(x, y);
    }
    assert_eq!(frame(&h, 0).scale, before.scale);

    tap(&mut h, "Undo");
    assert_eq!(frame(&h, 0), before);
    tap(&mut h, "Undo");
    tap(&mut h, "Undo");
    tap(&mut h, "Undo");
    assert_eq!(frame(&h, 0), start);
}
