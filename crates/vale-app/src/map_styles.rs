//! The styles of the layers in the maps and in the map styles.

use vale_store::{LayerId, Project};

/// Gives each map with no map style and each map style a style for each
/// layer that has a style in the project. Returns `true` if the project
/// changed.
pub fn fill(p: &mut Project) -> bool {
    let layers = needed(p);
    let globe: Vec<_> = (layers.into_iter())
        .filter_map(|id| Some((id, p.layer(id)?.style.clone()?)))
        .collect();
    fill_with(p, &globe)
}

/// The layers that `fill_with` needs the globe style of: each layer that
/// has no style in a map with no map style or in a map style.
pub fn needed(p: &Project) -> Vec<LayerId> {
    let atlas = &p.atlas;
    let maps = atlas.maps.iter().filter(|m| m.style.is_none());
    let sets: Vec<_> = (maps.map(|m| &m.styles))
        .chain(atlas.map_styles.iter().map(|s| &s.styles))
        .collect();
    let missing = (p.layers().iter()).filter(|l| sets.iter().any(|s| !s.contains_key(&l.id)));
    missing.map(|l| l.id).collect()
}

/// Gives each map with no map style and each map style a copy of the globe
/// style of each layer in `globe` that it has no style for. `globe` holds
/// the globe styles of the layers that `needed` gives. Returns `true` if the
/// project changed.
pub fn fill_with(p: &mut Project, globe: &[(LayerId, String)]) -> bool {
    let mut changed = false;
    let maps = p.atlas.maps.iter_mut().filter(|m| m.style.is_none());
    let sets = maps
        .map(|m| &mut m.styles)
        .chain(p.atlas.map_styles.iter_mut().map(|s| &mut s.styles));
    for styles in sets {
        for (layer, text) in globe {
            if !styles.contains_key(layer) {
                styles.insert(*layer, text.clone());
                changed = true;
            }
        }
    }
    changed
}
