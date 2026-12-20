//! The bands and the stops of a frame.

use crate::*;

#[test]
fn while_an_export_runs_the_form_is_off_and_cancel_stops_the_export() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = export_pad(2, 0);
    let start = |h: &mut Pad| {
        let s = h.state_mut();
        let page = s.doc.project.atlas.pages[0].clone();
        let pages = vec![page; 40];
        let path = dir.path().join("atlas.pdf");
        let options = ExportOptions::default();
        s.atlas_export = Some(PdfExport::new(s.doc.clone(), path, pages, options).unwrap());
        h.run_steps(2);
    };
    start(&mut h);
    assert!(h.state().atlas_export.is_some());
    for name in [export_form::EXPORT, export_form::FORMATS[1], &page_name(1)] {
        assert!(control(&h, name).is_none(), "{name}");
    }
    assert!(
        h.state()
            .atlas_export_progress()
            .unwrap()
            .starts_with("Exporting page")
    );

    tap(&mut h, export_form::CANCEL_EXPORT);
    let actions = std::mem::take(&mut h.state_mut().actions);
    assert_eq!(actions, [Action::CancelExport]);
    h.state_mut().run_action(Action::CancelExport);
    h.run_steps(2);
    assert!(h.state().atlas_export.is_none() && h.state().export_form.is_some());
    assert!(control(&h, export_form::EXPORT).is_some());

    // Cancel in the bar also stops the export, and closes the form.
    start(&mut h);
    tap(&mut h, export_form::CANCEL);
    assert_eq!(h.state().actions, [Action::CancelExport]);
    assert!(h.state().export_form.is_none());
}

#[test]
#[ignore = "gpu"]
fn the_pad_atlas_renders_a_page_with_a_main_frame_and_an_inset() {
    let _gpu = one_gpu_test();
    let prepare = |s: &mut AppState| {
        vale_app::ui::atlas::add_frame(s);
        vale_app::ui::atlas::add_frame(s);
        Ok(())
    };
    let (img, state) =
        vale_app::headless::ui_png_with(labeled_state(), (1194.0, 834.0), 1.0, prepare)
            .unwrap_or_else(|e| panic!("{e}"));
    std::fs::create_dir_all("../../target/app").unwrap();
    img.save("../../target/app/pad-atlas.png").unwrap();
    let place = state.atlas.place.unwrap();
    // The paper is white in the margin of the page.
    let margin = place.to_screen(Point::new(4.0, 50.0));
    let paper = img.get_pixel(margin.x as u32, margin.y as u32).0;
    assert_eq!(paper, [255, 255, 255, 255]);
    let colors: std::collections::HashSet<_> = img.pixels().map(|p| p.0).collect();
    assert!(colors.len() > 50, "{}", colors.len());
}

/// The number of bands of the height layer in the style of the inset map.
fn inset_bands(h: &Pad, layer: LayerId) -> usize {
    raster_style(h, Some(frame(h, 1).map), layer).colors.len()
}

#[test]
fn the_stops_page_of_a_frame_has_the_switch_and_opens_in_frame() {
    use vale_app::ui::pad::Page;
    use vale_app::ui::pad::raster::COLOR_STOPS;
    use vale_app::ui::pad::stops::{ALL_BANDS, IN_FRAME};
    let (mut h, _, _) = frame_stops_pad(45.0);
    screenshot::save(&mut h, "pad-atlas-frame-stops");
    assert_eq!(h.state().atlas.layer_page, Some(Page::Stops));
    assert!(control(&h, IN_FRAME).is_some());
    assert!(control(&h, ALL_BANDS).is_some());
    assert!(!h.state().atlas.stops_all);
    tap(&mut h, ALL_BANDS);
    assert!(h.state().atlas.stops_all);
    // The page opens again on "In frame".
    h.state_mut().atlas.layer_page = None;
    h.run_steps(2);
    scroll_to(&mut h, COLOR_STOPS);
    tap(&mut h, COLOR_STOPS);
    assert_eq!(h.state().atlas.layer_page, Some(Page::Stops));
    assert!(!h.state().atlas.stops_all);
}

