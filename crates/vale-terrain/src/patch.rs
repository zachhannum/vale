//! A square grid of heights on a plane that touches the sphere.

use crate::heightmap::Heightmap;
use crate::math::{V3, add, cross, length, normalize, scale};

/// A square grid of heights in meters on a plane. Row 0 is the south edge,
/// and each row runs from west to east. `size` is a power of two.
#[derive(Clone, Debug, PartialEq)]
pub struct Patch {
    pub size: usize,
    pub cell_m: f64,
    pub heights: Vec<f32>,
}

impl Patch {
    /// A patch on the plane that touches a sphere of radius `radius_km` at
    /// `center`, a unit vector. The x axis points east and the y axis points
    /// north. At an exact pole, the x axis is the direction of +Y. `height`
    /// gives the height in meters at a unit vector.
    pub fn from_fn(
        center: V3,
        radius_km: f64,
        size: usize,
        cell_m: f64,
        mut height: impl FnMut(V3) -> f64,
    ) -> Patch {
        assert!(size.is_power_of_two(), "the patch size is a power of two");
        let center = normalize(center);
        let east = cross([0.0, 0.0, 1.0], center);
        let east = if length(east) < 1e-12 {
            [0.0, 1.0, 0.0]
        } else {
            normalize(east)
        };
        let north = cross(center, east);
        let radius_m = radius_km * 1000.0;
        let half = (size as f64 - 1.0) * 0.5;
        let mut heights = Vec::with_capacity(size * size);
        for j in 0..size {
            let y = (j as f64 - half) * cell_m / radius_m;
            for i in 0..size {
                let x = (i as f64 - half) * cell_m / radius_m;
                let d = normalize(add(center, add(scale(east, x), scale(north, y))));
                heights.push(height(d) as f32);
            }
        }
        Patch {
            size,
            cell_m,
            heights,
        }
    }

    /// A patch of a heightmap, with bilinear reads. See `from_fn`.
    pub fn from_heightmap(
        map: &Heightmap,
        center: V3,
        radius_km: f64,
        size: usize,
        cell_m: f64,
    ) -> Patch {
        let elevation = map.elevation();
        Patch::from_fn(center, radius_km, size, cell_m, |d| {
            elevation.min + map.level_between(d, true) * elevation.meters_per_level()
        })
    }
}
