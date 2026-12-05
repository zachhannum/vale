//! The bookkeeping of a run: the step count, the monthly means, the log of
//! the years, and the end of the run.

use isotherm_fields::{Means, Output};

use crate::progress::{Radiation, RunEnd, YearSummary, is_stable};
use crate::{STEPS_PER_MONTH, STEPS_PER_YEAR};

/// The bookkeeping of a run.
#[derive(Clone, Debug)]
pub struct Ledger {
    pub means: Means,
    /// The steps that the run took.
    pub step: u64,
    /// The key of the settings that the run started with. The model keeps
    /// it and does not read it.
    pub settings_key: u64,
    pub end: Option<RunEnd>,
    /// The global means of each finished year.
    pub years: Vec<YearSummary>,
    /// The sums over the steps of the current year of the global means of
    /// the absorbed light and of the outgoing infrared, in W/m².
    pub year_energy: [f64; 2],
    /// The sums over the steps of the current year of the global means of
    /// the light at the top of the atmosphere and of the absorbed light and
    /// the outgoing infrared under a clear sky, in W/m², and the count of
    /// the steps. The ledger keeps them only in memory.
    pub year_clear: [f64; 3],
    pub clear_steps: u32,
    /// The radiation of the last year whose steps all ran in memory.
    pub radiation: Option<Radiation>,
}

impl Ledger {
    pub fn new(face_size: usize) -> Ledger {
        Ledger {
            means: Means::new(face_size, &Output::ALL),
            step: 0,
            settings_key: 0,
            end: None,
            years: Vec::new(),
            year_energy: [0.0; 2],
            year_clear: [0.0; 3],
            clear_steps: 0,
            radiation: None,
        }
    }

    /// The month of the next step, from 0 to 11.
    pub fn month(&self) -> usize {
        (self.step % u64::from(STEPS_PER_YEAR)) as usize / STEPS_PER_MONTH as usize
    }

    /// Adds the sums over the planet of the absorbed light and of the
    /// outgoing infrared of a step, in W.
    pub fn add_energy(&mut self, absorbed: f64, outgoing: f64) {
        let sphere = 4.0 * std::f64::consts::PI;
        self.year_energy[0] += absorbed / sphere;
        self.year_energy[1] += outgoing / sphere;
    }

    /// Adds the sums over the planet of the light at the top of the
    /// atmosphere and of the absorbed light and the outgoing infrared under
    /// a clear sky of a step, in W.
    pub fn add_clear(&mut self, incoming: f64, absorbed: f64, outgoing: f64) {
        let sphere = 4.0 * std::f64::consts::PI;
        self.year_clear[0] += incoming / sphere;
        self.year_clear[1] += absorbed / sphere;
        self.year_clear[2] += outgoing / sphere;
        self.clear_steps += 1;
    }

    /// Counts a step after its means are added. The last step of a month
    /// closes it, and fails the run if `healthy` returns false. The last
    /// step of a year logs it.
    pub fn end_step(&mut self, areas: &[f64], healthy: impl FnOnce() -> bool) {
        self.step += 1;
        // The last step of a month closes it, so a run of whole years has
        // the mean of each month.
        if self.step.is_multiple_of(u64::from(STEPS_PER_MONTH)) {
            self.means.close();
            if !healthy() {
                self.end = Some(RunEnd::Failed);
                return;
            }
        }
        if self.step.is_multiple_of(u64::from(STEPS_PER_YEAR)) {
            self.finish_year(areas);
        }
    }

    /// Adds the global means of the year that ends to the log, and stops a
    /// stable run.
    fn finish_year(&mut self, areas: &[f64]) {
        let field = self.means.field(Output::Temperature);
        let sum: f64 = field
            .year
            .iter()
            .enumerate()
            .map(|(i, &t)| f64::from(t) * areas[i])
            .sum();
        let steps = f64::from(STEPS_PER_YEAR);
        self.years.push(YearSummary {
            mean_c: sum / (4.0 * std::f64::consts::PI),
            absorbed_w: self.year_energy[0] / steps,
            outgoing_w: self.year_energy[1] / steps,
        });
        if self.clear_steps == STEPS_PER_YEAR {
            let [incoming, absorbed, outgoing] = self.year_clear.map(|v| v / steps);
            self.radiation = Some(Radiation {
                incoming_w: incoming,
                absorbed_w: self.year_energy[0] / steps,
                outgoing_w: self.year_energy[1] / steps,
                clear_absorbed_w: absorbed,
                clear_outgoing_w: outgoing,
            });
        }
        self.year_energy = [0.0; 2];
        self.year_clear = [0.0; 3];
        self.clear_steps = 0;
        let means: Vec<f64> = self.years.iter().map(|y| y.mean_c).collect();
        if is_stable(&means) {
            self.end = Some(RunEnd::Stable);
        }
    }

    pub fn heap_bytes(&self) -> u64 {
        self.means.heap_bytes() + (self.years.capacity() * size_of::<YearSummary>()) as u64
    }
}
