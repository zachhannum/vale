//! The time that each part of a run takes, for the Timing list of the Run
//! panel.

use std::time::Instant;

use crate::STEPS_PER_YEAR;

/// The times in a model year of a part of each step.
pub const EACH_STEP: u32 = STEPS_PER_YEAR;
/// The times in a model year of a part of each month.
pub const EACH_MONTH: u32 = 12;

/// The time of one part of a run.
#[derive(Clone, Debug, PartialEq)]
pub struct TimedPart {
    pub name: &'static str,
    /// The part runs on the GPU. Its time is inside the wait of the CPU for
    /// the GPU.
    pub gpu: bool,
    /// The seconds of the timed runs of the part, and their count.
    pub seconds: f64,
    pub count: u64,
    /// The runs of the part in a model year.
    pub per_year: u32,
}

impl TimedPart {
    /// The seconds of the part in a model year, from the mean of its timed
    /// runs.
    pub fn seconds_per_year(&self) -> f64 {
        if self.count == 0 {
            return 0.0;
        }
        self.seconds / self.count as f64 * f64::from(self.per_year)
    }
}

/// The times of the parts of a run, in the order of their first time.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Timing {
    parts: Vec<TimedPart>,
}

impl Timing {
    /// Adds one run of the part `name` of the CPU that took `seconds`.
    pub fn add(&mut self, name: &'static str, per_year: u32, seconds: f64) {
        self.add_part(name, false, per_year, seconds, 1);
    }

    /// Adds `seconds` to the last run of the part `name` of the CPU.
    pub fn extend(&mut self, name: &'static str, per_year: u32, seconds: f64) {
        self.add_part(name, false, per_year, seconds, 0);
    }

    /// Adds one run of the part `name` of the GPU that took `seconds`.
    pub fn add_gpu(&mut self, name: &'static str, seconds: f64) {
        self.add_part(name, true, EACH_STEP, seconds, 1);
    }

    fn add_part(&mut self, name: &'static str, gpu: bool, per_year: u32, seconds: f64, count: u64) {
        match self
            .parts
            .iter_mut()
            .find(|p| p.name == name && p.gpu == gpu)
        {
            Some(part) => {
                part.seconds += seconds;
                part.count += count;
            }
            None => self.parts.push(TimedPart {
                name,
                gpu,
                seconds,
                count,
                per_year,
            }),
        }
    }

    pub fn parts(&self) -> &[TimedPart] {
        &self.parts
    }

    /// These times and the times of `other`.
    pub fn joined(&self, other: &Timing) -> Timing {
        let mut out = self.clone();
        for p in &other.parts {
            out.add_part(p.name, p.gpu, p.per_year, p.seconds, p.count);
        }
        out
    }

    /// The seconds in a model year of the parts of the CPU.
    pub fn cpu_seconds_per_year(&self) -> f64 {
        self.parts
            .iter()
            .filter(|p| !p.gpu)
            .map(TimedPart::seconds_per_year)
            .sum()
    }
}

/// A clock that times the parts of a step one after the other: each lap
/// ends one part and starts the next.
#[derive(Clone, Copy, Debug)]
pub struct Lap(Instant);

impl Lap {
    pub fn start() -> Lap {
        Lap(Instant::now())
    }

    /// Ends a second span of the last run of the part `name`, and starts
    /// the next part.
    pub fn extend(&mut self, timing: &mut Timing, name: &'static str, per_year: u32) {
        let now = Instant::now();
        timing.extend(name, per_year, (now - self.0).as_secs_f64());
        self.0 = now;
    }

    /// Ends the part `name`, which runs `per_year` times in a model year,
    /// and starts the next part.
    pub fn lap(&mut self, timing: &mut Timing, name: &'static str, per_year: u32) {
        let now = Instant::now();
        timing.add(name, per_year, (now - self.0).as_secs_f64());
        self.0 = now;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_takes_the_mean_of_its_runs_times_its_runs_in_a_year() {
        let mut timing = Timing::default();
        timing.add("Air", EACH_STEP, 0.010);
        timing.add("Air", EACH_STEP, 0.030);
        timing.add("Ocean currents", EACH_MONTH, 0.5);
        timing.extend("Air", EACH_STEP, 0.020);
        timing.add_gpu("Heat solve", 0.002);
        let parts = timing.parts();
        assert_eq!(parts.len(), 3);
        assert_eq!(parts[0].count, 2);
        assert!((parts[0].seconds_per_year() - 0.030 * 360.0).abs() < 1e-9);
        assert!((parts[1].seconds_per_year() - 6.0).abs() < 1e-9);
        assert!(parts[2].gpu);
        assert!((timing.cpu_seconds_per_year() - (10.8 + 6.0)).abs() < 1e-9);
    }

    #[test]
    fn joined_times_add_the_runs_of_a_part_of_both() {
        let mut a = Timing::default();
        a.add("Air", EACH_STEP, 1.0);
        let mut b = Timing::default();
        b.add("Air", EACH_STEP, 3.0);
        b.add("Finishing", EACH_MONTH, 2.0);
        b.add_gpu("Air", 5.0);
        let joined = a.joined(&b);
        let parts = joined.parts();
        assert_eq!(parts.len(), 3);
        assert_eq!((parts[0].seconds, parts[0].count), (4.0, 2));
        assert_eq!(parts[1].name, "Finishing");
        assert!(parts[2].gpu);
    }

    #[test]
    fn a_part_with_no_run_takes_no_time() {
        let part = TimedPart {
            name: "Air",
            gpu: false,
            seconds: 0.0,
            count: 0,
            per_year: EACH_STEP,
        };
        assert_eq!(part.seconds_per_year(), 0.0);
    }
}