#[test]
fn in_frame_the_list_shows_the_bands_of_the_frame_with_their_shares() {
    use vale_app::ui::gradient::band_row;
    use vale_app::ui::pad::stops::{BANDS_ABOVE, BANDS_BELOW, fold_text};
    let (mut h, _, layer) = frame_stops_pad(45.0);
    let count = inset_bands(&h, layer);
    let w = stops_window(&h);
    // The frame shows from about 2100 m to 3300 m.
    assert!((2000.0..2200.0).contains(&w.lo), "{w:?}");
    assert!((3200.0..3400.0).contains(&w.hi), "{w:?}");
    assert!(w.bands.start > 0 && w.bands.len() < count, "{w:?}");
    for i in 0..count {
        assert_eq!(shown(&h, &band_row(i)), w.bands.contains(&i), "{i}");
    }
    let texts = frame_texts(&h);
    let has = |t: &str| texts.iter().any(|(s, _)| s == t);
    assert!(shown(&h, BANDS_BELOW));
    assert!(has(&fold_text(w.bands.start, "below")), "{texts:?}");
    assert_eq!(shown(&h, BANDS_ABOVE), w.bands.end < count);
    if w.bands.end < count {
        assert!(has(&fold_text(count - w.bands.end, "above")));
    }
    assert!(!has("Sea level"));
    // The shares are shares of the frame.
    let rows: Vec<Rect> = (w.bands.clone())
        .map(|i| h.get_by_label(&band_row(i)).rect())
        .collect();
    let shares: Vec<f64> = (texts.iter())
        .filter(|(t, r)| t.ends_with('%') && rows.iter().any(|row| row.contains(r.center())))
        .map(|(t, _)| match t.as_str() {
            "<1%" => 0.5,
            t => t.trim_end_matches('%').parse().unwrap(),
        })
        .collect();
    assert_eq!(shares.len(), w.bands.len(), "{texts:?}");
    let sum: f64 = shares.iter().sum();
    assert!((sum - 100.0).abs() <= shares.len() as f64, "{shares:?}");

    // A tap on a folded row shows all bands.
    tap(&mut h, BANDS_BELOW);
    assert!(h.state().atlas.stops_all);
    for i in 0..count {
        assert!(shown(&h, &band_row(i)), "{i}");
    }
    assert!(!shown(&h, BANDS_BELOW));
}

#[test]
fn in_frame_sea_level_shows_only_when_the_frame_has_land_and_sea() {
    let (h, _, _) = frame_stops_pad(0.0);
    let w = stops_window(&h);
    assert!(w.lo < 0.0 && w.hi > 0.0, "{w:?}");
    assert!(frame_texts(&h).iter().any(|(s, _)| s == "Sea level"));
}

#[test]
fn in_frame_the_histogram_shows_the_values_of_the_frame() {
    use vale_app::ui::pad::stops::HISTOGRAM;
    for lat in [45.0, 0.0] {
        let (h, height, _) = frame_stops_pad(lat);
        let w = stops_window(&h);
        let unit = h.state().doc.project.raster(height).unwrap().unit.clone();
        let text = |v: f64| vale_app::world::value_text(v, w.hi - w.lo, &unit);
        let histogram = h.get_by_label(HISTOGRAM).rect().expand(2.0);
        let texts = frame_texts(&h);
        let below = |t: &str| (texts.iter()).any(|(s, r)| s == t && histogram.contains(r.center()));
        assert!(below(&text(w.lo)), "{lat}: {texts:?}");
        assert!(below(&text(w.hi)), "{lat}: {texts:?}");
        assert_eq!(below("0"), lat == 0.0, "{lat}");
    }
}

