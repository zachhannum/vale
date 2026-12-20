//! The bands and the color stops of a raster layer.

use crate::*;

#[test]
fn each_control_is_large_and_is_outside_the_system_bands() {
    for size in BOARDS {
        let mut h = painted_pad(size);
        check_controls(&h, &format!("{size:?}"));
        for name in [
            "Layers",
            "Open Height",
            select::ATTRIBUTES,
            "Brush settings",
        ] {
            let tile = name == "Layers" || name == select::ATTRIBUTES;
            // The Brush button shows below an open sheet.
            if name == "Brush settings" {
                assert!(control(&h, name).is_some(), "{size:?}");
            }
            if tile {
                open_panel(&mut h, name);
            } else {
                tap(&mut h, name);
            }
            check_controls(&h, &format!("{size:?} after {name}"));
        }
        lower_sheet(&mut h);
        check_controls(&h, &format!("{size:?} with the sheet at its title row"));
        for group in ModeGroup::ALL {
            open_group(&mut h, group);
            let modes = h.state().pad.flyouts.rect.unwrap();
            let screen = h.state().pad.rects.unwrap().screen;
            assert!(screen.contains_rect(modes), "{size:?}: {modes:?}");
            // A list that is taller than the room scrolls to the rows past
            // its bottom.
            let shown =
                |h: &Pad, name: &str| control(h, name).is_some_and(|r| menu_of(h).contains_rect(r));
            for (name, ..) in group.modes() {
                show_section(&mut h, name);
                if !shown(&h, name) {
                    let from = modes.center();
                    drag(&mut h, from, from - vec2(0.0, modes.height()), None);
                }
                assert!(shown(&h, name), "{size:?}: {name}");
            }
            let what = format!("{size:?} with the {} modes", group.name());
            check_controls(&h, &what);
            quick_tap(&mut h, group.name());
            assert_eq!(h.state().pad.flyouts.open, None, "{size:?}");
        }
        if control(&h, "Workspace").is_some() {
            tap(&mut h, "Workspace");
            assert!(h.state().pad.menu);
            check_controls(&h, &format!("{size:?} with the menu"));
            h.state_mut().pad.menu = false;
        }
        tap(&mut h, PANELS);
        assert!(h.state().pad.panels_menu, "{size:?}");
        check_controls(&h, &format!("{size:?} with the Panels menu"));
        h.state_mut().pad.panels_menu = false;

        // The list of the layers, the menu of the new layers, and the panel
        // of a vector layer.
        let pad = &mut h.state_mut().pad;
        pad.close(Panel::Brush);
        pad.layer = None;
        pad.open(Panel::Layers);
        h.run_steps(2);
        sheet_up(&mut h);
        for name in [
            "Layer Height",
            "Layer Land",
            "Hide Rivers",
            "Open Places",
            ADD_LAYER,
        ] {
            assert!(control(&h, name).is_some(), "{size:?}: {name}");
        }
        check_controls(&h, &format!("{size:?} with the layer list"));
        tap(&mut h, ADD_LAYER);
        let menu = h.state().pad.add_rect.unwrap();
        for name in ["Lines", "Points", "Polygons"] {
            let row = control(&h, name).unwrap();
            assert!(menu.contains_rect(row), "{size:?}: {name}");
        }
        check_controls(&h, &format!("{size:?} with the menu of the new layers"));
        tap(&mut h, "Lines");
        for name in [LAYER_NAME, "Back to Layers"] {
            assert!(control(&h, name).is_some(), "{size:?}: {name}");
        }
        check_controls(&h, &format!("{size:?} with the panel of a layer"));
    }
}

#[test]
fn the_ceiling_level_is_a_slider_of_whole_meters_with_a_stop_at_sea_level() {
    const LEVEL: &str = "Brush ceiling level";
    let mut h = pad(BOARDS[1]);
    tap(&mut h, "Brush settings");
    tap(&mut h, "Brush ceiling");
    let ceiling = |h: &Pad| h.state().globe.brush.ceiling_m;
    assert_eq!(ceiling(&h), 1000.0);

    // A typed level keeps its meters.
    type_value(&mut h, LEVEL, "1237");
    assert_eq!(ceiling(&h), 1237.0);

    // A drag moves the level by whole meters, not by steps of the range.
    let at = control(&h, LEVEL).unwrap().center();
    drag(&mut h, at, at + vec2(13.0, 0.0), None);
    let moved = ceiling(&h);
    assert!(moved > 1237.0, "{moved}");
    assert_eq!(moved, moved.round());
    // The place of a level on the track, from 0 to 1. The levels near sea
    // level get more of the track, with the square of the place on each
    // side of sea level.
    let place = |m: f64| 0.5 + 0.5 * m.signum() * (m.abs() / 6000.0).sqrt();
    let length = 13.0 / (place(moved) - place(1237.0)) as f32;

    // A drag that goes a little past sea level stops at sea level.
    let to_sea = place(moved) as f32 * length - length / 2.0 + 2.0;
    drag(&mut h, at, at - vec2(to_sea, 0.0), None);
    assert_eq!(ceiling(&h), 0.0);

    // A drag from sea level does not stop at sea level until it leaves the
    // band of the stop, and a drag of 4 points goes less than 50 m.
    touch(&mut h, egui::TouchPhase::Start, at, None);
    h.step();
    for x in [-1.0, -2.0, -3.0, -4.0] {
        touch(&mut h, egui::TouchPhase::Move, at + vec2(x, 0.0), None);
        h.step();
    }
    touch(&mut h, egui::TouchPhase::End, at - vec2(4.0, 0.0), None);
    h.run_steps(3);
    let near = ceiling(&h);
    assert!(near < 0.0 && near > -50.0, "{near}");

    // The level goes to the ends of the range of the layer.
    slide_to_end(&mut h, LEVEL, true);
    assert_eq!(ceiling(&h), 6000.0);
    slide_to_end(&mut h, LEVEL, false);
    assert_eq!(ceiling(&h), -6000.0);
}

/// The iPad test of the undo log: paint, stop the app with no exit call,
/// start it, and undo.
#[test]
#[ignore = "gpu"]
fn the_undo_button_works_after_the_app_stops_and_starts() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut h = file_pad(&path);
    assert!(control(&h, "Undo").is_none());
    let c = h.state().globe.rect.center();
    let mut levels = [middle_level(&h); 3];
    for i in 1..3 {
        drag(&mut h, c - vec2(40.0, 0.0), c + vec2(40.0, 0.0), Some(0.5));
        settle_and_save(&mut h);
        levels[i] = middle_level(&h);
        assert!(levels[i] > levels[i - 1], "{levels:?}");
    }
    // The file has the steps, and the heightmap has none in memory.
    assert!(!h.state().globe.can_undo() && h.state().can_undo());
    drop(h);

    let mut h = file_pad(&path);
    assert_eq!(middle_level(&h), levels[2]);
    assert!(control(&h, "Redo").is_none());
    // Each stroke is one step.
    for level in levels[..2].iter().rev() {
        tap(&mut h, "Undo");
        settle_and_save(&mut h);
        assert_eq!(middle_level(&h), *level, "undo");
    }
    assert!(control(&h, "Undo").is_none());
    tap(&mut h, "Redo");
    settle_and_save(&mut h);
    assert_eq!(middle_level(&h), levels[1]);
    drop(h);

    let mut h = file_pad(&path);
    assert_eq!(middle_level(&h), levels[1]);
    tap(&mut h, "Redo");
    settle_and_save(&mut h);
    assert_eq!(middle_level(&h), levels[2]);
    assert!(control(&h, "Redo").is_none());
}

#[test]
fn the_style_section_has_a_strip_of_the_color_stops_and_no_rows_of_them() {
    use vale_app::ui::pad::raster::{COLOR_RAMPS, COLOR_STOPS, RESET_STOPS};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        open_height(&mut h);
        scroll_to_row(&mut h, COLOR_STOPS);
        check_controls(&h, &format!("{what} at the strip of the color stops"));
        // The one control of the name is the strip, with no drag area.
        assert_eq!(h.query_all_by_label(COLOR_STOPS).count(), 1, "{what}");
        let strip = control(&h, COLOR_STOPS).unwrap_or_else(|| panic!("{what}: no strip"));
        assert!(strip.height() < 2.0 * PANEL_ROW, "{what}: {strip:?}");
        assert!(h.query_by_label(&band_row(0)).is_none(), "{what}");
        for name in [RESET_STOPS, COLOR_RAMPS] {
            assert!(h.query_by_label(name).is_none(), "{what}: {name}");
        }
    }
}

#[test]
fn the_strip_of_the_globe_shows_all_bands() {
    use vale_app::ui::pad::raster::COLOR_STOPS;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    scroll_to_row(&mut h, COLOR_STOPS);
    let bands = h.state_mut().globe.bands_mut(height).unwrap().clone();
    let unit = h.state().doc.project.raster(height).unwrap().unit.clone();
    let span = bands.max() - bands.min();
    let texts = painted_texts(&h);
    for v in [bands.min(), bands.max()] {
        let text = vale_app::world::value_text(v, span, &unit);
        assert!(texts.iter().any(|(t, _)| *t == text), "{text}: {texts:?}");
    }
}

