//! The held areas of the mountains and the island modes.

use vale_terrain::{LevelsPreset, TaperCurve};

use super::rock::{differing, overlay_image};
use crate::*;

#[test]
fn the_tool_bar_has_the_area_paint_of_the_mountains_the_island_and_the_basin() {
    use vale_app::ui::panels::AREA_PAINTS;
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    // Each button of the area paint shows once, in the tool bar above the
    // globe, and the brush panel has none.
    let buttons = |h: &Harness<'static, AppState>| {
        let top = h.state().globe.rect.top();
        AREA_PAINTS
            .iter()
            .filter(|(_, name)| {
                let nodes: Vec<_> = h.query_all_by_label(name).collect();
                assert!(nodes.len() <= 1, "{name}");
                nodes.iter().any(|n| n.rect().bottom() <= top)
            })
            .count()
    };
    assert_eq!(buttons(&h), 0);
    for (mode, count) in [
        (Mode::Basin, 3),
        (Mode::Island, 2),
        (Mode::Mountains, 2),
        (Mode::Tilt, 2),
        (Mode::Land, 2),
    ] {
        h.state_mut().globe.brush.mode = mode;
        h.state_mut().globe.brush.area_paint = AreaPaint::Add;
        h.run_steps(2);
        assert_eq!(buttons(&h), count, "{mode:?}");
        let (paint, name) = AREA_PAINTS[count - 1];
        h.get_by_label(name).click();
        h.run_steps(2);
        assert_eq!(h.state().globe.brush.area_paint, paint, "{mode:?}");
    }
    h.state_mut().globe.tool = Tool::Pan;
    h.run_steps(2);
    assert_eq!(buttons(&h), 0);
}

#[test]
#[ignore = "gpu"]
fn an_area_stroke_makes_a_held_basin_with_a_main_river() {
    let _gpu = one_gpu_test();
    let mut h = basin_harness(7);
    let ground = h.state().globe.map.snapshot();
    let before = (all_levels(&h), canvas_image(&mut h));
    // The band shows while the pen paints.
    let mut band = false;
    pen_line_of(&mut h, basin_area_samples(), |h| {
        std::thread::sleep(std::time::Duration::from_millis(5));
        let preview = h.state().globe.area_preview().expect("the band");
        band |= !preview.band.is_empty();
    });
    assert!(band);
    wait_held(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Basin));
    assert_eq!(globe.basin_rivers(), 0);
    let preview = globe.area_preview().expect("the area");
    assert!(!preview.outline.is_empty() && preview.band.is_empty());
    assert!(preview.rivers.is_empty());
    // The held basin shows on the GPU only.
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() != before.1.as_raw());

    h.state_mut().globe.apply_held();
    run_until_idle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.area_preview().is_none());
    // The area with no drawn river gets a main river.
    let cpu = cpu_basin(&h, &ground, &[(AreaPaint::Add, basin_area_samples())], &[]);
    assert!(cpu != before.0);
    assert!(all_levels(&h) == cpu);
    // The basin is one undo step.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
}

/// A harness in the mountains mode on the empty world, with this seed.
fn mountains_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Mountains;
    h.run_steps(2);
    h
}

/// The radius of the brush of the mountains tests, in radians.
const MOUNTAINS_RADIUS: f64 = 0.05;

/// The samples of a mountains stroke along the equator, from `from` to `to`
/// degrees of longitude.
fn mountains_samples(from: f64, to: f64) -> Vec<vale_app::globe::brush::Sample> {
    let steps = ((to - from).abs() * 2.0).ceil() as usize;
    (0..=steps)
        .map(|k| vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(
                from + (to - from) * k as f64 / steps as f64,
                0.0,
            )),
            flow: 0.5,
            radius: MOUNTAINS_RADIUS,
        })
        .collect()
}

/// Paints a mountains stroke from `from` to `to` degrees of longitude, and
/// waits until its area is held with its last build.
fn mountains_stroke(h: &mut Harness<'static, AppState>, from: f64, to: f64) {
    pen_line_of(h, mountains_samples(from, to), |_| {});
    wait_held(h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
}

/// Applies the held area and returns the levels after it.
fn apply_mountains(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    h.state_mut().globe.apply_held();
    settle(h);
    assert!(h.state().globe.holding().is_none());
    all_levels(h)
}

/// Paints a mountains stroke and applies it.
fn applied_mountains(h: &mut Harness<'static, AppState>, from: f64, to: f64) -> Vec<u16> {
    mountains_stroke(h, from, to);
    apply_mountains(h)
}

/// The longitude and the latitude of each texel of `all_levels`, in
/// degrees.
fn texel_places(h: &Harness<'static, AppState>) -> Vec<(f64, f64)> {
    let map = &h.state().globe.map;
    let n = map.face_size();
    (0..6 * n * n)
        .map(|i| vale_terrain::math::dir_to_lonlat(map.texel_dir(i / (n * n), i % n, i / n % n)))
        .collect()
}

#[test]
#[ignore = "gpu"]
fn a_held_mountains_area_goes_into_the_heightmap_at_apply_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    // The texels of the builds go to the GPU while the pen paints, and the
    // globe shows the outline of the area and the band.
    let mut built = 0;
    pen_line_of(&mut h, mountains_samples(0.0, 20.0), |h| {
        let globe = &h.state().globe;
        built = built.max(globe.stats.last().unwrap().stamps.count);
        assert!(
            !globe
                .area_preview()
                .expect("the outline of the area")
                .band
                .is_empty()
        );
    });
    assert!(built > 0);
    wait_held(&mut h);
    // The held mountains show on the GPU only, and the outline stays.
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Mountains));
    let preview = globe.area_preview().expect("the area");
    assert!(!preview.outline.is_empty() && preview.band.is_empty());
    assert!(all_levels(&h) == before.0);
    let held = canvas_image(&mut h);
    assert!(held.as_raw() != before.1.as_raw());
    // A second stroke changes the held area.
    mountains_stroke(&mut h, 18.0, 30.0);
    assert!(all_levels(&h) == before.0);
    let after = apply_mountains(&mut h);
    let changed = after.iter().zip(&before.0).filter(|(a, b)| a != b);
    assert!(changed.count() > 100);
    assert!(h.state().globe.area_preview().is_none());

    // One undo puts back the ground from before the first stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
}

#[test]
#[ignore = "gpu"]
fn discard_or_undo_puts_back_the_ground_of_a_held_mountains_area_with_no_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    mountains_stroke(&mut h, 0.0, 20.0);
    mountains_stroke(&mut h, 18.0, 30.0);
    h.state_mut().globe.discard_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.area_preview().is_none());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    // An undo discards a held area too.
    mountains_stroke(&mut h, 0.0, 20.0);
    assert!(h.state_mut().globe.undo());
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

