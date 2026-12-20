//! The symbol library and the line widths.

use crate::*;

#[test]
fn a_width_drag_and_a_color_drag_redraw_and_are_one_undo_step_each() {
    use vale_app::ui::pad::rules::{STROKE_COLOR, STROKE_WIDTH};
    let size = BOARDS[1];
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(size, dir.path());
    let rivers = vector(&h, "Rivers");
    let stroke = |h: &Pad| rules(h, rivers)[0].stroke().unwrap();
    let before = stroke(&h);
    open_rule(&mut h, "Rivers", "Default");
    save_frames(&mut h);
    let saved = saves(&h);

    // A tap on the plus button of the width changes the style that the map
    // draws, and it saves once.
    scrolled_step(&mut h, STROKE_WIDTH, true);
    save_frames(&mut h);
    let width = stroke(&h).width;
    assert!(width > before.width, "{width}");
    assert_eq!(saves(&h), saved + 1);

    // Each step of a drag changes the style that the map draws, and the
    // drag saves once.
    let held = |h: &mut Pad, name: &str, from: f32, to: f32, value: &dyn Fn(&Pad) -> f64| {
        let rect = control(h, name).unwrap();
        let y = rect.center().y;
        let (from, to) = (pos2(rect.left() + from, y), pos2(rect.left() + to, y));
        touch(h, egui::TouchPhase::Start, from, None);
        step_and_save(h, true);
        let mut values = vec![value(h)];
        for i in 1..=6 {
            let at = from.lerp(to, i as f32 / 6.0);
            touch(h, egui::TouchPhase::Move, at, None);
            step_and_save(h, true);
            values.push(value(h));
        }
        touch(h, egui::TouchPhase::End, to, None);
        save_frames(h);
        values.dedup();
        values
    };
    scroll_to_control(&mut h, STROKE_COLOR);
    tap(&mut h, STROKE_COLOR);
    let shade = format!("{STROKE_COLOR} shade");
    scroll_to_control(&mut h, &shade);
    save_frames(&mut h);
    let saved = saves(&h);
    let rect = control(&h, &shade).unwrap();
    let reds = held(&mut h, &shade, 10.0, rect.width() - 10.0, &|h| {
        f64::from(stroke(h).color.r) + 256.0 * f64::from(stroke(h).color.g)
    });
    assert!(reds.len() >= 4, "{reds:?}");
    assert_eq!(saves(&h), saved + 1);

    tap(&mut h, "Undo");
    assert_eq!(stroke(&h).width, width);
    tap(&mut h, "Undo");
    assert_eq!(stroke(&h), before);
}

#[test]
fn the_symbol_page_of_an_empty_library_adds_an_svg_file() {
    use vale_app::ui::pad::geometry::TOUCH;
    use vale_app::ui::pad::rules::{ADD_SYMBOL, NO_SYMBOLS, SVG_SYMBOL, SYMBOL};
    let dir = tempfile::tempdir().unwrap();
    for size in [BOARDS[1], BOARDS[3]] {
        let what = format!("{size:?}");
        let mut h = pad(size);
        let places = vector(&h, "Places");
        let symbol = |h: &Pad| rules(h, places)[0].symbol().cloned();
        open_rule(&mut h, "Places", "Default");
        scroll_to_control(&mut h, SVG_SYMBOL);
        tap(&mut h, SVG_SYMBOL);
        assert_eq!(h.state().pad.page, Some(Page::Symbols(0)), "{what}");
        assert!(h.query_by_label(NO_SYMBOLS).is_some(), "{what}");
        let button = control(&h, ADD_SYMBOL).unwrap_or_else(|| panic!("{what}: no button"));
        assert!(button.height() >= TOUCH, "{what}: {button:?}");
        let card = panel(&h, Panel::Layers).unwrap();
        assert!(
            button.left() >= card.left() + 8.0 && button.right() <= card.right() - 8.0,
            "{what}: {button:?} {card:?}"
        );
        check_controls(&h, &format!("{what} with no symbols"));
        screenshot::save(&mut h, &format!("pad-symbols-empty-{}", size.0));
        tap(&mut h, ADD_SYMBOL);
        assert!(
            h.state().actions.contains(&Action::AddSymbolDialog),
            "{what}"
        );
        assert!(symbol(&h).is_none(), "{what}");

        // The file that the user picks shows as a tile, with a note.
        let file = dir.path().join("tree.svg");
        std::fs::write(&file, common::svg("tree")).unwrap();
        h.state_mut().run_action(Action::AddSymbol(file));
        h.run_steps(3);
        assert!(h.query_by_label("Added symbol tree").is_some(), "{what}");
        assert!(h.query_by_label(NO_SYMBOLS).is_none(), "{what}");
        assert!(control(&h, "tree").is_some(), "{what}");
        assert!(symbol(&h).is_none(), "{what}");

        // The back button keeps the circle.
        tap(&mut h, "Back to Default");
        assert_eq!(h.state().pad.page, Some(Page::Rule(0)), "{what}");
        assert!(symbol(&h).is_none(), "{what}");
        assert!(control(&h, SYMBOL).is_none(), "{what}");
    }
}

#[test]
fn a_start_width_drag_is_one_undo_step() {
    use vale_app::ui::pad::rules::{TAPER, TAPER_START};
    use vale_style::StrokeKind;
    let dir = tempfile::tempdir().unwrap();
    let mut h = saved_pad(BOARDS[1], dir.path());
    let rivers = vector(&h, "Rivers");
    let kind = |h: &Pad| rules(h, rivers)[0].stroke().unwrap().kind;
    open_rule(&mut h, "Rivers", "Default");
    scroll_to_control(&mut h, TAPER);
    tap(&mut h, TAPER);
    scroll_to_control(&mut h, TAPER_START);
    save_frames(&mut h);
    let saved = saves(&h);
    let rect = control(&h, TAPER_START).unwrap();
    let y = rect.center().y;
    let (from, to) = (pos2(rect.left() + 100.0, y), pos2(rect.left() + 200.0, y));
    touch(&mut h, egui::TouchPhase::Start, from, None);
    step_and_save(&mut h, true);
    let mut starts = Vec::new();
    for i in 1..=6 {
        touch(
            &mut h,
            egui::TouchPhase::Move,
            from.lerp(to, i as f32 / 6.0),
            None,
        );
        step_and_save(&mut h, true);
        if let StrokeKind::Taper { start } = kind(&h) {
            starts.push(start);
        }
    }
    touch(&mut h, egui::TouchPhase::End, to, None);
    save_frames(&mut h);
    starts.dedup();
    assert!(starts.len() >= 4, "{starts:?}");
    assert!(starts.is_sorted(), "{starts:?}");
    assert_eq!(saves(&h), saved + 1);

    // One undo takes back the whole drag, and the next takes back the taper.
    tap(&mut h, "Undo");
    assert_eq!(kind(&h), StrokeKind::taper());
    tap(&mut h, "Undo");
    assert_eq!(kind(&h), StrokeKind::Solid);
}
