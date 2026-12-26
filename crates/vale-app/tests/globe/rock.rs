//! How the strokes of the brush change the rock layers.

use crate::*;

use vale_terrain::{Heightmap, RockCell, RockMap};

/// Rock that is gone below each cell before the stroke of a test, in meters.
const GONE: u16 = 500;

/// A harness with the island in the middle of the view, and with rock cells of
/// one texel. In each cell, `GONE` meters of the list are gone.
fn rock_harness(mode: Mode) -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    let state = h.state_mut();
    let id = state.selected_raster().unwrap();
    set_island(&mut state.globe.map);
    assert_eq!(state.set_rock_detail(id, Some(1)), Ok(true));
    let map = &mut state.globe.map;
    let mut rock = map.rock().unwrap().clone();
    let gone = RockCell {
        list: rock.current(),
        gone: GONE,
        crack: 0,
    };
    rock.edit([1.0, 0.0, 0.0], std::f64::consts::PI, |_, _| gone);
    map.begin_stroke();
    map.set_rock(Some(rock));
    assert!(map.end_stroke());
    let globe = &mut state.globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.tool = Tool::Brush;
    globe.brush.mode = mode;
    h.run_steps(2);
    h
}

fn rock(h: &Harness<'static, AppState>) -> RockMap {
    h.state().globe.map.rock().unwrap().clone()
}

/// True if the two maps have the same rock in each cell.
fn same_cells(a: &RockMap, b: &RockMap) -> bool {
    let cells = |rock: &RockMap| {
        let tile = |(f, c, r)| ((f, c, r), rock.tile_bytes(f, c, r));
        rock.tiles().into_iter().map(tile).collect::<Vec<_>>()
    };
    cells(a) == cells(b)
}

/// Makes sure that the layers stayed at their heights and that the new ground
/// cuts them. Ground above the top of the list lifts it. Returns the count of
/// the texels that went down and of those that went up.
fn check_cut(before: &Heightmap, after: &Heightmap) -> (usize, usize) {
    let n = after.face_size();
    let rock = after.rock().unwrap();
    // The ground of a cell, in whole meters and not below the sea.
    let ground = |map: &Heightmap, f, x: usize, y: usize| {
        let meters = map.elevation().meters(map.get(f, x as i64, y as i64));
        meters.max(0.0).floor() as i32
    };
    let (mut down, mut up) = (0, 0);
    for (f, i) in (0..6).flat_map(|f| (0..n * n).map(move |i| (f, i))) {
        let (x, y) = (i % n, i / n);
        let (old, new) = (ground(before, f, x, y), ground(after, f, x, y));
        let gone = i32::from(rock.at(after.texel_dir(f, x, y)).gone);
        let want = (i32::from(GONE) + old - new).max(0);
        // A mean of 1 texel has the rounding of the levels.
        assert_eq!(gone, want, "{f} {x} {y}: {old} to {new}");
        down += usize::from(new < old);
        up += usize::from(new > old);
    }
    (down, up)
}

#[test]
#[ignore = "gpu"]
fn raise_moves_the_rock_with_the_ground() {
    let _gpu = one_gpu_test();
    let mut h = rock_harness(Mode::Raise);
    let (levels, before) = (all_levels(&h), rock(&h));
    assert!(pen_stroke_on_the_equator(&mut h) != levels);
    assert!(same_cells(&rock(&h), &before));
}

#[test]
#[ignore = "gpu"]
fn erode_and_paint_cut_the_rock_and_an_undo_puts_it_back() {
    let _gpu = one_gpu_test();
    for mode in [Mode::Erode, Mode::Paint] {
        let mut h = rock_harness(mode);
        let (map, before) = (h.state().globe.map.snapshot(), rock(&h));
        pen_stroke_on_the_equator(&mut h);
        let (down, up) = check_cut(&map, &h.state().globe.map);
        assert!(down + up > 100, "{mode:?}: {down} down, {up} up");
        assert!(mode != Mode::Erode || down > 100, "{down}");
        let after = rock(&h);
        assert!(!same_cells(&after, &before), "{mode:?}");
        assert!(h.state_mut().globe.undo());
        h.run_steps(2);
        assert!(same_cells(&rock(&h), &before), "{mode:?}");
        assert!(h.state().globe.map.same_tiles(&map), "{mode:?}");
        assert!(h.state_mut().globe.redo());
        h.run_steps(2);
        assert!(same_cells(&rock(&h), &after), "{mode:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn erode_reads_the_rock() {
    let _gpu = one_gpu_test();
    let mut h = rock_harness(Mode::Erode);
    let on_rock = pen_stroke_on_the_equator(&mut h);
    drop(h);
    let mut h = rock_harness(Mode::Erode);
    let state = h.state_mut();
    let id = state.selected_raster().unwrap();
    assert_eq!(state.set_rock_detail(id, None), Ok(true));
    assert!(pen_stroke_on_the_equator(&mut h) != on_rock);
}

/// A held area goes into the heightmap after the user chose another mode. The
/// layers move with the ground, as the mode of the stroke wants it.
#[test]
#[ignore = "gpu"]
fn a_held_stroke_changes_the_rock_by_its_own_mode() {
    let _gpu = one_gpu_test();
    let mut h = rock_harness(Mode::Mountains);
    let (levels, before) = (all_levels(&h), rock(&h));
    let samples = (0..=24).map(|k| vale_app::globe::brush::Sample {
        dir: Some(lonlat_to_dir(f64::from(k) - 12.0, 0.0)),
        flow: 0.5,
        radius: 0.06,
    });
    pen_line_of(&mut h, samples.collect(), |_| {});
    wait_held(&mut h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
    h.state_mut().globe.brush.mode = Mode::Erode;
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    assert!(all_levels(&h) != levels);
    assert!(same_cells(&rock(&h), &before));

    // The other way: a stroke that cuts the rock, and then Raise.
    let mut h = rock_harness(Mode::Paint);
    let map = h.state().globe.map.snapshot();
    h.state_mut().globe.pen_down();
    for i in 0..=24 {
        let sample = vale_app::globe::brush::Sample {
            dir: Some(lonlat_to_dir(f64::from(i) - 12.0, 0.0)),
            flow: 0.5,
            radius: 0.06,
        };
        let globe = &mut h.state_mut().globe;
        globe.pen_sample(sample, std::time::Instant::now());
        h.step();
    }
    h.state_mut().globe.pen_up();
    assert!(h.state().globe.busy());
    h.state_mut().globe.brush.mode = Mode::Raise;
    settle(&mut h);
    let (down, up) = check_cut(&map, &h.state().globe.map);
    assert!(down + up > 100, "{down} down, {up} up");
}
