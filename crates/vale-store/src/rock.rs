//! The rock record of a raster.

use serde_json::{Value, json};

/// The limits of `RockList` of `vale-terrain`.
const MAX_LAYERS: usize = 255;
const MAX_VARIATION: f64 = 4.0;
const MAX_DEPTH_M: f64 = 60_000.0;

/// The rock layers of a height layer.
#[derive(Clone, Debug, PartialEq)]
pub struct RasterRock {
    /// The side of a rock cell, in texels: 1, 2, or 4. If it changes, the
    /// next save removes the rock tiles of the old size.
    pub cell: u32,
    /// The number of the list of each untouched cell.
    pub current: u8,
    /// The current list and each other list that a rock tile names. The
    /// numbers are different, and no number is 0.
    pub lists: Vec<RockList>,
}

/// The rock layers from the top down.
#[derive(Clone, Debug, PartialEq)]
pub struct RockList {
    /// The number of the list in the rock cells.
    pub number: u8,
    /// The seed of the variation.
    pub seed: u32,
    /// How much the thickness of the layers changes over the globe, from 0
    /// to 4.
    pub variation: f64,
    /// One layer or more, and 255 at most.
    pub layers: Vec<RockLayer>,
}

#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RockLayer {
    /// The thickness in meters. The last layer of a list has no bottom, and
    /// its thickness is 0.
    pub thickness: f64,
    /// The hardness from 0 to 1.
    pub hardness: f64,
}

impl RasterRock {
    /// True if the raster has a list with this number.
    pub(crate) fn has_list(&self, number: u8) -> bool {
        self.lists.iter().any(|list| list.number == number)
    }

    pub(crate) fn is_valid(&self) -> bool {
        let unique =
            |(i, list): (usize, &RockList)| self.lists[..i].iter().all(|l| l.number != list.number);
        matches!(self.cell, 1 | 2 | 4)
            && self.has_list(self.current)
            && !self.has_list(0)
            && self.lists.iter().enumerate().all(unique)
            && self.lists.iter().all(RockList::is_valid)
    }

    /// The numbers and the lists as JSON. The last layer of a list has no
    /// thickness in the text.
    pub(crate) fn lists_text(&self) -> String {
        let lists = self.lists.iter().map(|list| {
            let mut layers: Vec<Value> = (list.layers.iter())
                .map(|l| json!({"thickness": l.thickness, "hardness": l.hardness}))
                .collect();
            if let Some(Value::Object(last)) = layers.last_mut() {
                last.remove("thickness");
            }
            json!({
                "number": list.number,
                "seed": list.seed,
                "variation": list.variation,
                "layers": layers,
            })
        });
        json!({"current": self.current, "lists": lists.collect::<Vec<_>>()}).to_string()
    }

    /// The rock of a cell size and the text of `lists_text`. `None`: they are
    /// not a valid rock.
    pub(crate) fn parse(cell: u32, text: &str) -> Option<RasterRock> {
        let text: Value = serde_json::from_str(text).ok()?;
        let lists = text.get("lists")?.as_array()?;
        let rock = RasterRock {
            cell,
            current: number(text.get("current")?)?,
            lists: lists.iter().map(RockList::parse).collect::<Option<_>>()?,
        };
        rock.is_valid().then_some(rock)
    }
}

fn number(value: &Value) -> Option<u8> {
    value.as_u64()?.try_into().ok()
}

impl RockList {
    fn is_valid(&self) -> bool {
        let Some((last, upper)) = self.layers.split_last() else {
            return false;
        };
        self.layers.len() <= MAX_LAYERS
            && (0.0..=MAX_VARIATION).contains(&self.variation)
            && last.thickness == 0.0
            && upper
                .iter()
                .all(|l| l.thickness.is_finite() && l.thickness > 0.0)
            && upper.iter().map(|l| l.thickness).sum::<f64>() <= MAX_DEPTH_M
            && (self.layers.iter()).all(|l| (0.0..=1.0).contains(&l.hardness))
    }

    fn parse(value: &Value) -> Option<RockList> {
        let layer = |value: &Value| {
            Some(RockLayer {
                thickness: match value.get("thickness") {
                    Some(thickness) => thickness.as_f64()?,
                    None => 0.0,
                },
                hardness: value.get("hardness")?.as_f64()?,
            })
        };
        let layers = value.get("layers")?.as_array()?;
        Some(RockList {
            number: number(value.get("number")?)?,
            seed: value.get("seed")?.as_u64()?.try_into().ok()?,
            variation: value.get("variation")?.as_f64()?,
            layers: layers.iter().map(layer).collect::<Option<_>>()?,
        })
    }
}
