//! The memory that the system still gives the app, and the memory that a
//! whole heightmap needs.

pub use vale_shell::memory::{available, set_test_available};
use vale_terrain::{FACES, Heightmap};

/// The bytes of one texel of a whole heightmap, as an iPhone measured: 2 in
/// the main memory, 2 on the GPU with a third more for the coarser levels,
/// and about 1.6 more that neither of them counts.
const BYTES_PER_TEXEL: f64 = 6.25;

/// The memory that stays free for the rest of the app after a heightmap
/// loads.
pub const RESERVE: u64 = 256 << 20;

/// The memory that a whole heightmap with all its tiles needs, in the main
/// memory and on the GPU together.
pub fn heightmap_bytes(face_size: usize) -> u64 {
    let texels = (FACES * face_size * face_size) as f64;
    (texels * BYTES_PER_TEXEL) as u64
}

/// True if a whole heightmap with `rock` bytes of rock fits in `available`
/// bytes and leaves `RESERVE`. With no limit, each heightmap fits.
pub fn heightmap_fits(face_size: usize, rock: u64, available: Option<u64>) -> bool {
    fits(heightmap_bytes(face_size) + rock, available)
}

/// True if `need` more bytes fit in `available` bytes and leave `RESERVE`.
/// With no limit, they fit.
pub fn fits(need: u64, available: Option<u64>) -> bool {
    available.is_none_or(|bytes| need + RESERVE <= bytes)
}

/// The bytes of the rock of a tile that is all land, as measured on tiles with
/// the rock of many strokes.
fn rock_tile_bytes(cell: usize) -> usize {
    match cell {
        1 => 500_000,
        2 => 150_000,
        _ => 45_000,
    }
}

/// The memory that the rock layers of a heightmap need after they turn on and
/// all the land gets rock, or after their cells get the size `cell`, in bytes.
pub fn rock_bytes(map: &Heightmap, cell: usize) -> u64 {
    if let Some(rock) = map.rock() {
        return (rock.memory_bytes() * rock.cell_size().pow(2) / cell.pow(2)) as u64;
    }
    let sea = map.elevation().sea_level();
    let land = |tile: &usize| {
        let levels = map.shared_tile(*tile);
        levels.is_some_and(|levels| levels.iter().any(|&level| u32::from(level) >= sea))
    };
    (map.allocated().filter(land).count() * rock_tile_bytes(cell)) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_heightmap_of_face_8192_needs_what_an_iphone_measured() {
        // The footprint grew by about 2,400 MB when the layer loaded.
        let mb = heightmap_bytes(8192) >> 20;
        assert!((2300..2500).contains(&mb), "{mb}");
    }

    #[test]
    fn a_heightmap_fits_only_with_the_reserve_left() {
        let need = heightmap_bytes(4096);
        assert!(heightmap_fits(4096, 0, None));
        assert!(heightmap_fits(4096, 0, Some(need + RESERVE)));
        assert!(!heightmap_fits(4096, 1, Some(need + RESERVE)));
        assert!(!heightmap_fits(4096, 0, Some(need + RESERVE - 1)));
        assert!(!heightmap_fits(8192, 0, Some(2 << 30)));
    }
}