#[test]
fn each_band_has_a_row_of_touch_size_highest_first_and_the_cells_touch() {
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    add_stops(&mut h, 21);
    open_stops(&mut h);
    check_controls(&h, "on the page of 20 bands");
    assert!(h.query_by_label(&band_row(20)).is_none());
    assert!(
        (h.query_by_label(vale_app::ui::gradient::GRADIENT)).is_none(),
        "the page has no bar"
    );
    let rows: Vec<Rect> = (0..20).map(|i| band_rect(&h, i)).collect();
    for (index, row) in rows.iter().enumerate() {
        assert!(row.height() >= 44.0, "{index}: {row:?}");
    }
    // The highest band is at the top, and the rows touch.
    for (index, pair) in rows.iter().zip(&rows[1..]).enumerate() {
        assert!(
            (pair.1.bottom() - pair.0.top()).abs() < 0.5,
            "{index}: {pair:?}"
        );
    }
    // The color cell of each row fills the height of the row, so the cells
    // touch.
    let card = panel(&h, Panel::Layers).unwrap();
    let bands = h.state().globe.map.bands.clone();
    let shapes = painted_shapes(&h);
    let near = |a: f32, b: f32| (a - b).abs() < 0.5;
    let mut seen = 0;
    for (index, row) in rows.iter().enumerate() {
        if !card.contains_rect(*row) {
            continue;
        }
        seen += 1;
        let color = color32(bands.colors()[index]);
        let cell = shapes.iter().any(|shape| match shape {
            egui::Shape::Rect(r) => {
                r.fill == color
                    && near(r.rect.left(), row.left())
                    && near(r.rect.top(), row.top())
                    && near(r.rect.bottom(), row.bottom())
                    && r.rect.width() >= 24.0
            }
            _ => false,
        });
        assert!(cell, "{index}: no cell in {row:?}");
    }
    assert!(seen >= 5, "{seen}");
    // No leader lines join the rows to a bar.
    let leaders = painted_lines(&h).iter().filter(|l| l.len() == 4).count();
    assert_eq!(leaders, 0);
}

/// The lines that the last frame painted, as lists of points.
fn painted_lines(h: &Pad) -> Vec<Vec<Pos2>> {
    fn visit(shape: &egui::Shape, lines: &mut Vec<Vec<Pos2>>) {
        match shape {
            egui::Shape::Path(path) => lines.push(path.points.clone()),
            egui::Shape::Vec(shapes) => shapes.iter().for_each(|s| visit(s, lines)),
            _ => {}
        }
    }
    let mut lines = Vec::new();
    for clipped in &h.output().shapes {
        visit(&clipped.shape, &mut lines);
    }
    lines
}

#[test]
fn each_stop_value_is_on_its_seam_with_its_line_weight_and_sea_level() {
    use vale_terrain::StopLine;
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    let line = StopLine {
        on: true,
        weight: 3.0,
        color: [250, 10, 10],
        ..StopLine::default()
    };
    let bands = &mut h.state_mut().globe.map.bands;
    let sea = bands.sea().unwrap();
    let lined = sea + 2;
    assert!(bands.set_line(lined, line));
    open_stops(&mut h);
    show_stop(&mut h, sea + 1);
    let bands = h.state().globe.map.bands.clone();
    let stops = bands.stops();
    // The ends of the range have no value in the list.
    assert!(h.query_by_label(&stop_name(0)).is_none());
    assert!(h.query_by_label(&stop_name(stops.len() - 1)).is_none());
    let card = panel(&h, Panel::Layers).unwrap();
    let texts = painted_texts(&h);
    let shapes = painted_shapes(&h);
    let span = bands.max() - bands.min();
    let on_line = |r: &Rect, y: f32| (r.center().y - y).abs() < 2.0;
    let mut seen = 0;
    for (index, stop) in stops.iter().enumerate().take(stops.len() - 1).skip(1) {
        let y = band_rect(&h, index).bottom();
        assert!((band_rect(&h, index - 1).top() - y).abs() < 0.5, "{index}");
        let at = seam(&h, index);
        assert!((at.y - y).abs() < 0.5, "{index}: {at:?} {y}");
        if !(card.top() + 20.0 < y && y < card.bottom() - 20.0) {
            continue;
        }
        seen += 1;
        let value = vale_app::world::value_text(stop.value, span, "m");
        let shown = texts.iter().any(|(t, r)| *t == value && on_line(r, y));
        assert!(shown, "{index}: no {value} at {y}");
        let sea_text = texts.iter().any(|(t, r)| t == "Sea level" && on_line(r, y));
        assert_eq!(sea_text, index == sea, "{index}");
        let weight = texts.iter().any(|(t, r)| t == "3 pt" && on_line(r, y));
        assert_eq!(weight, index == lined, "{index}");
        // A stop with a line has a line across the color cells.
        let across = shapes.iter().any(|shape| match shape {
            egui::Shape::LineSegment { points, stroke } => {
                stroke.color == color32(line.color)
                    && stroke.width == 3.0
                    && (points[0].y - y).abs() < 0.5
                    && points[0].x <= band_rect(&h, index).left() + 0.5
            }
            _ => false,
        });
        assert_eq!(across, index == lined, "{index}");
    }
    assert!(seen >= 4, "{seen}");
}

/// Sets the northern half of the height layer to 2500 m and the southern
/// half to -3000 m.
fn halves(h: &mut Pad) {
    let map = &mut h.state_mut().globe.map;
    let n = map.face_size();
    let (north, south) = (
        Elevation::default().level(2500.0),
        Elevation::default().level(-3000.0),
    );
    for face in 0..6 {
        for (x, y) in (0..n).flat_map(|y| (0..n).map(move |x| (x, y))) {
            let d = map.texel_dir(face, x, y);
            map.set(face, x, y, if d[2] > 0.0 { north } else { south });
        }
    }
    h.run_steps(2);
}

/// The band of a value.
fn band_of(h: &Pad, value: f64) -> usize {
    let stops = h.state().globe.map.bands.stops().to_vec();
    stops.partition_point(|s| s.value <= value) - 1
}

#[test]
fn the_stops_page_of_the_globe_has_no_frame_switch() {
    use vale_app::ui::pad::stops::{ALL_BANDS, BANDS_ABOVE, BANDS_BELOW, IN_FRAME};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    for name in [IN_FRAME, ALL_BANDS, BANDS_ABOVE, BANDS_BELOW] {
        assert!(h.query_by_label(name).is_none(), "{name}");
    }
    let count = h.state().globe.map.bands.colors().len();
    for i in 0..count {
        assert!(h.query_by_label(&band_row(i)).is_some(), "{i}");
    }
}

#[test]
fn a_row_shows_its_band_name_and_its_share_of_the_area() {
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    halves(&mut h);
    let (high, low) = (band_of(&h, 2500.0), band_of(&h, -3000.0));
    assert!(h.state_mut().globe.map.bands.set_name(high, "Alpine"));
    open_stops(&mut h);
    let count = h.state().globe.map.bands.colors().len();
    for index in [high, low, high - 1] {
        show_stop(&mut h, index);
        let row = band_rect(&h, index);
        let texts = painted_texts(&h);
        let in_row =
            |text: &str| (texts.iter()).any(|(t, r)| t == text && row.contains(r.center()));
        let share = if index == high || index == low {
            "50%"
        } else {
            "0%"
        };
        assert!(in_row(share), "{index}: no {share} in {texts:?}");
        assert_eq!(in_row("Alpine"), index == high, "{index}");
    }
    assert!(count > 3);
}

#[test]
fn the_histogram_shows_the_area_in_band_colors_and_dims_other_bands() {
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    halves(&mut h);
    open_stops(&mut h);
    let (high, low) = (band_of(&h, 2500.0), band_of(&h, -3000.0));
    let colors = h.state().globe.map.bands.colors().to_vec();
    let histogram = h.get_by_label(HISTOGRAM).rect();
    let columns = |h: &Pad| -> Vec<egui::Color32> {
        let shapes = painted_shapes(h);
        (shapes.iter())
            .filter_map(|shape| match shape {
                egui::Shape::Rect(r) if histogram.contains_rect(r.rect.shrink(0.2)) => Some(r.fill),
                _ => None,
            })
            .collect()
    };
    let shown = columns(&h);
    for band in [high, low] {
        assert!(shown.contains(&color32(colors[band])), "{band}: {shown:?}");
    }
    // The other bands have no area, so they have no columns.
    let other = color32(colors[high - 1]);
    assert!(colors[high - 1] == colors[high] || !shown.contains(&other));

    // While a band is selected, the other bands are dim.
    show_stop(&mut h, high);
    tap_handle(&mut h, high);
    assert_eq!(h.state().globe.preview.selected, Some((height, high)));
    scroll_to_y(&mut h, |h| h.get_by_label(HISTOGRAM).rect().center().y);
    let histogram = h.get_by_label(HISTOGRAM).rect();
    let dim = color32(colors[low]).gamma_multiply(0.25);
    let shown = columns(&h);
    assert!(shown.contains(&color32(colors[high])), "{shown:?}");
    assert!(shown.contains(&dim), "{shown:?}");
    assert!(!shown.contains(&color32(colors[low])), "{shown:?}");

    // A tap and a drag on the histogram do not change the layer.
    let bands = h.state().globe.map.bands.clone();
    finger_tap(&mut h, histogram.center());
    let from = histogram.center();
    drag(&mut h, from, from + vec2(60.0, 0.0), None);
    assert_eq!(h.state().globe.map.bands, bands);
    assert_eq!(h.state().globe.preview.selected, Some((height, high)));
}

#[test]
fn a_vertical_drag_on_a_stop_value_moves_it_between_its_neighbours() {
    use vale_app::ui::pad::raster::REMOVE_STOP;
    use vale_terrain::MIN_BAND;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let stops = |h: &Pad| h.state().globe.map.bands.stops().to_vec();
    let before = stops(&h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 2;
    let (low, high) = (before[index - 1].value, before[index + 1].value);
    show_stop(&mut h, index);
    // The band above the stop is selected, and its card is open.
    tap_handle(&mut h, index);
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    assert!(h.state().pad.style.card.is_some());

    // A drag up moves the stop up. The card hides during the drag, and the
    // selection stays.
    let row = band_rect(&h, index);
    let from = seam(&h, index);
    let to = from - vec2(0.0, 30.0);
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=6 {
        touch(
            &mut h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 6.0),
            None,
        );
        h.step();
    }
    let moved = stops(&h)[index].value;
    assert!(moved > before[index].value, "{moved}");
    assert!(moved < high, "{moved}");
    assert_eq!(h.state().pad.style.card, None);
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    assert!(h.state().pad.style.card.is_some());
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    // The page does not scroll, and the stop keeps its row.
    assert_eq!(band_rect(&h, index), row);

    // A long drag stops next to the stop above, and a long drag down next
    // to the stop below.
    let from = seam(&h, index);
    drag(&mut h, from, from - vec2(0.0, 300.0), None);
    assert_eq!(stops(&h)[index].value, high - MIN_BAND);
    let from = seam(&h, index);
    drag(&mut h, from, from + vec2(0.0, 300.0), None);
    assert_eq!(stops(&h)[index].value, low + MIN_BAND);
    assert_eq!(stops(&h).len(), before.len());

    // The button of the card removes the stop.
    tap(&mut h, REMOVE_STOP);
    assert_eq!(stops(&h).len(), before.len() - 1);
    assert_eq!(h.state().globe.preview.selected, None);

    // The sea stop does not move.
    let before = stops(&h);
    show_stop(&mut h, sea);
    let from = seam(&h, sea);
    drag(&mut h, from, from - vec2(0.0, 30.0), None);
    assert_eq!(stops(&h), before);
}

