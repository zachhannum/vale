//! The core at 0.1 bar on the Earth terrain: the first step at which the air
//! is not finite or leaves its range, and the field and the cell of it. Run with
//! `cargo test --release -p isotherm-sim --test worlds_01bar_manual -- --ignored --nocapture`.

use isotherm_sim::Model;

fn first_bad(model: &Model) -> Option<String> {
    let c = &model.atmosphere().core;
    let n = c.s.ps.len();
    let (grid, s) = (&c.grid, &c.s);
    let _ = grid;
    for (i, p) in s.ps.iter().enumerate() {
        if !(p.is_finite() && *p > 0.0) {
            return Some(format!("ps {p} at cell {i}"));
        }
    }
    for (j, t) in s.t.iter().enumerate() {
        if !(t.is_finite() && *t > 100.0 && *t < 400.0) {
            return Some(format!("T {t} at level {} cell {}", j / n, j % n));
        }
    }
    for (j, q) in s.q.iter().enumerate() {
        if !(q.is_finite() && *q > -1e-4) {
            return Some(format!("q {q} at level {} cell {}", j / n, j % n));
        }
    }
    for (j, u) in s.u.iter().enumerate() {
        if !u.is_finite() || u.abs() > 150.0 {
            return Some(format!("u {u} at edge index {j}"));
        }
    }
    None
}

fn run(grid: usize, steps: usize) {
    let mut world = isotherm_import::earth().unwrap();
    world.planet.atmosphere.surface_pressure_pa = 1.0e4;
    let start = std::time::Instant::now();
    let mut model = Model::new_core(&world, grid);
    println!(
        "grid {grid}: built in {:.1?}, bad: {:?}",
        start.elapsed(),
        first_bad(&model)
    );
    for k in 0..steps {
        model.step();
        if let Some(bad) = first_bad(&model) {
            println!("grid {grid}: step {k}: {bad}");
            return;
        }
    }
    println!("grid {grid}: {steps} steps finite, {:.1?}", start.elapsed());
}

#[test]
#[ignore = "manual: the first bad step of the core at 0.1 bar"]
fn manual_01bar_cpu_64() {
    run(64, isotherm_sim::STEPS_PER_YEAR as usize);
}

#[test]
#[ignore = "manual: the first bad step of the core at 0.1 bar"]
fn manual_01bar_cpu_256() {
    run(256, 500);
}
