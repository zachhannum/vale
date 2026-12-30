use std::time::Instant;

use super::*;
use crate::heightmap::Limits;
use crate::range::{RangeLine, RangeSpec, erode_range};

/// The time of the end of a stroke of Range over about 100 tiles, of a change
/// of the detail of its rock, and of a step of Erode.
#[test]
#[ignore = "gives times only"]
fn manual_times_of_the_rock() {
    const FACE: usize = 8192;
    let time = |what: &str, f: &mut dyn FnMut()| {
        let start = Instant::now();
        f();
        println!("  {what}: {:.1} ms", start.elapsed().as_secs_f64() * 1000.0);
    };
    // The ground after each stroke, from a first run with no rock.
    let mut ground = Heightmap::new(FACE, level(200.0));
    let states: Vec<Heightmap> = (0..3)
        .map(|k| {
            let spec = RangeSpec {
                radius: 0.15,
                height: 9000.0,
                spacing: 0.006,
                uniformity: 0.0,
                seed: k,
                limits: Limits::default(),
            };
            let mut line = RangeLine::new(spec, FACE);
            for i in 0..=100 {
                let at = [1.0, f64::from(i) * 0.01 - 0.5, 0.02 * f64::from(k)];
                line.push(crate::math::normalize(at), 1.0);
            }
            ground.range(&line.plan_between(0.0..line.length()));
            let heights =
                WindowHeights::new(&ground, Window::centered(erode::CENTER, FACE, 8, 512));
            let mut erosion = Erosion::window_alone(&heights);
            let step = erode_range(&mut erosion, &line, 0.0..line.length(), 0.5);
            ground.erode(&step);
            ground.snapshot()
        })
        .collect();
    for cell in [None, Some(4), Some(2), Some(1)] {
        println!("cells of {cell:?}");
        let mut map = Heightmap::new(FACE, level(200.0));
        map.set_rock_detail(cell);
        for (k, state) in states.iter().enumerate() {
            map.begin_stroke_with(RockRule::New, k as u64, ROCK_LIFT_KM / 6371.0);
            for (face, rect) in state.allocated_rects() {
                let mut levels = Vec::new();
                state.read_rect(face, rect, &mut levels);
                map.store_rect(face, rect, &levels);
            }
            time("end of a stroke", &mut || {
                map.end_stroke();
            });
        }
        println!("  {} tiles changed", map.changed().count());
        for cells in [2, 8] {
            let heights =
                WindowHeights::new(&map, Window::centered(erode::CENTER, FACE, cells, 512));
            let mut erosion = Erosion::window_alone(&heights);
            erosion.set_rock(map.rock().cloned());
            let brush = ErodeBrush {
                center: erode::CENTER,
                radius: 180.0 * cells as f64 * FRAC_PI_2 / FACE as f64,
                hardness: 0.4,
                flow: 1.0,
            };
            for step in ["first", "second", "third"] {
                time(
                    &format!("{step} step of Erode, {cells} texels"),
                    &mut || {
                        erosion.steps(&[brush], 2.0, 1);
                    },
                );
            }
        }
        for cells in [512, 768] {
            let heights = WindowHeights::new(&map, Window::centered(erode::CENTER, FACE, 1, cells));
            let mut erosion = Erosion::window_alone(&heights);
            erosion.set_rock(map.rock().cloned());
            let brush = ErodeBrush {
                center: erode::CENTER,
                radius: 0.37 * cells as f64 * FRAC_PI_2 / FACE as f64,
                hardness: 0.4,
                flow: 1.0,
            };
            let particles = ParticleBrush {
                settings: ParticleSettings::default(),
                world_km: 6371.0,
                runs: 1,
            };
            for step in ["first", "second", "third", "fourth"] {
                time(
                    &format!("{step} step with particles, {cells} cells"),
                    &mut || {
                        erosion.particle_step(&[brush], &particles);
                    },
                );
            }
        }
        let Some(rock) = map.rock() else {
            continue;
        };
        let (tiles, bytes) = (rock.tiles().len(), rock.memory_bytes());
        println!("  {tiles} tiles with {} KB each", bytes / tiles / 1024);
        for other in ROCK_CELLS.into_iter().filter(|other| Some(*other) != cell) {
            let mut map = map.snapshot();
            time(&format!("change to cells of {other}"), &mut || {
                map.set_rock_detail(Some(other));
            });
        }
        time("undo", &mut || {
            map.undo();
        });
    }
}