/// A harness in the Levels mode over applied mountains, with the levels
/// after the mountains.
fn levels_harness() -> (Harness<'static, AppState>, Vec<u16>) {
    let mut h = mountains_harness(7);
    let raised = applied_mountains(&mut h, 0.0, 20.0);
    let brush = &mut h.state_mut().globe.brush;
    brush.mode = Mode::Levels;
    brush.set_levels_preset(LevelsPreset::Compress);
    brush.set_levels_high(300.0, None);
    h.run_steps(2);
    (h, raised)
}

/// Paints a levels stroke from `from` to `to` degrees of longitude, and
/// waits until its area is held with its last build.
fn levels_stroke(h: &mut Harness<'static, AppState>, from: f64, to: f64) {
    pen_line_of(h, mountains_samples(from, to), |_| {});
    wait_held(h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Levels));
}

#[test]
#[ignore = "gpu"]
fn a_held_levels_area_goes_into_the_heightmap_at_apply_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let (mut h, raised) = levels_harness();
    let image = canvas_image(&mut h);
    levels_stroke(&mut h, 2.0, 12.0);
    // The held area shows on the GPU only, with its outline.
    let preview = h.state().globe.area_preview().expect("the area");
    assert!(!preview.outline.is_empty() && preview.band.is_empty());
    assert!(all_levels(&h) == raised);
    assert!(canvas_image(&mut h).as_raw() != image.as_raw());
    // A second stroke changes the held area.
    levels_stroke(&mut h, 10.0, 18.0);
    assert!(all_levels(&h) == raised);
    let after = apply_mountains(&mut h);
    // The ground inside goes down, and no texel goes up.
    assert!(lowered(&raised, &after) > 0);
    let changed = after.iter().zip(&raised).filter(|(a, b)| a != b);
    assert!(changed.count() > 100);
    assert!(h.state().globe.area_preview().is_none());

    // One undo puts back the mountains.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == raised);
    assert!(canvas_image(&mut h).as_raw() == image.as_raw());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
}

#[test]
#[ignore = "gpu"]
fn discard_puts_back_the_ground_of_a_held_levels_area_with_no_undo_step() {
    let _gpu = one_gpu_test();
    let (mut h, raised) = levels_harness();
    let image = canvas_image(&mut h);
    levels_stroke(&mut h, 2.0, 12.0);
    levels_stroke(&mut h, 10.0, 18.0);
    h.state_mut().globe.discard_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.area_preview().is_none());
    assert!(all_levels(&h) == raised);
    assert!(canvas_image(&mut h).as_raw() == image.as_raw());
    // The mountains are the one undo step.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_settings_builds_the_held_levels_area_again() {
    let _gpu = one_gpu_test();
    let lower = |h: &mut Harness<'static, AppState>| {
        let brush = &mut h.state_mut().globe.brush;
        brush.set_levels_high(100.0, None);
        brush.levels.curve = TaperCurve::new(&[[0.0, 0.0], [0.4, 0.8]]);
        brush.levels.feather_km = 120.0;
    };
    let (mut h, raised) = levels_harness();
    levels_stroke(&mut h, 2.0, 12.0);
    lower(&mut h);
    h.step();
    assert!(h.state().globe.held_updating());
    wait_held(&mut h);
    assert!(all_levels(&h) == raised);
    let rebuilt = apply_mountains(&mut h);
    // One build with the new settings gives the same result.
    drop(h);
    let (mut h, _) = levels_harness();
    lower(&mut h);
    levels_stroke(&mut h, 2.0, 12.0);
    let direct = apply_mountains(&mut h);
    assert!(rebuilt == direct);
    drop(h);
    let (mut h, _) = levels_harness();
    levels_stroke(&mut h, 2.0, 12.0);
    assert!(apply_mountains(&mut h) != direct);
}

#[test]
#[ignore = "gpu"]
fn a_levels_area_with_a_straight_curve_stays_held_and_then_follows_the_curve() {
    let _gpu = one_gpu_test();
    let (mut h, raised) = levels_harness();
    h.state_mut().globe.brush.reset_levels();
    assert!(h.state().globe.levels_ground().is_none());
    levels_stroke(&mut h, 2.0, 12.0);
    let ground = h.state().globe.levels_ground().expect("the ground");
    assert!(ground.range[1] > ground.range[0] + 1000.0);
    assert!(ground.bins.iter().sum::<u32>() > 100);
    h.run_steps(5);
    assert_eq!(h.state().globe.holding(), Some(Mode::Levels));
    // The presets follow the ground of the area.
    let brush = &mut h.state_mut().globe.brush;
    brush.set_levels_preset(LevelsPreset::Expand);
    let high = brush.levels_high(Some(&ground)).unwrap();
    assert!(high > ground.range[1]);
    h.step();
    wait_held(&mut h);
    let after = apply_mountains(&mut h);
    let top = |levels: &[u16]| levels.iter().copied().max();
    assert!(top(&after) > top(&raised));
    assert!(h.state().globe.levels_ground().is_none());
}

#[test]
#[ignore = "gpu"]
fn apply_of_a_levels_area_with_a_straight_curve_adds_no_undo_step() {
    let _gpu = one_gpu_test();
    let (mut h, raised) = levels_harness();
    h.state_mut().globe.brush.reset_levels();
    levels_stroke(&mut h, 2.0, 12.0);
    assert!(apply_mountains(&mut h) == raised);
    // The mountains are the one undo step.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(!h.state().globe.can_undo());
}

/// A harness in the Tilt mode on a plain with rock layers.
fn tilt_harness() -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let globe = &mut h.state_mut().globe;
    globe.map.fill(Elevation::default().level(300.0));
    globe.map.set_rock_detail(Some(1));
    globe.map.set_undo_steps(false);
    globe.map.set_undo_steps(true);
    globe.brush.mode = Mode::Tilt;
    h.run_steps(2);
    h
}

fn tilt_stroke(h: &mut Harness<'static, AppState>, from: f64, to: f64) {
    pen_line_of(h, mountains_samples(from, to), |_| {});
    wait_held(h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Tilt));
}

/// The table of the types and the cells of the rock.
fn rock_cells(h: &Harness<'static, AppState>) -> impl PartialEq + use<> {
    let rock = h.state().globe.map.rock().unwrap();
    let tiles: Vec<_> = (rock.tiles().into_iter())
        .map(|key| (key, rock.tile(key)))
        .collect();
    (rock.types().clone(), tiles)
}

#[test]
#[ignore = "gpu"]
fn a_held_tilt_is_one_undo_step_of_the_ground_and_the_rock() {
    let _gpu = one_gpu_test();
    let mut h = tilt_harness();
    let before = all_levels(&h);
    let edits = h.state().globe.edits();
    tilt_stroke(&mut h, 0.0, 10.0);
    tilt_stroke(&mut h, 9.0, 16.0);
    // The held tilt changes no ground and no rock of the heightmap.
    assert!(all_levels(&h) == before);
    assert!(h.state().globe.map.rock().unwrap().is_empty());
    assert!(!h.state().globe.preview.rock);
    let after = apply_mountains(&mut h);
    assert!(after != before);
    let globe = &h.state().globe;
    assert_eq!(globe.edits(), edits + 1);
    let rock = globe.map.rock().unwrap().clone();
    assert!(!rock.is_empty());
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(h.state().globe.map.rock().unwrap().is_empty());
    assert!(!h.state().globe.can_undo());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
    assert!(h.state().globe.map.rock().unwrap().same(&rock));
}

