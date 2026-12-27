//! How a stroke changes the rock.

use super::ground::block_ground;
use super::*;

/// How a stroke changes the rock under its ground.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RockRule {
    /// The layers move up and down with the ground.
    #[default]
    Follow,
    /// The layers stay at their heights, and the ground cuts them. Ground
    /// that goes up above the top of the list lifts the layers with it.
    Surface,
}

impl Mode {
    /// How a stroke of the mode changes the rock.
    pub fn rock_rule(self) -> RockRule {
        match self {
            Mode::Smooth
            | Mode::Flatten
            | Mode::Paint
            | Mode::Terrace
            | Mode::Shape
            | Mode::Carve
            | Mode::Ridge
            | Mode::Deposit
            | Mode::Erode
            | Mode::Weather
            | Mode::Noise
            | Mode::Coastline => RockRule::Surface,
            Mode::Raise
            | Mode::Lower
            | Mode::Uplift
            | Mode::Warp
            | Mode::OceanRidge
            | Mode::Range
            | Mode::Folds
            | Mode::Mountains
            | Mode::Island
            | Mode::Compress
            | Mode::Push
            | Mode::Basin
            | Mode::Seamounts
            | Mode::AbyssalHills
            | Mode::Margin
            | Mode::Hotspot
            | Mode::IslandChain
            | Mode::Plateau
            | Mode::Trench
            | Mode::Scarp => RockRule::Follow,
        }
    }
}

impl RockMap {
    /// Changes the rock by `RockRule::Surface` after a change of the ground in
    /// `rects` from `old` to `new`.
    pub(crate) fn cut(
        &mut self,
        old: &Heightmap,
        new: &Heightmap,
        rects: impl Iterator<Item = (usize, TexelRect)>,
    ) {
        let cell = self.cell;
        self.edit_cells(keys_over(rects), |key| {
            let ground = [old, new].map(|map| block_ground(map, key, cell));
            move |at, rock| {
                let [old, new] = [0, 1].map(|k| i32::from(ground[k][at]));
                let gone = i32::from(rock.gone) + old - new;
                RockCell {
                    gone: gone.clamp(0, u16::MAX.into()) as u16,
                    ..rock
                }
            }
        });
    }
}
