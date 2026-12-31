//! The sets of rock layers of the user, for the brushes that lay rock.

use std::collections::HashSet;

use serde_json::{Value, json};
use uuid::Uuid;

/// A set of rock layers that the user made.
#[derive(Clone, Debug, PartialEq)]
pub struct RockSetRecord {
    pub id: Uuid,
    pub name: String,
    /// From the top down. The last layer has no bottom. A set has at least
    /// one layer.
    pub layers: Vec<RockSetLayer>,
}

/// One layer of a set.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct RockSetLayer {
    /// The thickness in meters.
    pub thickness_m: f64,
    /// The hardness from 0 to 1.
    pub hardness: f64,
}

/// The sets as JSON.
pub(crate) fn sets_text(sets: &[RockSetRecord]) -> String {
    let layer = |l: &RockSetLayer| json!({"thickness_m": l.thickness_m, "hardness": l.hardness});
    let set = |set: &RockSetRecord| {
        let layers = set.layers.iter().map(layer).collect::<Vec<_>>();
        json!({"id": set.id.to_string(), "name": set.name, "layers": layers})
    };
    Value::from(sets.iter().map(set).collect::<Vec<_>>()).to_string()
}

/// The sets of the text of `sets_text`. `None`: they are not valid.
pub(crate) fn parse_sets(text: &str) -> Option<Vec<RockSetRecord>> {
    let layer = |value: &Value| {
        let layer = RockSetLayer {
            thickness_m: value.get("thickness_m")?.as_f64()?,
            hardness: value.get("hardness")?.as_f64()?,
        };
        let valid = layer.thickness_m > 0.0 && (0.0..=1.0).contains(&layer.hardness);
        valid.then_some(layer)
    };
    let mut ids = HashSet::new();
    let mut set = |value: &Value| {
        let layers = value.get("layers")?.as_array()?;
        let set = RockSetRecord {
            id: value.get("id")?.as_str()?.parse().ok()?,
            name: value.get("name")?.as_str()?.to_owned(),
            layers: layers.iter().map(layer).collect::<Option<_>>()?,
        };
        (!set.layers.is_empty() && ids.insert(set.id)).then_some(set)
    };
    let sets: Value = serde_json::from_str(text).ok()?;
    sets.as_array()?.iter().map(&mut set).collect()
}
