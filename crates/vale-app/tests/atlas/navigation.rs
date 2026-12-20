//! The pan and the zoom of the page.

use crate::*;

#[test]
fn the_pan_tool_is_the_default_selects_and_pans_the_page_without_a_change() {
    let h = pad_with(default_state(), BOARDS[0]);
    assert_eq!(h.state().atlas.tool, AtlasTool::Pan);
    assert_eq!(toggled(&h, PAN), Some(true));

    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, PAN);
    atlas::clear_selection(h.state_mut());
    h.run_steps(2);
    let shape = frame(&h, 0).shape.clone();
    // A tap on a frame selects the frame, and a tap on the paper clears the
    // selection.
    let id = frame(&h, 0).id;
    for input in INPUTS {
        let on_frame = middle(&h, 0);
        tap_with(&mut h, on_frame, input);
        assert_eq!(h.state().atlas.selection, AtlasSelection::Frame(id));
        h.run_steps(30);
        let on_paper = screen(&h, Point::new(4.0, 50.0));
        tap_with(&mut h, on_paper, input);
        assert_eq!(h.state().atlas.selection, AtlasSelection::None);
        h.run_steps(30);
    }
    // A tap on an item of furniture selects the item.
    add_item(&mut h, ItemKind::NorthArrow);
    atlas::clear_selection(h.state_mut());
    h.run_steps(2);
    let item_id = item(&h, 0).id;
    for input in INPUTS {
        let on_item = item_middle(&h, 0);
        tap_with(&mut h, on_item, input);
        assert_eq!(h.state().atlas.selection, AtlasSelection::Item(item_id));
        h.run_steps(30);
        atlas::clear_selection(h.state_mut());
        h.run_steps(2);
    }
    // A drag on a frame and on the paper pans the page, and the frame and
    // its map stay.
    let center = frame(&h, 0).center;
    for input in INPUTS {
        let offset = h.state().atlas.view.offset;
        let from = middle(&h, 0);
        drag(&mut h, from, from + vec2(40.0, 25.0), input);
        let moved = h.state().atlas.view.offset - offset;
        assert!(
            (moved - vec2(40.0, 25.0)).length() < 1.0,
            "{input:?}: {moved:?}"
        );
    }
    assert_eq!(frame(&h, 0).shape, shape);
    assert_eq!(frame(&h, 0).center, center);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert_eq!(open_page(&h).frames.len(), 2);
}

#[test]
fn the_pan_tool_has_deselect_alone_while_a_frame_is_selected() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, PAN);
    assert!(atlas::has_selection(h.state()));
    assert!(control(&h, DESELECT).is_some());
    assert!(control(&h, SNAP_TO_LAYOUT).is_none());
    assert!(control(&h, DELETE_SELECTION).is_none());
    tap(&mut h, DESELECT);
    assert!(!atlas::has_selection(h.state()));
    assert!(control(&h, DESELECT).is_none());
}

