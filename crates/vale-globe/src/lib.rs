//! The globe renderer, the navigation, and the flat view. The app gives the
//! renderer its layers and their looks.

pub use vale_shell::compile;
mod brushes;
mod compiles;
pub mod detail;
pub mod edge_cache;
pub mod edges;
pub mod extent;
pub mod flat;
mod flat_change;
pub mod frame;
pub mod gpu;
pub mod math;
pub mod nav;
pub mod preview;
pub mod tiles;
pub mod view;