#[test]
fn the_bands_of_a_frame_wait_for_the_frame_and_the_finger_to_stop() {
    use vale_app::ui::gradient::band_row;
    use vale_app::ui::pad::stops::{HISTOGRAM, stop_name};
    let (mut h, _, _) = frame_stops_pad(45.0);
    let before = stops_window(&h);
    // A finger holds the histogram while the frame moves south.
    let hold = h.get_by_label(HISTOGRAM).rect().center();
    touch(&mut h, 1, egui::TouchPhase::Start, hold, None);
    h.step();
    look_at(&mut h, -45.0);
    for _ in 0..3 {
        wait_areas(&mut h);
    }
    assert_eq!(stops_window(&h), before);
    touch(&mut h, 1, egui::TouchPhase::End, hold, None);
    h.run_steps(2);
    wait_areas(&mut h);
    let south = stops_window(&h);
    assert!(south.hi < 0.0, "{south:?}");
    assert!(south.bands.end <= before.bands.start, "{south:?}");

    // A stop that a finger drags out of the frame range stays in the list
    // until the finger lifts.
    look_at(&mut h, 45.0);
    h.run_steps(2);
    wait_areas(&mut h);
    let w = stops_window(&h);
    assert_eq!(w.bands, before.bands);
    let low = w.bands.start;
    let stop = low + 1;
    assert!(w.bands.len() >= 2, "{w:?}");
    let from = h.get_by_label(&stop_name(stop)).rect().center();
    let to = from + vec2(0.0, 80.0);
    touch(&mut h, 1, egui::TouchPhase::Start, from, None);
    h.step();
    for i in 1..=8 {
        touch(
            &mut h,
            1,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 8.0),
            None,
        );
        h.step();
    }
    wait_areas(&mut h);
    assert_eq!(stops_window(&h).bands, w.bands);
    assert!(shown(&h, &band_row(low)));
    assert!(shown(&h, &stop_name(stop)));
    touch(&mut h, 1, egui::TouchPhase::End, to, None);
    h.run_steps(3);
    wait_areas(&mut h);
    assert_eq!(stops_window(&h).bands.start, stop);
    assert!(!shown(&h, &band_row(low)));
    assert!(!shown(&h, &stop_name(stop)));
}

#[test]
fn in_frame_fit_colors_only_the_bands_of_the_frame() {
    let (mut h, height, layer) = frame_stops_pad(45.0);
    let w = stops_window(&h);
    let before = h.state_mut().globe.bands_mut(height).unwrap().clone();
    let colors = vec![[200, 40, 40], [220, 180, 40], [250, 250, 200]];
    assert_ne!(colors.len(), w.bands.len());
    open_ramp_card(&mut h, "Frame fit", colors);
    tap(&mut h, &format!("Fit to {} land bands", w.bands.len()));
    let after = raster_style(&h, Some(frame(&h, 1).map), layer);
    let values: Vec<f64> = after.stops.iter().map(|s| s.value).collect();
    let old: Vec<f64> = before.stops().iter().map(|s| s.value).collect();
    assert_eq!(values, old);
    let (a, b) = (w.bands.start, w.bands.end);
    assert_eq!(after.colors[..a], before.colors()[..a]);
    assert_eq!(after.colors[b..], before.colors()[b..]);
    assert_ne!(after.colors[a..b], before.colors()[a..b]);
}

#[test]
fn in_frame_make_spreads_the_bands_over_the_frame_and_keeps_sea_level() {
    use vale_app::ui::TOO_MANY_BANDS;
    let (mut h, height, layer) = frame_stops_pad(0.0);
    let w = stops_window(&h);
    let before = h.state_mut().globe.bands_mut(height).unwrap().clone();
    let old: Vec<f64> = before.stops().iter().map(|s| s.value).collect();
    let (a, b) = (w.bands.start, w.bands.end);
    let colors = vec![
        [20, 60, 160],
        [60, 120, 220],
        [120, 180, 90],
        [200, 160, 90],
    ];
    open_ramp_card(&mut h, "Frame make", colors);
    tap(&mut h, "New");
    tap(&mut h, "Make 4 bands");
    let after = raster_style(&h, Some(frame(&h, 1).map), layer);
    let values: Vec<f64> = after.stops.iter().map(|s| s.value).collect();
    let (lo, hi) = (w.lo.max(old[a]), w.hi.min(old[b]));
    let mut want = old[..=a].to_vec();
    want.extend([lo / 2.0, 0.0, hi / 2.0]);
    want.extend_from_slice(&old[b..]);
    assert_eq!(values.len(), want.len(), "{values:?} {want:?}");
    for (got, want) in values.iter().zip(&want) {
        assert!((got - want).abs() < 1e-6, "{values:?} {want:?}");
    }

    // A layer has at most 32 bands.
    let count = after.colors.len();
    let many: Vec<[u8; 3]> = (0..32).map(|i| [200, 100 + 4 * i as u8, 40]).collect();
    let w = stops_window(&h);
    open_ramp_card(&mut h, "Frame many", many);
    let land = w.bands.end - w.bands.start.max(before.sea().unwrap());
    assert!(count - land + 32 > 32);
    // The card offers only the bands that fit.
    tap(&mut h, "New");
    assert!(control(&h, "Make 32 land bands").is_none());
    let make = h
        .state()
        .pad
        .controls
        .iter()
        .map(|c| c.name.clone())
        .find(|n| n.starts_with("Make ") && n.ends_with(" land bands"))
        .unwrap();
    tap(&mut h, &make);
    assert!(!shown(&h, TOO_MANY_BANDS));
    assert_eq!(inset_bands(&h, layer), 32);
}

