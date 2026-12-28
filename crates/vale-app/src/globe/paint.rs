//! The paint of the globe for one frame of the UI.

use vale_globe::frame::{FramePlace, MAX_RUNS};
use vale_globe::gpu::{
    Draw, GlobeCallback, Group, ImageKey, Job as GpuJob, LayerKey, MapKey, MapKind, Pass, TargetId,
    TileLayer, VectorShapes,
};
use vale_store::{BlendMode, Hillshade, LayerId, RasterDisplay, RasterId, Smoothing};
use vale_terrain::{Bands, Heightmap};

use super::draw::{MaskedPass, Paint, RasterMask, StackItem};
use super::layer::Layer;
use super::rock_tiles::PLAIN_ROCK;
use super::{Canvas, Globe, WorldView, level_fit};

impl Globe {
    /// The things that the canvas paints in this frame, from the bottom, or
    /// `None` with no wgpu renderer.
    ///
    /// The list has one pass for each visible raster layer, between the
    /// vector layers, in the draw order. It starts at the top raster layer
    /// that hides each layer below it. With no such layer, it starts with
    /// the plain ground. The rock overlay, the graticule, and the soft edge of
    /// the globe are above the top raster layer.
    pub fn paint(&mut self, canvas: Canvas) -> Option<Vec<Paint>> {
        self.want_view(canvas.pixels_per_point);
        let format = self.format?;
        self.queue_changes();
        let river_layers = self.send_rivers();
        let rivers = |layer: LayerKey, display: RasterDisplay, on: bool| {
            let found = river_layers.iter().find(|(of, _)| *of == layer);
            let shown = on && display != RasterDisplay::Grey;
            found.map(|(_, size)| *size).filter(|_| shown)
        };

        // Each layer of the list, with the heightmap of a raster layer. A
        // vector layer with a raster mask has the layer of the mask, or
        // `None` while the GPU does not have it.
        enum Item<'a> {
            Raster(LayerDraw<'a>),
            Image(ImageDraw),
            Vector(LayerId),
            Tiles(LayerId),
            Masked(LayerId, Option<(LayerDraw<'a>, RasterMask)>),
            Markers(LayerId),
        }
        let mut items: Vec<Item> = Vec::new();
        match &self.stack {
            None => {
                let key = self.full.expect("a globe with no list has a heightmap");
                let display = self.preview.display;
                items.push(Item::Raster(LayerDraw {
                    key,
                    bands: &self.map.bands,
                    opacity: 1.0,
                    display,
                    smoothing: Smoothing::default(),
                    hillshade: Hillshade::default(),
                    rivers: rivers(key.layer, display, self.preview.rivers),
                    window: true,
                    lines: true,
                    blend: BlendMode::Normal,
                    fit: self.fit_of(key),
                }));
            }
            Some(stack) => {
                for item in stack {
                    match *item {
                        StackItem::Vector(id) => {
                            let mask = self.raster_masks.iter().find(|(of, _)| *of == id);
                            items.push(match mask {
                                Some((_, mask)) => {
                                    Item::Masked(id, self.mask_draw(stack, mask, &rivers))
                                }
                                None if self.marker_masks.contains(&id) => Item::Markers(id),
                                None if self.vector_tiles.contains(&id) => Item::Tiles(id),
                                None => Item::Vector(id),
                            });
                        }
                        StackItem::Image { id, opacity, blend } => {
                            if let Some(key) = self.image_source(id) {
                                let opacity = opacity.clamp(0.0, 1.0);
                                items.push(Item::Image(ImageDraw {
                                    key,
                                    opacity,
                                    blend,
                                }));
                            }
                        }
                        StackItem::Raster {
                            id,
                            opacity,
                            display,
                            smoothing,
                            hillshade,
                            rivers: on,
                            lines,
                            blend,
                        } => {
                            let source = self.view_source(id).zip(self.display_map(id));
                            if let Some((key, map)) = source {
                                items.push(Item::Raster(LayerDraw {
                                    key,
                                    bands: &map.bands,
                                    opacity: opacity.clamp(0.0, 1.0),
                                    display,
                                    smoothing,
                                    hillshade,
                                    rivers: rivers(key.layer, display, on),
                                    window: key.kind == MapKind::Full,
                                    lines,
                                    blend,
                                    fit: self.fit_of(key),
                                }));
                            }
                        }
                    }
                }
            }
        }
        // A layer that blends shows the layers below it through itself.
        let opaque = |item: &Item| matches!(item, Item::Raster(layer) if layer.opacity >= 1.0 && layer.blend == BlendMode::Normal);
        let start = items.iter().rposition(opaque);
        let top = items
            .iter()
            .rposition(|i| matches!(i, Item::Raster(..) | Item::Image(..)));

        let smooth_full = items.iter().any(|item| match item {
            Item::Raster(layer) | Item::Masked(_, Some((layer, _))) => Some(layer.key) == self.full,
            _ => false,
        });
        let flat_mesh = (self.world_view == WorldView::Flat).then(|| self.flat.mesh());
        let frame = self.gpu_frame(format, smooth_full, &river_layers, flat_mesh.clone());
        let draw_job = |draw| GpuJob::Draw(Box::new(draw));
        let callback = |job| {
            Paint::Callback(GlobeCallback {
                frame: frame.clone(),
                job,
            })
        };
        let clip = {
            let r = self.rect * canvas.pixels_per_point;
            [r.min.x, r.min.y, r.max.x, r.max.y]
        };
        let plain = |pass, graticule| Draw {
            pass,
            source: None,
            image: None,
            rivers: false,
            lines: false,
            clip,
            uniforms: self.uniforms(canvas, None, graticule, None),
        };
        let layer = |item: &Item| match item {
            Item::Raster(layer) => Some(Draw {
                pass: Pass::Layer(layer.key.layer),
                source: Some(layer.key),
                image: None,
                rivers: layer.rivers.is_some() && layer.fit.is_none(),
                lines: layer.lines
                    && layer.fit.is_none()
                    && layer.display == RasterDisplay::Bands
                    && layer.bands.stops().iter().any(|stop| stop.line.on),
                clip,
                uniforms: self.uniforms(canvas, Some(layer), false, None),
            }),
            Item::Image(image) => Some(self.image_pass(canvas, image, clip, None)),
            Item::Tiles(id) => Some(Draw {
                pass: Pass::Tiles(TileLayer::Vector(*id)),
                ..plain(Pass::Ground, false)
            }),
            Item::Vector(_) | Item::Masked(..) | Item::Markers(_) => None,
        };

        let mut out = Vec::new();
        let graticule = self.preview.graticule;
        let rock = self.rock_tiles;
        // The rock overlay, the graticule, and then the soft edge of the
        // globe.
        let look = self.preview.rock_look;
        let brushed = items.iter().find_map(|item| match item {
            Item::Raster(draw) | Item::Masked(_, Some((draw, _))) => {
                let id = self.raster.map(LayerKey::Raster);
                (Some(draw.key.layer) == id).then_some(draw)
            }
            _ => None,
        });
        let over = || {
            let rock = rock.then(|| {
                let mut tiles = plain(Pass::Tiles(TileLayer::Rock), false);
                let land = brushed.filter(|_| look.plain);
                let Some(mut land) = land.and_then(|draw| layer(&Item::Raster(*draw))) else {
                    tiles.uniforms.layer[0] = look.opacity;
                    return callback(draw_job(tiles));
                };
                // The plain rock is below the other rock, so the two have a
                // target of their own, which has the opacity.
                land.rivers = false;
                land.lines = false;
                land.uniforms.layer[0] = 1.0;
                land.uniforms.layer[3] = 1.0;
                land.uniforms.turn[2] = 0.0;
                let [r, g, b] = PLAIN_ROCK.map(|c| f32::from(c) / 255.0);
                land.uniforms.ground = [r, g, b, 1.0];
                callback(GpuJob::Group(Box::new(Group {
                    target: ROCK_TARGET,
                    place: None,
                    mesh: flat_mesh.clone(),
                    mask: None,
                    draws: vec![land, tiles],
                    capture: None,
                    vector: None,
                    cover: None,
                    cover_offset: 0.0,
                    holes: None,
                    pixel_grid: [0.0; 3],
                    opacity: look.opacity,
                    cache: true,
                })))
            });
            let graticule = graticule.then(|| plain(Pass::Graticule, true));
            let passes = graticule.into_iter().chain([plain(Pass::Rim, false)]);
            (rock.into_iter()).chain(passes.map(|draw| callback(draw_job(draw))))
        };
        // The passes of the raster layers between two vector layers. A run
        // draws into a target of its own, which keeps the picture between
        // frames, and a blend reads the pixels below the layer there.
        let mut run: Vec<Draw> = Vec::new();
        let mut groups = 0;
        let mut masked = 0;
        let mut flush = |run: &mut Vec<Draw>, out: &mut Vec<Paint>| {
            let draws = std::mem::take(run);
            if draws.is_empty() {
                return;
            }
            groups += 1;
            let group = Group {
                target: groups,
                place: None,
                mesh: flat_mesh.clone(),
                mask: None,
                draws,
                capture: None,
                vector: None,
                cover: None,
                cover_offset: 0.0,
                holes: None,
                pixel_grid: [0.0; 3],
                opacity: 1.0,
                cache: true,
            };
            out.push(callback(GpuJob::Group(Box::new(group))));
        };
        if start.is_none() {
            run.push(plain(Pass::Ground, false));
        }
        if top.is_none() {
            flush(&mut run, &mut out);
            out.extend(over());
        }
        for (at, item) in items.iter().enumerate().skip(start.unwrap_or(0)) {
            match item {
                Item::Vector(id) => {
                    flush(&mut run, &mut out);
                    out.push(Paint::Vector(*id));
                }
                // The layer does not draw until the GPU has its mask.
                Item::Masked(_, None) => {}
                Item::Masked(id, Some((draw, mask))) => {
                    flush(&mut run, &mut out);
                    masked += 1;
                    let Some(mut cover) = layer(&Item::Raster(*draw)) else {
                        continue;
                    };
                    cover.uniforms.range = mask_range(draw.bands, mask);
                    let group = Group {
                        target: MASK_TARGET + masked,
                        place: None,
                        mesh: flat_mesh.clone(),
                        mask: None,
                        draws: Vec::new(),
                        capture: None,
                        vector: None,
                        cover: Some(cover),
                        cover_offset: mask.offset * canvas.pixels_per_point,
                        holes: None,
                        pixel_grid: [0.0; 3],
                        opacity: 1.0,
                        cache: true,
                    };
                    let frame = frame.clone();
                    out.push(Paint::Masked(
                        *id,
                        MaskedPass {
                            frame,
                            group: Box::new(group),
                        },
                    ));
                }
                Item::Markers(id) => {
                    flush(&mut run, &mut out);
                    masked += 1;
                    let group = Group {
                        target: MASK_TARGET + masked,
                        place: None,
                        mesh: flat_mesh.clone(),
                        mask: None,
                        draws: Vec::new(),
                        capture: None,
                        vector: None,
                        cover: None,
                        cover_offset: 0.0,
                        holes: Some(VectorShapes {
                            pixels_per_point: canvas.pixels_per_point,
                            meshes: Vec::new(),
                        }),
                        pixel_grid: [0.0; 3],
                        opacity: 1.0,
                        cache: false,
                    };
                    let frame = frame.clone();
                    out.push(Paint::Masked(
                        *id,
                        MaskedPass {
                            frame,
                            group: Box::new(group),
                        },
                    ));
                }
                // A layer from tiles draws above the graticule, as the
                // other vector layers do.
                Item::Tiles(_) => run.extend(layer(item)),
                Item::Raster(..) | Item::Image(..) => {
                    run.extend(layer(item));
                    if top == Some(at) {
                        flush(&mut run, &mut out);
                        out.extend(over());
                    }
                }
            }
        }
        flush(&mut run, &mut out);
        if self.extent.is_some() {
            let mut shade = plain(Pass::Extent, false);
            shade.uniforms.layer[0] = EXTENT_SHADE;
            out.push(callback(draw_job(shade)));
        }
        Some(out)
    }
}

/// The opacity of the shade outside the extent of a map.
const EXTENT_SHADE: f32 = 0.3;

/// The value range of a raster mask for the shader: the limits as levels
/// over the highest level, then 1 for each limit inside the range of the
/// bands.
pub(super) fn mask_range(bands: &Bands, mask: &RasterMask) -> [f32; 4] {
    let level = |v: f64| f32::from(bands.level(v)) / 65535.0;
    let min = mask.min.filter(|&v| v > bands.min());
    let max = mask.max.filter(|&v| v < bands.max());
    [
        min.map_or(0.0, level),
        max.map_or(1.0, level),
        if min.is_some() { 1.0 } else { 0.0 },
        if max.is_some() { 1.0 } else { 0.0 },
    ]
}

/// The opacity of a layer for the test of what it hides. A layer that
/// blends hides nothing.
pub(super) fn hides(opacity: f32, blend: BlendMode) -> f32 {
    if blend == BlendMode::Normal {
        opacity
    } else {
        0.0
    }
}

/// The light of a hillshade for the shader: its direction in east, north,
/// and up, and the exaggeration of the slopes.
pub(super) fn light(h: &Hillshade) -> [f32; 4] {
    let (az, alt) = (h.azimuth.to_radians(), h.altitude.to_radians());
    [
        az.sin() * alt.cos(),
        az.cos() * alt.cos(),
        alt.sin(),
        h.exaggeration,
    ]
}

/// The whole heightmap of a raster layer in the main memory.
pub(super) fn memory_map<'a>(
    layers: &'a [Layer],
    brush: &'a Heightmap,
    raster: Option<RasterId>,
    id: RasterId,
) -> Option<&'a Heightmap> {
    if raster == Some(id) {
        return Some(brush);
    }
    let layer = layers.iter().find(|layer| layer.id == id)?;
    layer.full.as_ref()
}