#[test]
fn pan_zoom_and_rotate_in_a_frame_set_its_center_scale_and_rotation() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, "Move");
    assert_eq!(h.state().atlas.tool, AtlasTool::Move);
    // Only the map of the selected frame moves.
    let at = middle(&h, 0) - vec2(60.0, 0.0);
    tap_with(&mut h, at, Input::Finger);
    assert_eq!(
        h.state().atlas.selection,
        AtlasSelection::Frame(frame(&h, 0).id)
    );

    // One finger, a pen, and the mouse move the map, and the place under
    // the pointer stays under it.
    for input in INPUTS {
        let from = middle(&h, 0) - vec2(60.0, 20.0);
        let to = from + vec2(30.0, 20.0);
        let place = place_at(&mut h, 0, from);
        let center = frame(&h, 0).center;
        drag(&mut h, from, to, input);
        assert_ne!(frame(&h, 0).center, center, "{input:?}");
        let at = pos_of(&mut h, 0, place);
        assert!(at.distance(to) < 1.0, "{input:?}: {at:?} {to:?}");
    }
    // The frame does not move.
    assert_eq!(shape_bbox(&frame(&h, 0).shape).x0, 10.0);

    // Two fingers zoom the map about their middle, and a twist does not
    // turn it.
    let id = frame(&h, 0).id;
    h.state_mut()
        .doc
        .project
        .atlas
        .frame_mut(id)
        .unwrap()
        .center = [0.0, 0.0];
    h.run_steps(2);
    let at = middle(&h, 0) - vec2(60.0, 0.0);
    let scale = frame(&h, 0).scale;
    pinch(&mut h, at, 100.0, 150.0, 0.0, Vec2::ZERO);
    let zoomed = frame(&h, 0).scale;
    assert!((scale / zoomed - 1.5).abs() < 0.01, "{scale} {zoomed}");
    let place = place_at(&mut h, 0, at);
    pinch(&mut h, at, 120.0, 120.0, 30.0, Vec2::ZERO);
    assert_eq!(frame(&h, 0).rotation, 0.0);
    assert!(pos_of(&mut h, 0, place).distance(at) < 1.0);
    assert!((frame(&h, 0).scale / zoomed - 1.0).abs() < 0.01);
    // Two fingers also move the map, and never the frame.
    let center = frame(&h, 0).center;
    pinch(&mut h, at, 120.0, 120.0, 0.0, vec2(40.0, 0.0));
    assert_ne!(frame(&h, 0).center, center);
    assert_eq!(shape_bbox(&frame(&h, 0).shape).x0, 10.0);

    // The wheel zooms at the pointer.
    let scale = frame(&h, 0).scale;
    h.event(egui::Event::PointerMoved(at));
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 200.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(10);
    assert!(frame(&h, 0).scale < scale / 1.05);

    // Alt and a drag turn the map.
    let rotation = frame(&h, 0).rotation;
    h.event(egui::Event::ModifiersChanged(Modifiers::ALT));
    let c = middle(&h, 0);
    drag(
        &mut h,
        c + vec2(100.0, 0.0),
        c + vec2(0.0, 100.0),
        Input::Mouse,
    );
    h.event(egui::Event::ModifiersChanged(Modifiers::NONE));
    let turned = (frame(&h, 0).rotation - rotation).rem_euclid(360.0);
    assert!((turned - 90.0).abs() < 1.0, "{turned}");
}

#[test]
fn a_drag_of_the_page_shows_the_parts_of_a_map_that_come_into_view() {
    let mut h = inset_pad(BOARDS[0]);
    let id = frame(&h, 0).id;
    let at = margin(&h);
    pinch(&mut h, at, 100.0, 400.0, 0.0, Vec2::ZERO);
    settle(&mut h);
    let [rest, ..] = h.state().atlas.painted_rects(id);
    let rest = rest.unwrap();
    let shape = place(&h).rect_to_screen(shape_bbox(&frame(&h, 0).shape));
    assert!(!rest.contains_rect(shape), "{rest:?} {shape:?}");
    tap(&mut h, "Move");
    let composes = h.state().atlas.composes;
    let renders = h.state().atlas.tile_renders();
    let from = margin(&h);
    // The drag goes past the ring of tiles around the canvas.
    let to = from - vec2(1100.0, 0.0);
    drag_steps(&mut h, from, to, Input::Finger, 10);
    // The map covers the part of the canvas that it covered at rest, with
    // the tiles that it has, at their scales. The lists of the frame stay.
    let [map, ..] = h.state().atlas.painted_rects(id);
    let map = map.unwrap();
    assert!(map.expand(1.0).contains_rect(rest), "{map:?} {rest:?}");
    assert_eq!(h.state().atlas.frame_paint(id).unwrap().blank, 0);
    assert_eq!(h.state().atlas.composes, composes);
    // At rest, the tiles that came into view render at the scale of the
    // screen.
    release(&mut h, to, Input::Finger);
    settle(&mut h);
    assert!(h.state().atlas.tile_renders() > renders);
    let scale = place(&h).pixels_per_page_point(1.0);
    assert_eq!(h.state().atlas.frame_paint(id).unwrap().scales, vec![scale]);
    assert_eq!(h.state().atlas.composes, composes);
}

