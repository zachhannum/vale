//! The rock record of a raster.

use serde_json::{Value, json};

/// The rock layers of a height layer.
#[derive(Clone, Debug, PartialEq)]
pub struct RasterRock {
    /// The side of a rock cell, in texels: 1, 2, or 4. If it changes, the
    /// next save removes the rock tiles of the old size.
    pub cell: u32,
    /// The types of rock that the rock tiles name. The numbers are different,
    /// and no number is 0, because 0 is plain rock.
    pub types: Vec<RockType>,
}

/// One type of rock.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RockType {
    /// The number of the type in the rock tiles.
    pub number: u8,
    /// The hardness from 0 to 1.
    pub hardness: f64,
}

impl RasterRock {
    pub(crate) fn is_valid(&self) -> bool {
        let mut known = [false; 256];
        known[0] = true;
        matches!(self.cell, 1 | 2 | 4)
            && self.types.iter().all(|kind| {
                let taken = std::mem::replace(&mut known[usize::from(kind.number)], true);
                !taken && (0.0..=1.0).contains(&kind.hardness)
            })
    }

    /// The types as JSON.
    pub(crate) fn types_text(&self) -> String {
        let types = (self.types.iter())
            .map(|kind| json!({"number": kind.number, "hardness": kind.hardness}))
            .collect::<Vec<_>>();
        json!({"types": types}).to_string()
    }

    /// The rock of a cell size and the text of `types_text`. `None`: they are
    /// not a valid rock.
    pub(crate) fn parse(cell: u32, text: &str) -> Option<RasterRock> {
        let text: Value = serde_json::from_str(text).ok()?;
        let kind = |value: &Value| {
            Some(RockType {
                number: value.get("number")?.as_u64()?.try_into().ok()?,
                hardness: value.get("hardness")?.as_f64()?,
            })
        };
        let types = text.get("types")?.as_array()?;
        let types = types.iter().map(kind).collect::<Option<_>>()?;
        let rock = RasterRock { cell, types };
        rock.is_valid().then_some(rock)
    }
}