/// A touch that moves through `path` in steps, and does not end.
fn hold_through(h: &mut Pad, path: &[Pos2]) {
    touch(h, egui::TouchPhase::Start, path[0], None);
    h.step();
    for pair in path.windows(2) {
        for i in 1..=6 {
            let pos = pair[0].lerp(pair[1], i as f32 / 6.0);
            touch(h, egui::TouchPhase::Move, pos, None);
            h.step();
        }
    }
}

#[test]
fn a_vertical_drag_on_a_color_cell_moves_the_stop_below_it() {
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let stops = |h: &Pad| h.state().globe.map.bands.stops().to_vec();
    let before = stops(&h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 2;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    assert!(h.state().pad.style.card.is_some());
    // A drag up on the cell of the band moves the stop at its lower edge
    // up, and the card hides during the drag.
    let row = band_rect(&h, index);
    let from = cell(&h, index);
    let to = from - vec2(0.0, 20.0);
    hold_through(&mut h, &[from, to]);
    let moved = stops(&h);
    assert!(moved[index].value > before[index].value, "{moved:?}");
    assert!(moved[index].value < before[index + 1].value, "{moved:?}");
    for i in (0..before.len()).filter(|&i| i != index) {
        assert_eq!(moved[i], before[i], "{i}");
    }
    assert_eq!(h.state().pad.style.card, None);
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    assert!(h.state().pad.style.card.is_some());
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    assert_eq!(band_rect(&h, index), row);
    // A tap on the cell clears the selection, and a second tap selects the
    // band again.
    let at = cell(&h, index);
    finger_tap(&mut h, at);
    assert_eq!(h.state().globe.preview.selected, None);
    finger_tap(&mut h, at);
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
}

#[test]
fn a_drag_on_the_cell_of_the_lowest_band_or_above_sea_level_scrolls_the_page() {
    let mut h = long_stops(BOARDS[2]);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, 0);
    let from = cell(&h, 0);
    // The rows below the lowest band fit in the sheet beside the rail, so
    // the page scrolls down.
    check_scrolls(&mut h, "the lowest band", from, 30.0);
    show_stop(&mut h, sea);
    let from = cell(&h, sea);
    check_scrolls(&mut h, "the band above sea level", from, 30.0);
}

#[test]
fn a_stop_drag_slows_when_the_finger_moves_sideways() {
    use vale_app::ui::elevation::bar_fraction;
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let bands = h.state().globe.map.bands.clone();
    let index = bands.sea().unwrap() + 2;
    show_stop(&mut h, index);
    let place = |h: &Pad| {
        let bands = &h.state().globe.map.bands;
        bar_fraction(bands, bands.stops()[index].value)
    };
    let start = place(&h);
    // A drag of 12 points up at full speed.
    let from = seam(&h, index);
    hold_through(&mut h, &[from, from - vec2(0.0, 12.0)]);
    let full = place(&h) - start;
    touch(&mut h, egui::TouchPhase::End, from, None);
    h.run_steps(3);
    let high = bands.stops()[index + 1].value - vale_terrain::MIN_BAND;
    assert!(h.state().globe.map.bands.stops()[index].value < high);
    h.state_mut().globe.map.bands = bands.clone();
    h.run_steps(2);
    // The same drag with the finger 80 points to the side moves the stop
    // half as far, and the range gives way to the name of the speed. A
    // drag that starts to the right is a swipe of the row.
    let side = from - vec2(80.0, 0.0);
    hold_through(&mut h, &[from, side, side - vec2(0.0, 12.0)]);
    let half = place(&h) - start;
    let texts = painted_texts(&h);
    assert!(texts.iter().any(|(t, _)| t == "Half speed"), "{texts:?}");
    let span = bands.max() - bands.min();
    let text = |v: f64| vale_app::world::value_text(v, span, "m");
    let stops = bands.stops();
    let range = format!(
        "{} to {}",
        text(stops[index - 1].value),
        text(stops[index + 1].value)
    );
    assert!(!texts.iter().any(|(t, _)| *t == range), "{texts:?}");
    touch(&mut h, egui::TouchPhase::End, side, None);
    h.run_steps(3);
    assert!(full > 0.03, "{full}");
    assert!((half - full / 2.0).abs() < 0.005, "{full} {half}");
}

#[test]
fn a_tap_on_a_row_opens_the_card_of_its_stop_and_a_second_tap_closes_it() {
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 1;
    show_stop(&mut h, index);
    let row = band_rect(&h, index);
    finger_tap(&mut h, row.center());
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    let stop = h.state().pad.style.card.unwrap();
    assert!(stop.top() < row.center().y && row.center().y < stop.bottom());
    let panel = panel(&h, Panel::Layers).unwrap();
    assert!(stop.right() <= panel.left(), "{stop:?} {panel:?}");
    finger_tap(&mut h, row.center());
    assert_eq!(h.state().globe.preview.selected, None);
    assert_eq!(h.state().pad.style.card, None);
}

fn color32(c: [u8; 3]) -> egui::Color32 {
    egui::Color32::from_rgb(c[0], c[1], c[2])
}

#[test]
fn a_tap_on_a_row_or_a_stop_value_opens_the_band_card() {
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    for index in [0, sea, sea + 2] {
        show_stop(&mut h, index);
        let row = band_rect(&h, index);
        finger_tap(&mut h, row.center());
        assert_eq!(h.state().globe.preview.selected, Some((height, index)));
        let card = h.state().pad.style.card.unwrap();
        assert!(card.top() < row.center().y && row.center().y < card.bottom());
        finger_tap(&mut h, row.center());
        assert_eq!(h.state().globe.preview.selected, None);
        if index == 0 {
            continue;
        }
        // The value of the stop at the lower edge of the band opens the
        // same card, also for the sea stop.
        let value = seam(&h, index);
        finger_tap(&mut h, value);
        assert_eq!(h.state().globe.preview.selected, Some((height, index)));
        assert!(h.state().pad.style.card.is_some());
        finger_tap(&mut h, value);
        assert_eq!(h.state().globe.preview.selected, None);
    }
}

#[test]
fn the_lowest_band_card_has_no_value_or_line() {
    use vale_app::ui::pad::raster::{FILL_COLOR, LINE, LINE_WEIGHT, REMOVE_STOP, STOP_VALUE};
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    show_stop(&mut h, 0);
    tap_handle(&mut h, 0);
    assert_eq!(h.state().globe.preview.selected, Some((height, 0)));
    check_controls(&h, "the card of the lowest band");
    for name in [STOP_VALUE, LINE, LINE_WEIGHT, REMOVE_STOP] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    // The picker sets the color of the band.
    open_fill(&mut h);
    let before = h.state().globe.map.bands.colors().to_vec();
    let square = control(&h, &format!("{FILL_COLOR} shade")).unwrap();
    finger_tap(&mut h, square.center() + vec2(40.0, 30.0));
    let after = h.state().globe.map.bands.colors().to_vec();
    assert_ne!(after[0], before[0]);
    assert_eq!(after[1..], before[1..]);
}