#[test]
fn a_zoom_of_the_page_draws_scaled_tiles_and_then_sharp_ones() {
    let mut h = inset_pad(BOARDS[0]);
    let id = frame(&h, 0).id;
    settle(&mut h);
    let rest = place(&h).pixels_per_page_point(1.0);
    let at = middle(&h, 0);
    let fingers = |t: f32| {
        let half = 50.0 + 50.0 * t;
        (at - vec2(half, 0.0), at + vec2(half, 0.0))
    };
    let (a, b) = fingers(0.0);
    touch(&mut h, 1, egui::TouchPhase::Start, a, None);
    h.step();
    touch(&mut h, 2, egui::TouchPhase::Start, b, None);
    h.step();
    for i in 1..=6 {
        let (a, b) = fingers(i as f32 / 6.0);
        touch(&mut h, 1, egui::TouchPhase::Move, a, None);
        touch(&mut h, 2, egui::TouchPhase::Move, b, None);
        h.step();
        let now = place(&h).pixels_per_page_point(1.0);
        let painted = h.state().atlas.frame_paint(id).unwrap();
        assert_eq!(painted.blank, 0, "step {i}");
        assert!(!painted.scales.contains(&now), "step {i}: {now}");
    }
    let zoomed = place(&h).pixels_per_page_point(1.0);
    assert!(zoomed > 1.5 * rest, "{rest} {zoomed}");
    let (a, b) = fingers(1.0);
    touch(&mut h, 2, egui::TouchPhase::End, b, None);
    h.step();
    touch(&mut h, 1, egui::TouchPhase::End, a, None);
    settle(&mut h);
    let painted = h.state().atlas.frame_paint(id).unwrap();
    assert_eq!(painted.scales, vec![zoomed]);
    assert_eq!(painted.blank, 0);
}

#[test]
fn a_pinch_on_the_paper_zooms_and_moves_the_page_and_not_the_maps() {
    let mut h = inset_pad(BOARDS[0]);
    let (before, maps_before) = (place(&h), maps(&h));
    let at = margin(&h);
    let mm = before.to_mm(at);
    pinch(&mut h, at, 100.0, 150.0, 0.0, Vec2::ZERO);
    let after = place(&h);
    let zoom = after.pts_per_mm / before.pts_per_mm;
    assert!((zoom - 1.5).abs() < 0.01, "{zoom}");
    assert!(after.to_mm(at).distance(mm) < 0.5);
    assert_eq!(maps(&h), maps_before);
    // The middle of the fingers moves the page.
    pinch(&mut h, at, 120.0, 120.0, 0.0, vec2(40.0, 20.0));
    let moved = place(&h).rect.min - after.rect.min;
    assert!((moved - vec2(40.0, 20.0)).length() < 1.0, "{moved:?}");
    assert_eq!(maps(&h), maps_before);
}

#[test]
fn a_drag_on_the_paper_moves_the_page() {
    let mut h = inset_pad(BOARDS[0]);
    let maps_before = maps(&h);
    for tool in ["Move", "Frame tool"] {
        tap(&mut h, tool);
        for input in INPUTS {
            let before = place(&h);
            // With the Frame tool, a drag on the paper draws a frame, and a
            // drag off the paper moves the page.
            let from = match tool {
                "Move" => margin(&h),
                _ => place(&h).rect.left_center() - vec2(20.0, 0.0),
            };
            drag(&mut h, from, from + vec2(60.0, 30.0), input);
            let moved = place(&h).rect.min - before.rect.min;
            assert!(
                (moved - vec2(60.0, 30.0)).length() < 1.0,
                "{tool} {input:?}: {moved:?}"
            );
            assert_eq!(place(&h).pts_per_mm, before.pts_per_mm);
        }
    }
    // A drag on a frame that is not selected also moves the page with the
    // Move tool.
    tap(&mut h, "Move");
    let before = place(&h);
    let from = middle(&h, 0) - vec2(60.0, 0.0);
    drag(&mut h, from, from + vec2(-40.0, 20.0), Input::Finger);
    let moved = place(&h).rect.min - before.rect.min;
    assert!((moved - vec2(-40.0, 20.0)).length() < 1.0, "{moved:?}");
    assert_eq!(maps(&h), maps_before);
}

