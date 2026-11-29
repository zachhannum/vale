//! The Earth preset: the terrain of ETOPO 2022 and the planet of the Earth.

use isotherm_world::{Planet, World};

use crate::{ImportError, Samples, Scale, read_image, to_terrain};

/// The heightmap of the Earth preset. `scripts/etopo-earth.sh` makes it.
const EARTH_PNG: &[u8] = include_bytes!("../data/earth.png");

/// The face size of the terrain of the Earth preset.
pub const EARTH_FACE_SIZE: usize = 256;

/// The Earth preset.
pub fn earth() -> Result<World, ImportError> {
    let samples = stretch_signed_16(read_image("earth.png", EARTH_PNG)?);
    Ok(World {
        name: "Earth".to_owned(),
        planet: Planet::earth(),
        terrain: to_terrain(&samples, Scale::default(), EARTH_FACE_SIZE)?,
    })
}

/// Heights in meters from the levels of a signed 16-bit heightmap, where a
/// level minus 32,768 is the height. The range of the heights is that of the
/// data, so the sea level slider spans only the heights of the world.
fn stretch_signed_16(samples: Samples) -> Samples {
    let Samples::Levels {
        width,
        height,
        levels,
        ..
    } = samples
    else {
        return samples;
    };
    let low = levels.iter().copied().min().unwrap_or(0);
    let high = levels.iter().copied().max().unwrap_or(0).max(low + 1);
    let span = f64::from(high - low);
    let levels = levels
        .iter()
        .map(|&l| (f64::from(l - low) / span * 65535.0).round() as u16)
        .collect();
    let meters = |l: u16| f64::from(i32::from(l) - 32768);
    Samples::Meters {
        width,
        height,
        levels,
        low_m: meters(low),
        high_m: meters(high),
    }
}
