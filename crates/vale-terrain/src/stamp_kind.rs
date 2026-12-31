//! The kinds of GPU passes that change levels.

use crate::heightmap::Mode;
#[cfg(feature = "gpu")]
use crate::heightmap::Stamp;

/// A kind of pass of `GpuHeightmap`. Each kind has its own pipeline.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum StampKind {
    Raise,
    Lower,
    Smooth,
    /// The means of the ground on the fine nodes of a smooth stamp.
    SmoothFine,
    /// The same for a large smooth stamp, with the means of blocks.
    SmoothBlock,
    /// The means on the nodes of the filter of a smooth stamp.
    SmoothMean,
    /// The filter on those nodes.
    SmoothBlur,
    Flatten,
    Carve,
    Erode,
    Weather,
    Warp,
    Ridge,
    Deposit,
    OceanRidge,
    Range,
    Push,
    Noise,
    Terrace,
    Shape,
    Paint,
    Seamounts,
    Abyssal,
    Margin,
    Hotspot,
    Plateau,
    Trench,
    Scarp,
    Coastline,
    Land,
    /// An uplift stamp with a relief above 0. Without it, the kind is
    /// `Raise`.
    Uplift,
}

impl StampKind {
    /// Each kind one time, in the order in which a background queue compiles
    /// them. The kinds of the common brushes come first.
    pub const ALL: [StampKind; 31] = [
        StampKind::Raise,
        StampKind::Lower,
        StampKind::Smooth,
        StampKind::SmoothFine,
        StampKind::SmoothBlock,
        StampKind::SmoothMean,
        StampKind::SmoothBlur,
        StampKind::Erode,
        StampKind::Paint,
        StampKind::Flatten,
        StampKind::Weather,
        StampKind::Uplift,
        StampKind::Noise,
        StampKind::Coastline,
        StampKind::Land,
        StampKind::Carve,
        StampKind::Ridge,
        StampKind::Deposit,
        StampKind::Range,
        StampKind::Terrace,
        StampKind::Shape,
        StampKind::Warp,
        StampKind::Push,
        StampKind::Margin,
        StampKind::Trench,
        StampKind::OceanRidge,
        StampKind::Hotspot,
        StampKind::Seamounts,
        StampKind::Plateau,
        StampKind::Abyssal,
        StampKind::Scarp,
    ];