#[test]
fn with_the_frame_tool_a_pinch_and_the_wheel_in_the_selected_frame_zoom_the_page() {
    let mut h = inset_pad(BOARDS[0]);
    assert_eq!(h.state().atlas.tool, AtlasTool::Frame);
    let (before, maps_before) = (place(&h), maps(&h));
    let scale = frame(&h, 1).scale;
    let at = middle(&h, 1);
    pinch(&mut h, at, 40.0, 60.0, 0.0, Vec2::ZERO);
    let zoom = place(&h).pts_per_mm / before.pts_per_mm;
    assert!((zoom - 1.5).abs() < 0.01, "{zoom}");
    let zoomed = place(&h);
    let at = middle(&h, 1);
    h.event(egui::Event::PointerMoved(at));
    h.step();
    h.event(egui::Event::MouseWheel {
        unit: egui::MouseWheelUnit::Point,
        delta: vec2(0.0, 200.0),
        phase: egui::TouchPhase::Move,
        modifiers: Modifiers::NONE,
    });
    h.run_steps(10);
    assert!(place(&h).pts_per_mm > zoomed.pts_per_mm * 1.05);
    assert_eq!(frame(&h, 1).scale, scale);
    assert_eq!(maps(&h), maps_before);
}

#[test]
fn with_the_move_tool_a_pinch_in_the_selected_frame_changes_only_that_frame() {
    let mut h = inset_pad(BOARDS[0]);
    tap(&mut h, "Move");
    let (before, maps_before) = (place(&h), maps(&h));
    let scale = frame(&h, 1).scale;
    let at = middle(&h, 1);
    pinch(&mut h, at, 40.0, 60.0, 0.0, Vec2::ZERO);
    assert_eq!(place(&h), before);
    assert!((scale / frame(&h, 1).scale - 1.5).abs() < 0.01);
    assert_eq!(maps(&h)[0], maps_before[0]);
}

#[test]
fn a_pinch_in_a_frame_that_is_not_selected_zooms_the_page() {
    let mut h = inset_pad(BOARDS[0]);
    let (before, maps_before) = (place(&h), maps(&h));
    let at = middle(&h, 0) - vec2(60.0, 0.0);
    pinch(&mut h, at, 100.0, 150.0, 0.0, Vec2::ZERO);
    let zoom = place(&h).pts_per_mm / before.pts_per_mm;
    assert!((zoom - 1.5).abs() < 0.01, "{zoom}");
    assert_eq!(maps(&h), maps_before);
}

#[test]
fn a_double_tap_off_the_page_fits_the_page_again() {
    let mut h = inset_pad(BOARDS[0]);
    let fit = place(&h);
    let at = margin(&h);
    pinch(&mut h, at, 150.0, 100.0, 0.0, vec2(30.0, 0.0));
    assert_ne!(place(&h), fit);
    let off = pos2(place(&h).rect.center().x, place(&h).rect.bottom() + 30.0);
    double_tap(&mut h, off, Input::Finger);
    assert_eq!(h.state().atlas.selection, AtlasSelection::None);
    assert!((place(&h).pts_per_mm - fit.pts_per_mm).abs() < 1e-9);
    assert!(place(&h).rect.min.distance(fit.rect.min) < 0.01);
    // A page that opens also fits.
    let s = h.state_mut();
    s.atlas.view.zoom = 3.0;
    vale_app::ui::atlas::add_page(s);
    h.run_steps(2);
    assert_eq!(h.state().atlas.view.zoom, 1.0);
}

