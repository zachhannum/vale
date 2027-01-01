//! The sets of layers that a brush can lay.

use super::source::missing_types;
use super::*;

/// The most layers of a set.
pub const ROCK_SET_LAYERS: usize = 12;
/// The limits of the thickness of a layer of a set, in meters.
pub const ROCK_LAYER_M: std::ops::RangeInclusive<f64> = 100.0..=5000.0;

/// One layer of a set.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RockLayer {
    /// The thickness in meters. The last layer of a set has no bottom, so its
    /// thickness has no effect.
    pub thickness_m: f64,
    /// The hardness from 0 to 1, in whole percent.
    pub hardness: f64,
}

/// A set of layers from the top down. It has at least one layer.
#[derive(Clone, Copy, Debug)]
pub struct RockSet {
    layers: [RockLayer; ROCK_SET_LAYERS],
    count: usize,
}

impl PartialEq for RockSet {
    fn eq(&self, other: &RockSet) -> bool {
        self.layers() == other.layers()
    }
}

/// A set that is part of the app.
#[derive(Clone, Copy, Debug)]
pub struct ReadyRockSet {
    /// The name in a saved file. It does not change.
    pub id: &'static str,
    pub name: &'static str,
    pub set: RockSet,
}

/// The sets of the app. The first one is the default.
pub const READY_ROCK_SETS: [ReadyRockSet; 5] = [
    ReadyRockSet {
        id: "ridges",
        name: "Ridges",
        set: RockSet::of(&[
            (260.0, 0.05),
            (340.0, 0.95),
            (550.0, 0.15),
            (330.0, 1.0),
            (670.0, 0.0),
            (350.0, 0.88),
            (800.0, 0.1),
            (1000.0, 1.0),
        ]),
    },
    ReadyRockSet {
        id: "hard-cap",
        name: "Hard cap",
        set: RockSet::of(&[(400.0, 1.0), (1000.0, 0.0)]),
    },
    ReadyRockSet {
        id: "hard-core",
        name: "Hard core",
        set: RockSet::of(&[(1100.0, 0.05), (1000.0, 1.0)]),
    },
    ReadyRockSet {
        id: "hard-rock",
        name: "Hard rock",
        set: RockSet::of(&[(1000.0, 1.0)]),
    },
    ReadyRockSet {
        id: "soft-rock",
        name: "Soft rock",
        set: RockSet::of(&[(1000.0, 0.0)]),
    },
];

impl Default for RockSet {
    fn default() -> RockSet {
        READY_ROCK_SETS[0].set
    }
}

impl RockSet {
    /// The first `ROCK_SET_LAYERS` of some layers, with each value inside its
    /// limits. `None`: there is no layer, or a value is not a number.
    pub fn new(layers: &[RockLayer]) -> Option<RockSet> {
        let layers = &layers[..layers.len().min(ROCK_SET_LAYERS)];
        let finite = |l: &RockLayer| l.thickness_m.is_finite() && l.hardness.is_finite();
        if layers.is_empty() || !layers.iter().all(finite) {
            return None;
        }
        let pairs: Vec<(f64, f64)> = (layers.iter())
            .map(|layer| {
                let (low, high) = (*ROCK_LAYER_M.start(), *ROCK_LAYER_M.end());
                let hardness = (layer.hardness.clamp(0.0, 1.0) * 100.0).round() / 100.0;
                (layer.thickness_m.round().clamp(low, high), hardness)
            })
            .collect();
        Some(RockSet::of(&pairs))
    }

    const fn of(pairs: &[(f64, f64)]) -> RockSet {
        let empty = RockLayer {
            thickness_m: 0.0,
            hardness: 0.0,
        };
        let mut layers = [empty; ROCK_SET_LAYERS];
        let mut k = 0;
        while k < pairs.len() {
            layers[k] = RockLayer {
                thickness_m: pairs[k].0,
                hardness: pairs[k].1,
            };
            k += 1;
        }
        RockSet {
            layers,
            count: pairs.len(),
        }
    }

    /// The layers from the top down.
    pub fn layers(&self) -> &[RockLayer] {
        &self.layers[..self.count]
    }
}

/// The list of the types of rock has no room for a set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RockTypesFull;

impl std::fmt::Display for RockTypesFull {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("the layer has 255 types of rock, and no more fit")
    }
}

impl std::error::Error for RockTypesFull {}

impl RockMap {
    /// Makes room for the types of a set. If the list of the types is too
    /// full, the types that no cell has go away. An undo step holds the types
    /// of its own rock, so it does not need them.
    pub fn make_room(&mut self, set: &RockSet) -> Result<(), RockTypesFull> {
        self.make_room_for(&LayerSet::of(set))
    }

    /// Makes room for the types of the layers of a stroke.
    pub(crate) fn make_room_for(&mut self, set: &LayerSet) -> Result<(), RockTypesFull> {
        let wanted = set.hardnesses();
        let fits = |types: &BTreeMap<u8, f64>| {
            types.len() + missing_types(types, &wanted) <= usize::from(u8::MAX)
        };
        if fits(&self.types) {
            return Ok(());
        }
        let used = self.used_types();
        let mut types = (*self.types).clone();
        types.retain(|&number, _| used[usize::from(number)]);
        if !fits(&types) {
            return Err(RockTypesFull);
        }
        self.types = Arc::new(types);
        Ok(())
    }

    /// Whether a cell has the type of each number.
    fn used_types(&self) -> [bool; 256] {
        let keys = self.tiles();
        let found = par::tasks(keys.len(), |k| {
            let mut used = [false; 256];
            for kind in self.read(keys[k]).iter().flat_map(|tile| &tile.types) {
                used[usize::from(*kind)] = true;
            }
            used
        });
        found.into_iter().fold([false; 256], |mut all, used| {
            all.iter_mut()
                .zip(used)
                .for_each(|(all, used)| *all |= used);
            all
        })
    }
}
