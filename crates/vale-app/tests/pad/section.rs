//! The Cross section tool.

use vale_app::globe::math::V3;
use vale_app::ui::pad::{CLEAR_LINE, SECTION};
use vale_app::ui::section::{CLOSE, HARD, PLAIN, SOFT};
use vale_terrain::RockRule;

use crate::*;

/// A pad with land that has a layer of rock, and the rock overlay on.
fn section_pad(size: (f32, f32), safe: [f32; 4]) -> Pad {
    let mut h = safe_pad(size, safe);
    let state = h.state_mut();
    let id = state.add_height();
    assert_eq!(state.set_rock_detail(id, Some(1)), Ok(true));
    raise(state);
    state.globe.preview.rock = true;
    h.run_steps(3);
    assert!(h.state().globe.rock_overlay());
    h
}

/// Brings 1500 m of new rock on each face.
fn raise(state: &mut AppState) {
    let map = &mut state.globe.map;
    let size = map.face_size();
    map.begin_stroke_with(RockRule::New, 1, 0.003);
    for face in 0..6 {
        for i in 0..size * size {
            map.set(face, i % size, i / size, Elevation::default().level(1500.0));
        }
    }
    assert!(map.end_stroke());
}

/// Three places on the lower half of the canvas, from left to right, and a
/// place away from the line between them.
fn places(h: &Pad) -> ([Pos2; 3], Pos2) {
    let mid = h.state().globe.rect.center() + vec2(0.0, 40.0);
    let across = [-80.0, 0.0, 80.0].map(|x| mid + vec2(x, 0.0));
    (across, mid + vec2(0.0, 70.0))
}

fn ends(h: &Pad) -> [Pos2; 2] {
    let globe = &h.state().globe;
    let line = globe.section.line().expect("a line");
    line.map(|end: V3| globe.project(end).unwrap())
}

fn is_at(a: Pos2, b: Pos2) -> bool {
    a.distance(b) < 2.0
}

#[test]
fn the_strip_has_the_cross_section_cell_while_the_rock_overlay_shows() {
    for (size, safe) in measure_screens() {
        let what = format!("{size:?}");
        let mut h = section_pad(size, safe);
        h.state_mut().globe.preview.rock = false;
        h.run_steps(2);
        assert!(control(&h, SECTION).is_none(), "{what}");
        h.state_mut().globe.preview.rock = true;
        for tool in [Tool::Pan, Tool::Brush, Tool::Select, Tool::Measure] {
            h.state_mut().globe.tool = tool;
            h.run_steps(2);
            if control(&h, SECTION).is_none() {
                scroll_column_to_end(&mut h);
            }
            let cell = control(&h, SECTION).unwrap_or_else(|| panic!("{what} {tool:?}"));
            assert!(cell.width() >= 44.0 && cell.height() >= 44.0, "{what}");
        }
        h.state_mut().globe.tool = Tool::Pan;
        h.run_steps(2);
        if control(&h, SECTION).is_none() {
            scroll_column_to_end(&mut h);
        }
        quick_tap(&mut h, SECTION);
        assert_eq!(h.state().globe.tool, Tool::Section, "{what}");
        assert_eq!(toggled(&h, SECTION), Some(true), "{what}");
        assert_ne!(toggled(&h, "Pan"), Some(true), "{what}");
        assert!(disabled(&h, CLEAR_LINE), "{what}");
        // The tool goes away with the overlay.
        h.state_mut().globe.preview.rock = false;
        h.run_steps(2);
        assert_eq!(h.state().globe.tool, Tool::Pan, "{what}");
    }
}

#[test]
fn a_pen_and_a_finger_draw_the_line_and_move_its_ends_and_the_line() {
    for view in WORLD_VIEWS {
        for force in [Some(0.5), None] {
            let what = format!("{view:?} {force:?}");
            let mut h = section_pad(BOARDS[0], [0.0; 4]);
            h.state_mut().globe.world_view = view;
            h.state_mut().globe.tool = Tool::Section;
            h.run_steps(3);
            let ([a, mid, b], off) = places(&h);
            drag(&mut h, a, b, force);
            let [from, to] = ends(&h);
            assert!(is_at(from, a) && is_at(to, b), "{what}: {from} {to}");
            assert!(h.state().section_card.is_some(), "{what}");

            // An end.
            let end = b + vec2(30.0, 30.0);
            drag(&mut h, b, end, force);
            let [from, to] = ends(&h);
            assert!(is_at(from, a) && is_at(to, end), "{what}: {from} {to}");
            drag(&mut h, end, b, force);

            // The whole line.
            let before = h.state().globe.section.line().unwrap();
            drag(&mut h, mid, mid + vec2(0.0, 30.0), force);
            let after = h.state().globe.section.line().unwrap();
            assert!(before[0] != after[0] && before[1] != after[1], "{what}");
            let [from, to] = ends(&h);
            assert!(from.y > a.y + 10.0 && to.y > b.y + 10.0, "{what}");

            // A drag beside the line moves the view and keeps the line.
            let shown = ends(&h);
            drag(&mut h, off, off + vec2(40.0, 0.0), force);
            assert_eq!(h.state().globe.section.line(), Some(after), "{what}");
            assert!(!is_at(ends(&h)[0], shown[0]), "{what}");
        }
    }
}