#[test]
fn a_double_tap_and_drag_zooms_the_page_where_a_drag_pans_it() {
    use egui::TouchPhase::{End, Move, Start};
    let double_tap_and_drag = |h: &mut Pad, at: Pos2| {
        touch(h, 1, Start, at, None);
        h.step();
        touch(h, 1, End, at, None);
        h.step();
        touch(h, 1, Start, at, None);
        h.step();
        // A drag down zooms in.
        for i in 1..=10 {
            touch(h, 1, Move, at + vec2(0.0, 10.0 * i as f32), None);
            h.step();
        }
        touch(h, 1, End, at + vec2(0.0, 100.0), None);
        h.run_steps(3);
    };
    let mut h = inset_pad(BOARDS[0]);
    let at = margin(&h);
    // On the paper, the drag of the Frame tool draws a frame.
    assert_eq!(h.state().atlas.tool, AtlasTool::Frame);
    double_tap_and_drag(&mut h, at);
    assert_eq!(h.state().atlas.view.zoom, 1.0);
    h.state_mut().atlas.tool = AtlasTool::Pan;
    h.run_steps(3);
    let before = place(&h).rect;
    double_tap_and_drag(&mut h, at);
    assert!((h.state().atlas.view.zoom - 2.0).abs() < 1e-6);
    // The page does not pan, so the place of the taps stays.
    let min = at + (before.min - at) * 2.0;
    // The page is at whole points.
    assert!(
        (place(&h).rect.min - min).abs().max_elem() <= 0.5,
        "{:?}",
        place(&h).rect
    );
}

#[test]
fn a_double_tap_of_two_fingers_zooms_the_page_out() {
    use egui::TouchPhase::{End, Start};
    let mut h = inset_pad(BOARDS[0]);
    let c = margin(&h);
    let (a, b) = (c, c + vec2(40.0, 0.0));
    for _ in 0..2 {
        touch(&mut h, 1, Start, a, None);
        touch(&mut h, 2, Start, b, None);
        h.step();
        touch(&mut h, 2, End, b, None);
        touch(&mut h, 1, End, a, None);
        h.step();
    }
    h.run_steps(3);
    assert!((h.state().atlas.view.zoom - 0.5).abs() < 1e-6);
}

#[test]
fn at_a_page_zoom_of_20_the_texture_of_a_frame_is_no_larger_than_the_canvas() {
    let mut h = inset_pad(BOARDS[0]);
    h.state_mut().atlas.view.zoom = 20.0;
    h.run_steps(3);
    let (w, hh) = h.state().canvas_size;
    let main = frame(&h, 0).id;
    let size = h.state().atlas.image_size(main).unwrap();
    assert!(size[0] as f64 <= w && size[1] as f64 <= hh, "{size:?}");
    for f in open_page(&h).frames {
        if let Some(size) = h.state().atlas.image_size(f.id) {
            assert!(size[0] as f64 <= w && size[1] as f64 <= hh, "{size:?}");
        }
    }
    // The handles keep their size.
    for (handle, rect) in &h.state().atlas.handles {
        assert!(
            (rect.size() - vec2(44.0, 44.0)).length() < 0.01,
            "{handle:?}"
        );
    }
}

#[test]
fn a_hand_set_interval_stays_through_a_zoom() {
    let mut h = feature_pad(BOARDS[0], GRATICULE);
    assert_eq!(frame(&h, 1).graticule.interval, None);
    scroll_to(&mut h, &field(INTERVAL));
    step(&mut h, INTERVAL, false);
    let set = frame(&h, 1).graticule.interval;
    assert!(set.is_some());
    assert!(control(&h, AUTO_INTERVAL).is_some());

    tap(&mut h, "Move");
    let scale = frame(&h, 1).scale;
    let at = middle(&h, 1);
    pinch(&mut h, at, 40.0, 80.0, 0.0, Vec2::ZERO);
    assert!(frame(&h, 1).scale < scale / 1.5);
    assert_eq!(frame(&h, 1).graticule.interval, set);

    // The switch puts the interval back on the scale of the frame.
    scroll_to(&mut h, AUTO_INTERVAL);
    tap(&mut h, AUTO_INTERVAL);
    assert_eq!(frame(&h, 1).graticule.interval, None);
    tap(&mut h, AUTO_INTERVAL);
    let id = frame(&h, 1).id;
    let (_, auto) = vale_app::ui::atlas::graticule_intervals(h.state_mut(), id).unwrap();
    assert_eq!(frame(&h, 1).graticule.interval, Some(auto));
}

