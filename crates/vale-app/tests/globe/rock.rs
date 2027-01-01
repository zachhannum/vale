//! How the strokes of the brush change the rock layers.

use crate::*;

use vale_app::rock_sets::RockChoice;
use vale_app::session::Session;
use vale_app::ui::Action;
use vale_terrain::{Heightmap, RockMap, RockRule};

/// The layers at a place, from the top down: the type and the thickness.
type Layers = Vec<(u8, u16)>;

/// A layer below this thickness in meters merges with the one next to it.
const THIN_M: usize = 80;

/// A harness with an island of new rock in the middle of the view, and with
/// rock cells of one texel.
fn rock_harness(mode: Mode) -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    let state = h.state_mut();
    let id = state.selected_raster().unwrap();
    assert_eq!(state.set_rock_detail(id, Some(1)), Ok(true));
    let map = &mut state.globe.map;
    map.begin_stroke_with(RockRule::New, 1, 0.003);
    set_island(map);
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

/// The layers and the ground in whole meters at each second degree along the
/// equator of the island.
fn columns(map: &Heightmap) -> Vec<(Layers, u32)> {
    let n = map.face_size();
    let column = |x: usize| {
        let meters = map.elevation().meters(map.get(0, x as i64, n as i64 / 2));
        let layers = map.rock().unwrap().pieces_at(map.texel_dir(0, x, n / 2));
        (layers, meters.max(0.0) as u32)
    };
    (0..n).step_by(4).map(column).collect()
}

/// The type of each meter of the ground, from the top down. A place with no
/// layers is plain rock or sea.
fn types((layers, ground): (Layers, u32)) -> Vec<u8> {
    if layers.is_empty() {
        return vec![0; ground as usize];
    }
    let meters = layers
        .into_iter()
        .flat_map(|(kind, thickness)| vec![kind; thickness.into()])
        .collect::<Vec<u8>>();
    assert_eq!(meters.len(), ground as usize, "the thickness of the layers");
    meters
}

/// Makes sure that the layers of each place are as thick as its ground, and
/// that the stroke changed them by its rule. Returns the count of the places
/// that went down and of those that went up.
fn check_rule(before: &Heightmap, after: &Heightmap, rule: RockRule) -> (usize, usize) {
    let (mut down, mut up) = (0, 0);
    for (old, new) in columns(before).into_iter().zip(columns(after)) {
        let (old, new) = (types(old), types(new));
        let (was, now) = (old.len(), new.len());
        if now < was {
            down += 1;
            let left = match rule {
                RockRule::Move => &old[..now],
                RockRule::New | RockRule::Surface => &old[was - now..],
            };
            // The thin rest of a layer at the cut merges with the next layer.
            let thin = now.min(THIN_M - 1);
            let same = match rule {
                RockRule::Move => new[..now - thin] == left[..now - thin],
                RockRule::New | RockRule::Surface => new[thin..] == left[thin..],
            };
            assert!(same, "{was} m to {now} m");
        } else if now > was {
            up += 1;
            let added = match rule {
                // The rock goes up by whole meters, so the last old layer can
                // be 2 m thicker.
                RockRule::New | RockRule::Move => &new[(was + 2).min(now)..],
                RockRule::Surface => &new[..now - was],
            };
            let next = match rule {
                RockRule::New | RockRule::Move => old.last(),
                RockRule::Surface => old.first(),
            };
            // Thin plain rock merges with the layer next to it.
            let kind = match next {
                Some(&next) if now - was < THIN_M => next,
                _ => 0,
            };
            let same = added.iter().all(|&added| added == kind);
            assert!(same || rule == RockRule::New, "{was} m to {now} m");
            let plain = added.iter().all(|&kind| kind == 0);
            assert!(!plain || rule != RockRule::New, "{was} m to {now} m");
        }
    }
    (down, up)
}

#[test]
#[ignore = "gpu"]
fn a_stroke_changes_the_rock_by_the_rule_of_its_mode() {
    let _gpu = one_gpu_test();
    // A range or an uplift that keeps the rock moves it with the ground.
    for (mode, rule) in [
        (Mode::Raise, RockRule::Move),
        (Mode::Paint, RockRule::Surface),
        (Mode::Uplift, RockRule::Move),
        (Mode::Range, RockRule::Move),
    ] {
        let mut h = rock_harness(mode);
        h.state_mut().globe.brush.erosion = 0.0;
        h.state_mut().globe.brush.strata_rock = RockChoice::Keep;
        let before = h.state().globe.map.snapshot();
        pen_stroke_on_the_equator(&mut h);
        let map = &h.state().globe.map;
        let (down, up) = check_rule(&before, map, rule);
        assert!(down + up > 5, "{mode:?}: {down} down, {up} up");
    }
}