#[test]
fn the_band_card_renames_the_band() {
    use vale_app::ui::pad::raster::BAND_NAME;
    let mut h = painted_pad(BOARDS[1]);
    let dir = tempfile::tempdir().unwrap();
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("w.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    let height = open_height(&mut h);
    open_stops(&mut h);
    let index = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    check_controls(&h, "the card with the name field");
    type_text(&mut h, BAND_NAME, "Lowland");
    assert_eq!(h.state().globe.map.bands.name(index), "Lowland");

    // The name reaches the record, and an undo takes it away.
    h.state_mut().save_waiting().unwrap();
    let names = |h: &Pad| h.state().doc.project.raster(height).unwrap().names.clone();
    assert_eq!(names(&h)[index], "Lowland");
    h.state_mut().undo();
    h.run_steps(2);
    assert_eq!(h.state().globe.map.bands.name(index), "");
    assert!(names(&h).is_empty());
}

#[test]
fn add_and_remove_keep_band_colors() {
    use vale_app::ui::pad::raster::REMOVE_STOP;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    let bands = &mut h.state_mut().globe.map.bands;
    for i in 0..bands.colors().len() {
        bands.set_color(i, [10 * i as u8, 100, 200]);
    }
    let before = bands.clone();
    open_stops(&mut h);
    let colors = |h: &Pad| h.state().globe.map.bands.colors().to_vec();
    // The button of the band from 1000 m to 2000 m splits it, and the two
    // parts keep its color.
    let low = before
        .stops()
        .iter()
        .position(|s| s.value == 1000.0)
        .unwrap();
    show_stop(&mut h, low);
    tap_handle(&mut h, low);
    tap(&mut h, ADD_STOP);
    assert_eq!(h.state().globe.preview.selected, Some((height, low + 1)));
    let mut want = before.colors().to_vec();
    want.insert(low + 1, want[low]);
    assert_eq!(colors(&h), want);
    tap(&mut h, REMOVE_STOP);
    assert_eq!(h.state().globe.map.bands, before);
    // The removal of the stop at 1000 m joins the band below it and the band
    // above it, with the color of the band below.
    tap_handle(&mut h, low);
    assert_eq!(h.state().globe.preview.selected, Some((height, low)));
    tap(&mut h, REMOVE_STOP);
    let mut want = before.colors().to_vec();
    want.remove(low);
    assert_eq!(colors(&h), want);
    assert_eq!(colors(&h)[low - 1], before.colors()[low - 1]);
}

#[test]
fn the_add_button_splits_the_selected_band_in_the_middle_until_32_bands() {
    use vale_app::ui::pad::raster::{FULL, RESET_STOPS};
    use vale_terrain::MAX_BANDS;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let has_note = |h: &Pad| painted_texts(h).iter().any(|(t, _)| t == FULL);
    assert!(!has_note(&h));
    // Only the selected row has the button.
    assert!(control(&h, ADD_STOP).is_none());
    let before = h.state().globe.map.bands.clone();
    let low = before.stops().iter().position(|s| s.value == 1000.0);
    let low = low.unwrap();
    show_stop(&mut h, low);
    tap_handle(&mut h, low);
    let button = control(&h, ADD_STOP).unwrap();
    assert!(band_rect(&h, low).contains_rect(button), "{button:?}");
    check_controls(&h, "with the button that adds a stop");
    // The button adds a stop in the middle of the band and selects the new
    // band above the stop.
    tap(&mut h, ADD_STOP);
    let stops = h.state().globe.map.bands.stops().to_vec();
    assert_eq!(stops.len(), before.stops().len() + 1);
    assert_eq!(stops[low + 1].value, 1500.0);
    assert_eq!(h.state().globe.preview.selected, Some((height, low + 1)));
    assert!(h.state().pad.style.card.is_some());
    // With the most bands, the selected row has no button, and the page
    // shows a note.
    add_stops(&mut h, MAX_BANDS + 1);
    show_stop(&mut h, low);
    tap_handle(&mut h, low);
    assert_eq!(h.state().globe.preview.selected, Some((height, low)));
    assert!(control(&h, ADD_STOP).is_none());
    scroll_to_row(&mut h, RESET_STOPS);
    assert!(has_note(&h));
    check_controls(&h, "on the page of a full layer");
    assert_eq!(h.state().globe.map.bands.stops().len(), MAX_BANDS + 1);
}

#[test]
fn a_tap_on_a_handle_opens_the_card_of_its_stop_and_a_tap_elsewhere_closes_it() {
    use vale_app::ui::pad::raster::FILL_COLOR;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    show_stop(&mut h, 1);
    let shade = format!("{FILL_COLOR} shade");
    let card = |h: &Pad| h.state().pad.style.card;
    tap_handle(&mut h, 1);
    assert_eq!(h.state().globe.preview.selected, Some((height, 1)));
    // The card is at the left of the panel, at the height of the row.
    let stop = card(&h).unwrap();
    let panel = panel(&h, Panel::Layers).unwrap();
    assert!(stop.right() < panel.left(), "{stop:?}");
    let y = band_rect(&h, 1).center().y;
    assert!(stop.top() < y && y < stop.bottom(), "{stop:?}");
    // A tap in the square of the picker changes the color of the stop.
    open_fill(&mut h);
    let bands = |h: &Pad| h.state().globe.map.bands.clone();
    let before = bands(&h);
    let square = control(&h, &shade).unwrap();
    finger_tap(&mut h, square.center() + vec2(40.0, 30.0));
    let after = bands(&h);
    assert_ne!(after.colors()[1], before.colors()[1]);
    assert_eq!(after.stops()[1].value, before.stops()[1].value);
    assert_eq!(h.state().globe.preview.selected, Some((height, 1)));
    // A second tap on the handle closes the card.
    tap_handle(&mut h, 1);
    assert_eq!(h.state().globe.preview.selected, None);
    assert_eq!(card(&h), None);
    assert!(control(&h, &shade).is_none());
    // A tap at another place on the panel also closes the card.
    tap_handle(&mut h, 1);
    assert!(card(&h).is_some());
    // The margin at the left of the rows has no control.
    let left = pos2(panel.left() + 6.0, band_rect(&h, 1).center().y);
    assert!(left.x < band_rect(&h, 1).left(), "{left:?}");
    finger_tap(&mut h, left);
    assert_eq!(h.state().globe.preview.selected, None);
    assert_eq!(card(&h), None);
}

/// A swipe to the right on the row of a band.
fn swipe_band(h: &mut Pad, index: usize) {
    let row = band_rect(h, index);
    let from = pos2(row.left() + row.width() * 0.6, row.center().y);
    drag(h, from, from + vec2(120.0, 0.0), None);
}

#[test]
fn a_swipe_to_the_right_adds_a_band_to_the_selection() {
    use vale_app::ui::pad::raster::{BAND_NAME, REMOVE_STOPS};
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 2;
    show_stop(&mut h, index);
    let selection = |h: &Pad| {
        let more = h.state().pad.style.more.filter(|m| m.0 == height);
        (h.state().globe.preview.selected, more.map_or(0, |m| m.1))
    };

    // With no selection, a swipe selects the band, and the selection
    // stays a selection of a swipe.
    swipe_band(&mut h, index);
    assert_eq!(selection(&h), (Some((height, index)), 0));
    assert_eq!(h.state().pad.style.more, Some((height, 0)));
    assert!(control(&h, BAND_NAME).is_some());

    // A swipe on another band adds it, and the card goes to it.
    swipe_band(&mut h, index + 1);
    assert_eq!(selection(&h), (Some((height, index + 1)), 1 << index));
    assert!(h.state().pad.style.card.is_some());
    assert!(control(&h, BAND_NAME).is_none());
    assert!(control(&h, REMOVE_STOPS).is_some());
    check_controls(&h, "the card of two bands");
    screenshot::save(&mut h, "pad-two-bands");

    // A swipe on a selected band removes it.
    swipe_band(&mut h, index + 1);
    assert_eq!(selection(&h), (Some((height, index)), 0));
    assert!(control(&h, BAND_NAME).is_some());

    // A swipe from the value of a stop adds the band and does not move
    // the stop.
    let stops = h.state().globe.map.bands.stops().to_vec();
    let from = seam(&h, index + 1) - vec2(0.0, 8.0);
    drag(&mut h, from, from + vec2(120.0, 0.0), None);
    assert_eq!(selection(&h), (Some((height, index + 1)), 1 << index));
    assert_eq!(h.state().globe.map.bands.stops(), &stops[..]);

    // A tap selects only one band.
    tap_handle(&mut h, index + 2);
    assert_eq!(selection(&h), (Some((height, index + 2)), 0));
    assert_eq!(h.state().pad.style.more, None);

    // A picture of a swipe that adds a band to a selection of two.
    swipe_band(&mut h, index + 1);
    let row = band_rect(&h, index);
    let from = pos2(row.left() + row.width() * 0.6, row.center().y);
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=4 {
        let at = from + vec2(10.0 * i as f32, 0.0);
        touch(&mut h, egui::TouchPhase::Move, at, None);
        h.step();
    }
    screenshot::save(&mut h, "pad-band-swipe");
    touch(&mut h, egui::TouchPhase::End, from + vec2(40.0, 0.0), None);
    h.run_steps(3);
    let all = vale_app::ui::pad::stops::mask(
        h.state().globe.preview.selected.map(|s| s.1),
        selection(&h).1,
    );
    assert_eq!(all, 1 << index | 1 << (index + 1) | 1 << (index + 2));
}

#[test]
fn the_card_of_several_bands_sets_each_band() {
    use vale_app::ui::pad::raster::{FILL_COLOR, LINE, LINE_WEIGHT, REMOVE_STOPS};
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 2;
    // The two bands start with lines of different colors and weights.
    let bands = &mut h.state_mut().globe.map.bands;
    let mut low = bands.stops()[index].line;
    (low.color, low.weight, low.on) = ([200, 0, 0], 1.0, false);
    bands.set_line(index, low);
    let mut high = bands.stops()[index + 1].line;
    (high.color, high.weight, high.on) = ([0, 0, 200], 2.0, false);
    bands.set_line(index + 1, high);
    let colors_before = bands.colors().to_vec();
    h.run_steps(1);
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    swipe_band(&mut h, index + 1);
    assert_eq!(h.state().globe.preview.selected, Some((height, index + 1)));
    let line = |h: &Pad, i: usize| h.state().globe.map.bands.stops()[i].line;
    let colors = |h: &Pad| h.state().globe.map.bands.colors().to_vec();

    // The picker sets the fill of each selected band and of no other band.
    open_fill(&mut h);
    assert!(control(&h, "Back to 2 bands").is_some());
    type_keys(&mut h, &format!("{FILL_COLOR} hex"), "00FF00");
    let after = colors(&h);
    assert_eq!(after[index], [0, 255, 0]);
    assert_eq!(after[index + 1], [0, 255, 0]);
    for (i, (a, b)) in after.iter().zip(&colors_before).enumerate() {
        if i != index && i != index + 1 {
            assert_eq!(a, b, "band {i}");
        }
    }
    close_picker(&mut h);

    // The switch turns on each line, and each line keeps its color and its
    // weight.
    tap(&mut h, LINE);
    assert!(line(&h, index).on && line(&h, index + 1).on);
    assert_eq!(
        (line(&h, index).color, line(&h, index).weight),
        ([200, 0, 0], 1.0)
    );
    assert_eq!(line(&h, index + 1).color, [0, 0, 200]);

    // The weight of the band of the card goes to each line.
    step(&mut h, LINE_WEIGHT, true);
    assert_eq!(line(&h, index).weight, 2.05);
    assert_eq!(line(&h, index + 1).weight, 2.05);
    assert_eq!(line(&h, index).color, [200, 0, 0]);

    // The button removes the stop of each band.
    let count = h.state().globe.map.bands.stops().len();
    tap(&mut h, REMOVE_STOPS);
    assert_eq!(h.state().globe.map.bands.stops().len(), count - 2);
    assert_eq!(h.state().globe.preview.selected, None);

    // The sea stop stays.
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    swipe_band(&mut h, sea + 1);
    let count = h.state().globe.map.bands.stops().len();
    tap(&mut h, REMOVE_STOPS);
    assert_eq!(h.state().globe.map.bands.stops().len(), count - 1);
    assert_eq!(h.state().globe.map.bands.sea(), Some(sea));
}

#[test]
fn the_card_of_a_stop_sets_its_line() {
    use vale_app::ui::pad::raster::{FILL_COLOR, LINE, LINE_COLOR, LINE_WEIGHT};
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    show_stop(&mut h, sea);
    tap_handle(&mut h, sea);
    assert_eq!(h.state().globe.preview.selected, Some((height, sea)));
    check_controls(&h, "the card of a stop");
    let stop = |h: &Pad| h.state().globe.map.bands.stops()[sea];
    let colors = |h: &Pad| h.state().globe.map.bands.colors().to_vec();
    let before = stop(&h);
    let colors_before = colors(&h);
    assert!(!before.line.on);
    assert!(!switch_is_on(&h, LINE));
    let shade = format!("{LINE_COLOR} shade");

    // The card opens with no picker.
    assert!(control(&h, FILL_COLOR).is_some());
    assert!(control(&h, &format!("{FILL_COLOR} shade")).is_none());

    // With the line off, the card has no weight and no color of the line.
    {
        use vale_app::ui::pad::raster::{CUSTOM, FROM_FILL};
        for name in [
            &format!("Increase {LINE_WEIGHT}"),
            FROM_FILL,
            CUSTOM,
            LINE_COLOR,
        ] {
            assert!(control(&h, name).is_none(), "{name}");
        }
    }

    let switch = control(&h, LINE).unwrap();
    finger_tap(&mut h, switch.center());
    assert!(stop(&h).line.on);
    assert!(switch_is_on(&h, LINE));

    // The weight goes in steps of 0.05 points from 0.1 points to 8 points.
    // A button is off at the end of the range.
    for (up, end) in [(true, 8.0), (false, 0.1)] {
        let button = format!("{} {LINE_WEIGHT}", if up { "Increase" } else { "Decrease" });
        for _ in 0..200 {
            if control(&h, &button).is_none() {
                break;
            }
            let weight = stop(&h).line.weight;
            step(&mut h, LINE_WEIGHT, up);
            assert!(((stop(&h).line.weight - weight).abs() - 0.05).abs() < 1e-4);
        }
        assert!((stop(&h).line.weight - end).abs() < 1e-4);
    }
    // A typed weight takes the nearest step.
    type_value(&mut h, LINE_WEIGHT, "2.43");
    assert!((stop(&h).line.weight - 2.45).abs() < 1e-4);
    type_value(&mut h, LINE_WEIGHT, "0.25");

    // The row of the custom color opens its picker page. The page sets the
    // color of the line and not the colors of the stop.
    let row = control(&h, LINE_COLOR).unwrap();
    finger_tap(&mut h, row.center());
    let square = control(&h, &shade).unwrap();
    finger_tap(&mut h, square.center() + vec2(40.0, 30.0));
    let after = stop(&h);
    assert_ne!(after.line.color, before.line.color);
    assert_eq!(colors(&h), colors_before);
    assert_eq!(h.state().globe.preview.selected, Some((height, sea)));
    close_picker(&mut h);

    // The project gets the line with the stop.
    let mut raster = h.state().doc.project.raster(height).unwrap().clone();
    vale_app::session::sync_record(&mut raster, &h.state().globe.map);
    let line = raster.stops[sea].line;
    let want = (true, 0.25, after.line.color);
    assert_eq!((line.on, line.weight, line.color), want);

    // A darker line takes the sea color of the stop at sea level, and it has
    // no color to pick.
    use vale_app::ui::pad::raster::{CUSTOM, DARKEN, FROM_FILL};
    let darker = control(&h, FROM_FILL).unwrap();
    finger_tap(&mut h, darker.center());
    assert!(stop(&h).line.darker);
    assert!(control(&h, LINE_COLOR).is_none());
    let slider = control(&h, DARKEN).unwrap();
    drag(
        &mut h,
        slider.left_center(),
        slider.right_center() + vec2(40.0, 0.0),
        None,
    );
    assert_eq!(stop(&h).line.darken, 1.0);
    let bands = &h.state().globe.map.bands;
    assert_eq!(bands.line_color(sea), Some([0; 3]));
    check_controls(&h, "the card of a stop with a darker line");
    let custom = control(&h, CUSTOM).unwrap();
    finger_tap(&mut h, custom.center());
    assert!(!stop(&h).line.darker);
    assert_eq!(stop(&h).line.color, after.line.color);
    assert!(control(&h, DARKEN).is_none());
}

#[test]
fn a_dragged_stop_shows_its_value_and_its_range_and_the_histogram_marks_it() {
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let bands = h.state().globe.map.bands.clone();
    let sea = bands.sea().unwrap();
    let index = sea + 2;
    let span = bands.max() - bands.min();
    let text = |v: f64| vale_app::world::value_text(v, span, "m");
    let range = format!(
        "{} to {}",
        text(bands.stops()[index - 1].value),
        text(bands.stops()[index + 1].value)
    );
    // The page shows the histogram and the stop.
    let histogram = h.get_by_label(HISTOGRAM).rect();
    let card = panel(&h, Panel::Layers).unwrap();
    assert!(card.contains_rect(histogram), "{histogram:?}");
    let from = seam(&h, index);
    assert!(card.contains(from), "{from:?}");
    let to = from - vec2(0.0, 40.0);
    touch(&mut h, egui::TouchPhase::Start, from, None);
    h.step();
    let start = h.state().globe.map.bands.stops()[index].value;
    let mut seen = 0;
    for i in 1..=6 {
        let pos = from.lerp(to, i as f32 / 6.0);
        touch(&mut h, egui::TouchPhase::Move, pos, None);
        h.step();
        let value = h.state().globe.map.bands.stops()[index].value;
        // The drag starts after a few points.
        if value == start {
            continue;
        }
        seen += 1;
        // The value stays on its seam, next to the range of the stop.
        let texts = painted_texts(&h);
        let on_seam =
            |t: &str| (texts.iter()).any(|(s, r)| s == t && (r.center().y - from.y).abs() < 2.0);
        assert!(on_seam(&text(value)), "frame {i}: no {value} in {texts:?}");
        assert!(on_seam(&range), "frame {i}: no {range}");
        // The histogram marks the value of the stop.
        let (min, max) = (bands.min(), bands.max());
        let x = histogram.left() + ((value - min) / (max - min)) as f32 * histogram.width();
        let marked = painted_shapes(&h).iter().any(|shape| match shape {
            egui::Shape::LineSegment { points, stroke } => {
                stroke.color == vale_app::ui::pad::theme::ACCENT
                    && (points[0].x - x).abs() < 0.5
                    && histogram.contains(points[0])
            }
            _ => false,
        });
        assert!(marked, "frame {i}: no mark at {x}");
    }
    assert!(seen >= 3, "{seen}");
    touch(&mut h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    assert!(!painted_texts(&h).iter().any(|(t, _)| *t == range));
}

#[test]
fn reset_colors_asks_first_and_puts_back_the_default_stops() {
    use vale_app::ui::pad::raster::{RESET, RESET_STOPS};
    let mut h = painted_pad(BOARDS[0]);
    let height = open_height(&mut h);
    let bands = h.state().globe.map.bands.clone();
    let default = vale_terrain::Bands::with_range(bands.min(), bands.max(), true).unwrap();
    let default = default.stops().to_vec();
    let disabled = |h: &Pad| h.get_by_label(RESET_STOPS).accesskit_node().is_disabled();
    // A new stop changes the stops.
    let count = bands.stops().len();
    open_stops(&mut h);
    let value = widest_gap_value(&bands);
    assert!(h.state_mut().globe.map.bands.add(value).is_some());
    h.run_steps(2);
    assert_eq!(h.state().globe.map.bands.stops().len(), count + 1);
    scroll_to_row(&mut h, RESET_STOPS);
    assert!(!disabled(&h));
    // A tap on the row opens the card, and a tap outside closes it with no
    // change.
    tap(&mut h, RESET_STOPS);
    let card = h.state().pad.style.reset_card.unwrap();
    check_controls(&h, "with the card of the reset");
    let panel = panel(&h, Panel::Layers).unwrap();
    assert!(card.right() < panel.left(), "{card:?}");
    finger_tap(&mut h, pos2(panel.left() + 6.0, panel.top() + 130.0));
    assert_eq!(h.state().pad.style.reset_card, None);
    assert_eq!(h.state().globe.map.bands.stops().len(), count + 1);
    // The Reset button of the card puts back the default stops.
    tap(&mut h, RESET_STOPS);
    tap(&mut h, RESET);
    assert_eq!(h.state().globe.map.bands.stops(), default);
    assert_eq!(h.state().pad.style.reset_card, None);
    assert_eq!(h.state().globe.preview.selected, None);
    assert!(disabled(&h));
    assert_eq!(h.state().pad.layer, Some(LayerRef::Raster(height)));
    assert_eq!(h.state().pad.page, Some(Page::Stops));
}

#[test]
fn a_typed_value_moves_the_selected_stop() {
    use vale_app::ui::pad::raster::STOP_VALUE;
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    open_stops(&mut h);
    let sea = h.state().globe.map.bands.sea().unwrap();
    let index = sea + 1;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    assert_eq!(h.state().globe.preview.selected, Some((height, index)));
    type_keys(&mut h, STOP_VALUE, "123");
    assert!(no_keyboard(&h));
    assert_eq!(h.state().globe.map.bands.stops()[index].value, 123.0);
    // A value past the next stop stops short of it.
    let next = h.state().globe.map.bands.stops()[index + 1].value;
    type_keys(&mut h, STOP_VALUE, "99999");
    let value = h.state().globe.map.bands.stops()[index].value;
    assert!(value < next && value > next - 2.0, "{value}");
}

#[test]
fn a_tap_chooses_each_display() {
    let mut h = painted_pad(BOARDS[1]);
    let height = open_height(&mut h);
    let display = |h: &Pad| h.state().doc.project.raster(height).unwrap().display;
    assert_eq!(display(&h), RasterDisplay::Bands);
    for (name, shown) in [
        ("Gradient", RasterDisplay::Gradient),
        ("Grey", RasterDisplay::Grey),
        ("Bands", RasterDisplay::Bands),
    ] {
        tap(&mut h, name);
        assert_eq!(display(&h), shown, "{name}");
    }
    let card = panel(&h, Panel::Layers).unwrap();
    let row = h
        .get_by_label(vale_app::ui::pad::raster::COLOR_STOPS)
        .rect();
    assert!(card.contains_rect(row), "{row:?} is not in {card:?}");
}

#[test]
fn the_style_section_has_the_switch_of_the_band_lines() {
    use vale_app::ui::pad::raster::BAND_LINES;
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = painted_pad(size);
        let height = open_height(&mut h);
        let lines = |h: &Pad| h.state().doc.project.raster(height).unwrap().lines;
        assert!(lines(&h), "{what}");
        scroll_to(&mut h, BAND_LINES);
        let card = panel(&h, Panel::Layers).unwrap();
        let rect = control(&h, BAND_LINES).unwrap_or_else(|| panic!("{what}: no switch"));
        assert!(card.contains_rect(rect), "{what}: the switch is {rect:?}");
        check_controls(&h, &format!("{what} with the band lines"));
        tap(&mut h, BAND_LINES);
        assert!(!lines(&h), "{what}");
        tap(&mut h, BAND_LINES);
        assert!(lines(&h), "{what}");
    }
}

#[test]
fn the_snap_panel_has_a_color_stops_toggle_for_each_visible_raster_layer() {
    use vale_app::ui::pad::{SNAP_STOPS, snap_target_name};
    for size in BOARDS {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let rain = vale_app::ui::RasterSpec {
            name: "Rain".to_string(),
            unit: "mm".to_string(),
            min: 0.0,
            max: 4000.0,
            face_size: 256,
        };
        h.state_mut().add_raster(rain).unwrap();
        show_as(h.state_mut(), RasterDisplay::Bands);
        let lines = h.state_mut().doc.add_layer(vale_store::GeometryKind::Line);
        // The vector layers of the sample are hidden, so the rows fit.
        let ids: Vec<_> = h
            .state()
            .doc
            .project
            .layers()
            .iter()
            .map(|l| l.id)
            .collect();
        for id in ids {
            let layer = h.state().doc.project.layer(id).unwrap();
            let shown = id == lines || layer.raster().is_some();
            h.state_mut().doc.project.set_layer_visible(id, shown);
        }
        h.state_mut().select(Some(LayerRef::Vector(lines)));
        h.run_steps(2);
        quick_tap(&mut h, VECTOR);
        assert!(h.state().globe.lining(), "{what}");
        open_snap(&mut h);
        let layers = h.state().doc.project.layers();
        let rasters: Vec<_> = (layers.iter())
            .filter(|l| l.raster().is_some())
            .map(|l| (l.id, snap_target_name(SNAP_STOPS, &l.name)))
            .collect();
        assert_eq!(rasters.len(), 2, "{what}");
        for (id, name) in rasters {
            let on = |h: &Pad| snap_types(h, lines, id)[2];
            assert!(!on(&h), "{what}: {name}");
            tap(&mut h, &name);
            assert!(on(&h), "{what}: {name} after a finger");
            pen_tap(&mut h, &name);
            assert!(!on(&h), "{what}: {name} after a pen");
            click(&mut h, &name);
            assert!(on(&h), "{what}: {name} after a mouse");
        }
        check_controls(&h, &format!("{what} with the toggles of the stops"));
        screenshot::save(&mut h, &format!("pad-snap-stops-{}", size.0));
    }
}

#[test]
fn a_point_layer_has_a_points_snap_toggle_and_a_dim_one_for_a_raster_with_no_stops() {
    use vale_app::ui::pad::{SNAP_EDGES, SNAP_POINTS, SNAP_STOPS, SNAP_VERTICES, snap_target_name};
    for size in BOARDS {
        let what = format!("{size:?}");
        let (mut h, lines) = line_pad(size);
        let places = vector(&h, "Places");
        // A long name does not move the toggle.
        let long = "Places of the northern kingdoms and the far isles";
        h.state_mut().doc.rename_layer(places, long);
        let height = h.state().doc.project.rasters()[0].id;
        let height = h.state().doc.project.raster_layer(height).unwrap().id;
        let other = RasterDisplay::ALL
            .into_iter()
            .find(|d| *d != RasterDisplay::Bands);
        show_as(h.state_mut(), other.unwrap());
        let ids: Vec<_> = (h.state().doc.project.layers().iter())
            .map(|l| l.id)
            .collect();
        for id in ids {
            let shown = [lines, places, height].contains(&id);
            h.state_mut().doc.project.set_layer_visible(id, shown);
        }
        h.run_steps(2);
        open_snap(&mut h);
        sheet_up(&mut h);
        let project = &h.state().doc.project;
        let name = |id| project.layer(id).unwrap().name.clone();
        let (places, height_name) = (name(places), name(height));
        let points = snap_target_name(SNAP_POINTS, &places);
        for label in [SNAP_VERTICES, SNAP_EDGES] {
            let toggle = snap_target_name(label, &places);
            assert!(h.query_by_label(&toggle).is_none(), "{what}: {toggle}");
        }
        let right = h.state().pad.panels.iter().find(|(p, _)| *p == Panel::Snap);
        let right = right.unwrap().1.right();
        assert!(control(&h, &points).unwrap().right() < right, "{what}");
        // The Points toggle sets the vertices of the target.
        let id = vector(&h, long);
        tap(&mut h, &points);
        assert_eq!(snap_types(&h, lines, id), [true, false, false], "{what}");
        pen_tap(&mut h, &points);
        assert_eq!(snap_types(&h, lines, id), [false; 3], "{what}");
        click(&mut h, &points);
        assert_eq!(snap_types(&h, lines, id), [true, false, false], "{what}");
        // A raster that does not show its color stops has a dim toggle.
        let stops = snap_target_name(SNAP_STOPS, &height_name);
        assert!(control(&h, &stops).is_none(), "{what}");
        assert!(disabled(&h, &stops), "{what}");
        check_controls(&h, &format!("{what} with a point layer"));
        screenshot::save(&mut h, &format!("pad-snap-points-{}", size.0));
    }
}

/// Holds a finger on the rule row `name` until it lifts, drags it onto the
/// row `onto`, and lets go.
fn hold_drag_rule(h: &mut Pad, name: &str, onto: &str) {
    scroll_to_control(h, name);
    let from = control(h, name).unwrap().center();
    let to = control(h, onto).unwrap().center();
    touch(h, egui::TouchPhase::Start, from, None);
    for _ in 0..200 {
        h.step();
        if h.state().pad.rules.list.lift.is_some() {
            break;
        }
    }
    assert!(h.state().pad.rules.list.lift.is_some(), "no lift");
    for i in 1..=6 {
        let pos = from.lerp(to, i as f32 / 6.0);
        touch(h, egui::TouchPhase::Move, pos, None);
        h.step();
    }
    touch(h, egui::TouchPhase::End, to, None);
    h.run_steps(3);
}

#[test]
fn the_style_section_adds_moves_and_deletes_rules() {
    use vale_app::ui::pad::rules::{ADD_RULE, DELETE_RULE, MOVE_DOWN, MOVE_UP};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let dir = tempfile::tempdir().unwrap();
        let mut h = saved_pad(size, dir.path());
        let rivers = vector(&h, "Rivers");
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Rivers");
        scroll_to_control(&mut h, ADD_RULE);
        tap(&mut h, ADD_RULE);
        save_frames(&mut h);
        assert_eq!(h.state().pad.page, Some(Page::Rule(1)), "{what}");
        tap(&mut h, "Back to Rivers");
        scroll_to_control(&mut h, ADD_RULE);
        tap(&mut h, ADD_RULE);
        save_frames(&mut h);
        assert_eq!(rule_names(&h, rivers), ["Default", "Rule 1", "Rule 2"]);
        // A new rule copies the stroke of the last rule, with a new color.
        let r = rules(&h, rivers);
        let (first, last) = (r[0].stroke().unwrap(), r[2].stroke().unwrap());
        assert_eq!(first.width, last.width, "{what}");
        assert_ne!(first.color, last.color, "{what}");

        // The rule page has no move buttons. A hold and a drag move a rule.
        scroll_to_control(&mut h, DELETE_RULE);
        for name in [MOVE_UP, MOVE_DOWN] {
            assert!(control(&h, name).is_none(), "{what}: {name}");
        }
        tap(&mut h, "Back to Rivers");
        hold_drag_rule(&mut h, "Rule 2", "Rule 1");
        save_frames(&mut h);
        assert_eq!(rule_names(&h, rivers), ["Default", "Rule 2", "Rule 1"]);
        assert!(h.state().pad.rules.list.lift.is_none(), "{what}");
        quick_tap(&mut h, "Rule 2");
        assert_eq!(h.state().pad.page, Some(Page::Rule(1)), "{what}");
        scroll_to_control(&mut h, DELETE_RULE);
        tap(&mut h, DELETE_RULE);
        save_frames(&mut h);
        assert_eq!(rule_names(&h, rivers), ["Default", "Rule 1"], "{what}");
        assert_eq!(h.state().pad.page, None, "{what}");

        tap(&mut h, "Undo");
        assert_eq!(rule_names(&h, rivers), ["Default", "Rule 2", "Rule 1"]);
        tap(&mut h, "Undo");
        assert_eq!(rule_names(&h, rivers), ["Default", "Rule 1", "Rule 2"]);
    }
}

