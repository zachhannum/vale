//! The GPU run with the preview air: the statistical-dynamical air of tier 2,
//! on the Coarse grid. It is the GPU side of `isotherm_sim::preview`.

pub mod model;
pub mod solve;
mod vapor;

pub use model::{GpuPreviewModel, SECTIONS};