/// A harness with an island of plain rock. `rock`: the rock layers are on.
fn plain_harness(mode: Mode, rock: bool) -> Harness<'static, AppState> {
    let mut h = gpu_harness();
    let state = h.state_mut();
    if rock {
        let id = state.selected_raster().unwrap();
        assert_eq!(state.set_rock_detail(id, Some(1)), Ok(true));
    }
    let map = &mut state.globe.map;
    map.begin_stroke();
    set_island(map);
    assert!(map.end_stroke());
    let globe = &mut state.globe;
    globe.view = GlobeView::centered(0.0, 0.0);
    globe.tool = Tool::Brush;
    globe.brush.mode = mode;
    h.run_steps(2);
    h
}

fn all_levels(h: &Harness<'static, AppState>) -> Vec<Vec<u16>> {
    let map = &h.state().globe.map;
    let n = map.face_size();
    let whole = vale_terrain::TexelRect {
        x0: 0,
        y0: 0,
        x1: n,
        y1: n,
    };
    let face = |face| {
        let mut levels = Vec::new();
        map.read_rect(face, whole, &mut levels);
        levels
    };
    (0..6).map(face).collect()
}

#[test]
#[ignore = "gpu"]
fn a_mountain_stroke_that_keeps_plain_rock_has_the_ground_of_no_rock_layers() {
    let _gpu = one_gpu_test();
    for mode in [Mode::Uplift, Mode::Range] {
        let [on, off] = [true, false].map(|layers| {
            let mut h = plain_harness(mode, layers);
            h.state_mut().globe.brush.strata_rock = RockChoice::Keep;
            pen_stroke_on_the_equator(&mut h);
            assert!(!layers || rock(&h).is_empty(), "{mode:?}");
            all_levels(&h)
        });
        assert!(on == off, "{mode:?}");
    }
}

#[test]
#[ignore = "gpu"]
fn a_mountain_stroke_lays_its_layers_and_one_undo_puts_back_the_ground_and_the_rock() {
    let _gpu = one_gpu_test();
    for mode in [Mode::Uplift, Mode::Range] {
        for (erosion, particles) in [(0.0, false), (0.5, false), (0.5, true)] {
            for layers in [false, true] {
                let mut h = if layers {
                    rock_harness(mode)
                } else {
                    plain_harness(mode, true)
                };
                let brush = &mut h.state_mut().globe.brush;
                assert_eq!(brush.strata_rock, RockChoice::Automatic);
                brush.erosion = erosion;
                (brush.uplift_particles, brush.range_particles) = (particles, particles);
                let (ground, old) = (all_levels(&h), rock(&h));
                pen_stroke_on_the_equator(&mut h);
                let case =
                    format!("{mode:?}, erosion {erosion}, particles {particles}, layers {layers}");
                let new = rock(&h);
                assert!(all_levels(&h) != ground && new != old, "{case}");
                // The layers of each place are as thick as the ground.
                let columns = columns(&h.state().globe.map);
                assert!(columns.iter().any(|(layers, _)| layers.len() > 1), "{case}");
                columns.into_iter().map(types).for_each(drop);
                let map = &mut h.state_mut().globe.map;
                assert!(map.undo(), "{case}");
                assert!(all_levels(&h) == ground && rock(&h) == old, "{case}");
                assert!(h.state_mut().globe.map.redo(), "{case}");
                assert!(rock(&h) == new, "{case}");
            }
        }
    }
}

#[test]
#[ignore = "gpu"]
fn erode_cuts_the_rock_and_an_undo_puts_it_back() {
    let _gpu = one_gpu_test();
    let mut h = rock_harness(Mode::Erode);
    let (map, before) = (h.state().globe.map.snapshot(), rock(&h));
    pen_stroke_on_the_equator(&mut h);
    let (down, _) = check_rule(&map, &h.state().globe.map, RockRule::Surface);
    assert!(down > 5, "{down}");
    let after = rock(&h);
    assert!(after != before);
    assert!(h.state_mut().globe.undo());
    h.run_steps(2);
    assert!(rock(&h) == before);
    assert!(h.state().globe.map.same_tiles(&map));
    assert!(h.state_mut().globe.redo());
    h.run_steps(2);
    assert!(rock(&h) == after);
}