#[test]
fn in_frame_area_spacing_uses_the_areas_of_the_frame() {
    use vale_app::areas::FrameKey;
    use vale_app::ui::RampApply;
    use vale_terrain::{Area, Part, Round};
    let (mut h, height, _) = frame_stops_pad(0.0);
    let w = stops_window(&h);
    let before = h.state_mut().globe.bands_mut(height).unwrap().clone();
    // Far outside the frame, the world is at one height inside the values
    // of the frame, so the areas of the world differ from the areas of the
    // frame.
    let map = h.state_mut().globe.raster_map_mut(height).unwrap();
    let n = map.face_size();
    for face in 0..6 {
        for (x, y) in (0..n).flat_map(|y| (0..n).map(move |x| (x, y))) {
            if map.texel_dir(face, x, y)[2].asin().to_degrees() > 40.0 {
                map.set(face, x, y, before.level(w.hi / 2.0));
            }
        }
    }
    let colors = vec![[20, 60, 160], [120, 180, 90], [200, 160, 90]];
    h.state_mut().ramps.add("Frame area", colors).unwrap();
    let at = h.state().ramps.list().len() - 1;
    let ramp = h.state().ramps.list()[at].clone();
    let ramp = ramp.colors();
    let record = frame(&h, 1);
    let state = h.state_mut();
    let spec = state.doc.projection(record.map);
    let key = FrameKey::new(&record, spec, state.doc.project.world.radius_km * 1000.0);
    let map = state.globe.value_map(height).unwrap();
    let inside = (state.areas.frame_bins_now(record.id, height, key, map)).unwrap();
    let world = state.areas.bins_now(height, map).unwrap();
    let (count, interval) = (6, 100.0);
    let want = |bins: &[f64]| {
        let area = Area {
            bins,
            round: Round::Interval,
            interval,
            balance: 1.0,
        };
        let range = (w.lo, w.hi);
        let bands = before.painted_by_area(&ramp, Part::All, w.bands.clone(), range, count, &area);
        let bands = bands.unwrap();
        bands.stops().iter().map(|s| s.value).collect::<Vec<f64>>()
    };
    let (frame_want, world_want) = (want(&inside.bins), want(&world));
    assert_ne!(frame_want, world_want);

    let how = RampApply::Area {
        count,
        round: Round::Interval,
        interval,
        balance: 1.0,
    };
    h.state_mut()
        .apply_ramp(height, at, how, Part::All, Some(&w))
        .unwrap();
    let after = h.state_mut().globe.bands_mut(height).unwrap().clone();
    let values: Vec<f64> = after.stops().iter().map(|s| s.value).collect();
    assert_eq!(values, frame_want);
    let (a, b) = (w.bands.start, w.bands.end);
    let new = &values[a + 1..values.len() - (before.stops().len() - b)];
    assert!(new.contains(&0.0), "{new:?}");
    for v in new.iter().filter(|v| **v != 0.0) {
        assert!(w.lo <= *v && *v <= w.hi, "{v} {w:?}");
        assert_eq!(v % interval, 0.0, "{v}");
    }
}

#[test]
fn all_bands_on_the_ramp_card_in_a_frame_changes_the_bands_out_of_the_frame() {
    use vale_app::ui::pad::raster::SCOPE_NAMES;
    for all in [false, true] {
        let (mut h, height, layer) = frame_stops_pad(45.0);
        let w = stops_window(&h);
        let before = h.state_mut().globe.bands_mut(height).unwrap().clone();
        let globe = raster_style(&h, None, layer);
        let sea = before.sea().unwrap();
        open_ramp_card(&mut h, "Scope", LAND_RAMP.to_vec());
        if all {
            tap(&mut h, SCOPE_NAMES[1]);
        }
        tap(&mut h, "New");
        tap(&mut h, "Make 3 land bands");
        let after = raster_style(&h, Some(frame(&h, 1).map), layer);
        let (a, b) = (w.bands.start, w.bands.end);
        let old = before.colors();
        if all {
            assert_eq!(after.colors.len(), sea + 3, "{all}");
            assert_eq!(after.colors[..sea], old[..sea]);
            assert_eq!(after.colors[sea..], LAND_RAMP);
        } else {
            let tail = old.len() - b;
            assert_eq!(after.colors[..a], old[..a]);
            assert_eq!(after.colors[after.colors.len() - tail..], old[b..]);
        }
        assert_eq!(raster_style(&h, None, layer), globe, "{all}");
    }
}