#[test]
#[ignore = "gpu"]
fn the_overlay_shows_the_rock_of_held_mountains() {
    let _gpu = one_gpu_test();
    let mut h = tilt_harness();
    h.state_mut().globe.brush.mode = Mode::Mountains;
    pen_line_of(&mut h, mountains_samples(0.0, 10.0), |_| {});
    wait_held(&mut h);
    let ground = overlay_image(&mut h);
    h.state_mut().globe.preview.rock = true;
    let held = overlay_image(&mut h);
    assert!(h.state().globe.map.rock().unwrap().is_empty());
    assert!(differing(&ground, &held) > 200);
    // The rock does not change when the user applies the area. The outline of
    // the area goes away, so the ground tells where to compare.
    apply_mountains(&mut h);
    let applied = overlay_image(&mut h);
    h.state_mut().globe.preview.rock = false;
    let bare = overlay_image(&mut h);
    let (mut rock, mut other) = (0, 0);
    for (((ground, held), bare), applied) in (ground.pixels().zip(held.pixels()))
        .zip(bare.pixels())
        .zip(applied.pixels())
    {
        if ground == bare && held != ground {
            rock += 1;
            other += usize::from((0..3).any(|k| held[k].abs_diff(applied[k]) > 2));
        }
    }
    assert!(rock > 100 && other * 50 < rock, "{other} of {rock}");
}

#[test]
#[ignore = "gpu"]
fn applied_mountains_lay_their_rock_in_one_undo_step() {
    let _gpu = one_gpu_test();
    let run = |influence: f64| {
        let mut h = tilt_harness();
        let brush = &mut h.state_mut().globe.brush;
        (brush.mode, brush.mountains_rock) = (Mode::Mountains, influence);
        h.run_steps(2);
        let before = all_levels(&h);
        pen_line_of(&mut h, mountains_samples(0.0, 10.0), |_| {});
        wait_held(&mut h);
        assert!(h.state().globe.map.rock().unwrap().is_empty());
        let after = apply_mountains(&mut h);
        (h, before, after)
    };
    // The rule for new rock takes a random seed, so equal rock is the rock of
    // the mountains.
    let (h, _, first) = run(0.3);
    assert!(!h.state().globe.map.rock().unwrap().is_empty());
    let rock = rock_cells(&h);
    drop(h);
    let (mut h, before, after) = run(0.3);
    assert!(after == first && rock_cells(&h) == rock);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(h.state().globe.map.rock().unwrap().is_empty());
    drop(h);
    assert!(run(1.0).2 != first);
}

#[test]
#[ignore = "gpu"]
fn a_tilt_with_no_height_and_no_erosion_changes_only_the_rock_and_shows_it() {
    let _gpu = one_gpu_test();
    let mut h = tilt_harness();
    let brush = &mut h.state_mut().globe.brush;
    (brush.tilt_height_m, brush.tilt_erosion) = (0.0, 0.0);
    let before = (all_levels(&h), canvas_image(&mut h));
    tilt_stroke(&mut h, 0.0, 10.0);
    // The overlay shows the rock of the held area.
    assert!(h.state().globe.rock_overlay());
    h.run_steps(4);
    let held = canvas_image(&mut h);
    assert!(held.as_raw() != before.1.as_raw());
    // The user can turn the overlay off, and it stays off.
    h.state_mut().globe.preview.rock = false;
    tilt_stroke(&mut h, 9.0, 16.0);
    assert!(!h.state().globe.rock_overlay());
    let edits = h.state().globe.edits();
    assert!(apply_mountains(&mut h) == before.0);
    assert_eq!(h.state().globe.edits(), edits + 1);
    assert!(!h.state().globe.map.rock().unwrap().is_empty());
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(h.state().globe.map.rock().unwrap().is_empty());
}

#[test]
#[ignore = "gpu"]
fn discard_of_a_held_tilt_changes_nothing() {
    let _gpu = one_gpu_test();
    let mut h = tilt_harness();
    let before = (all_levels(&h), canvas_image(&mut h));
    tilt_stroke(&mut h, 0.0, 10.0);
    h.state_mut().globe.discard_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(all_levels(&h) == before.0);
    assert!(h.state().globe.map.rock().unwrap().is_empty());
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_settings_builds_the_held_tilt_again() {
    let _gpu = one_gpu_test();
    let change = |h: &mut Harness<'static, AppState>| {
        let brush = &mut h.state_mut().globe.brush;
        (brush.tilt_angle, brush.tilt_direction) = (1.0, 45.0);
        (brush.tilt_height_m, brush.tilt_erosion) = (250.0, 0.3);
    };
    same_as_one_tilt(change);
    same_as_one_tilt(|h| h.state_mut().globe.brush.tilt_particles = true);
}