#[test]
fn the_band_card_opens_on_its_groups() {
    use vale_app::ui::pad::raster::{BAND_NAME, FILL_COLOR};
    let mut h = painted_pad(BOARDS[1]);
    open_height(&mut h);
    open_stops(&mut h);
    let index = h.state().globe.map.bands.sea().unwrap() + 2;
    show_stop(&mut h, index);
    tap_handle(&mut h, index);
    tap(&mut h, FILL_COLOR);
    assert!(control(&h, &format!("{FILL_COLOR} shade")).is_some());
    tap_handle(&mut h, index + 1);
    assert_eq!(
        h.state().globe.preview.selected.map(|s| s.1),
        Some(index + 1)
    );
    assert!(control(&h, BAND_NAME).is_some());
    assert!(control(&h, &format!("{FILL_COLOR} shade")).is_none());
    assert!(h.state().pad.color_page.open.is_none());
}

/// A pen stroke through places with a force.
fn pen_way_force(h: &mut Pad, way: &[[f64; 2]], force: f32) {
    let points: Vec<Pos2> = way.iter().map(|p| screen_at(h, p[0], p[1])).collect();
    touch(h, egui::TouchPhase::Start, points[0], Some(force));
    h.step();
    for pair in points.windows(2) {
        let n = (pair[0].distance(pair[1]) / 3.0).ceil().max(1.0) as usize;
        for i in 1..=n {
            let pos = pair[0].lerp(pair[1], i as f32 / n as f32);
            touch(h, egui::TouchPhase::Move, pos, Some(force));
            h.step();
        }
    }
    touch(
        h,
        egui::TouchPhase::End,
        points[points.len() - 1],
        Some(force),
    );
    h.run_steps(3);
}