#[test]
fn fit_stops_to_frame_shows_only_in_frame() {
    use vale_app::ui::pad::raster::{FIT_TO_FRAME, RESET_STOPS};
    use vale_app::ui::pad::stops::ALL_BANDS;
    let (mut h, _, _) = frame_stops_pad(45.0);
    scroll_to(&mut h, FIT_TO_FRAME);
    assert!(control(&h, FIT_TO_FRAME).is_some());
    tap(&mut h, ALL_BANDS);
    scroll_to(&mut h, RESET_STOPS);
    assert!(control(&h, FIT_TO_FRAME).is_none());
    assert!(h.query_by_label(FIT_TO_FRAME).is_none());
}

#[test]
fn fit_stops_to_frame_keeps_sea_level_on_a_frame_across_it() {
    use vale_app::ui::pad::raster::FIT_TO_FRAME;
    let (mut h, height, layer) = frame_stops_pad(0.0);
    let w = stops_window(&h);
    assert!(w.lo < 0.0 && 0.0 < w.hi, "{w:?}");
    let before = h.state_mut().globe.bands_mut(height).unwrap().clone();
    let globe = raster_style(&h, None, layer);
    let old = inset_values(&h, layer);
    scroll_to(&mut h, FIT_TO_FRAME);
    tap(&mut h, FIT_TO_FRAME);
    let style = raster_style(&h, Some(frame(&h, 1).map), layer);
    assert_eq!(style.colors, before.colors());
    let new = inset_values(&h, layer);
    assert_eq!(new.len(), old.len());
    let last = old.len() - 1;
    assert_eq!((new[0], new[last]), (old[0], old[last]));
    let sea = before.sea().unwrap();
    assert_eq!(new[sea], 0.0);
    let (min, max) = (old[0], old[last]);
    for i in (1..last).filter(|&i| i != sea) {
        let (got, want) = match i < sea {
            true => (new[i] / w.lo, old[i] / min),
            false => (new[i] / w.hi, old[i] / max),
        };
        assert!((got - want).abs() < 1e-9, "{i}: {old:?} {new:?}");
        assert!((w.lo..=w.hi).contains(&new[i]), "{i}: {new:?}");
    }
    assert_eq!(raster_style(&h, None, layer), globe);
}

#[test]
fn fit_stops_to_frame_moves_only_the_land_on_a_land_frame() {
    use vale_app::ui::pad::raster::FIT_TO_FRAME;
    let (mut h, height, layer) = frame_stops_pad(45.0);
    let w = stops_window(&h);
    let sea = h
        .state_mut()
        .globe
        .bands_mut(height)
        .unwrap()
        .sea()
        .unwrap();
    let old = inset_values(&h, layer);
    scroll_to(&mut h, FIT_TO_FRAME);
    tap(&mut h, FIT_TO_FRAME);
    let new = inset_values(&h, layer);
    let last = old.len() - 1;
    assert_eq!(new[..=sea], old[..=sea]);
    assert_eq!(new[last], old[last]);
    for i in sea + 1..last {
        let got = (new[i] - w.lo) / (w.hi - w.lo);
        let want = old[i] / old[last];
        assert!((got - want).abs() < 1e-9, "{i}: {old:?} {new:?}");
    }
}