/// Makes sure that a change of the settings of a held tilt gives the same
/// result as one stroke with the new settings.
fn same_as_one_tilt(change: impl Fn(&mut Harness<'static, AppState>)) {
    let mut h = tilt_harness();
    tilt_stroke(&mut h, 0.0, 10.0);
    change(&mut h);
    h.step();
    assert!(h.state().globe.held_updating());
    wait_held(&mut h);
    let rebuilt = (apply_mountains(&mut h), rock_cells(&h));
    drop(h);
    // One stroke with the new settings gives the same result.
    let mut h = tilt_harness();
    change(&mut h);
    tilt_stroke(&mut h, 0.0, 10.0);
    let direct = (apply_mountains(&mut h), rock_cells(&h));
    assert!(rebuilt == direct);
}

/// Prints the times of a large held Levels area: the frames while the
/// pen paints, the last build of each stroke, a change of the settings,
/// and Apply. `VALE_FACE` sets the face size, 8192 by default.
#[test]
#[ignore = "gpu"]
fn manual_times_of_a_large_levels_area() {
    let _gpu = one_gpu_test();
    let mode = Mode::Levels;
    let n: usize = std::env::var("VALE_FACE").map_or(8192, |v| v.parse().unwrap());
    let mut state = state();
    state.globe.set_face_size(n);
    add_height(&mut state);
    let globe = &mut state.globe;
    globe.preview.graticule = false;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.tool = Tool::Brush;
    globe.brush.mode = mode;
    globe.brush.set_levels_high(300.0, None);
    // Rolling ground with relief on face 0, from about -25 to 25 degrees.
    let half = (n as f64 * 0.3) as usize;
    let start = std::time::Instant::now();
    for y in n / 2 - half..n / 2 + half {
        for x in n / 2 - half..n / 2 + half {
            let d = globe.map.texel_dir(0, x, y);
            let meters = 1200.0 + 1000.0 * hills(d, 12.0);
            globe.map.set(0, x, y, Elevation::default().level(meters));
        }
    }
    eprintln!("ground {:?}", start.elapsed());
    let setup = egui_kittest::wgpu::default_wgpu_setup();
    let mut h = headless::ui_harness(state, (1194.0, 834.0), 1.0, setup);
    h.set_render_every_step(true);
    h.run_steps(3);
    let samples = |lat: f64| -> Vec<vale_app::globe::brush::Sample> {
        (0..=60)
            .map(|k| vale_app::globe::brush::Sample {
                dir: Some(lonlat_to_dir(-15.0 + 0.5 * k as f64, lat)),
                flow: 0.5,
                radius: MOUNTAINS_RADIUS,
            })
            .collect()
    };
    for lat in [-6.0, -3.0, 0.0, 3.0, 6.0] {
        eprintln!("--- stroke at {lat}");
        let start = std::time::Instant::now();
        let mut frames = Vec::new();
        h.state_mut().globe.pen_down();
        for sample in samples(lat) {
            let t = std::time::Instant::now();
            h.state_mut()
                .globe
                .pen_sample(sample, std::time::Instant::now());
            h.step();
            frames.push(t.elapsed().as_secs_f64() * 1e3);
            // The pen gives a sample each 1/120 s.
            std::thread::sleep(std::time::Duration::from_millis(8));
        }
        h.state_mut().globe.pen_up();
        h.step();
        let painted = start.elapsed();
        let t = std::time::Instant::now();
        wait_held(&mut h);
        frames.sort_by(f64::total_cmp);
        eprintln!(
            "STROKE {mode:?} paint {painted:?} frames median {:.1} ms max {:.1} ms, last build {:?}",
            frames[frames.len() / 2],
            frames[frames.len() - 1],
            t.elapsed()
        );
    }
    let t = std::time::Instant::now();
    h.state_mut().globe.brush.set_levels_high(600.0, None);
    h.step();
    wait_held(&mut h);
    eprintln!("SETTINGS {mode:?} {:?}", t.elapsed());
    let t = std::time::Instant::now();
    h.state_mut().globe.apply_held();
    settle(&mut h);
    eprintln!("APPLY {mode:?} {:?}", t.elapsed());
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_settings_builds_the_held_mountains_area_again() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 20.0);
    let globe = &mut h.state_mut().globe;
    globe.brush.mountains_height_m = 5000.0;
    globe.brush.mountains_plateau = 0.5;
    h.step();
    assert!(h.state().globe.held_updating());
    wait_held(&mut h);
    let rebuilt = apply_mountains(&mut h);
    // One build with the new settings gives the same result.
    drop(h);
    let mut h = mountains_harness(7);
    let globe = &mut h.state_mut().globe;
    globe.brush.mountains_height_m = 5000.0;
    globe.brush.mountains_plateau = 0.5;
    let direct = applied_mountains(&mut h, 0.0, 20.0);
    assert!(rebuilt == direct);
    drop(h);
    let mut h = mountains_harness(7);
    assert!(applied_mountains(&mut h, 0.0, 20.0) != direct);
}

#[test]
#[ignore = "gpu"]
fn a_stroke_on_an_updating_mountains_area_starts_at_once_and_gives_the_same_result() {
    let _gpu = one_gpu_test();
    let taller = |h: &mut Harness<'static, AppState>| {
        let globe = &mut h.state_mut().globe;
        globe.brush.mountains_height_m = 5000.0;
        globe.brush.mountains_plateau = 0.5;
    };
    // The second stroke waits for each build.
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 20.0);
    taller(&mut h);
    wait_held(&mut h);
    let waited = applied_mountains(&mut h, 18.0, 30.0);
    drop(h);

    // The second stroke starts while the area builds with the new settings.
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 20.0);
    taller(&mut h);
    h.step();
    assert!(h.state().globe.held_updating());
    pen_line_of(&mut h, mountains_samples(18.0, 30.0), |h| {
        assert!(h.state().globe.holding().is_none());
    });
    wait_held(&mut h);
    assert!(apply_mountains(&mut h) == waited);
    drop(h);

    // The second stroke starts before the last build of the first one.
    let direct = applied_mountains_strokes(&[(0.0, 20.0), (18.0, 30.0)]);
    let mut h = mountains_harness(7);
    pen_line_of(&mut h, mountains_samples(0.0, 20.0), |_| {});
    pen_line_of(&mut h, mountains_samples(18.0, 30.0), |h| {
        assert!(h.state().globe.holding().is_none());
    });
    wait_held(&mut h);
    assert!(apply_mountains(&mut h) == direct);
}

/// The levels after these mountains strokes, applied, on a new harness.
fn applied_mountains_strokes(strokes: &[(f64, f64)]) -> Vec<u16> {
    let mut h = mountains_harness(7);
    for &(from, to) in strokes {
        mountains_stroke(&mut h, from, to);
    }
    apply_mountains(&mut h)
}

/// An undo or a redo of the held mountains area, and the frames until its
/// build arrives.
fn mountain_step(h: &mut Harness<'static, AppState>, redo: bool) {
    let globe = &mut h.state_mut().globe;
    assert!(if redo { globe.redo() } else { globe.undo() });
    wait_held(h);
}

#[test]
#[ignore = "gpu"]
fn the_particles_build_the_held_mountains_area_again_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = all_levels(&h);
    mountains_stroke(&mut h, 0.0, 20.0);
    h.state_mut().globe.brush.mountains_particles = true;
    h.step();
    assert!(h.state().globe.held_updating());
    wait_held(&mut h);
    let rebuilt = apply_mountains(&mut h);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before && !h.state().globe.can_undo());
    drop(h);
    // One build with the particles gives the same result.
    let mut h = mountains_harness(7);
    h.state_mut().globe.brush.mountains_particles = true;
    let direct = applied_mountains(&mut h, 0.0, 20.0);
    assert!(rebuilt == direct);
    drop(h);
    let mut h = mountains_harness(7);
    assert!(applied_mountains(&mut h, 0.0, 20.0) != direct);
}