#[test]
#[ignore = "gpu"]
fn erode_reads_the_rock() {
    let _gpu = one_gpu_test();
    for particles in [false, true] {
        let mut h = rock_harness(Mode::Erode);
        h.state_mut().globe.brush.erode_particles = particles;
        let on_rock = pen_stroke_on_the_equator(&mut h);
        drop(h);
        let mut h = rock_harness(Mode::Erode);
        let state = h.state_mut();
        state.globe.brush.erode_particles = particles;
        let id = state.selected_raster().unwrap();
        assert_eq!(state.set_rock_detail(id, None), Ok(true));
        assert!(pen_stroke_on_the_equator(&mut h) != on_rock);
    }
}

/// Two equal strokes on the same ground, and the world closes and opens between
/// them. Mountains and Island hold their stroke until the user applies it.
#[test]
#[ignore = "gpu"]
fn an_equal_stroke_after_a_reopen_brings_other_rock_only_with_random_layers() {
    let _gpu = one_gpu_test();
    for mode in [Mode::Uplift, Mode::Mountains, Mode::Island] {
        let mut h = rock_harness(mode);
        h.state_mut().globe.brush.erosion = 0.0;
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("world.gpkg");
        let state = h.state_mut();
        state.session = Some(Session::open(&path, &mut state.doc).unwrap());
        state.save_waiting().unwrap();
        let start = (all_levels(&h), rock(&h));
        let stroke = |h: &mut Harness<'static, AppState>| {
            let brush = &mut h.state_mut().globe.brush;
            (brush.mode, brush.erosion) = (mode, 0.0);
            let levels = pen_stroke_on_the_equator(h);
            h.state_mut().save_waiting().unwrap();
            (levels, rock(h))
        };
        let first = stroke(&mut h);
        assert!(first.1 != start.1);

        h.state_mut().run_action(Action::OpenWorld(path));
        for _ in 0..4000 {
            h.step();
            if h.state().opening().is_none() && !h.state().globe.loading() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        let id = h.state().doc.project.rasters()[0].id;
        h.state_mut().select(Some(LayerRef::Raster(id)));
        h.state_mut().globe.tool = Tool::Brush;
        h.run_steps(3);
        assert!(rock(&h) == first.1, "{mode:?}");
        h.state_mut().undo();
        h.run_steps(3);
        assert!((all_levels(&h), rock(&h)) == start, "{mode:?}");
        let second = stroke(&mut h);
        assert!(second.0 == first.0, "{mode:?} is not the same stroke");
        // The ground of an uplift and of mountains follows their layers, so
        // the layers come from the seed of the world.
        assert_eq!(second.1 == first.1, mode != Mode::Island, "{mode:?}");
    }
}

/// A held area goes into the heightmap after the user chose another mode. It
/// still brings the new rock of its own mode.
#[test]
#[ignore = "gpu"]
fn a_held_stroke_changes_the_rock_by_its_own_mode() {
    let _gpu = one_gpu_test();
    let mut h = rock_harness(Mode::Mountains);
    let before = h.state().globe.map.snapshot();
    let samples = (0..=24).map(|k| vale_app::globe::brush::Sample {
        dir: Some(lonlat_to_dir(f64::from(k) - 12.0, 0.0)),
        flow: 0.5,
        radius: 0.06,
    });
    pen_line_of(&mut h, samples.collect(), |_| {});
    wait_held(&mut h);
    assert_eq!(h.state().globe.holding(), Some(Mode::Mountains));
    // A held stroke does not change the rock.
    assert!(rock(&h) == *before.rock().unwrap());
    h.state_mut().globe.brush.mode = Mode::Erode;
    run_until_idle(&mut h);
    assert!(h.state().globe.holding().is_none());
    let (_, up) = check_rule(&before, &h.state().globe.map, RockRule::New);
    assert!(up > 5, "{up}");
}

/// Runs frames until the tiles of the overlay are there, and gives the canvas.
pub fn overlay_image(h: &mut Harness<'static, AppState>) -> image::RgbaImage {
    for _ in 0..400 {
        h.step();
        if !h.state().pipeline.vtiles().loading() {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(2));
    }
    assert!(!h.state().pipeline.vtiles().loading());
    h.run_steps(2);
    canvas_image(h)
}