#[test]
fn a_light_pen_paints_a_narrower_band() {
    let dir = tempfile::tempdir().unwrap();
    let (mut h, picks) = select_pad(WorldView::Globe, dir.path());
    select_layer(&mut h, picks.polygon.layer);
    choose_polygon_brush(&mut h);
    set_brush_degrees(&mut h, 1.0);
    let layer = picks.polygon.layer;
    // A force of 0.5 is full pressure, and 0.15 is less than a third.
    pen_way_force(&mut h, &[[-8.0, -5.0], [8.0, -5.0]], 0.5);
    pen_way_force(&mut h, &[[-8.0, -1.0], [8.0, -1.0]], 0.15);
    h.run_steps(3);
    let features = line_features(&h, layer);
    assert_eq!(features.len(), 3);
    let (full, light) = (&features[1].geometry, &features[2].geometry);
    assert!(inside_polygon(full, 0.0, -5.6));
    assert!(!inside_polygon(light, 0.0, -1.6));
    assert!(inside_polygon(light, 0.0, -1.0));
}

/// The points to test: a grid over the globe, and points around each cube
/// corner and along the face edges near it.
fn test_points() -> Vec<[f64; 2]> {
    use vale_terrain::math::{dir_to_lonlat, normalize};
    let mut out = Vec::new();
    for i in 0..90 {
        for j in 0..60 {
            let lon = -179.3 + i as f64 * 3.97;
            let lat = -88.7 + j as f64 * 2.99;
            out.push([lon, lat]);
        }
    }
    for sx in [-1.0, 1.0] {
        for sy in [-1.0, 1.0] {
            for sz in [-1.0, 1.0] {
                for r in [0.003, 0.01, 0.02, 0.04] {
                    for k in 0..24 {
                        let t = k as f64 / 24.0 * std::f64::consts::TAU + 0.1;
                        let (u, v) = (r * t.cos(), r * t.sin());
                        let d = normalize([sx + u, sy + v, sz - u - v]);
                        let (lon, lat) = dir_to_lonlat(d);
                        out.push([lon, lat]);
                    }
                }
            }
        }
    }
    out
}

