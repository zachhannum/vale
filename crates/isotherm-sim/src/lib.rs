//! The climate model of Isotherm: a CPU reference version of each step.

use std::f64::consts::PI;

pub mod advection;
pub mod air;
pub mod circulation;
pub mod derived;
pub mod fine;
pub mod grid;
pub mod gyre;
pub mod humidity;
pub mod ice_drift;
pub mod knob;
pub mod ledger;
pub mod memory;
pub mod model;
pub mod observations;
pub mod ocean;
pub mod ops;
pub mod overturning;
pub mod preview;
pub mod progress;
pub mod rivers;
pub mod setup;
pub mod solver;
pub mod sparse_lu;
mod spline;
pub mod stepper;
pub mod summary;
pub mod sun;
pub mod timing;
pub mod tunable;
pub mod water;
pub mod zonal;

pub use air::Air;
pub use circulation::Circulation;
pub use fine::{Fine, Months, Threshold};
pub use grid::{Edge, Grid, Vector};
pub use ledger::Ledger;
pub use model::{MODEL_VERSION, Model, Params, RunState, cell_heights, land_cells};
pub use ops::Ops;
pub use progress::{
    ClearSky, Radiation, RunEnd, YearSummary, is_stable, is_unbalanced, result_fields, settings_key,
};
pub use setup::{Setup, State};
pub use stepper::Stepper;
pub use timing::Timing;
pub use water::WaterState;

/// The steps of each model year. The step count does not depend on the
/// planet, so a year of any length takes the same work.
pub const STEPS_PER_YEAR: u32 = 360;
/// The steps of each month. The twelve months are equal slices of the year.
pub const STEPS_PER_MONTH: u32 = STEPS_PER_YEAR / 12;

/// The mean flux of the star over one day at the top of the atmosphere, in
/// W/m², with `s0` the flux at the distance of the planet. The latitude and
/// the declination are in radians.
pub fn daily_mean_insolation(s0: f64, lat_rad: f64, declination_rad: f64) -> f64 {
    // The hour angle of sunset. 0 is polar night, and π is polar day.
    let h0 = (-lat_rad.tan() * declination_rad.tan())
        .clamp(-1.0, 1.0)
        .acos();
    s0 / PI
        * (h0 * lat_rad.sin() * declination_rad.sin()
            + lat_rad.cos() * declination_rad.cos() * h0.sin())
}

#[cfg(test)]
mod tests {
    use super::*;

    const S0: f64 = 1361.0;

    #[test]
    fn equator_at_equinox_gets_s0_over_pi() {
        let q = daily_mean_insolation(S0, 0.0, 0.0);
        assert!((q - S0 / PI).abs() < 1e-9);
    }

    #[test]
    fn pole_in_polar_night_gets_nothing() {
        let tilt = 23.44_f64.to_radians();
        assert!(daily_mean_insolation(S0, PI / 2.0, -tilt).abs() < 1e-9);
    }

    #[test]
    fn pole_in_polar_day_gets_s0_sin_declination() {
        let tilt = 23.44_f64.to_radians();
        let q = daily_mean_insolation(S0, PI / 2.0, tilt);
        assert!((q - S0 * tilt.sin()).abs() < 1e-6);
    }
}