#[test]
fn the_screen_draws_the_line_widths_of_the_page_at_each_zoom() {
    let mut h = inset_pad(BOARDS[0]);
    let id = frame(&h, 0).id;
    let frame = h.state_mut().doc.project.atlas.frame_mut(id).unwrap();
    frame.neatline.width = 2.5;
    frame.graticule.on = true;
    frame.graticule.width = 0.7;
    let (neatline, graticule) = (frame.neatline.clone(), frame.graticule.clone());
    let mut ground = None;
    for zoom in [1.0, 3.0, 0.5] {
        h.state_mut().atlas.view.zoom = zoom;
        h.state_mut().atlas.selection = AtlasSelection::Frame(id);
        h.run_steps(3);
        // The list is in points of paper, so the widths are the ones of the
        // export at every zoom.
        let composed = h.state().composed.as_ref().unwrap();
        // One point is the same ground distance at every zoom.
        let km = *ground.get_or_insert(composed.km_per_point);
        assert!(
            (composed.km_per_point / km - 1.0).abs() < 1e-9,
            "zoom {zoom}"
        );
        let list = &composed.list;
        let wide = |c: [u8; 4], w: f64| {
            let c = vale_render::Color::rgba(c[0], c[1], c[2], c[3]);
            (list.items.iter()).any(
                |i| matches!(i, Item::Stroke { color, width, .. } if *color == c && *width == w),
            )
        };
        assert!(wide(neatline.color, neatline.width), "neatline at {zoom}");
        assert!(
            wide(graticule.color, graticule.width),
            "graticule at {zoom}"
        );
    }
}

#[test]
fn a_page_point_grows_and_shrinks_with_the_zoom_of_the_page() {
    use vale_app::ui::atlas::{PagePlace, PageView};
    let place = PagePlace {
        rect: Rect::from_min_size(Pos2::ZERO, vec2(100.0, 100.0)),
        pts_per_mm: vale_app::atlas::PT_PER_MM,
    };
    assert_eq!(place.pixels_per_page_point(2.0), 2.0);
    let zoomed = place.viewed(PageView {
        zoom: 3.0,
        offset: Vec2::ZERO,
    });
    assert_eq!(zoomed.pixels_per_page_point(2.0), 6.0);
}

/// A frame of 500 by 500 pixels on the middle of face 0, at about one
/// texel of `striped::FACE` in each pixel. The raster layer has the look
/// of its record.
fn zoomed_draw(id: u32, raster: &vale_store::Raster) -> vale_app::globe::FrameDraw {
    use vale_app::globe::flat::{DEFAULT_SPEC, FlatMesh};
    let projection = vale_sphere::Projection::new(DEFAULT_SPEC, 1.0).unwrap();
    vale_app::globe::FrameDraw {
        id,
        place: vale_app::globe::FramePlace {
            center: [250.0; 2],
            map_center: [0.0; 2],
            units_to_pixels: 20000.0,
            rotation: 0.0,
            points_per_radian: 20000.0,
            pixels_per_page_point: 1.0,
        },
        rect: [0, 0, 500, 500],
        mesh: std::sync::Arc::new(FlatMesh::new(&projection)),
        mask: None,
        layers: vec![vale_app::globe::FrameItem::Raster(
            raster.id,
            vale_app::globe::RasterLook {
                look: vale_app::globe::Look {
                    opacity: raster.opacity,
                    blend: raster.blend,
                    display: raster.display,
                },
                lines: raster.lines,
                smoothing: raster.smoothing,
                hillshade: raster.hillshade,
                bands: None,
            },
        )],
        mask_looks: Vec::new(),
    }
}

