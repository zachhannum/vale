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

/// Paints an uplift stroke, and saves it if there is a project file.
fn saved_stroke(h: &mut Harness<'static, AppState>) {
    uplift_stroke(h);
    if h.state().session.is_some() {
        h.state_mut().save_waiting().unwrap();
        h.run_steps(2);
    }
}

/// Paints two uplift strokes that bring new rock, and undoes and redoes the
/// second one with `step`.
fn check_undo(
    h: &mut Harness<'static, AppState>,
    mut step: impl FnMut(&mut Harness<'static, AppState>, bool),
) {
    let plain = types(h);
    saved_stroke(h);
    let first = types(h);
    assert!(first != plain);
    assert!(first.iter().any(|&t| (1..12).contains(&t)));
    saved_stroke(h);
    let second = types(h);
    assert!(second != first);
    step(h, false);
    assert!(types(h) == first);
    step(h, true);
    assert!(types(h) == second);
}

#[test]
#[ignore = "gpu"]
fn an_uplift_stroke_brings_rock_that_undo_and_redo_follow() {
    let _gpu = one_gpu_test();
    let mut h = uplift_harness();
    turn_on(&mut h);
    check_undo(&mut h, |h, redo| {
        let globe = &mut h.state_mut().globe;
        assert!(if redo { globe.redo() } else { globe.undo() });
        h.run_steps(2);
    });
}

#[test]
#[ignore = "gpu"]
fn undo_through_the_project_file_brings_back_the_rock() {
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.session = Some(Session::open(&dir.path().join("project.gpkg"), &mut state.doc).unwrap());
    state.save_waiting().unwrap();
    h.run_steps(2);
    turn_on(&mut h);
    check_undo(&mut h, |h, redo| {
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
