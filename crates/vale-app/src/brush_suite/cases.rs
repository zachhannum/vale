//! The table of the suite: the ground, the settings, and the stroke of each
//! brush mode.

use vale_globe::math::{V3, add, cross, normalize, scale};
use vale_terrain::{ISLANDS_REACH, InletKind, Mode, SWELL_REACH};

use crate::globe::brush::{BrushSettings, max_radius};

/// The ground under a stroke.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ground {
    /// Land with hills and valleys.
    Hills,
    /// Deep sea floor with low hills.
    Sea,
    /// Land to the west of the middle of the stroke, and sea to the east.
    Coast,
}

/// The kind of the GPU pass that draws a mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pass {
    /// A stamp that reads its own texel.
    Stamp,
    /// A stamp that reads the texels around its own.
    Neighbors,
    /// A stamp that follows the rivers.
    Rivers,
    /// A step of the erosion of a worker.
    Erode,
    Ridge,
    Range,
    Hotspot,
    Trench,
    Seamounts,
    Abyssal,
    Margin,
    Plateau,
    Scarp,
    Land,
    /// The CPU computes the texels, and the GPU gets a copy.
    Upload,
}

/// How the suite paints one brush mode, and what it accepts.
#[derive(Clone, Copy, Debug)]
pub struct Case {
    pub mode: Mode,
    pub pass: Pass,
    pub ground: Ground,
    /// Changes the default settings of the brush.
    pub settings: fn(&mut BrushSettings),
    /// The places of the pen, in kilometers to the east and to the north of
    /// the middle of the ground.
    pub stroke: &'static [[f64; 2]],
    /// The brush stops at the largest radius of the mode.
    pub radius_km: f64,
    /// The mode can change the ground up to this distance from the stroke,
    /// in brush radii.
    pub reach: f64,
    /// The largest difference between a level of the GPU and a level of the
    /// CPU.
    pub tolerance: u16,
}

/// The parts of a stroke between two of its places.
const PARTS: usize = 6;

impl Case {
    /// The brush radius on a world with this radius, in radians.
    pub fn radius(&self, world_km: f64) -> f64 {
        (self.radius_km / world_km).min(max_radius(self.mode, world_km))
    }

    /// The places of the pen on a world with this radius. `middle` is the
    /// middle of the ground.
    pub fn places(&self, middle: V3, world_km: f64) -> Vec<V3> {
        let east = normalize(cross([0.0, 0.0, 1.0], middle));
        let north = cross(middle, east);
        let place = |[x, y]: [f64; 2]| {
            let side = add(scale(east, x / world_km), scale(north, y / world_km));
            normalize(add(middle, side))
        };
        let mut places = Vec::new();
        for pair in self.stroke.windows(2) {
            let [[ax, ay], [bx, by]] = [pair[0], pair[1]];
            for part in 0..PARTS {
                let t = part as f64 / PARTS as f64;
                places.push(place([ax + (bx - ax) * t, ay + (by - ay) * t]));
            }
        }
        places.extend(self.stroke.last().map(|&end| place(end)));
        places
    }
}

/// A line with a bend, from the west to the east.
const LINE: &[[f64; 2]] = &[[-150.0, -40.0], [0.0, 30.0], [150.0, 0.0]];

/// The reach of a brush that lays a feature along its line, in brush radii.
const LINE_REACH: f64 = 1.5;

/// A case with the default settings on `ground`.
const fn plain(pass: Pass, ground: Ground) -> Case {
    Case {
        mode: Mode::Raise,
        pass,
        ground,
        settings: |_| {},
        stroke: LINE,
        radius_km: 100.0,
        reach: 1.0,
        tolerance: 1,
    }
}

/// Makes `MODES` and `case` from one list. The `match` of `case` has no
/// other arm, so a new mode with no entry does not compile.
macro_rules! table {
    ($($mode:ident => $case:expr,)*) => {
        /// Each brush mode.
        pub const MODES: &[Mode] = &[$(Mode::$mode,)*];

        /// The entry of a mode.
        pub fn case(mode: Mode) -> Case {
            match mode {
                $(Mode::$mode => Case { mode, ..$case },)*
            }
        }
    };
}