#[test]
fn a_zoomed_frame_loads_the_tiles_of_a_layer_from_the_project_file() {
    let dir = tempfile::tempdir().unwrap();
    let (mut state, height, _) = striped::project(&dir.path().join("world.gpkg"), 4.0e5);
    // A thread reads the tiles.
    state.headless = false;
    state.sync_globe();
    let draw = zoomed_draw(1, state.doc.project.raster(height).unwrap());
    state.want_frames(vec![draw.clone()]);
    let globe = &state.globe;
    assert!(globe.raster_map(height).is_none(), "in the main memory");
    assert_eq!(globe.frame_detail_level(1, height), Some(0));
    let tiles = globe.frame_detail_tiles(1, height);
    assert!(!tiles.is_empty() && tiles.len() <= 16, "{tiles:?}");
    assert!(!globe.frame_details_ready(1) && globe.details_loading());

    let start = Instant::now();
    while !state.globe.frame_details_ready(1) {
        assert!(start.elapsed().as_secs() < 60, "the tiles did not load");
        std::thread::sleep(std::time::Duration::from_millis(1));
        state.pump_details(false);
        state.want_frames(vec![draw.clone()]);
    }
    assert!(state.globe.frame_ready(&draw));
    assert!(!state.globe.details_loading());
    assert!(state.status.is_empty(), "{}", state.status);
}

#[test]
fn the_handles_of_a_frame_are_44_points_apart_at_each_zoom_of_the_page() {
    let mut h = iphone_pad();
    add_frame(&mut h);
    add_frame(&mut h);
    h.state_mut().atlas.snap = false;
    // The sheet shows its title row only, so the page is free.
    h.state_mut().pad.sheet.offset = 10_000.0;
    let smallest = vale_app::ui::atlas::PAGE_ZOOM.0;
    for zoom in [smallest, 0.5, 1.0, 2.0, 8.0] {
        h.state_mut().atlas.view.zoom = zoom;
        h.state_mut().atlas.view.offset = Vec2::ZERO;
        h.run_steps(2);
        let handles = h.state().atlas.handles.clone();
        assert!(handles.len() >= 4, "{zoom}: {}", handles.len());
        for (i, (a, ra)) in handles.iter().enumerate() {
            for (b, rb) in &handles[i + 1..] {
                let d = ra.center().distance(rb.center());
                assert!(d >= 44.0 - 1e-3, "{zoom}: {a:?} {b:?} {d}");
            }
        }
    }

    // At the smallest zoom, a drag of a corner moves the corner by the drag,
    // and not to the place of its handle.
    h.state_mut().atlas.view.zoom = smallest;
    h.run_steps(2);
    let before = shape_bbox(&frame(&h, 1).shape);
    let at = handle(&h, Handle::Resize(4));
    let d = vec2(30.0, 20.0);
    drag(&mut h, at, at + d, Input::Finger);
    let after = shape_bbox(&frame(&h, 1).shape);
    let mm = f64::from(d.x) / place(&h).pts_per_mm;
    assert!(
        (after.x1 - before.x1 - mm).abs() < 0.5,
        "{before:?} {after:?}"
    );
    assert_eq!((after.x0, after.y0), (before.x0, before.y0));
}

#[test]
fn a_double_tap_in_a_frame_enters_it_and_selects_the_feature_under_it() {
    for input in [Input::Finger, Input::Pen, Input::Mouse] {
        let (mut h, at, _) = towns_pad_outside(BOARDS[0]);
        let inset = frame(&h, 1).id;
        tap_with(&mut h, at, input);
        assert_eq!(h.state().atlas.entered, None, "{input:?}");
        assert!(h.state().feature_selection.is_empty(), "{input:?}");
        let (mut h, at, town) = towns_pad_outside(BOARDS[0]);
        double_tap(&mut h, at, input);
        assert_eq!(h.state().atlas.entered, Some(inset), "{input:?}");
        assert_eq!(h.state().feature_selection, vec![town], "{input:?}");
    }
}