#[test]
#[ignore = "gpu"]
fn undo_and_redo_take_back_and_paint_again_the_strokes_of_a_held_mountains_area() {
    let _gpu = one_gpu_test();
    let strokes = [(0.0, 12.0), (10.0, 20.0), (18.0, 28.0)];
    let two = applied_mountains_strokes(&strokes[..2]);
    let three = applied_mountains_strokes(&strokes);
    let mut h = mountains_harness(7);
    let before = all_levels(&h);
    for &(from, to) in &strokes {
        mountains_stroke(&mut h, from, to);
    }
    // An undo takes back the last stroke, and a redo paints it again. The
    // heightmap and its undo steps do not change.
    assert!(!h.state().globe.can_redo());
    mountain_step(&mut h, false);
    mountain_step(&mut h, false);
    assert!(h.state().globe.can_undo() && h.state().globe.can_redo());
    mountain_step(&mut h, true);
    assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
    assert!(all_levels(&h) == before && !h.state().globe.map.can_undo());
    // Apply puts the strokes before the undo into the heightmap, as one
    // undo step.
    assert!(apply_mountains(&mut h) == two);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before && !h.state().globe.can_undo());
    drop(h);

    // A redo gives the same texels as the first time.
    let mut h = mountains_harness(7);
    for &(from, to) in &strokes {
        mountains_stroke(&mut h, from, to);
    }
    mountain_step(&mut h, false);
    mountain_step(&mut h, true);
    assert!(!h.state().globe.can_redo());
    assert!(apply_mountains(&mut h) == three);
}

#[test]
#[ignore = "gpu"]
fn an_undo_of_the_first_mountains_stroke_puts_back_the_ground_and_ends_the_area() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    mountains_stroke(&mut h, 0.0, 20.0);
    assert!(h.state_mut().globe.undo());
    run_until_idle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.area_preview().is_none());
    assert!(!globe.can_undo() && !globe.can_redo());
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

#[test]
#[ignore = "gpu"]
fn a_new_mountains_stroke_after_an_undo_drops_the_redo() {
    let _gpu = one_gpu_test();
    let direct = applied_mountains_strokes(&[(0.0, 12.0), (8.0, 4.0)]);
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 12.0);
    mountains_stroke(&mut h, 10.0, 20.0);
    mountain_step(&mut h, false);
    assert!(h.state().globe.can_redo());
    mountains_stroke(&mut h, 8.0, 4.0);
    assert!(!h.state().globe.can_redo());
    assert!(apply_mountains(&mut h) == direct);
}

#[test]
#[ignore = "gpu"]
fn a_mountains_stroke_with_river_paints_as_add() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let add = applied_mountains(&mut h, 0.0, 20.0);
    drop(h);
    let mut h = mountains_harness(7);
    h.state_mut().globe.brush.area_paint = AreaPaint::River;
    assert!(applied_mountains(&mut h, 0.0, 20.0) == add);
}

#[test]
#[ignore = "gpu"]
fn another_mode_applies_the_held_mountains_area_first() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = all_levels(&h);
    mountains_stroke(&mut h, 0.0, 20.0);
    // The Range mode is another mode too.
    h.state_mut().globe.brush.mode = Mode::Range;
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    let applied = all_levels(&h);
    assert!(applied != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn another_seed_gives_other_mountains() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = all_levels(&h);
    let first = applied_mountains(&mut h, 0.0, 20.0);
    drop(h);
    let mut h = mountains_harness(8);
    let other = applied_mountains(&mut h, 0.0, 20.0);
    assert!(first != before && other != before && other != first);
}

#[test]
#[ignore = "gpu"]
fn a_second_mountains_stroke_extends_the_area_and_keeps_the_far_mountains() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = all_levels(&h);
    let places = texel_places(&h);
    let first = applied_mountains(&mut h, 0.0, 20.0);
    drop(h);
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 20.0);
    let second = applied_mountains(&mut h, 18.0, 32.0);
    let texels = || places.iter().zip(&before).zip(first.iter().zip(&second));
    // The far part of the first mountains does not change.
    let far = texels().filter(|((p, _), _)| p.0 < 10.0 && p.1.abs() < 6.0);
    assert!(far.clone().all(|(_, (a, b))| a == b));
    assert!(far.filter(|((_, g), (a, _))| a != g).count() > 10);
    // The mountains grows past the end of the first stroke.
    let new = texels().filter(|((p, _), _)| p.0 > 25.0 && p.1.abs() < 6.0);
    assert!(new.filter(|((_, g), (a, b))| a == g && b != g).count() > 10);
}

#[test]
#[ignore = "gpu"]
fn a_subtract_mountains_stroke_puts_back_the_ground_where_it_cuts_the_area() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    let before = all_levels(&h);
    let places = texel_places(&h);
    let first = applied_mountains(&mut h, 0.0, 20.0);
    drop(h);
    let mut h = mountains_harness(7);
    mountains_stroke(&mut h, 0.0, 20.0);
    h.state_mut().globe.brush.area_paint = AreaPaint::Subtract;
    mountains_stroke(&mut h, 13.0, 26.0);
    let cut = apply_mountains(&mut h);
    let texels = || places.iter().zip(&before).zip(first.iter().zip(&cut));
    let gone = texels().filter(|((p, _), _)| (14.0..20.0).contains(&p.0) && p.1.abs() < 1.5);
    assert!(gone.clone().filter(|((_, g), (a, _))| a != g).count() > 0);
    assert!(gone.clone().all(|((_, g), (_, b))| b == g));
    // The rest of the mountains stays.
    let kept = texels().filter(|((p, _), _)| p.0 < 5.0 && p.1.abs() < 6.0);
    assert!(kept.filter(|((_, g), (_, b))| b != g).count() > 10);
}

#[test]
#[ignore = "gpu"]
fn the_desktop_shows_discard_and_apply_while_a_mountains_area_is_held() {
    let _gpu = one_gpu_test();
    let mut h = mountains_harness(7);
    for name in ["Discard", "Apply"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    mountains_stroke(&mut h, 0.0, 20.0);
    for name in ["Discard", "Apply"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    // The capsule shows the peak of the held area.
    let peak = h.state().globe.held_peak_m().unwrap();
    let text = vale_app::ui::panels::peak_text(peak);
    assert!(h.query_all_by_label(&text).next().is_some(), "{text}");
    h.get_by_label("Apply").click();
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            break;
        }
    }
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.can_undo());
}

/// A harness in the Island mode on the empty world, with this seed.
fn island_area_harness(seed: u32) -> Harness<'static, AppState> {
    let mut h = uplift_harness();
    let state = h.state_mut();
    state.doc.project.world.seed = seed;
    state.globe.brush.mode = Mode::Island;
    h.run_steps(2);
    h
}

/// Paints an island stroke from `from` to `to` degrees of longitude, and
/// waits until its area is held with its island laid.
fn island_area_stroke(h: &mut Harness<'static, AppState>, from: f64, to: f64) {
    pen_line_of(h, mountains_samples(from, to), |_| {});
    wait_held(h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Island));
}

/// Applies the held island, waits for its erosion, and returns the levels
/// after it.
fn apply_island_area(h: &mut Harness<'static, AppState>) -> Vec<u16> {
    h.state_mut().globe.apply_held();
    settle(h);
    assert!(h.state().globe.holding().is_none());
    all_levels(h)
}