table! {
    Raise => Case { tolerance: 3, ..plain(Pass::Stamp, Ground::Hills) },
    Lower => Case { tolerance: 3, ..plain(Pass::Stamp, Ground::Hills) },
    Smooth => Case { tolerance: 2, ..plain(Pass::Neighbors, Ground::Hills) },
    Flatten => plain(Pass::Stamp, Ground::Hills),
    Paint => plain(Pass::Stamp, Ground::Hills),
    Terrace => plain(Pass::Stamp, Ground::Hills),
    Shape => Case { tolerance: 4, ..plain(Pass::Neighbors, Ground::Hills) },
    Carve => Case { tolerance: 3, ..plain(Pass::Rivers, Ground::Hills) },
    Ridge => Case { tolerance: 3, ..plain(Pass::Rivers, Ground::Hills) },
    Deposit => Case { tolerance: 3, ..plain(Pass::Rivers, Ground::Hills) },
    Erode => plain(Pass::Erode, Ground::Hills),
    Weather => Case { tolerance: 2, ..plain(Pass::Neighbors, Ground::Hills) },
    // An erode step can make a rounding difference of the step before it
    // larger.
    Uplift => Case { tolerance: 5, ..plain(Pass::Erode, Ground::Hills) },
    Warp => Case { tolerance: 2, ..plain(Pass::Neighbors, Ground::Hills) },
    // A hill or a fault rises by up to 5,000 levels for each texel of a large
    // face, so a move of a few meters changes some levels.
    OceanRidge => Case { tolerance: 6, reach: LINE_REACH, ..plain(Pass::Ridge, Ground::Sea) },
    Range => Case { tolerance: 4, reach: LINE_REACH, ..plain(Pass::Range, Ground::Hills) },
    Folds => Case { reach: LINE_REACH, ..plain(Pass::Upload, Ground::Hills) },
    // The foot of the mountains bends across the edge of the paint.
    Mountains => Case { reach: 1.2, ..plain(Pass::Upload, Ground::Hills) },
    // The rise under an island is wider than the paint.
    Island => Case { reach: 5.0, ..plain(Pass::Upload, Ground::Sea) },
    Compress => Case {
        settings: |brush| brush.compress_target_m = 500.0,
        ..plain(Pass::Upload, Ground::Hills)
    },
    // The erosion cuts valleys past the edge of the paint.
    Tilt => Case { reach: 1.5, ..plain(Pass::Upload, Ground::Hills) },
    // The shelf goes around the paint, and its slope goes down to the floor.
    Land => Case { reach: 4.0, ..plain(Pass::Land, Ground::Sea) },
    Push => Case { tolerance: 2, ..plain(Pass::Neighbors, Ground::Hills) },
    Noise => Case { tolerance: 8, ..plain(Pass::Stamp, Ground::Hills) },
    Basin => plain(Pass::Upload, Ground::Hills),
    // A volcano with its center under the brush reaches past the brush.
    Seamounts => Case { tolerance: 2, reach: 2.0, ..plain(Pass::Seamounts, Ground::Sea) },
    AbyssalHills => Case { tolerance: 2, ..plain(Pass::Abyssal, Ground::Sea) },
    Margin => Case { tolerance: 2, ..plain(Pass::Margin, Ground::Coast) },
    // The flank of a volcano rises by 1,000 levels for each texel of a large
    // face, so a move of a few meters changes some levels.
    Hotspot => Case {
        reach: LINE_REACH * SWELL_REACH,
        tolerance: 8,
        ..plain(Pass::Hotspot, Ground::Sea)
    },
    IslandChain => Case { reach: ISLANDS_REACH, ..plain(Pass::Upload, Ground::Sea) },
    Plateau => Case { tolerance: 2, ..plain(Pass::Plateau, Ground::Sea) },
    Trench => Case { radius_km: f64::INFINITY, tolerance: 5, reach: LINE_REACH, ..plain(Pass::Trench, Ground::Sea) },
    Scarp => Case { tolerance: 2, reach: 2.0, ..plain(Pass::Scarp, Ground::Sea) },
    Coastline => Case {
        settings: |brush| {
            (brush.coast_land_m, brush.coast_sea_m) = (1000.0, 1000.0);
            brush.set_inlet_kind(InletKind::Ria);
        },
        tolerance: 8,
        ..plain(Pass::Rivers, Ground::Coast)
    },
}

/// The entry of each mode.
pub fn all() -> Vec<Case> {
    MODES.iter().map(|&mode| case(mode)).collect()
}

/// The entry of the first mode of each kind of GPU pass.
pub fn one_of_each_pass() -> Vec<Case> {
    let mut cases: Vec<Case> = Vec::new();
    for case in all() {
        if cases.iter().all(|c| c.pass != case.pass) {
            cases.push(case);
        }
    }
    cases
}
