//! The finishing step of Isotherm. At the end of each month, it brings the
//! temperature, the rain, and the snow from the simulation grid to the
//! finer finishing grid of the quality setting, with the heights of the
//! terrain. It does not change the simulation. `docs/isotherm/SCIENCE.md`
//! gives the rules under "Finishing step".

pub mod fft;
pub mod finisher;
pub mod orographic;

pub use finisher::{Constants, FinishedMonth, Finisher, MonthInputs};
