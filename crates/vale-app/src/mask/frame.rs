//! The raster masks of the layers in the map frames.

use vale_store::{FrameBreakArea, FrameRecord, Layer, LayerId};
use vale_style::Mask;

use crate::atlas::FrameTarget;
use crate::document::Document;
use crate::globe::RasterMask;
use crate::mask::PageMask;
use crate::pipeline::FRAME_BREAK_KEY;

/// The raster mask of each layer that the map of `frame` draws with a
/// raster mask in its style in that map, and the mask of the land of its
/// frame break as `FRAME_BREAK_KEY`.
pub fn frame_raster_masks(doc: &Document, frame: &FrameRecord) -> Vec<(LayerId, RasterMask)> {
    let mut masks = layer_masks(doc, frame);
    masks.extend(land_mask(doc, frame).map(|mask| (FRAME_BREAK_KEY, mask)));
    masks
}

fn layer_masks(doc: &Document, frame: &FrameRecord) -> Vec<(LayerId, RasterMask)> {
    (doc.frame.entries.iter())
        .filter(|entry| doc.shown(frame.map, entry.layer))
        .filter_map(|entry| {
            let style = doc.map_entry(Some(frame.map), entry.layer)?;
            let Mask::Raster {
                layer,
                min,
                max,
                offset,
            } = style.style.style.mask?
            else {
                return None;
            };
            let raster = doc.project.layer(layer)?.raster()?;
            let mask = RasterMask {
                raster,
                min,
                max,
                offset,
                smoothing: doc.project.raster(raster)?.smoothing,
            };
            Some((entry.layer, mask))
        })
        .collect()
}

/// The mask of the land of a frame break of the land: the part at or above 0
/// of its height layer.
fn land_mask(doc: &Document, frame: &FrameRecord) -> Option<RasterMask> {
    let b = &frame.frame_break;
    if !b.on || b.area != FrameBreakArea::Land {
        return None;
    }
    let raster = land_layer(doc, frame)?.raster()?;
    Some(RasterMask {
        raster,
        min: Some(0.0),
        max: None,
        offset: 0.0,
        smoothing: doc.project.raster(raster)?.smoothing,
    })
}

/// The height layer of the land of a frame break: the top height layer that
/// the map of `frame` shows, or else the first height layer.
pub fn land_layer<'a>(doc: &'a Document, frame: &FrameRecord) -> Option<&'a Layer> {
    let height = |l: &&Layer| {
        let raster = l.raster().and_then(|r| doc.project.raster(r));
        raster.is_some_and(crate::ui::is_height)
    };
    let layers = doc.project.layers();
    let mut shown = layers.iter().rev().filter(|l| doc.shown(frame.map, l.id));
    shown.find(height).or_else(|| layers.iter().find(height))
}

/// The page mask of the cover of a raster mask, from
/// `Globe::capture_frame_mask`: one byte for each pixel, row by row. The
/// outline is where the cover is one half. `at` maps page millimeters to
/// the pixels.
pub fn cover_mask(cover: &[u8], width: usize, height: usize, at: FrameTarget) -> PageMask {
    let grid: Vec<f32> = cover.iter().map(|&c| f32::from(c) / 255.0).collect();
    PageMask::from_grid(&grid, width, height, 0.5, f32::INFINITY, at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use kurbo::Point;

    #[test]
    fn the_outline_of_a_cover_is_where_it_is_one_half() {
        // 4 × 1 pixels, with the edge in the middle of the second pixel.
        let cover = [255, 128, 0, 0];
        let mask = cover_mask(&cover, 4, 1, FrameTarget::MM);
        assert_eq!(mask.rings().len(), 1);
        let right = (mask.rings()[0].iter()).fold(f64::NEG_INFINITY, |m, p| m.max(p.x));
        assert!((right - 1.5).abs() < 0.01, "{right}");
        let top = (mask.rings()[0].iter()).fold(f64::INFINITY, |m, p: &Point| m.min(p.y));
        assert!(top >= 0.0, "{top}");
    }
}