/// One raster layer in a frame.
#[derive(Clone, Copy)]
pub(super) struct LayerDraw<'a> {
    /// The heightmap on the GPU that the pass reads.
    pub(super) key: MapKey,
    pub(super) bands: &'a Bands,
    pub(super) opacity: f32,
    pub(super) display: RasterDisplay,
    pub(super) smoothing: Smoothing,
    pub(super) hillshade: Hillshade,
    /// The size of the channel map of the rivers of the layer. `None`: the
    /// pass draws no rivers.
    pub(super) rivers: Option<usize>,
    /// The pass reads the full heightmap, so it has the window of small
    /// rivers.
    pub(super) window: bool,
    /// The pass draws the lines of the stops.
    pub(super) lines: bool,
    pub(super) blend: BlendMode,
    /// The fit of an imported heightmap that the pass applies to the levels.
    pub(super) fit: Option<level_fit::FitUniform>,
}

/// One image layer in a frame.
#[derive(Clone, Copy)]
pub(super) struct ImageDraw {
    /// The copy on the GPU that the pass reads.
    pub(super) key: ImageKey,
    pub(super) opacity: f32,
    pub(super) blend: BlendMode,
}

/// One layer of a map frame.
#[derive(Clone, Copy)]
pub(super) enum FrameLayer<'a> {
    Raster(LayerDraw<'a>),
    Image(ImageDraw),
}

/// Pixels in one point of a width, with `pixels_per_point` pixels in one
/// point of the screen. A map frame draws a width in points of the page.
pub(super) fn point_scale(pixels_per_point: f32, frame: Option<&FramePlace>) -> f32 {
    frame.map_or(pixels_per_point, |frame| frame.pixels_per_page_point)
}

/// The first number of a target of a map frame. The numbers below it are for
/// the groups of the canvas.
pub const FRAME_TARGET: TargetId = 1 << 32;
/// The target of the rock overlay with a color for plain rock.
const ROCK_TARGET: TargetId = FRAME_TARGET - 1;
pub(super) const CAPTURE_TARGET: TargetId = 1 << 48;
/// The target of run `run` of the frame `frame`, from the first number
/// `base`. The run is in the bits from 33, below `MASK_TARGET`.
pub(super) fn run_target(base: TargetId, frame: u32, run: usize) -> TargetId {
    base + u64::from(frame) + ((run.min(MAX_RUNS - 1) as u64) << 33)
}
/// The first target of the captures of the raster masks of the map frames.
pub(super) const MASK_CAPTURE_TARGET: TargetId = 1 << 52;
/// The first target of the vector layers with a raster mask.
const MASK_TARGET: TargetId = 1 << 40;