#[test]
fn polygonize_matches_the_bands_with_no_gap_or_overlap() {
    use vale_terrain::math::{angle, dir_to_lonlat, lonlat_to_dir};
    let (mut h, height) = islands_pad();
    let state = h.state_mut();
    state.polygonize.smooth = 0.0;
    let layers = state.polygonize().unwrap();
    let bands = state.globe.bands_mut(height).unwrap().clone();
    let map = state.globe.value_map(height).unwrap();
    let step = std::f64::consts::FRAC_PI_2 / 128.0;
    let band_at = |d: [f64; 3]| {
        let value = bands.value(map.sample(d));
        let stops = bands.stops();
        stops[stops
            .partition_point(|s| s.value <= value)
            .clamp(1, stops.len() - 1)
            - 1]
        .value
    };
    let mut checked = 0;
    for p in test_points() {
        let found = bands_at(state, &layers, p);
        assert_eq!(found.len(), 1, "{p:?} is in {found:?}");
        // Away from a band limit, the polygon has the band of the preview.
        let d = lonlat_to_dir(p[0], p[1]);
        let band = band_at(d);
        let near = (0..8).all(|k| {
            let t = k as f64 / 8.0 * std::f64::consts::TAU;
            let (lon, lat) = (p[0] + 2.5 * step.to_degrees() * t.cos(), p[1]);
            let lat = (lat + 2.5 * step.to_degrees() * t.sin()).clamp(-90.0, 90.0);
            let q = lonlat_to_dir(lon, lat);
            angle(q, d) < 4.0 * step && band_at(q) == band
        });
        if near {
            assert_eq!(found[0], band, "{p:?}");
            checked += 1;
        }
    }
    assert!(checked > 4000, "{checked}");
    // An island in a lake on an island: the small island, the lake, and the
    // island around it each have their own band.
    let at = |d: [f64; 3]| {
        let (lon, lat) = dir_to_lonlat(d);
        bands_at(state, &layers, [lon, lat])
    };
    assert_eq!(at(CORNER), [band_at(CORNER)]);
    let toward = |a: f64| {
        let off = lonlat_to_dir(10.0, 10.0);
        let axis = vale_terrain::math::normalize(vale_terrain::math::cross(CORNER, off));
        let (c, s) = (a.cos(), a.sin());
        let k = vale_terrain::math::cross(axis, CORNER);
        [0, 1, 2].map(|i| CORNER[i] * c + k[i] * s)
    };
    let (small, lake, island) = (at(toward(0.05)), at(toward(0.2)), at(toward(0.45)));
    assert!(small[0] >= 0.0 && lake[0] < 0.0 && island[0] >= 0.0);
    assert_ne!(small, island);
}

#[test]
fn polygonize_shows_its_progress_and_stops_on_cancel() {
    use vale_app::globe::DISPLAY_CAP;
    use vale_app::ui::RasterSpec;
    use vale_app::ui::pad::toolbox::RUN;
    use vale_app::ui::polygonize::{CANCEL, LEVELS, STOPPED};
    let mut h = empty_pad(BOARDS[1]);
    let state = h.state_mut();
    let n = 2 * DISPLAY_CAP as usize;
    let height = state.add_raster(RasterSpec::height("Height", n)).unwrap();
    // The trace goes over each cell of a face, so a plain map takes as long
    // as a painted one.
    let map = state.globe.raster_map_mut(height).unwrap();
    map.fill(Elevation::default().level(-3000.0));
    h.run_steps(2);
    open_polygonize(&mut h);
    assert!(h.query_by_label_contains(LEVELS).is_some());
    let before = h.state().doc.project.layers().len();
    // The run does not wait for the worker outside of the tests.
    h.state_mut().headless = false;
    tap(&mut h, RUN);
    h.state_mut().headless = true;
    assert!(h.state().polygonize.job.is_some());
    assert!(h.state().polygonize_progress().is_some());
    h.run_steps(1);
    assert!(control(&h, RUN).is_none());
    check_controls(&h, "the page of a run of Polygonize");
    screenshot::save(&mut h, "pad-polygonize-progress");
    tap(&mut h, CANCEL);
    h.state_mut().poll_polygonize(true);
    h.run_steps(2);
    assert!(h.state().polygonize.job.is_none());
    assert_eq!(h.state().doc.project.layers().len(), before);
    assert!(h.query_by_label(STOPPED).is_some());
    assert!(control(&h, RUN).is_some());
}

#[test]
fn polygonize_makes_bands_at_an_interval_from_the_levels_page() {
    use vale_app::ui::polygonize::{INTERVAL, LEVELS};
    let (mut h, _) = islands_pad();
    open_polygonize(&mut h);
    tap(&mut h, LEVELS);
    tap(&mut h, INTERVAL);
    h.state_mut().polygonize.levels = vale_app::ui::polygonize::Levels::Interval {
        step: 1000.0,
        base: 0.0,
    };
    h.run_steps(2);
    let count = h.state_mut().polygonize_bands().unwrap().len();
    assert!(h.query_by_label(&format!("{count} bands.")).is_some());
    screenshot::save(&mut h, "polygonize-levels");
    tap(
        &mut h,
        &format!("Back to {}", vale_app::ui::polygonize::POLYGONIZE),
    );
    screenshot::save(&mut h, "polygonize-page");
    let (low, high) = h.state_mut().polygonize_range().unwrap();
    let layers = h.state_mut().polygonize().unwrap();
    let state = h.state();
    let mins: Vec<f64> = (layers.iter())
        .flat_map(|id| &state.doc.layer(*id).unwrap().features)
        .filter_map(|f| match f.attributes.get("elev_min") {
            Some(vale_store::Value::Number(v)) => Some(*v),
            _ => None,
        })
        .collect();
    assert!(!mins.is_empty());
    for v in mins {
        assert!(v == low || (v / 1000.0).fract() == 0.0, "{v} of {high}");
    }
}