/// The count of the pixels that differ.
pub fn differing(a: &image::RgbaImage, b: &image::RgbaImage) -> usize {
    a.pixels().zip(b.pixels()).filter(|(a, b)| a != b).count()
}

#[test]
#[ignore = "gpu"]
fn the_overlay_follows_a_stroke_an_undo_and_a_redo() {
    use vale_app::globe::WorldView;
    let _gpu = one_gpu_test();
    for world_view in [WorldView::Globe, WorldView::Flat] {
        let mut h = rock_harness(Mode::Erode);
        h.state_mut().globe.world_view = world_view;
        h.run_steps(2);
        let off = overlay_image(&mut h);
        h.state_mut().globe.preview.rock = true;
        let before = overlay_image(&mut h);
        assert!(differing(&off, &before) > 500, "{world_view:?}");
        h.state_mut().globe.world_view = WorldView::Globe;
        h.run_steps(2);
        pen_stroke_on_the_equator(&mut h);
        h.state_mut().globe.world_view = world_view;
        let after = overlay_image(&mut h);
        save(&before, &format!("rock_overlay_{world_view:?}_before"));
        save(&after, &format!("rock_overlay_{world_view:?}_after"));
        assert!(differing(&before, &after) > 50, "{world_view:?}");
        assert!(h.state_mut().globe.undo());
        assert!(differing(&overlay_image(&mut h), &before) < 5);
        assert!(h.state_mut().globe.redo());
        assert!(differing(&overlay_image(&mut h), &after) < 5);
        h.state_mut().globe.preview.rock = false;
        assert!(h.state_mut().globe.undo());
        assert!(differing(&overlay_image(&mut h), &off) < 5);
    }
}

/// One half of the island has new rock, and plain rock covers the other.
#[test]
#[ignore = "gpu"]
fn the_overlay_shows_plain_rock_with_the_opacity_of_the_settings() {
    use vale_app::globe::WorldView;
    use vale_app::globe::rock_tiles::PLAIN_ROCK;
    let _gpu = one_gpu_test();
    let near =
        |a: &image::Rgba<u8>, b: [f32; 3]| (0..3).all(|k| (f32::from(a[k]) - b[k]).abs() < 3.0);
    let gray = PLAIN_ROCK.map(f32::from);
    for world_view in [WorldView::Globe, WorldView::Flat] {
        let mut h = rock_harness(Mode::Uplift);
        let state = h.state_mut();
        let map = &mut state.globe.map;
        let (n, e) = (map.face_size(), map.elevation());
        map.begin_stroke_with(RockRule::Surface, 1, 0.003);
        for (y, x) in (0..n).flat_map(|y| (0..n / 2).map(move |x| (y, x))) {
            let meters = e.meters(map.get(0, x as i64, y as i64));
            if meters > 0.0 {
                map.set(0, x, y, e.level(meters + 100.0));
            }
        }
        assert!(map.end_stroke());
        state.globe.world_view = world_view;
        state.globe.preview.graticule = false;
        h.run_steps(2);
        let off = overlay_image(&mut h);
        let mut look = |opacity, plain| {
            let state = h.state_mut();
            state.globe.preview.rock = true;
            state.settings.rock_look.opacity = opacity;
            state.settings.rock_look.plain = plain;
            let name = format!("rock_look_{world_view:?}_{opacity}_{plain}");
            let image = overlay_image(&mut h);
            save(&image, &name);
            image
        };
        let (bare, full, half) = (look(1.0, false), look(1.0, true), look(0.5, true));
        let (mut plain, mut rock, mut sea) = (0, 0, 0);
        for (((off, bare), full), half) in (off.pixels().zip(bare.pixels()))
            .zip(full.pixels())
            .zip(half.pixels())
        {
            let mean = [0, 1, 2].map(|k| (f32::from(off[k]) + f32::from(full[k])) / 2.0);
            assert!(
                near(half, mean),
                "{world_view:?}: {off:?} {full:?} {half:?}"
            );
            if near(full, gray) && off == bare {
                plain += 1;
            } else if off != bare && bare == full {
                rock += 1;
            } else if off == full {
                sea += 1;
            }
        }
        for (name, count) in [("plain", plain), ("rock", rock), ("sea", sea)] {
            assert!(count > 200, "{world_view:?}: {count} pixels of {name}");
        }
    }
}