    /// The name of the pipeline.
    pub fn label(self) -> &'static str {
        match self {
            StampKind::Raise => "stamp raise",
            StampKind::Lower => "stamp lower",
            StampKind::Smooth => "stamp smooth",
            StampKind::SmoothFine => "stamp smooth fine",
            StampKind::SmoothBlock => "stamp smooth block",
            StampKind::SmoothMean => "stamp smooth mean",
            StampKind::SmoothBlur => "stamp smooth blur",
            StampKind::Flatten => "stamp flatten",
            StampKind::Carve => "stamp carve",
            StampKind::Erode => "stamp erode",
            StampKind::Weather => "stamp weather",
            StampKind::Warp => "stamp warp",
            StampKind::Ridge => "stamp ridge",
            StampKind::Deposit => "stamp deposit",
            StampKind::OceanRidge => "stamp ocean ridge",
            StampKind::Range => "stamp range",
            StampKind::Push => "stamp push",
            StampKind::Noise => "stamp noise",
            StampKind::Terrace => "stamp terrace",
            StampKind::Shape => "stamp shape",
            StampKind::Paint => "stamp paint",
            StampKind::Seamounts => "stamp seamounts",
            StampKind::Abyssal => "stamp abyssal",
            StampKind::Margin => "stamp margin",
            StampKind::Hotspot => "stamp hotspot",
            StampKind::Plateau => "stamp plateau",
            StampKind::Trench => "stamp trench",
            StampKind::Scarp => "stamp scarp",
            StampKind::Coastline => "stamp coastline",
            StampKind::Land => "stamp land",
            StampKind::Uplift => "stamp uplift",
        }
    }

    /// All kinds that a brush of a mode can use with any setting, with those
    /// of its later passes. A mode that the CPU applies has none.
    pub fn of_mode(mode: Mode) -> &'static [StampKind] {
        use StampKind::*;
        match mode {
            Mode::Raise => &[Raise],
            Mode::Lower => &[Lower],
            Mode::Smooth => &[SmoothFine, SmoothBlock, SmoothMean, SmoothBlur, Smooth],
            Mode::Flatten => &[Flatten],
            Mode::Paint => &[Paint],
            Mode::Terrace => &[Terrace],
            Mode::Shape => &[Shape],
            Mode::Carve => &[Carve],
            Mode::Ridge => &[Ridge],
            Mode::Deposit => &[Deposit],
            Mode::Erode => &[Erode],
            Mode::Weather => &[Weather],
            Mode::Uplift => &[Raise, Uplift, Erode, Weather],
            Mode::Warp => &[Warp],
            Mode::Push => &[Push],
            Mode::Noise => &[Noise],
            Mode::Coastline => &[Coastline],
            Mode::Land => &[Land],
            Mode::OceanRidge => &[OceanRidge],
            Mode::Range => &[Range, Erode],
            Mode::Seamounts => &[Seamounts],
            Mode::AbyssalHills => &[Abyssal],
            Mode::Margin => &[Margin, Erode],
            Mode::Hotspot => &[Hotspot, Erode],
            Mode::Plateau => &[Plateau],
            Mode::Trench => &[Trench, Erode],
            Mode::Scarp => &[Scarp],
            Mode::Folds
            | Mode::Tilt
            | Mode::Mountains
            | Mode::Island
            | Mode::Compress
            | Mode::Basin
            | Mode::IslandChain => &[],
        }
    }

    /// The kind of the passes of a stamp, or `None` for a stamp that changes
    /// nothing.
    #[cfg(feature = "gpu")]
    pub(crate) fn of_stamp(stamp: &Stamp) -> Option<StampKind> {
        Some(match stamp.mode {
            Mode::Uplift if stamp.relief > 0.0 || stamp.irregularity > 0.0 || stamp.grain > 0.0 => {
                StampKind::Uplift
            }
            Mode::Raise | Mode::Uplift => StampKind::Raise,
            Mode::Lower => StampKind::Lower,
            Mode::Smooth => StampKind::Smooth,
            Mode::Flatten => StampKind::Flatten,
            Mode::Carve => StampKind::Carve,
            Mode::Weather => StampKind::Weather,
            Mode::Warp => StampKind::Warp,
            Mode::Ridge => StampKind::Ridge,
            Mode::Deposit => StampKind::Deposit,
            Mode::Push => StampKind::Push,
            Mode::Noise => StampKind::Noise,
            Mode::Terrace => StampKind::Terrace,
            Mode::Shape => StampKind::Shape,
            Mode::Paint => StampKind::Paint,
            Mode::Coastline => StampKind::Coastline,
            Mode::Erode
            | Mode::OceanRidge
            | Mode::Range
            | Mode::Folds
            | Mode::Tilt
            | Mode::Mountains
            | Mode::Island
            | Mode::Compress
            | Mode::Land
            | Mode::Basin
            | Mode::Seamounts
            | Mode::AbyssalHills
            | Mode::Margin
            | Mode::Hotspot
            | Mode::IslandChain
            | Mode::Plateau
            | Mode::Trench
            | Mode::Scarp => return None,
        })
    }

    /// The entry point of the kind in `stamp/main.wgsl`.
    #[cfg(feature = "gpu")]
    pub(crate) fn entry_point(self) -> &'static str {
        match self {
            StampKind::Raise => "fs_raise",
            StampKind::Lower => "fs_lower",
            StampKind::Smooth => "fs_smooth",
            StampKind::SmoothFine => "fs_smooth_fine",
            StampKind::SmoothBlock => "fs_smooth_block",
            StampKind::SmoothMean => "fs_smooth_mean",
            StampKind::SmoothBlur => "fs_smooth_blur",
            StampKind::Flatten => "fs_flatten",
            StampKind::Carve => "fs_carve",
            StampKind::Erode => "fs_erode",
            StampKind::Weather => "fs_weather",
            StampKind::Warp => "fs_warp",
            StampKind::Ridge => "fs_ridge",
            StampKind::Deposit => "fs_deposit",
            StampKind::OceanRidge => "fs_ocean_ridge",
            StampKind::Range => "fs_range",
            StampKind::Push => "fs_push",
            StampKind::Noise => "fs_noise",
            StampKind::Terrace => "fs_terrace",
            StampKind::Shape => "fs_shape",
            StampKind::Paint => "fs_paint",
            StampKind::Seamounts => "fs_seamounts",
            StampKind::Abyssal => "fs_abyssal",
            StampKind::Margin => "fs_margin",
            StampKind::Hotspot => "fs_hotspot",
            StampKind::Plateau => "fs_plateau",
            StampKind::Trench => "fs_trench",
            StampKind::Scarp => "fs_scarp",
            StampKind::Coastline => "fs_coastline",
            StampKind::Land => "fs_land",
            StampKind::Uplift => "fs_uplift",
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn all_holds_each_kind_once() {
        // The kinds are the numbers from 0, so 31 different kinds are all
        // kinds when the last one has the number 30.
        let kinds: HashSet<_> = StampKind::ALL.into_iter().collect();
        assert_eq!(kinds.len(), StampKind::ALL.len());
        assert_eq!(StampKind::Uplift as usize + 1, StampKind::ALL.len());
        let labels: HashSet<_> = StampKind::ALL.map(StampKind::label).into_iter().collect();
        assert_eq!(labels.len(), StampKind::ALL.len());
    }
}
