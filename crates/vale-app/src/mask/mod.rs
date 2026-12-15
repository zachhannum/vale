//! The regions of the style masks, and the parts of the features inside
//! them.

pub mod frame;
pub mod knockout;
mod page;
pub mod trace;

pub use page::PageMask;

use std::collections::HashMap;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

use vale_store::{Geometry, LayerId, LonLat};
use vale_style::Mask;

use crate::document::Document;
use crate::globe::mask::{Region, clip_lines, clip_polygons, polygon_outlines};
use crate::lod::{self, Detail};

/// Polygons in longitude and latitude.
pub type Polygons = Vec<Vec<Vec<LonLat>>>;

static GENERATION: AtomicU64 = AtomicU64::new(1);

fn next_generation() -> u64 {
    GENERATION.fetch_add(1, Ordering::Relaxed)
}

/// The part of a feature inside the mask of its layer.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MaskedFeature {
    /// The part of a polygon feature: the fill and the label.
    pub polygons: Polygons,
    /// The part of a line feature, or of the outline of a polygon feature:
    /// the stroke. The edge of the mask is no part of it.
    pub lines: Vec<Vec<LonLat>>,
}

/// The parts of the features of a layer inside its mask.
#[derive(Debug)]
pub struct MaskedLayer {
    /// One for each feature of the layer. `None` for a point feature.
    pub features: Vec<Option<MaskedFeature>>,
    /// A new number for each new cut.
    pub generation: u64,
    /// The parts are the polygons that a Subtract stroke of the Polygon
    /// brush cuts while the pen is down. A `None` feature draws whole, at
    /// its level of detail.
    pub erase: bool,
}

impl MaskedLayer {
    /// The parts of the features of a layer of `count` features that an
    /// erase cuts. The other features draw whole.
    pub fn erased(count: usize, parts: Vec<(usize, MaskedFeature)>) -> MaskedLayer {
        let mut features = vec![None; count];
        for (i, part) in parts {
            if let Some(f) = features.get_mut(i) {
                *f = Some(part);
            }
        }
        MaskedLayer {
            features,
            generation: next_generation(),
            erase: true,
        }
    }
}

/// What a cut comes from.
#[derive(Clone, Debug, PartialEq)]
struct Key {
    mask: Mask,
    features: usize,
    mask_features: usize,
    /// The level of detail of the layer, as `lod::key` gives it.
    detail: usize,
}

/// The most cuts of one layer that the cache keeps. Each map can have its
/// own mask for a layer, and each level of detail has its own cut.
const MAX_CUTS: usize = 8;

/// The cuts of the masked layers. The last cut of a layer is first.
#[derive(Default)]
pub struct MaskCache {
    entries: HashMap<LayerId, Vec<(Key, Arc<MaskedLayer>)>>,
}

impl MaskCache {
    /// The parts of the features of layer `id` at `detail` inside `mask`.
    /// `None`: no mask or a raster mask, so the layer draws whole.
    pub fn layer(
        &mut self,
        doc: &Document,
        id: LayerId,
        mask: Option<Mask>,
        detail: Option<&Arc<Detail>>,
    ) -> Option<Arc<MaskedLayer>> {
        let key = key(doc, id, mask?, detail)?;
        let cuts = self.entries.entry(id).or_default();
        if let Some(i) = cuts.iter().position(|(old, _)| *old == key) {
            let cut = cuts.remove(i);
            let masked = cut.1.clone();
            cuts.insert(0, cut);
            return Some(masked);
        }
        let layer = doc.layer(id)?;
        let region = Region::new(&region_polygons(doc, &key.mask)?);
        let features = (layer.features.iter().enumerate())
            .map(
                |(i, f)| match lod::geometry(detail.map(Arc::as_ref), i, &f.geometry) {
                    None => Some(MaskedFeature::default()),
                    Some(Geometry::Points(_)) => None,
                    Some(Geometry::Lines(lines)) => Some(MaskedFeature {
                        polygons: Vec::new(),
                        lines: clip_lines(&region, lines),
                    }),
                    Some(Geometry::Polygons(polygons)) => Some(MaskedFeature {
                        polygons: clip_polygons(&region, polygons),
                        lines: clip_lines(&region, &polygon_outlines(polygons)),
                    }),
                },
            )
            .collect();
        let masked = Arc::new(MaskedLayer {
            features,
            generation: next_generation(),
            erase: false,
        });
        let cuts = self.entries.entry(id).or_default();
        cuts.insert(0, (key, masked.clone()));
        cuts.truncate(MAX_CUTS);
        Some(masked)
    }

    /// Cuts layer `id` again, and each layer that `id` masks.
    pub fn forget(&mut self, id: LayerId) {
        self.entries.remove(&id);
        for cuts in self.entries.values_mut() {
            cuts.retain(|(key, _)| key.mask.layer() != id);
        }
    }

    /// Keeps only the cuts of the layers that `keep` gives.
    pub fn retain(&mut self, keep: impl Fn(LayerId) -> bool) {
        self.entries.retain(|id, _| keep(*id));
    }
}

/// What the cut of layer `id` by `mask` comes from. `None`: the layer
/// draws whole.
fn key(doc: &Document, id: LayerId, mask: Mask, detail: Option<&Arc<Detail>>) -> Option<Key> {
    let layer = doc.layer(id)?;
    layer.geometry()?;
    let mask_features = match mask {
        Mask::Polygons { layer: of } => doc.layer(of)?.features.len(),
        Mask::Raster { .. } | Mask::Markers { .. } => return None,
    };
    Some(Key {
        mask,
        features: layer.features.len(),
        mask_features,
        detail: lod::key(detail),
    })
}

/// The polygons of the region of a polygon mask.
fn region_polygons(doc: &Document, mask: &Mask) -> Option<Polygons> {
    match *mask {
        Mask::Polygons { layer } => Some(
            (doc.layer(layer)?.features.iter())
                .filter_map(|f| match &f.geometry {
                    Geometry::Polygons(p) => Some(p.iter().cloned()),
                    _ => None,
                })
                .flatten()
                .collect(),
        ),
        Mask::Raster { .. } | Mask::Markers { .. } => None,
    }
}