/// The levels after these island strokes, applied, on a new harness.
fn applied_island_area(strokes: &[(f64, f64)]) -> Vec<u16> {
    let mut h = island_area_harness(7);
    for &(from, to) in strokes {
        island_area_stroke(&mut h, from, to);
    }
    apply_island_area(&mut h)
}

/// Applies the held island with its erosion held back, and waits until
/// the capsule of the progress shows the erosion.
fn apply_island_area_to_erosion(h: &mut Harness<'static, AppState>) {
    use vale_app::globe::Finish;
    let globe = &mut h.state_mut().globe;
    globe.finish_show = std::time::Duration::ZERO;
    globe.hold_island_erosion(true);
    globe.apply_held();
    for _ in 0..400 {
        h.step();
        if h.state().globe.finishing() == Some(Finish::Eroding) {
            break;
        }
    }
    // The capsule takes its size in the first frame.
    h.run_steps(2);
    let globe = &h.state().globe;
    assert_eq!(globe.finishing(), Some(Finish::Eroding));
    assert!(globe.holding().is_none() && globe.can_cancel_finish());
}

#[test]
#[ignore = "gpu"]
fn a_held_island_area_erodes_at_apply_and_goes_in_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = island_area_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    // The island shows on the GPU while the pen paints, with the outline of
    // the area and the band.
    let mut laid = 0;
    pen_line_of(&mut h, mountains_samples(0.0, 20.0), |h| {
        let globe = &h.state().globe;
        laid = laid.max(globe.stats.last().unwrap().stamps.count);
        assert!(
            !globe
                .area_preview()
                .expect("the outline of the area")
                .band
                .is_empty()
        );
    });
    assert!(laid > 0);
    wait_held(&mut h);
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Island));
    let preview = globe.area_preview().expect("the area");
    assert!(!preview.outline.is_empty() && preview.band.is_empty());
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() != before.1.as_raw());
    island_area_stroke(&mut h, 18.0, 30.0);
    assert!(all_levels(&h) == before.0);
    // Apply erodes the island, with the capsule of the progress and Cancel.
    apply_island_area_to_erosion(&mut h);
    assert!(all_levels(&h) == before.0);
    h.state_mut().globe.hold_island_erosion(false);
    settle(&mut h);
    let after = all_levels(&h);
    let changed = after.iter().zip(&before.0).filter(|(a, b)| a != b);
    assert!(changed.count() > 100);
    assert!(h.state().globe.area_preview().is_none());
    // One undo puts back the ground from before the first stroke.
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(all_levels(&h) == after);
}

#[test]
#[ignore = "gpu"]
fn discard_or_undo_puts_back_the_ground_of_a_held_island_area() {
    let _gpu = one_gpu_test();
    let mut h = island_area_harness(7);
    let before = (all_levels(&h), canvas_image(&mut h));
    island_area_stroke(&mut h, 0.0, 20.0);
    island_area_stroke(&mut h, 18.0, 30.0);
    h.state_mut().globe.discard_held();
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.area_preview().is_none());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
    // An undo of the first stroke discards the area too.
    island_area_stroke(&mut h, 0.0, 20.0);
    assert!(h.state_mut().globe.undo());
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(all_levels(&h) == before.0);
    assert!(!h.state().globe.can_undo());
    assert!(canvas_image(&mut h).as_raw() == before.1.as_raw());
}

#[test]
#[ignore = "gpu"]
fn a_change_of_the_settings_lays_the_held_island_area_again() {
    let _gpu = one_gpu_test();
    let set = |h: &mut Harness<'static, AppState>| {
        let brush = &mut h.state_mut().globe.brush;
        (brush.island_height_m, brush.island_follow) = (4000.0, 0.9);
    };
    let mut h = island_area_harness(7);
    island_area_stroke(&mut h, 0.0, 20.0);
    set(&mut h);
    h.step();
    assert!(h.state().globe.held_updating());
    wait_held(&mut h);
    let rebuilt = apply_island_area(&mut h);
    drop(h);
    let mut h = island_area_harness(7);
    set(&mut h);
    island_area_stroke(&mut h, 0.0, 20.0);
    let direct = apply_island_area(&mut h);
    drop(h);
    assert!(rebuilt == direct);
    assert!(applied_island_area(&[(0.0, 20.0)]) != direct);
}

#[test]
#[ignore = "gpu"]
fn undo_and_redo_take_back_the_strokes_of_a_held_island_area() {
    let _gpu = one_gpu_test();
    let strokes = [(0.0, 12.0), (10.0, 20.0), (18.0, 28.0)];
    let two = applied_island_area(&strokes[..2]);
    let three = applied_island_area(&strokes);
    let mut h = island_area_harness(7);
    let before = all_levels(&h);
    for &(from, to) in &strokes {
        island_area_stroke(&mut h, from, to);
    }
    // An undo takes back the last stroke, and a redo paints it again. The
    // heightmap and its undo steps do not change.
    assert!(!h.state().globe.can_redo());
    mountain_step(&mut h, false);
    mountain_step(&mut h, false);
    assert!(h.state().globe.can_undo() && h.state().globe.can_redo());
    mountain_step(&mut h, true);
    assert_eq!(h.state().globe.holding(), Some(Mode::Island));
    assert!(all_levels(&h) == before && !h.state().globe.map.can_undo());
    assert!(apply_island_area(&mut h) == two);
    drop(h);
    let mut h = island_area_harness(7);
    for &(from, to) in &strokes {
        island_area_stroke(&mut h, from, to);
    }
    mountain_step(&mut h, false);
    mountain_step(&mut h, true);
    assert!(!h.state().globe.can_redo());
    assert!(apply_island_area(&mut h) == three);
}