#[test]
#[ignore = "gpu"]
fn the_overlay_uses_memory_on_the_gpu_only_while_it_shows() {
    use vale_globe::gpu::tile_bytes;
    let _gpu = one_gpu_test();
    let render_state = render_state();
    let mut h = gpu_harness_on(render_state.clone());
    let id = h.state().selected_raster().unwrap();
    let state = h.state_mut();
    assert_eq!(state.set_rock_detail(id, Some(1)), Ok(true));
    overlay_image(&mut h);
    assert_eq!(tile_bytes(&render_state), 0);
    h.state_mut().globe.preview.rock = true;
    overlay_image(&mut h);
    assert!(tile_bytes(&render_state) > 0);
    // A hidden layer shows no rock.
    h.state_mut().set_raster_visible(id, false);
    overlay_image(&mut h);
    assert_eq!(tile_bytes(&render_state), 0);
    h.state_mut().set_raster_visible(id, true);
    overlay_image(&mut h);
    assert!(tile_bytes(&render_state) > 0);
    h.state_mut().globe.preview.rock = false;
    overlay_image(&mut h);
    assert_eq!(tile_bytes(&render_state), 0);
}

/// Paints an uplift and a range on a plain with rock layers, and saves the
/// ground and the rock overlay, for a person to look at. Prints the time from
/// the pen up to the end of the stroke.
#[test]
#[ignore = "gpu"]
fn manual_screenshots_of_the_rock_of_mountains() {
    let _gpu = one_gpu_test();
    for (name, mode, height) in [
        ("dome", Mode::Uplift, 500.0),
        ("alps", Mode::Uplift, 2500.0),
        ("range", Mode::Range, 1500.0),
    ] {
        let mut state = state();
        state.globe.set_face_size(8192);
        add_height(&mut state);
        let id = state.selected_raster().unwrap();
        assert_eq!(state.set_rock_detail(id, Some(1)), Ok(true));
        let globe = &mut state.globe;
        globe.preview.graticule = false;
        globe.view = GlobeView::centered(0.0, 0.0);
        globe.view.zoom = 9.0;
        globe.map.fill(Elevation::default().level(300.0));
        let setup = egui_kittest::wgpu::default_wgpu_setup();
        let mut h = headless::ui_harness(state, (1000.0, 800.0), 1.0, setup);
        h.set_render_every_step(true);
        h.run_steps(3);
        h.state_mut().globe.tool = Tool::Brush;
        choose_mode(&mut h, mode);
        h.state_mut().globe.brush.strength_m = height;
        h.state_mut().globe.pen_down();
        for i in 0..=60 {
            let t = f64::from(i) / 60.0 - 0.5;
            let sample = vale_app::globe::brush::Sample {
                dir: Some(lonlat_to_dir(6.0 * t, 1.2 * (4.0 * t).sin())),
                flow: 1.0,
                radius: 0.021,
            };
            let globe = &mut h.state_mut().globe;
            globe.pen_sample(sample, std::time::Instant::now());
            h.step();
        }
        h.state_mut().globe.pen_up();
        let start = std::time::Instant::now();
        while h.state().globe.busy() {
            h.step();
        }
        println!("{name}: {:.2} s", start.elapsed().as_secs_f64());
        for overlay in [false, true] {
            h.state_mut().globe.preview.rock = overlay;
            let image = overlay_image(&mut h);
            save(&image, &format!("mountain-rock-{name}-{overlay}"));
        }
    }
}

#[test]
#[ignore = "gpu"]
fn an_uplift_and_a_range_lay_the_chosen_rock_set() {
    use vale_app::rock_sets::RockSetRef;
    let _gpu = one_gpu_test();
    for mode in [Mode::Uplift, Mode::Range] {
        let mut h = plain_harness(mode, true);
        let set = RockSetRef::Ready("soft-rock");
        h.state_mut().globe.brush.strata_rock = RockChoice::Set(set);
        h.run_steps(2);
        pen_stroke_on_the_equator(&mut h);
        let rock = rock(&h);
        let used = (rock.tiles().into_iter()).flat_map(|key| rock.top_types(key).unwrap());
        let hard: Vec<f64> = used.filter_map(|k| rock.types().get(&k).copied()).collect();
        // The soft rock of the set, and its weak edge.
        assert!(
            !hard.is_empty() && hard.iter().all(|h| *h <= 0.2),
            "{mode:?}"
        );
    }
}
