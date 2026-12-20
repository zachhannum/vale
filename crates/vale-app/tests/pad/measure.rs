//! The measure tool.

use crate::*;

#[test]
fn the_place_shows_while_the_measure_tool_has_a_result() {
    let mut h = pad(BOARDS[0]);
    h.state_mut().globe.tool = Tool::Measure;
    h.run_steps(2);
    assert_eq!(h.state().pad.place_rect, None);
    let measure = &mut h.state_mut().measure;
    measure.add([0.0, 0.0], true);
    measure.add([10.0, 0.0], true);
    h.run_steps(2);
    assert!(h.state().measure_readout().is_some());
    assert!(h.state().pad.place_rect.is_some());
}

#[test]
fn the_measure_cell_of_the_tool_strip_opens_the_tool_with_any_layer_on_each_screen() {
    use vale_store::GeometryKind;
    for (size, safe) in measure_screens() {
        let mut h = safe_pad(size, safe);
        let height = h.state().doc.project.rasters()[0].id;
        let mut layers = vec![None, Some(LayerRef::Raster(height))];
        for kind in [
            GeometryKind::Line,
            GeometryKind::Point,
            GeometryKind::Polygon,
        ] {
            let id = h.state_mut().doc.add_layer(kind);
            layers.push(Some(LayerRef::Vector(id)));
        }
        for layer in layers {
            let what = format!("{size:?} with {layer:?}");
            h.state_mut().select(layer);
            h.run_steps(2);
            assert!(!h.state().globe.measuring(), "{what}");
            scroll_strip_to(&mut h, MEASURE);
            let strip = h.state().pad.rects.unwrap().tools;
            let cell = control(&h, MEASURE).unwrap_or_else(|| panic!("{what}"));
            assert!(strip.contains_rect(cell), "{what}");
            assert!(cell.width() >= 44.0 && cell.height() >= 44.0, "{what}");
            // The cell comes after Move.
            if let Some(pan) = control(&h, "Pan") {
                let row = h.state().pad.rects.unwrap().row;
                let after = if row {
                    pan.right() <= cell.left()
                } else {
                    pan.bottom() <= cell.top()
                };
                assert!(after, "{what}");
            }
            assert!(!disabled(&h, MEASURE), "{what}");
            quick_tap(&mut h, MEASURE);
            assert!(h.state().globe.measuring(), "{what}");
            assert_eq!(toggled(&h, MEASURE), Some(true), "{what}");
            // No other cell of the tool strip is active.
            for name in ["Pan", SCULPT, TERRAIN, VECTOR] {
                assert_ne!(toggled(&h, name), Some(true), "{what}: {name}");
            }
            // A disabled cell is not in the list of the controls, so the
            // path gets three points.
            let center = pos2(size.0 / 2.0, size.1 / 2.0);
            for offset in [vec2(-50.0, -40.0), vec2(50.0, -40.0), vec2(0.0, 50.0)] {
                finger_tap(&mut h, center + offset);
            }
            assert_eq!(h.state().measure.points.len(), 3, "{what}");
            scroll_column_to_end(&mut h);
            let card = context_card(&h);
            for name in [SNAP, CLEAR_PATH] {
                let rect = control(&h, name).unwrap_or_else(|| panic!("{what}: {name}"));
                assert!(card.contains_rect(rect), "{what}");
            }
            for name in ["Close path", "Remove point"] {
                assert!(control(&h, name).is_none(), "{what}: {name}");
            }
            check_controls(&h, &format!("{what} with Measure"));
            check_safe(&h, size, safe, &what);
            let screen = Rect::from_min_size(Pos2::ZERO, size.into());
            for card in cards(&h) {
                assert!(screen.contains_rect(card), "{what}: {card:?}");
            }
            // Move leaves the tool and clears the path.
            scroll_strip_to(&mut h, "Pan");
            quick_tap(&mut h, "Pan");
            assert!(!h.state().globe.measuring(), "{what}");
            assert_eq!(h.state().globe.tool, Tool::Pan, "{what}");
            assert!(h.state().measure.is_empty(), "{what}");
        }
    }
}