#[test]
fn two_taps_draw_the_line_and_the_buttons_clear_it() {
    let mut h = section_pad(BOARDS[0], [0.0; 4]);
    h.state_mut().globe.tool = Tool::Section;
    h.run_steps(2);
    let ([a, _, b], _) = places(&h);
    finger_tap_at(&mut h, a);
    assert!(h.state().globe.section.line().is_none());
    finger_tap_at(&mut h, b);
    let [from, to] = ends(&h);
    assert!(is_at(from, a) && is_at(to, b));
    quick_tap(&mut h, CLEAR_LINE);
    assert!(h.state().globe.section.is_empty());
    assert!(h.state().section_card.is_none());

    drag(&mut h, a, b, Some(0.5));
    quick_tap(&mut h, CLOSE);
    assert!(h.state().globe.section.is_empty());
}

#[test]
fn two_fingers_zoom_with_and_without_a_line() {
    let mut h = section_pad(BOARDS[0], [0.0; 4]);
    h.state_mut().globe.tool = Tool::Section;
    h.run_steps(2);
    let ([a, mid, b], _) = places(&h);
    let place = h.state().globe.unproject(a).unwrap();
    let zoom = |h: &mut Pad| {
        let before = h.state().globe.project(place);
        let at = |k: f32| [mid - vec2(20.0 + k, 0.0), mid + vec2(20.0 + k, 0.0)];
        for (k, phase) in [
            (0.0, egui::TouchPhase::Start),
            (12.0, egui::TouchPhase::Move),
        ] {
            finger(h, 1, phase, at(k)[0]);
            h.step();
            finger(h, 2, phase, at(k)[1]);
            h.step();
        }
        for k in 13..40 {
            finger(h, 1, egui::TouchPhase::Move, at(k as f32)[0]);
            finger(h, 2, egui::TouchPhase::Move, at(k as f32)[1]);
            h.step();
        }
        finger(h, 1, egui::TouchPhase::End, at(40.0)[0]);
        finger(h, 2, egui::TouchPhase::End, at(40.0)[1]);
        h.run_steps(3);
        assert_ne!(before, h.state().globe.project(place));
    };
    zoom(&mut h);
    assert!(h.state().globe.section.is_empty());
    drag(&mut h, a, b, Some(0.5));
    let line = h.state().globe.section.line().unwrap();
    zoom(&mut h);
    assert_eq!(h.state().globe.section.line(), Some(line));
}

#[test]
fn the_card_has_the_legend_and_hides_with_the_overlay() {
    for (size, safe) in measure_screens() {
        let what = format!("{size:?}");
        let mut h = section_pad(size, safe);
        h.state_mut().globe.tool = Tool::Section;
        h.run_steps(2);
        let ([a, _, b], _) = places(&h);
        drag(&mut h, a, b, None);
        let card = h.state().section_card.unwrap_or_else(|| panic!("{what}"));
        check_safe(&h, size, safe, &what);
        check_controls(&h, &what);
        let rects = h.state().pad.rects.unwrap();
        assert!(
            !card.intersects(rects.workspace) && !card.intersects(rects.actions),
            "{what}"
        );
        if size == BOARDS[0] {
            assert_eq!(card.top(), rects.workspace.top(), "{what}");
        }
        for name in [SOFT, HARD, PLAIN] {
            let texts = painted_texts(&h);
            let (_, rect) = texts
                .iter()
                .find(|(t, _)| t == name)
                .unwrap_or_else(|| panic!("{what}: {name}"));
            assert!(card.contains_rect(*rect), "{what}: {name} is {rect:?}");
        }
        // A touch on the canvas and the Measure tool show no capsule over the
        // card.
        let ([_, mid, _], off) = places(&h);
        touch(&mut h, egui::TouchPhase::Start, off, None);
        h.run_steps(2);
        let clear = |h: &Pad| {
            let card = h.state().section_card.unwrap();
            let pad = &h.state().pad;
            let capsules = [pad.scale_rect, pad.place_rect, pad.view_rect];
            assert!(
                !capsules.into_iter().flatten().any(|c| c.intersects(card)),
                "{what}"
            );
        };
        clear(&h);
        touch(&mut h, egui::TouchPhase::End, off, None);
        h.state_mut().globe.tool = Tool::Measure;
        h.run_steps(2);
        for at in [off, mid] {
            let dir = h.state().globe.unproject(at).unwrap();
            let (lon, lat) = vale_app::globe::math::dir_to_lonlat(dir);
            h.state_mut().measure.add([lon, lat], true);
        }
        h.run_steps(3);
        assert!(h.state().measure_readout().is_some(), "{what}");
        clear(&h);
        h.state_mut().measure.reset();
        h.state_mut().globe.tool = Tool::Section;
        h.run_steps(3);
        screenshot::save(&mut h, &format!("pad-section-{}", size.0));

        // The line comes back with the overlay.
        h.state_mut().globe.preview.rock = false;
        h.run_steps(2);
        assert!(h.state().section_card.is_none(), "{what}");
        h.state_mut().globe.preview.rock = true;
        h.run_steps(2);
        assert!(h.state().section_card.is_some(), "{what}");
    }
}
