//! The time of a model year at each grid size. Run it with
//! `cargo test --release -p isotherm-sim --test speed -- --ignored --nocapture`.

use std::time::Instant;

use isotherm_sim::{Model, STEPS_PER_YEAR};

/// The seconds of one model year of the Earth at face size `n`, after one
/// year of spin-up, and the mean V-cycles of a solve.
fn year(n: usize) -> (f64, f64) {
    let world = isotherm_import::earth().unwrap();
    let mut model = Model::new(&world, n);
    model.run(u64::from(STEPS_PER_YEAR));
    let mut cycles = 0;
    let start = Instant::now();
    for _ in 0..STEPS_PER_YEAR {
        model.step();
        cycles += model.iterations();
    }
    let seconds = start.elapsed().as_secs_f64();
    (seconds, cycles as f64 / f64::from(STEPS_PER_YEAR))
}

#[test]
#[ignore = "manual"]
fn manual_a_year_at_64_takes_less_than_5_times_a_year_at_32() {
    let sizes: Vec<usize> = std::env::var("ISOTHERM_SIZES")
        .map(|s| s.split(',').map(|n| n.parse().unwrap()).collect())
        .unwrap_or(vec![32, 64]);
    let mut times = Vec::new();
    for &n in &sizes {
        let (seconds, cycles) = year(n);
        eprintln!("n = {n}: {seconds:.2} s per year, {cycles:.1} cycles per solve");
        times.push(seconds);
    }
    if sizes.starts_with(&[32, 64]) {
        assert!(times[1] < 5.0 * times[0], "{times:?}");
    }
}