#[test]
fn fit_stops_to_frame_is_one_undo_step() {
    use vale_app::ui::pad::raster::FIT_TO_FRAME;
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("project.gpkg");
    let mut s = state();
    s.session = Some(Session::open(&path, &mut s.doc).unwrap());
    let mut h = pad_with(s, BOARDS[0]);
    add_frame(&mut h);
    add_frame(&mut h);
    h.state_mut().save_waiting().unwrap();
    let (mut h, _, layer) = frame_stops_on(h, 45.0);
    h.state_mut().save_waiting().unwrap();
    let old = inset_values(&h, layer);
    scroll_to(&mut h, FIT_TO_FRAME);
    tap(&mut h, FIT_TO_FRAME);
    h.state_mut().save_waiting().unwrap();
    assert_ne!(inset_values(&h, layer), old);
    tap(&mut h, "Undo");
    assert_eq!(inset_values(&h, layer), old);
}

#[test]
fn the_bar_of_the_style_section_of_a_frame_shows_the_bands_of_the_frame() {
    use vale_app::ui::pad::raster::COLOR_STOPS;
    let (mut h, height, _) = frame_stops_pad(45.0);
    h.state_mut().atlas.layer_page = None;
    h.run_steps(2);
    scroll_to(&mut h, COLOR_STOPS);
    let w = stops_window(&h);
    let bands = h.state_mut().globe.bands_mut(height).unwrap().clone();
    let stops = bands.stops();
    assert!(
        w.bands.start > 0 && w.bands.end < bands.colors().len(),
        "{w:?}"
    );
    let (lo, hi) = (stops[w.bands.start].value, stops[w.bands.end].value);
    let texts = frame_texts(&h);
    let has = |t: &str| texts.iter().any(|(s, _)| s == t);
    let text = |v: f64, span: f64| vale_app::world::value_text(v, span, "m");
    assert!(has(&text(lo, hi - lo)), "{texts:?}");
    assert!(has(&text(hi, hi - lo)), "{texts:?}");
    let span = bands.max() - bands.min();
    assert!(!has(&text(bands.min(), span)), "{texts:?}");
    assert!(!has(&text(bands.max(), span)), "{texts:?}");
    assert!(!has("Sea level"), "{texts:?}");
}

/// Asserts that each run of text of the key `id` is inside its box.
fn assert_texts_inside(h: &mut Pad, id: vale_store::FurnitureId) {
    let rect = rect_of(h.state().doc.project.atlas.furniture(id).unwrap());
    let pt = vale_app::atlas::PT_PER_MM;
    let (left, right) = (rect.x0 * pt, rect.x1 * pt);
    let runs = key_runs(h, id);
    assert!(!runs.is_empty());
    for (text, x0, x1) in runs {
        assert!(
            x0 >= left - 1e-6 && x1 <= right + 1e-6,
            "{text}: {x0}..{x1} in {left}..{right}"
        );
    }
}

/// The text of the values of a strip from `from` to `to`: depths with no
/// sign.
fn strip_values(values: &[f64]) -> Vec<String> {
    let text = |v: f64| vale_app::color_key::number_text(v.abs());
    values.iter().map(|&v| text(v)).collect()
}

#[test]
fn in_frame_the_strip_has_closed_ends_at_the_bands_of_the_frame() {
    let (mut h, layer, id) = frame_key_pad(45.0, vale_store::KeyLayout::Strip);
    let w = stops_window(&h);
    let values = inset_values(&h, layer);
    // Only land: one row, closed at both ends.
    let mut want = strip_values(&values[w.bands.start..=w.bands.end]);
    want.push("meters".to_string());
    assert_eq!(key_texts(&mut h, id), want);

    // Land and sea: a row for each, split at sea level.
    let (mut h, layer, id) = frame_key_pad(0.0, vale_store::KeyLayout::Strip);
    screenshot::save(&mut h, "pad-atlas-color-key-in-frame");
    let w = stops_window(&h);
    let values = inset_values(&h, layer);
    let sea = values.iter().position(|v| *v == 0.0).unwrap();
    assert!(w.bands.start < sea && sea < w.bands.end, "{w:?}");
    let mut want = strip_values(&values[w.bands.start..=sea]);
    want.push("meters".to_string());
    want.extend(strip_values(&values[sea..=w.bands.end]));
    want.push("meters".to_string());
    assert_eq!(key_texts(&mut h, id), want);
    // The values at the closed ends of both rows stay inside the key, also
    // in a narrow key.
    assert_texts_inside(&mut h, id);
    let s = h.state_mut();
    s.doc.project.atlas.furniture_mut(id).unwrap().rect = [10.0, 10.0, 40.0, 60.0];
    assert_texts_inside(&mut h, id);
}
