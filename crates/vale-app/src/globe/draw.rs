//! The previews of the tools, the stack of layers, and the raster masks.

use std::sync::Arc;

use eframe::egui::{Pos2, Rect, Vec2};
use vale_globe::gpu::{Frame, GlobeCallback, Group, Job as GpuJob, VectorShapes};
use vale_store::{BlendMode, Hillshade, ImageId, LayerId, RasterDisplay, RasterId, Smoothing};
use vale_terrain::{Heightmap, TexelRect};

/// The distance between two teeth of the axis of a trench, and the width
/// and the height of a tooth, in screen points.
const TOOTH_SPACING: f32 = 28.0;
const TOOTH_WIDTH: f32 = 11.0;
pub(super) const TOOTH_HEIGHT: f32 = 8.0;

/// The held area of an area mode in screen points, the band of an Add
/// stroke while the pen is down, and the rivers of a basin.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct AreaPreview {
    /// The parts on screen of the rings of the area. The part of a ring
    /// that shows in full ends at its first point.
    pub outline: Vec<Vec<Pos2>>,
    /// The parts on screen of the rings of the band of an Add stroke.
    pub band: Vec<Vec<Pos2>>,
    /// The parts on screen of the rivers of a basin, with the river that
    /// the pen draws.
    pub rivers: Vec<Vec<Pos2>>,
}

/// The axis of a trench in screen points: its outline, and its teeth.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct TrenchAxis {
    /// The line with each tooth in it: along the line to the start of the
    /// base of a tooth, out to its tip, back to the end of its base, and on
    /// along the line. One stroke draws the line and the teeth.
    pub outline: Vec<Pos2>,
    /// Each tooth: the start and the end of its base, and its tip.
    pub teeth: Vec<[Pos2; 3]>,
}

/// The axis of a trench along a line in screen points, with the teeth on
/// its left side seen along the line, or on its right side. The base of a
/// tooth is the chord of the line between two places `TOOTH_WIDTH` apart
/// along it, and the tip is square to the middle of that chord.
pub(super) fn toothed(line: &[Pos2], left: bool) -> TrenchAxis {
    // The distance along the line at each point.
    let mut along = Vec::with_capacity(line.len());
    let mut total = 0.0;
    for (i, &p) in line.iter().enumerate() {
        if i > 0 {
            total += line[i - 1].distance(p);
        }
        along.push(total);
    }
    let at = |d: f32| {
        let i = along.partition_point(|&a| a <= d).clamp(1, line.len() - 1);
        let (a, b) = (line[i - 1], line[i]);
        let length = along[i] - along[i - 1];
        let t = if length > 1e-3 {
            (d - along[i - 1]) / length
        } else {
            0.0
        };
        a + (b - a) * t.clamp(0.0, 1.0)
    };
    let half = TOOTH_WIDTH / 2.0;
    let mut axis = TrenchAxis::default();
    let mut next = TOOTH_SPACING / 2.0;
    let mut point = 0;
    while point < line.len() {
        if line.len() > 1 && next + half <= total && along[point] > next - half {
            let (start, end) = (at(next - half), at(next + half));
            let chord = end - start;
            let d = chord / chord.length().max(1e-3);
            // The y axis of the screen points down, so the left side of a
            // direction is a turn against the clock.
            let side = if left {
                Vec2::new(d.y, -d.x)
            } else {
                Vec2::new(-d.y, d.x)
            };
            let tip = start + chord * 0.5 + side * TOOTH_HEIGHT;
            axis.outline.extend([start, tip, end]);
            axis.teeth.push([start, end, tip]);
            // The points under the base of the tooth leave the outline.
            while point < line.len() && along[point] < next + half {
                point += 1;
            }
            next += TOOTH_SPACING;
            continue;
        }
        axis.outline.push(line[point]);
        point += 1;
    }
    axis
}

pub(super) fn union(a: Option<TexelRect>, b: TexelRect) -> TexelRect {
    match a {
        Some(a) => TexelRect {
            x0: a.x0.min(b.x0),
            y0: a.y0.min(b.y0),
            x1: a.x1.max(b.x1),
            y1: a.y1.max(b.y1),
        },
        None => b,
    }
}

/// One visible layer of the world, for the draw order of the globe.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StackItem {
    /// A raster layer, how much it hides the layers below it, from 0 to 1,
    /// how it colors its values, how it smooths them by the scale, and
    /// whether it shows its rivers and the lines of its stops.
    Raster {
        id: RasterId,
        opacity: f32,
        display: RasterDisplay,
        smoothing: Smoothing,
        /// The hillshade. It is off for a layer that is not a height layer.
        hillshade: Hillshade,
        rivers: bool,
        lines: bool,
        /// How the layer mixes with the layers below it.
        blend: BlendMode,
    },
    /// An image layer, how much it hides the layers below it, from 0 to 1,
    /// on top of the alpha of each pixel, and how it mixes with them.
    Image {
        id: ImageId,
        opacity: f32,
        blend: BlendMode,
    },
    Vector(LayerId),
}

/// One visible layer of the picture of the globe.
pub enum PictureLayer<'a> {
    /// The heightmap and the opacity of a raster layer.
    Raster(&'a Heightmap, f32),
    Vector(LayerId),
}

/// One thing that the canvas paints for the globe, from the bottom.
pub enum Paint {
    /// A pass of the GPU.
    Callback(GlobeCallback),
    /// The shapes of a vector layer.
    Vector(LayerId),
    /// A vector layer with a raster mask or a markers mask: its fills and
    /// its strokes go through the GPU, which cuts them to the pixels inside
    /// the value range of the raster, or outside the holes of the markers.
    /// Its other shapes go above them.
    Masked(LayerId, MaskedPass),
}

/// The mask of a vector layer from the values of a raster layer: the
/// pixels where the raster layer has a value from `min` up to `max`, in the
/// units of the raster. `None` is no limit.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RasterMask {
    pub raster: RasterId,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// The distance in points that the mask grows by. A negative offset
    /// shrinks it.
    pub offset: f32,
    /// How the raster layer smooths its values. The mask of a hidden
    /// raster layer follows it.
    pub smoothing: Smoothing,
}

/// The passes of a vector layer with a raster mask or a markers mask, which
/// wait for the shapes of the layer.
pub struct MaskedPass {
    pub(super) frame: Arc<Frame>,
    pub(super) group: Box<Group>,
}

impl MaskedPass {
    /// The pass is for a markers mask, and it waits for its holes.
    pub fn markers(&self) -> bool {
        self.group.holes.is_some()
    }

    /// Sets the holes of a markers mask: meshes as in `callback`.
    pub fn set_holes(
        &mut self,
        pixels_per_point: f32,
        meshes: Vec<(Rect, eframe::egui::Mesh, f32)>,
    ) {
        if self.markers() {
            self.group.holes = Some(VectorShapes {
                pixels_per_point,
                meshes,
            });
        }
    }

    /// The callback that draws the meshes `meshes`, each with its clip
    /// rectangle in points and its alpha, cut to the mask.
    pub fn callback(
        self,
        pixels_per_point: f32,
        meshes: Vec<(Rect, eframe::egui::Mesh, f32)>,
    ) -> GlobeCallback {
        let mut group = self.group;
        group.vector = Some(VectorShapes {
            pixels_per_point,
            meshes,
        });
        GlobeCallback {
            frame: self.frame,
            job: GpuJob::Group(group),
        }
    }
}
