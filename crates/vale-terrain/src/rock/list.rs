//! The list of the rock layers of a height layer.

use crate::heightmap::{hash, noise3x};
use crate::math::{V3, scale};

/// The most layers of a list.
pub const MAX_ROCK_LAYERS: usize = 255;

/// The largest strength of a `Variation`.
pub const MAX_VARIATION: f64 = 4.0;

/// The most meters from the top of a list to its last layer.
const MAX_DEPTH_M: f64 = 60_000.0;

/// The least depth of a generated list, in meters. It is the height of the
/// highest land.
const LIST_DEPTH_M: f64 = crate::cube::ELEV_LIMIT;

/// The strength of the variation of a generated list.
const LIST_VARIATION: f64 = 1.2;

/// The scale of the noise of the thickness, in lattice cells for a radius of
/// the globe.
const VARIATION_SCALE: f64 = 7.0;

/// The hardness is a mean over this number of meters to each side of a
/// height.
const BLEND_M: i32 = 80;

/// One layer of a rock list.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RockLayer {
    /// The thickness in meters. The last layer of a list has no bottom, and
    /// its thickness has no effect.
    pub thickness: f64,
    /// 0 is the softest rock, and 1 is the hardest.
    pub hardness: f64,
}

/// How the thickness of the layers changes over the globe.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Variation {
    pub seed: u32,
    /// The layers are at most 2 to the power of `strength` times as thick as
    /// in the list, and at least the inverse of that. It is from 0 to
    /// `MAX_VARIATION`.
    pub strength: f64,
}

/// The rock layers from the ground down, before a brush removes rock.
#[derive(Clone, Debug, PartialEq)]
pub struct RockList {
    layers: Vec<RockLayer>,
    variation: Variation,
    /// The mean hardness at each meter down from `BLEND_M` above the top.
    table: Vec<f32>,
}

impl RockList {
    /// `None`: there is no layer or there are too many, a number is not in
    /// its range, or the layers are too thick.
    pub fn new(mut layers: Vec<RockLayer>, variation: Variation) -> Option<RockList> {
        let count = layers.len();
        let (last, upper) = layers.split_last_mut()?;
        let valid = count <= MAX_ROCK_LAYERS
            && upper
                .iter()
                .all(|l| l.thickness.is_finite() && l.thickness > 0.0)
            && (upper.iter().chain([&*last])).all(|l| (0.0..=1.0).contains(&l.hardness))
            && upper.iter().map(|l| l.thickness).sum::<f64>() <= MAX_DEPTH_M
            && (0.0..=MAX_VARIATION).contains(&variation.strength);
        if !valid {
            return None;
        }
        // Equal lists have an equal thickness of the last layer.
        last.thickness = 0.0;
        let table = hardness_table(&layers);
        Some(RockList {
            layers,
            variation,
            table,
        })
    }

    /// A list of hard and soft layers in turn, each with its own thickness.
    /// Equal seeds give equal lists.
    pub fn mixed(seed: u32) -> RockList {
        let random = |layer: u32, part: u32| f64::from(hash(layer, part, 0, seed)) / 2f64.powi(32);
        let first = u32::from(random(0, 0) > 0.5);
        let mut layers = Vec::new();
        let mut depth = 0.0;
        while depth < LIST_DEPTH_M {
            let k = layers.len() as u32;
            let hard = (k + first).is_multiple_of(2);
            let ([thin, thick], [soft, firm]) = if hard {
                ([200.0, 550.0], [0.75, 1.0])
            } else {
                ([250.0, 850.0], [0.0, 0.25])
            };
            let thickness = (thin + (thick - thin) * random(k, 1)).round();
            let hardness = soft + (firm - soft) * random(k, 2);
            depth += thickness;
            layers.push(RockLayer {
                thickness,
                hardness: (hardness * 100.0).round() / 100.0,
            });
        }
        let variation = Variation {
            seed,
            strength: LIST_VARIATION,
        };
        RockList::new(layers, variation).expect("the layers are valid")
    }

    /// The layers from the top down.
    pub fn layers(&self) -> &[RockLayer] {
        &self.layers
    }

    pub fn variation(&self) -> Variation {
        self.variation
    }

    /// The number of the layer at a depth in meters below the top of the
    /// list. The first layer goes on above the top.
    pub fn layer(&self, depth: f64) -> usize {
        let upper = &self.layers[..self.layers.len() - 1];
        let mut bottom = 0.0;
        let found = upper.iter().position(|layer| {
            bottom += layer.thickness;
            depth < bottom
        });
        found.unwrap_or(upper.len())
    }

    /// The thickness of the layers at a direction, as a part of the
    /// thickness in the list. A change of this formula moves the layers of
    /// each saved project.
    pub(super) fn stretch(&self, dir: V3) -> f64 {
        let Variation { seed, strength } = self.variation;
        if strength == 0.0 {
            return 1.0;
        }
        (strength * noise3x(scale(dir, VARIATION_SCALE), seed)).exp2()
    }

    /// The hardness at a depth in meters below the top of the list.
    pub(super) fn hardness(&self, depth: f64) -> f64 {
        let k = (depth + f64::from(BLEND_M)).max(0.0) as usize;
        f64::from(self.table[k.min(self.table.len() - 1)])
    }
}

fn hardness_table(layers: &[RockLayer]) -> Vec<f32> {
    let depth: f64 = layers.iter().map(|l| l.thickness).sum();
    let depth = depth.ceil() as i32;
    // The hardness at each meter from `2 * BLEND_M` above the top.
    let (mut k, mut bottom) = (0, layers[0].thickness);
    let hard: Vec<f64> = (-2 * BLEND_M..=depth + 2 * BLEND_M)
        .map(|down| {
            while k + 1 < layers.len() && f64::from(down) >= bottom {
                k += 1;
                bottom += layers[k].thickness;
            }
            layers[k].hardness
        })
        .collect();
    let step = BLEND_M as usize / 4;
    (0..hard.len() - 8 * step)
        .map(|at| ((0..9).map(|s| hard[at + s * step]).sum::<f64>() / 9.0) as f32)
        .collect()
}