#[test]
#[ignore = "gpu"]
fn another_mode_applies_the_held_island_area_first() {
    let _gpu = one_gpu_test();
    let direct = applied_island_area(&[(0.0, 20.0)]);
    let mut h = island_area_harness(7);
    let before = all_levels(&h);
    island_area_stroke(&mut h, 0.0, 20.0);
    h.state_mut().globe.brush.mode = Mode::Mountains;
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    // The island erodes, as at Apply.
    assert!(all_levels(&h) == direct);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn another_seed_gives_another_island() {
    let _gpu = one_gpu_test();
    let first = applied_island_area(&[(0.0, 20.0)]);
    let mut h = island_area_harness(8);
    let before = all_levels(&h);
    island_area_stroke(&mut h, 0.0, 20.0);
    let other = apply_island_area(&mut h);
    assert!(first != before && other != before && other != first);
}

#[test]
#[ignore = "gpu"]
fn cancel_during_apply_holds_the_island_area_again() {
    use vale_app::ui::panels::CANCEL_FINISH;
    let _gpu = one_gpu_test();
    let direct = applied_island_area(&[(0.0, 20.0)]);
    let mut h = island_area_harness(7);
    let before = (all_levels(&h), h.state().globe.edits());
    island_area_stroke(&mut h, 0.0, 20.0);
    let held = canvas_image(&mut h);
    apply_island_area_to_erosion(&mut h);
    h.get_by_label(CANCEL_FINISH).click();
    h.step();
    h.state_mut().globe.hold_island_erosion(false);
    wait_held(&mut h);
    // The island is held again, as before Apply, and nothing went into the
    // heightmap.
    let globe = &h.state().globe;
    assert_eq!(globe.holding(), Some(Mode::Island));
    assert!(globe.finishing().is_none() && !globe.can_cancel_finish());
    assert_eq!(globe.edits(), before.1);
    assert!(all_levels(&h) == before.0);
    assert!(canvas_image(&mut h).as_raw() == held.as_raw());
    // Apply erodes it again.
    assert!(apply_island_area(&mut h) == direct);
}

#[test]
#[ignore = "gpu"]
fn the_desktop_shows_discard_and_apply_while_an_island_area_is_held() {
    let _gpu = one_gpu_test();
    let mut h = island_area_harness(7);
    for name in ["Discard", "Apply"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    island_area_stroke(&mut h, 0.0, 20.0);
    for name in ["Discard", "Apply"] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    h.get_by_label("Apply").click();
    for _ in 0..400 {
        h.step();
        if !h.state().globe.busy() {
            break;
        }
    }
    assert!(h.state().globe.holding().is_none());
    assert!(h.state().globe.can_undo());
}

#[test]
fn the_brush_panel_has_the_mountains_mode_and_its_settings() {
    let mut h = harness();
    h.state_mut().globe.tool = Tool::Brush;
    h.run_steps(2);
    // The Plateau mode has the label "Plateau" too.
    for name in ["Relief", "Seed", "Subtract"] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    h.get_by_label("Mountains").click();
    h.run_steps(2);
    let brush = &h.state().globe.brush;
    assert_eq!(brush.mode, Mode::Mountains);
    assert_eq!(
        (brush.mountains_valleys, brush.mountains_variance),
        (0.3, 0.5)
    );
    assert!(!brush.size_is_fixed() && !brush.area_subtract());
    assert_eq!(
        (brush.mountains_height_m, brush.mountains_plateau),
        (vale_terrain::MOUNTAINS_HEIGHT_M, 0.0)
    );
    for name in [
        "Radius",
        "Relief",
        "Add",
        "Subtract",
        "Plateau",
        "Basins",
        "Divide",
        "Valleys",
        "Variance",
        "Rock influence",
        "Seed",
    ] {
        assert!(h.query_all_by_label(name).next().is_some(), "{name}");
    }
    for name in [
        "Hardness",
        "Flow",
        "Strength",
        "Spacing",
        "Erosion",
        "Branching",
        "Wind",
        "Rain shadow",
    ] {
        assert!(h.query_all_by_label(name).next().is_none(), "{name}");
    }
    // The controls set the height, the plateau, the mode, and the seed of
    // the world.
    set_slider(&mut h, "Relief", 4500.0);
    set_slider(&mut h, "Plateau", 40.0);
    set_slider(&mut h, "Basins", 60.0);
    set_slider(&mut h, "Divide", 80.0);
    set_slider(&mut h, "Valleys", 70.0);
    set_slider(&mut h, "Variance", 20.0);
    set_slider(&mut h, "Seed", 42.0);
    h.get_by_label("Subtract").click();
    h.run_steps(2);
    let s = h.state();
    assert!((s.globe.brush.mountains_height_m - 4500.0).abs() < 1.0);
    assert!((s.globe.brush.mountains_plateau - 0.4).abs() < 1e-9);
    assert!((s.globe.brush.mountains_basins - 0.6).abs() < 1e-9);
    assert!((s.globe.brush.mountains_divide - 0.8).abs() < 1e-9);
    assert!((s.globe.brush.mountains_valleys - 0.7).abs() < 1e-9);
    assert!((s.globe.brush.mountains_variance - 0.2).abs() < 1e-9);
    assert!(s.globe.brush.area_subtract());
    assert_eq!(s.doc.project.world.seed, 42);
}

/// Prints the times of a scribble of four seconds at 120 samples a second in
/// the Mountains mode and the Island mode, on a project with faces of 8,192
/// texels, with the workers on their threads: the number of changes of the
/// band and of the outline, the longest time between two changes, and the
/// frame times.
#[test]
#[ignore = "manual"]
fn manual_frame_times_of_an_area_stroke() {
    use std::time::{Duration, Instant};
    let _gpu = one_gpu_test();
    let dir = tempfile::tempdir().unwrap();
    let mut h = large_project(dir.path());
    h.state_mut().globe.set_rivers_sync(false);
    {
        let globe = &mut h.state_mut().globe;
        globe.view = GlobeView::centered(0.0, 0.0);
        globe.tool = Tool::Brush;
        globe.brush.size_points = 60.0;
    }
    for (mode, size) in [
        (Mode::Mountains, 16.0),
        (Mode::Island, 16.0),
        (Mode::Mountains, 6.0),
        (Mode::Island, 6.0),
    ] {
        h.state_mut().globe.brush.mode = mode;
        h.run_steps(3);
        let world_km = h.state().globe.world_km;
        let rate = 120.0;
        let seconds = 4.0;
        let count = (rate * seconds) as usize;
        let place = |i: usize| {
            let t = i as f64 / count as f64;
            // A zigzag over a patch of `size` by `size / 2` degrees.
            let lon = size * (((t * 6.0).fract() - 0.5).abs() * 2.0 - 0.5);
            let lat = size * 0.5 * (t - 0.5);
            lonlat_to_dir(lon, lat)
        };
        let mut idle = 0.0f64;
        for _ in 0..30 {
            let at = Instant::now();
            h.step();
            idle += at.elapsed().as_secs_f64() * 1000.0 / 30.0;
        }
        println!("{mode:?}: idle frame mean {idle:.1} ms");
        let mut frames: Vec<f64> = Vec::new();
        let (mut last_band, mut last_outline) = (Vec::new(), Vec::new());
        let (mut band_at, mut outline_at, mut band_gap, mut outline_gap) =
            (0.0, 0.0, 0.0f64, 0.0f64);
        let (mut band_count, mut outline_count) = (0, 0);
        h.state_mut().globe.pen_down();
        let start = Instant::now();
        let mut sent = 0;
        while sent < count {
            let due = ((start.elapsed().as_secs_f64() * rate) as usize + 1).min(count);
            for i in sent..due {
                let sample = vale_app::globe::brush::Sample {
                    dir: Some(place(i)),
                    flow: 0.5,
                    radius: 7.5 * size / world_km,
                };
                h.state_mut().globe.pen_sample(sample, Instant::now());
            }
            sent = due;
            let at = Instant::now();
            h.step();
            frames.push(at.elapsed().as_secs_f64() * 1000.0);
            let preview = h.state().globe.area_preview();
            let (band, outline) = preview.map_or((Vec::new(), Vec::new()), |p| (p.band, p.outline));
            let now = start.elapsed().as_secs_f64() * 1000.0;
            if band != last_band {
                band_gap = band_gap.max(now - band_at);
                (band_at, last_band, band_count) = (now, band, band_count + 1);
            }
            if outline != last_outline {
                outline_gap = outline_gap.max(now - outline_at);
                (outline_at, last_outline, outline_count) = (now, outline, outline_count + 1);
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let paint_ms = start.elapsed().as_secs_f64() * 1000.0;
        println!(
            "{mode:?} {size}°: band changed {band_count} times, outline {outline_count} times in \
             {paint_ms:.0} ms; longest time with no change: band {band_gap:.0} ms, outline \
             {outline_gap:.0} ms"
        );
        h.state_mut().globe.pen_up();
        let at = Instant::now();
        let mut after: f64 = 0.0;
        for _ in 0..2000 {
            let f = Instant::now();
            h.step();
            after = after.max(f.elapsed().as_secs_f64() * 1000.0);
            if h.state().globe.held_idle() {
                break;
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        let held = at.elapsed().as_secs_f64() * 1000.0;
        let mean = frames.iter().sum::<f64>() / frames.len() as f64;
        let worst = frames.iter().cloned().fold(0.0, f64::max);
        let slow = frames.iter().filter(|&&f| f > 16.0).count();
        println!(
            "{mode:?} {size}°: {} frames while the pen paints, mean {mean:.1} ms, worst {worst:.1} ms, \
             {slow} over 16 ms; held after pen up in {held:.0} ms, worst frame {after:.1} ms",
            frames.len()
        );
        h.state_mut().globe.discard_held();
        h.run_steps(5);
    }
}

/// Paints strokes of the Land mode one after the other, and waits until the
/// last one is in the heightmap.
fn land_strokes(h: &mut Harness<'static, AppState>, strokes: &[(f64, f64)]) {
    for &(from, to) in strokes {
        pen_line_of(h, mountains_samples(from, to), |_| {});
    }
    settle(h);
    assert!(h.state().globe.holding().is_none());
}

/// A harness in the Land mode on the empty world.
fn land_harness(roughness: f64) -> Harness<'static, AppState> {
    let mut h = mountains_harness(7);
    let brush = &mut h.state_mut().globe.brush;
    brush.mode = Mode::Land;
    brush.land_roughness = roughness;
    h.run_steps(2);
    h
}

/// The elevation of the ground at this longitude on the equator.
fn equator_m(h: &Harness<'static, AppState>, lon: f64) -> f64 {
    let map = &h.state().globe.map;
    map.elevation().meters(map.sample(lonlat_to_dir(lon, 0.0)))
}

#[test]
#[ignore = "gpu"]
fn a_land_stroke_applies_at_once_as_one_undo_step() {
    let _gpu = one_gpu_test();
    let mut h = land_harness(0.0);
    let before = all_levels(&h);
    assert!(equator_m(&h, 5.0) < 0.0);
    // The new land shows while the pen paints, with no outline and no band.
    let mut built = 0;
    pen_line_of(&mut h, mountains_samples(0.0, 10.0), |h| {
        std::thread::sleep(std::time::Duration::from_millis(5));
        let globe = &h.state().globe;
        built = built.max(globe.stats.last().unwrap().stamps.count);
        assert!(globe.area_preview().is_none());
    });
    assert!(built > 0);
    settle(&mut h);
    let globe = &h.state().globe;
    assert!(globe.holding().is_none() && globe.area_preview().is_none());
    assert!(equator_m(&h, 5.0) > 0.0);
    let land = all_levels(&h);

    // Subtract makes sea in a part of the new land.
    h.state_mut().globe.brush.area_paint = AreaPaint::Subtract;
    land_strokes(&mut h, &[(5.0, 6.0)]);
    assert!(equator_m(&h, 5.5) < 0.0);
    assert!(equator_m(&h, 0.0) > 0.0);

    h.state_mut().globe.undo();
    settle(&mut h);
    assert!(all_levels(&h) == land);
    h.state_mut().globe.undo();
    settle(&mut h);
    assert!(all_levels(&h) == before);
    assert!(!h.state().globe.can_undo());
}

#[test]
#[ignore = "gpu"]
fn two_quick_land_strokes_are_two_undo_steps_and_equal_strokes_are_equal() {
    let _gpu = one_gpu_test();
    let strokes = [(0.0, 6.0), (4.0, 12.0)];
    let mut h = land_harness(0.6);
    land_strokes(&mut h, &strokes);
    let both = all_levels(&h);
    h.state_mut().globe.undo();
    settle(&mut h);
    let first = all_levels(&h);
    assert!(first != both);
    assert!(h.state().globe.can_undo());

    let mut again = land_harness(0.6);
    land_strokes(&mut again, &strokes[..1]);
    assert!(all_levels(&again) == first);
    land_strokes(&mut again, &strokes[1..]);
    assert!(all_levels(&again) == both);
}

#[test]
#[ignore = "gpu"]
fn a_land_stroke_gives_the_levels_of_the_cpu_land() {
    use vale_app::globe::brush::Stroke;
    use vale_terrain::{Heightmap, Land, LandStroke, PenPlace};
    let _gpu = one_gpu_test();
    let mut h = land_harness(0.6);
    land_strokes(&mut h, &[(0.0, 10.0)]);
    let app = all_levels(&h);

    // The same stroke on the CPU, in one step.
    let globe = &h.state().globe;
    let (brush, n) = (globe.brush, globe.map.face_size());
    let mut stamps = Vec::new();
    let mut stroke = Stroke::default();
    for sample in mountains_samples(0.0, 10.0) {
        stroke.add_sample(&brush, n, sample, |_| 0, &mut stamps);
    }
    stroke.finish(&brush, n, &mut stamps);
    let places: Vec<PenPlace> = (stamps.iter())
        .map(|s| PenPlace {
            center: s.center,
            radius: s.radius,
            hardness: s.hardness,
            flow: s.flow,
            joined: s.motion != [0.0; 3],
        })
        .collect();
    let land = Land {
        radius: MOUNTAINS_RADIUS,
        ..brush.land(globe.world_km, globe.world_seed)
    };
    let mut cpu = Heightmap::new(n, globe.map.base());
    let ground = cpu.snapshot();
    cpu.begin_stroke();
    for plan in LandStroke::new(land, n, ground.elevation()).step(&ground, &places) {
        cpu.land(&plan);
    }
    cpu.end_stroke();
    let cpu: Vec<u16> = (0..6 * n * n)
        .map(|i| cpu.get(i / (n * n), (i % n) as i64, (i / n % n) as i64))
        .collect();
    // The GPU has 32-bit numbers, and the slopes near the bays are steep.
    let most = app.iter().zip(&cpu).map(|(a, b)| a.abs_diff(*b)).max();
    assert!(most <= Some(32), "{most:?}");
}
