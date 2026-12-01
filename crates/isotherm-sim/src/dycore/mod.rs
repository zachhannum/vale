//! The dynamical core of the atmosphere: a C-grid on the cube sphere of
//! [`crate::grid::Grid`]. The module does not depend on the rest of the
//! climate model.

pub mod mesh;

pub use mesh::Mesh;
