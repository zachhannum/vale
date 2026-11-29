//! The grid sizes that fit in the memory that the system gives the app, and
//! that the device runs fast enough.

use std::time::Instant;

use isotherm_fields::cells;
use isotherm_sim::memory::{model_bytes, snapshot_bytes};
use isotherm_sim::{Model, STEPS_PER_YEAR};
use isotherm_world::World;
pub use vale_shell::memory::{available, set_test_available};

/// The face sizes of the quality setting.
pub const QUALITIES: [usize; 4] = [32, 64, 128, 256];

/// The memory that stays free for the terrain, the globe, and the rest of
/// the app.
pub const RESERVE: u64 = 256 << 20;

/// The budget where the system gives no limit.
pub const FIXED_BUDGET: u64 = 1 << 30;

/// The longest time of a model year that the quality setting offers, in
/// seconds.
pub const YEAR_LIMIT_S: f64 = 60.0;

/// The time of a step at each face size of [`QUALITIES`], relative to 32,
/// as a desktop CPU measures it.
pub const STEP_FACTORS: [f64; 4] = [1.0, 4.7, 25.3, 140.4];

/// The time of a model year at face size `n`, in seconds, from the time of
/// a step at 32 in milliseconds.
pub fn year_seconds(ms_per_step_32: f64, face_size: usize) -> f64 {
    let factor = QUALITIES
        .iter()
        .position(|&n| n == face_size)
        .map_or(f64::INFINITY, |i| STEP_FACTORS[i]);
    ms_per_step_32 * factor * f64::from(STEPS_PER_YEAR) / 1000.0
}

/// The time of a step at 32 on this device, in milliseconds: the mean of a
/// few steps of `world`, after two steps that warm the caches.
pub fn measure_ms_per_step(world: &World) -> f64 {
    let mut model = Model::new(world, 32);
    model.run(2);
    let steps = 8;
    let start = Instant::now();
    model.run(steps);
    start.elapsed().as_secs_f64() * 1000.0 / steps as f64
}

/// The memory that a run of face size `n` needs at its peak: the model, one
/// copy of the state during a save, and the temperature layer of the globe,
/// with its levels in the main memory and on the GPU.
pub fn run_bytes(face_size: usize) -> u64 {
    let overlay = cells(face_size) as u64 * 2 * 2;
    model_bytes(face_size) + snapshot_bytes(face_size) + overlay
}

/// The face sizes whose run fits in `available` with `RESERVE` left.
/// `None`: the fixed budget. The smallest size is always offered.
pub fn offered(available: Option<u64>) -> Vec<usize> {
    let budget = available.unwrap_or(FIXED_BUDGET);
    QUALITIES
        .into_iter()
        .enumerate()
        .filter(|&(i, n)| i == 0 || run_bytes(n) + RESERVE <= budget)
        .map(|(_, n)| n)
        .collect()
}

/// The face sizes of the quality setting: the sizes that fit and whose
/// model year takes at most [`YEAR_LIMIT_S`]. `ms_per_step_32`: the measured
/// time of a step at 32, or `None` before the measurement, which offers 32
/// only.
pub fn qualities(available: Option<u64>, ms_per_step_32: Option<f64>) -> Vec<usize> {
    offered(available)
        .into_iter()
        .enumerate()
        .filter(|&(i, n)| {
            i == 0 || ms_per_step_32.is_some_and(|ms| year_seconds(ms, n) <= YEAR_LIMIT_S)
        })
        .map(|(_, n)| n)
        .collect()
}

/// The face size of a new run: the grid of the live view.
pub fn default_quality(offered: &[usize]) -> usize {
    offered.first().copied().unwrap_or(QUALITIES[0])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_holds_the_model_and_a_snapshot() {
        for n in QUALITIES {
            assert!(run_bytes(n) >= model_bytes(n) + snapshot_bytes(n));
        }
    }

    #[test]
    fn the_offered_sizes_grow_with_the_memory() {
        assert_eq!(offered(Some(0)), vec![32]);
        assert_eq!(offered(Some(RESERVE + run_bytes(64))), vec![32, 64]);
        assert_eq!(offered(None), vec![32, 64, 128]);
        let mut last = 0;
        for mb in (0..2048).step_by(64) {
            let sizes = offered(Some(mb << 20));
            assert_eq!(sizes[..], QUALITIES[..sizes.len()]);
            assert!(sizes.len() >= last);
            last = sizes.len();
        }
    }

    #[test]
    fn the_memory_of_a_run_is_the_table_of_the_design() {
        // The table "Memory of a run" in `docs/isotherm/DESIGN.md`, in MB of
        // 2^20 bytes.
        let table = [(32, 13.2), (64, 52.6), (128, 209.8), (256, 838.6)];
        for (n, mb) in table {
            let got = run_bytes(n) as f64 / f64::from(1 << 20);
            assert!((got - mb).abs() < 0.05, "{n}: {got:.2} MB");
        }
    }

    #[test]
    fn the_quality_setting_offers_the_grids_that_run_a_year_in_a_minute() {
        // 4 ms per step: a year takes 1.4 s at 32, 6.8 s at 64, 36 s at 128,
        // and 202 s at 256.
        let all = Some(u64::MAX);
        assert_eq!(qualities(all, Some(4.0)), vec![32, 64, 128]);
        assert_eq!(qualities(all, Some(1.0)), QUALITIES.to_vec());
        assert_eq!(qualities(all, Some(1000.0)), vec![32]);
        assert_eq!(qualities(all, None), vec![32]);
        // The memory still limits the grids of a fast device.
        assert_eq!(qualities(Some(0), Some(0.1)), vec![32]);
        assert!((year_seconds(4.0, 32) - 1.44).abs() < 1e-9);
        assert!((year_seconds(4.0, 128) - 36.432).abs() < 1e-9);
        assert_eq!(default_quality(&qualities(None, None)), 32);
    }

    #[test]
    fn a_step_takes_a_measured_time() {
        let world = World::flat("Flat", isotherm_world::Planet::earth(), 8);
        let ms = measure_ms_per_step(&world);
        assert!(ms > 0.0 && ms.is_finite(), "{ms}");
    }
}