#[test]
fn the_cells_of_the_measure_card_act_on_the_path() {
    let screens = [
        (BOARDS[0], [0.0; 4]),
        ((393.0, 852.0), [59.0, 0.0, 34.0, 0.0]),
        ((852.0, 393.0), [0.0, 59.0, 21.0, 59.0]),
    ];
    for (size, safe) in screens {
        let what = format!("{size:?}");
        let mut h = safe_pad(size, safe);
        h.state_mut().select(None);
        h.run_steps(2);
        scroll_strip_to(&mut h, MEASURE);
        quick_tap(&mut h, MEASURE);
        // With no points, the readout is the readout of the place.
        let value = h.state().readout_value();
        let place = readout_text(h.state().cursor_lonlat, value.as_deref());
        assert_eq!(readout_line(h.state()), place, "{what}");
        assert!(disabled(&h, CLEAR_PATH), "{what}");
        let center = pos2(size.0 / 2.0, size.1 / 2.0);
        for offset in [vec2(-50.0, -40.0), vec2(50.0, -40.0), vec2(0.0, 50.0)] {
            finger_tap(&mut h, center + offset);
        }
        assert_eq!(h.state().measure.points.len(), 3, "{what}");
        let text = readout_line(h.state());
        assert!(text.starts_with("Length "), "{what}: {text}");
        assert_eq!(Some(text), h.state().measure_readout(), "{what}");

        // A tap on the first point closes the path.
        finger_tap(&mut h, center + vec2(-50.0, -40.0));
        assert!(h.state().measure.closed, "{what}");
        let text = readout_line(h.state());
        assert!(text.starts_with("Perimeter "), "{what}: {text}");
        // Undo reopens the path and removes a point, and redo puts them
        // back.
        tap(&mut h, "Undo");
        assert!(!h.state().measure.closed, "{what}");
        tap(&mut h, "Undo");
        assert_eq!(h.state().measure.points.len(), 2, "{what}");
        tap(&mut h, "Redo");
        tap(&mut h, "Redo");
        assert!(h.state().measure.closed, "{what}");
        assert!(disabled(&h, "Redo"), "{what}");
        scroll_strip_to(&mut h, CLEAR_PATH);
        tap(&mut h, CLEAR_PATH);
        assert!(h.state().measure.is_empty(), "{what}");
        assert!(disabled(&h, CLEAR_PATH), "{what}");
        tap(&mut h, "Undo");
        assert!(h.state().measure.closed, "{what}");

        let snap = h.state().globe.snap.on;
        scroll_strip_to(&mut h, SNAP);
        quick_tap(&mut h, SNAP);
        assert_eq!(h.state().globe.snap.on, !snap, "{what}");
        quick_tap(&mut h, SNAP);

        // A cell of the tool strip leaves the tool and clears the path.
        let height = h.state().doc.project.rasters()[0].id;
        h.state_mut().select(Some(LayerRef::Raster(height)));
        finger_tap(&mut h, center);
        assert!(!h.state().measure.is_empty(), "{what}");
        scroll_strip_to(&mut h, SCULPT);
        quick_tap(&mut h, SCULPT);
        assert!(!h.state().globe.measuring(), "{what}");
        assert!(h.state().measure.is_empty(), "{what}");
    }
}

#[test]
fn a_crossing_path_shows_the_perimeter_and_no_area_or_hint() {
    let mut h = safe_pad(BOARDS[0], [0.0; 4]);
    h.state_mut().select(None);
    h.state_mut().globe.snap.on = false;
    quick_tap(&mut h, MEASURE);
    let center = pos2(597.0, 417.0);
    let bow = [
        vec2(-60.0, -60.0),
        vec2(60.0, 60.0),
        vec2(60.0, -60.0),
        vec2(-60.0, 60.0),
    ];
    for offset in bow.into_iter().chain([bow[0]]) {
        finger_tap(&mut h, center + offset);
    }
    assert!(h.state().measure.closed);
    let text = readout_line(h.state());
    assert!(text.starts_with("Perimeter "), "{text}");
    assert!(!text.contains("Area") && !text.contains('·'), "{text}");
    assert!(h.query_by_label_contains("crosses").is_none());
}
