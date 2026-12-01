//! The dynamical core of the atmosphere: a C-grid on the cube sphere of
//! [`crate::grid::Grid`]. The module does not depend on the rest of the
//! climate model.

#![allow(clippy::needless_range_loop)]

pub mod cases;
pub mod forcing;
pub mod horizontal;
pub mod implicit;
pub mod mesh;
pub mod parallel;
pub mod shallow;
pub mod state;
pub mod step;
pub mod tracer;
pub mod vertical;

pub use mesh::Mesh;
