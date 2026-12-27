//! The rock stacks of the prototype in the app: real strokes, undo, and Erode.

use crate::*;

use vale_app::settings::Feature;
use vale_app::ui::Layout;

fn turn_on(h: &mut Harness<'static, AppState>) {
    let settings = &mut h.state_mut().settings;
    settings.set_feature(Feature::RockStack, true).unwrap();
    h.run_steps(2);
    assert!(h.state().globe.map.has_rock_stack());
}

/// The harness of the uplift tests, with land 300 m high for a folds stroke.
fn stroke_harness(folds: bool) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    if folds {
        let map = &mut h.state_mut().globe.map;
        map.fill(Elevation::default().level(300.0));
        map.set_undo_steps(false);
        map.set_undo_steps(true);
        h.run_steps(2);
    }
    h
}

/// The rock type at the surface of each cell.
fn types(h: &Harness<'static, AppState>) -> Vec<u8> {
    let map = &h.state().globe.map;
    let mut out = Vec::new();
    let mut index = 0;
    let n = map.face_size() / vale_terrain::ROCK_STACK_CELL;
    while out.len() < 6 * n * n {
        out.extend(map.rock_stack_types(index).unwrap());
        index += 1;
    }
    out
}

/// Paints a stroke, and saves it if there is a project file.
fn saved_stroke(h: &mut Harness<'static, AppState>, folds: bool) {
    if folds {
        choose_mode(h, Mode::Folds);
        pen_line(h, |_| {});
        settle(h);
    } else {
        uplift_stroke(h);
    }
    if h.state().session.is_some() {
        h.state_mut().save_waiting().unwrap();
        h.run_steps(2);
    }
}

/// Paints an uplift stroke and a second stroke that each bring new rock, and
/// undoes and redoes the second one with `step`. With `folds`, the second stroke
/// is a folds stroke.
fn check_undo(
    h: &mut Harness<'static, AppState>,
    folds: bool,
    mut step: impl FnMut(&mut Harness<'static, AppState>, bool),
) {
    let plain = types(h);
    saved_stroke(h, false);
    let first = (types(h), all_levels(h));
    // The old rock stays at the surface of land.
    assert_eq!(first.0 == plain, folds);
    assert!(folds || first.0.iter().any(|&t| (1..12).contains(&t)));
    saved_stroke(h, folds);
    let second = (types(h), all_levels(h));
    assert!(second.1 != first.1);
    assert!(second.0 != first.0);
    step(h, false);
    assert!((types(h), all_levels(h)) == first);
    step(h, true);
    assert!((types(h), all_levels(h)) == second);
}

#[test]
#[ignore = "gpu"]
fn a_stroke_brings_rock_that_undo_and_redo_follow() {
    let _gpu = one_gpu_test();
    for folds in [false, true] {
        let mut h = stroke_harness(folds);
        turn_on(&mut h);
        check_undo(&mut h, folds, |h, redo| {
            let globe = &mut h.state_mut().globe;
            assert!(if redo { globe.redo() } else { globe.undo() });
            h.run_steps(2);
        });
    }
}

#[test]
#[ignore = "gpu"]
fn undo_through_the_project_file_brings_back_the_rock() {
    let _gpu = one_gpu_test();
    for folds in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let mut h = stroke_harness(folds);
        let state = h.state_mut();
        let path = dir.path().join("project.gpkg");
        state.session = Some(Session::open(&path, &mut state.doc).unwrap());
        state.save_waiting().unwrap();
        h.run_steps(2);
        turn_on(&mut h);
        check_undo(&mut h, folds, |h, redo| {
            let state = h.state_mut();
            if redo {
                state.redo()
            } else {
                state.undo()
            }
            for _ in 0..200 {
                h.step();
                std::thread::sleep(std::time::Duration::from_millis(2));
            }
        });
    }
}

#[test]
#[ignore = "gpu"]
fn cancel_stops_a_folds_stroke_with_no_change() {
    let _gpu = one_gpu_test();
    let mut h = stroke_harness(true);
    turn_on(&mut h);
    choose_mode(&mut h, Mode::Folds);
    let globe = &mut h.state_mut().globe;
    globe.finish_show = std::time::Duration::ZERO;
    globe.set_rivers_sync(false);
    let edits = globe.edits();
    let before = (types(&h), all_levels(&h));
    pen_line(&mut h, |_| {});
    let globe = &mut h.state_mut().globe;
    assert!(globe.can_cancel_finish());
    globe.cancel_finish();
    run_until_idle(&mut h);
    assert_eq!(h.state().globe.edits(), edits);
    assert!(!h.state().globe.can_undo());
    assert!((types(&h), all_levels(&h)) == before);
}

#[test]
fn only_the_experiment_has_the_folds_mode() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    assert!(h.query_by_label("Folds").is_none());
    // A mode from the settings of the last run.
    h.state_mut().globe.brush.mode = Mode::Folds;
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Range);
    let settings = &mut h.state_mut().settings;
    settings.set_feature(Feature::RockStack, true).unwrap();
    h.run_steps(2);
    h.get_by_label("Folds").click();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Folds);
    for name in ["Uplift", "Fold height", "Intensity", "Skew", "Erosion"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    let settings = &mut h.state_mut().settings;
    settings.set_feature(Feature::RockStack, false).unwrap();
    h.run_steps(2);
    assert_eq!(h.state().globe.brush.mode, Mode::Range);
}

#[test]
#[ignore = "gpu"]
fn erode_reads_the_rock_stacks() {
    let _gpu = one_gpu_test();
    let run = |stack: bool| {
        let mut h = uplift_harness();
        turn_on(&mut h);
        let ground = uplift_stroke(&mut h);
        if !stack {
            let settings = &mut h.state_mut().settings;
            settings.set_feature(Feature::RockStack, false).unwrap();
            h.run_steps(2);
        }
        choose_mode(&mut h, Mode::Erode);
        (ground, pen_stroke_on_the_equator(&mut h))
    };
    let (rock, plain) = (run(true), run(false));
    assert!(rock.0 == plain.0);
    assert!(rock.1 != plain.1);
}

#[test]
#[ignore = "gpu"]
fn the_rock_colors_show_on_land_and_are_not_in_the_project() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    turn_on(&mut h);
    uplift_stroke(&mut h);
    for layout in [Layout::Plain, Layout::Desktop, Layout::Pad] {
        h.state_mut().layout = layout;
        h.state_mut().rock_colors = false;
        h.run_steps(20);
        let off = canvas_image(&mut h);
        h.get_by_label("Rock colors").click();
        h.run_steps(20);
        assert!(h.state().rock_colors, "{layout:?}");
        assert!(canvas_image(&mut h) != off, "{layout:?}");
    }
    assert!(h.state().doc.project.images().is_empty());
}