#[test]
fn a_larger_simplify_gives_fewer_points() {
    let (mut h, _) = islands_pad();
    let points = |h: &mut Pad, simplify: f64| -> usize {
        h.state_mut().polygonize.simplify = simplify;
        let layers = h.state_mut().polygonize().unwrap();
        (layers.iter())
            .flat_map(|id| &h.state().doc.layer(*id).unwrap().features)
            .map(|f| vale_app::lod::points(&f.geometry))
            .sum()
    };
    let fine = points(&mut h, 0.5);
    let coarse = points(&mut h, 4.0);
    assert!(coarse * 2 < fine, "{coarse} and {fine}");
}

#[test]
fn a_long_collection_name_stops_before_the_label() {
    let mut h = painted_pad(BOARDS[0]);
    let long = "Settlements & Roads of the Northern Kingdoms and the Western Isles";
    let rivers = vector(&h, "Rivers");
    let id = h.state_mut().add_collection_with(long, rivers).unwrap();
    h.state_mut().pad.add_collection = Some(CollectionChoice::Existing(id));
    open_panel(&mut h, "Layers");
    tap(&mut h, ADD_LAYER);
    h.run_steps(2);
    let texts = painted_texts(&h);
    let (_, label) = (texts.iter())
        .find(|(t, _)| t == collection_choice::COLLECTION)
        .unwrap();
    let (_, value) = (texts.iter())
        .find(|(t, r)| t == long && (r.center().y - label.center().y).abs() < 4.0)
        .unwrap();
    assert!(value.left() > label.right(), "{label:?} {value:?}");
}

#[test]
fn the_style_section_sets_the_reference_scale() {
    use vale_app::ui::pad::rules::{REFERENCE_SCALE, USE_CURRENT_SCALE};
    for size in [BOARDS[0], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let rivers = vector(&h, "Rivers");
        let reference = |h: &Pad| h.state().doc.entry(rivers).unwrap().style.reference_scale;
        open_panel(&mut h, "Layers");
        tap(&mut h, "Open Rivers");
        assert_eq!(reference(&h), None, "{what}");

        type_scrolled_keys(&mut h, REFERENCE_SCALE, "5000000");
        assert_eq!(reference(&h), Some(5_000_000.0), "{what}");
        check_controls(&h, &format!("{what} with a reference scale"));
        if size == BOARDS[0] {
            scroll_to_control(&mut h, USE_CURRENT_SCALE);
            screenshot::save(&mut h, "pad-reference-scale");
        }

        // The button takes the scale of the globe.
        scroll_to_control(&mut h, USE_CURRENT_SCALE);
        tap(&mut h, USE_CURRENT_SCALE);
        let state = h.state();
        let current = vale_style::scale_denominator(
            state.doc.project.world.radius_km * 1000.0 / state.globe.radius(),
        );
        assert_eq!(reference(&h), Some(current.round()), "{what}");
    }
}

/// The levels of each texel of the heightmap that the brush paints.
fn brush_levels(h: &Pad) -> Vec<u16> {
    let map = &h.state().globe.map;
    let n = map.face_size();
    let texels = (0..6 * n * n).map(|i| (i / (n * n), i % n, i / n % n));
    texels
        .map(|(face, x, y)| map.get(face, x as i64, y as i64))
        .collect()
}

/// Checks that the stroke ended with no change: the levels are `before`,
/// and the edits are as before the stroke. One undo puts back the ground
/// from before the ocean floor.
fn island_chain_canceled(h: &mut Pad, before: &[u16], edits: u64) {
    h.state_mut().globe.hold_island_erosion(false);
    settle(h);
    let globe = &h.state().globe;
    assert!(globe.finishing().is_none() && !globe.can_cancel_finish());
    assert_eq!(globe.edits(), edits);
    assert!(brush_levels(h) == before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(brush_levels(h) != before);
    assert!(!h.state().globe.can_undo());
    h.run_steps(4);
    assert!(h.query_by_label(panels::CANCEL_FINISH).is_none());
}

#[test]
#[ignore = "gpu"]
fn the_cancel_button_stops_an_island_chain_with_no_change() {
    let _gpu = one_gpu_test();
    let mut h = island_chain_pad((1194.0, 834.0));
    let (before, edits) = (brush_levels(&h), h.state().globe.edits());
    island_chain_waits(&mut h);
    screenshot::save(&mut h, "pad-finish-cancel");
    tap(&mut h, panels::CANCEL_FINISH);
    island_chain_canceled(&mut h, &before, edits);
}

#[test]
#[ignore = "gpu"]
fn the_globe_turns_and_zooms_while_an_island_chain_erodes() {
    use vale_app::globe::Finish;
    let _gpu = one_gpu_test();
    let mut h = island_chain_pad((1194.0, 834.0));
    island_chain_waits(&mut h);
    let c = h.state().globe.rect.center();
    let before = h.state().globe.view;
    drag(&mut h, c, c + vec2(60.0, 0.0), None);
    let turned = h.state().globe.view;
    assert_ne!(turned.rot, before.rot);
    let finger = |h: &mut Pad, id: u64, phase: egui::TouchPhase, pos: Pos2| {
        h.event(egui::Event::Touch {
            device_id: egui::TouchDeviceId(0),
            id: egui::TouchId(id),
            phase,
            pos,
            force: None,
        });
    };
    let (a, b) = (c - vec2(40.0, 0.0), c + vec2(40.0, 0.0));
    let (a2, b2) = (a - vec2(40.0, 0.0), b + vec2(40.0, 0.0));
    finger(&mut h, 1, egui::TouchPhase::Start, a);
    finger(&mut h, 2, egui::TouchPhase::Start, b);
    h.step();
    finger(&mut h, 1, egui::TouchPhase::Move, a2);
    finger(&mut h, 2, egui::TouchPhase::Move, b2);
    h.step();
    finger(&mut h, 1, egui::TouchPhase::End, a2);
    finger(&mut h, 2, egui::TouchPhase::End, b2);
    h.run_steps(3);
    assert!(
        h.state().globe.view.zoom > turned.zoom * 1.5,
        "a pinch zooms"
    );
    // The work goes on, and its capsule shows.
    assert_eq!(h.state().globe.finishing(), Some(Finish::Eroding));
    assert!(control(&h, panels::CANCEL_FINISH).is_some());
    h.state_mut().globe.hold_island_erosion(false);
    settle(&mut h);
    assert!(h.state().globe.finishing().is_none());
}

#[test]
#[ignore = "gpu"]
fn a_tap_of_two_fingers_stops_an_island_chain_with_no_change() {
    let _gpu = one_gpu_test();
    let mut h = island_chain_pad((1194.0, 834.0));
    let (before, edits) = (brush_levels(&h), h.state().globe.edits());
    island_chain_waits(&mut h);
    tap_fingers(&mut h, 2);
    island_chain_canceled(&mut h, &before, edits);
}

/// Pictures of the card of a band: one band with the line off, with the
/// picker page of the fill, with the line colored from the fill, with a
/// custom line color and its picker page, and two bands.
#[test]
fn manual_band_card_pictures() {
    use vale_app::ui::pad::raster::{CUSTOM, FILL_COLOR, FROM_FILL, LINE, LINE_COLOR};
    for size in [BOARDS[0], BOARDS[1]] {
        let tag = format!("{}x{}", size.0, size.1);
        let mut h = painted_pad(size);
        open_height(&mut h);
        open_stops(&mut h);
        let sea = h.state().globe.map.bands.sea().unwrap();
        let index = sea + 2;
        show_stop(&mut h, index);
        tap_handle(&mut h, index);
        screenshot::save(&mut h, &format!("band-card-off-{tag}"));
        tap(&mut h, FILL_COLOR);
        screenshot::save(&mut h, &format!("band-card-fill-{tag}"));
        close_picker(&mut h);
        tap(&mut h, LINE);
        tap(&mut h, FROM_FILL);
        screenshot::save(&mut h, &format!("band-card-from-fill-{tag}"));
        tap(&mut h, CUSTOM);
        screenshot::save(&mut h, &format!("band-card-custom-{tag}"));
        tap(&mut h, LINE_COLOR);
        screenshot::save(&mut h, &format!("band-card-line-{tag}"));
        swipe_band(&mut h, index + 1);
        screenshot::save(&mut h, &format!("band-card-two-{tag}"));
    }
}

#[test]
fn the_steppers_change_the_elevations_and_stop_at_the_range() {
    let (mut h, _) = fit_pad(BOARDS[0]);
    let uniform = h.state().globe.fit_uniform();
    h.state_mut().set_fit_black_m(-20.0);
    h.state_mut().set_fit_white_m(20.0);
    h.run_steps(2);
    fit_tap(&mut h, "Increase Black elevation");
    assert_eq!(fit_input(&h).black_m, -10.0);
    assert_ne!(h.state().globe.fit_uniform(), uniform);
    quick_tap(&mut h, "Increase Black elevation");
    assert_eq!(fit_input(&h).black_m, 0.0);
    // The black point is at 0 m or lower.
    assert!(disabled(&h, "Increase Black elevation"));
    fit_tap(&mut h, "Decrease White elevation");
    quick_tap(&mut h, "Decrease White elevation");
    assert_eq!(fit_input(&h).white_m, 0.0);
    assert!(disabled(&h, "Decrease White elevation"));
    // The white point stops at the top of the range.
    let max = h.state().height_fit.as_ref().unwrap().fit.range.max;
    h.state_mut().set_fit_white_m(max - 10.0);
    h.run_steps(2);
    fit_tap(&mut h, "Increase White elevation");
    assert_eq!(fit_input(&h).white_m, max);
    assert!(disabled(&h, "Increase White elevation"));
    // The sea level stepper moves sea level by a tenth of a percent.
    let sea = fit_input(&h).sea;
    fit_tap(&mut h, "Increase Sea level grey");
    let step = f64::from(fit_input(&h).sea) - f64::from(sea);
    assert!((step - 65.535).abs() < 1.0, "{step}");
}
