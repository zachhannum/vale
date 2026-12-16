//! The map pipeline: query, clip, project, style, label, emit.

use std::borrow::Cow;
use std::collections::{BTreeMap, HashMap};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::{Arc, OnceLock};

use anyhow::anyhow;
use kurbo::{Affine, BezPath, Circle, Point, Rect, Shape};
use vale_labeler::Fonts;
use vale_render::hatch::{hatch_segments, offset_ring};
use vale_render::{DisplayList, FillRule, Item, Symbol, Symbols, stroke, symbol_items};
use vale_sphere::{
    ClipRect, LonLat, Projection, ProjectionSpec, auto_interval, graticule, graticule_in, wrap180,
};
use vale_store::{
    FrameBreak, FrameBreakArea, FrameId, FrameRecord, FrameShape, Geometry, GeometryKind, Layer,
    LayerId, MapId, PageRecord, Uuid, Value,
};
use vale_style::expr::{Context, RasterValues};
use vale_style::{
    DashPattern, Extent, Hatch, MarkerShape, Mask, Paint, Stroke, StrokeKind, scale_denominator,
};

use crate::atlas::{self, FrameTarget, PT_PER_MM};
use crate::document::{Document, LayerEntry};
use crate::frame_break::{self, Region};
use crate::globe::shapes::ShapeCache;
use crate::globe::vtiles::{LEVELS, VectorTiles};
use crate::lod::{self, LodCache};
use crate::mask::knockout::{Mark, footprint, knockout_path};
use crate::mask::{MaskCache, MaskedFeature, MaskedLayer, PageMask};
use crate::raster_values::{LayerRasters, RasterCache};
use crate::scatter::{self, ScatterCache, ScatterFill};
use crate::view::{View, ViewTransform};
use crate::{edge_labels, frame_border, furniture, labels, pick};

#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Quality {
    Interactive,
    Final,
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub struct Selection {
    pub layer: LayerId,
    pub feature: usize,
}

#[derive(Clone, Debug, PartialEq)]
pub struct UnplacedInfo {
    pub layer: String,
    pub text: String,
    pub reason: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct LabelSummary {
    pub placed: usize,
    pub unplaced: Vec<UnplacedInfo>,
}

/// One visible layer in page space. Only features whose bounding box meets the page are present.
pub struct PageLayer<'a> {
    /// The layer with the style of the map.
    pub entry: Cow<'a, LayerEntry>,
    pub layer: &'a Layer,
    /// The geometry kind of the layer.
    pub kind: GeometryKind,
    pub features: Vec<PageFeature>,
    /// The scale denominator of the view.
    pub scale: f64,
    /// The factor of the sizes of the symbols, from the reference scale of the style.
    pub size: f64,
    /// The radius of the world, in kilometers.
    pub radius_km: f64,
    /// The values of the raster layers under the features.
    pub rasters: Option<LayerRasters<'a>>,
    /// The largest drained area of the lines of the layer, in steradians,
    /// for a style with a Flow stroke. `None` before the flow arrives.
    pub largest_flow: Option<f64>,
}

impl PageLayer<'_> {
    /// The style context of feature `index` of `layer.features`.
    pub fn context(&self, index: usize) -> Context<'_> {
        static NONE: BTreeMap<String, Value> = BTreeMap::new();
        let feature = self.layer.features.get(index);
        Context {
            attributes: feature.map_or(&NONE, |f| &f.attributes),
            scale: self.scale,
            geometry: self.kind,
            shape: feature.map(|f| &f.geometry),
            radius_km: self.radius_km,
            page: None,
            rasters: self.rasters.as_ref().map(|r| r as &dyn RasterValues),
            index,
        }
    }

    /// The paints of feature `index` at the size factor of the layer.
    pub fn paints(&self, index: usize, out: &mut Vec<Paint>) {
        let start = out.len();
        self.entry.style.style.paints(&self.context(index), out);
        let scaled: Vec<_> = out.drain(start..).map(|p| p.scaled(self.size)).collect();
        out.extend(scaled);
    }

    /// How far the paint of feature `index` reaches.
    pub fn extent(&self, index: usize) -> Extent {
        let mut paints = Vec::new();
        self.paints(index, &mut paints);
        vale_style::extent_of(&paints)
    }
}

pub struct PageFeature {
    /// Index in `layer.features`.
    pub index: usize,
    /// Point layers.
    pub points: Vec<Point>,
    /// Line layers, and the outlines of polygons.
    pub lines: Vec<Vec<Point>>,
    /// Polygon layers: closed rings for an even-odd fill.
    pub rings: Vec<Vec<Point>>,
    /// The whole geometry of a feature that a polygon mask cuts, for the
    /// paints that do not apply the mask. `lines` and `rings` are the cut.
    pub whole: Option<Box<Whole>>,
    /// The box of the cut and of the whole geometry.
    pub bbox: Rect,
    /// The drained area at places along a line, in steradians, on the page,
    /// for a style with a Flow stroke. `None` before the flow arrives.
    pub flow: Option<Vec<(Point, f64)>>,
}

/// The lines and the rings of a feature before a polygon mask cuts them.
pub struct Whole {
    pub lines: Vec<Vec<Point>>,
    pub rings: Vec<Vec<Point>>,
}

impl PageFeature {
    /// The lines that a paint draws: the cut if the paint applies the mask,
    /// else the whole lines.
    pub fn lines_for(&self, masked: bool) -> &[Vec<Point>] {
        match &self.whole {
            Some(w) if !masked => &w.lines,
            _ => &self.lines,
        }
    }

    /// The rings that a paint draws, as `lines_for` gives the lines.
    pub fn rings_for(&self, masked: bool) -> &[Vec<Point>] {
        match &self.whole {
            Some(w) if !masked => &w.rings,
            _ => &self.rings,
        }
    }
}

/// A symbol that a map drew.
#[derive(Clone, Debug, PartialEq)]
pub struct PlacedSymbol {
    pub layer: LayerId,
    /// Index in `layer.features`.
    pub feature: usize,
    /// The center in target points.
    pub center: Point,
    /// The box of the symbol in target points.
    pub bounds: Rect,
    /// The place on the sphere of a symbol of a scatter fill. `None` for a
    /// point symbol.
    pub lonlat: Option<LonLat>,
}

#[derive(Clone, Debug)]
pub struct Composed {
    pub list: DisplayList,
    /// The symbols of the point symbols and the scatter fills.
    pub symbols: Vec<PlacedSymbol>,
    /// The view that was used (the fitted one when the document had none).
    pub view: View,
    pub labels: LabelSummary,
    /// Ground distance of one point at the middle of the view.
    pub km_per_point: f64,
    pub graticule_step: Option<f64>,
    /// The index of the first item of the decorations of a map frame: the
    /// edge labels, the neatline, and the border. They do not move with the
    /// map.
    pub decor: usize,
    /// The index of the item at the start of each run of raster layers and
    /// image layers of a map frame, from `raster_style::frame_cuts`. At a
    /// cut, only the clip to the shape of the frame is open.
    pub cuts: Vec<usize>,
}

impl Composed {
    /// The items of a map frame below `decor`, cut at the cuts: one list
    /// below each run of raster layers and image layers, and one list on
    /// top. Each list has the clip to the shape of the frame. The labels,
    /// the graticule, and the outline are in the top list.
    pub fn vector_groups(&self) -> Vec<DisplayList> {
        let items = &self.list.items;
        let shape = items.first().filter(|i| matches!(i, Item::PushClip { .. }));
        let (Some(shape), Some(end)) = (shape, self.decor.checked_sub(1)) else {
            return vec![DisplayList {
                items: items[..self.decor].to_vec(),
                ..self.list.clone()
            }];
        };
        let bounds = std::iter::once(1).chain(self.cuts.iter().copied());
        let ends = self.cuts.iter().copied().chain(std::iter::once(end));
        (bounds.zip(ends))
            .map(|(from, to)| {
                let mut group = Vec::with_capacity(to.saturating_sub(from) + 2);
                group.push(shape.clone());
                group.extend_from_slice(&items[from..to.max(from)]);
                group.push(Item::PopClip);
                DisplayList {
                    items: group,
                    ..self.list.clone()
                }
            })
            .collect()
    }
}

/// The geometry of one feature in projected meters.
struct ProjFeature {
    points: Vec<Point>,
    lines: Vec<Vec<Point>>,
    rings: Vec<Vec<Point>>,
    whole: Option<Box<Whole>>,
    bbox: Rect,
}

struct Cache {
    spec: ProjectionSpec,
    radius_m: f64,
    projection: Projection,
    outline: Vec<Point>,
    bounds: Rect,
    /// The projected features of each layer, with the generation of the
    /// cut of a masked layer. A layer with a mask in some maps has more
    /// than one cut. The cut of the last `ensure` is first.
    layers: HashMap<LayerId, Vec<ProjLayer>>,
    /// The graticule lines over the whole sphere, by interval. Only intervals of 1° or more.
    graticules: HashMap<u64, Vec<Vec<Point>>>,
    /// The graticule lines of the last window, for an interval under 1°.
    window_graticule: Option<WindowGraticule>,
    /// The parallels for labels, in projected meters. Made at the first use.
    parallels: OnceLock<Vec<Vec<Point>>>,
}

struct WindowGraticule {
    interval: f64,
    window: ClipRect,
    lines: Vec<Vec<Point>>,
}

/// The projected features of a layer, with the generation of its cut and
/// the key of its level of detail. `None`: the layer draws whole. The flag
/// of the cut is true if the features keep their whole geometry too.
type ProjLayer = ((Option<(u64, bool)>, usize), Vec<Option<ProjFeature>>);

/// The most caches that a pipeline keeps.
const MAX_CACHES: usize = 3;

/// The most cuts of one layer that a cache keeps. Each map can have its own
/// mask for a layer.
const MAX_CUTS: usize = 4;

#[derive(Default)]
pub struct Pipeline {
    /// The most recently used cache first.
    caches: Vec<Cache>,
    scatter: ScatterCache,
    masks: MaskCache,
    globe: ShapeCache,
    lod: LodCache,
    rasters: RasterCache,
    vtiles: VectorTiles,
    /// The raster masks of the layers in the map frames.
    page_masks: HashMap<(FrameId, LayerId), Arc<PageMask>>,
    /// The levels of the raster layers inside the frames of the color keys
    /// that show the bands of their frame.
    frame_levels: crate::color_key::FrameLevels,
    /// The frame break region of each frame, with the settings it comes from.
    frame_breaks: HashMap<FrameId, (FrameBreakKey, Option<Arc<Region>>)>,
    /// The polygons of the frame break layers in projected meters.
    frame_break_layers: HashMap<LayerId, FrameBreakLayer>,
    /// The polygons that a Subtract stroke of the Polygon brush cuts while
    /// the pen is down, and their layer.
    erase: Option<(LayerId, Arc<MaskedLayer>)>,
}

/// The layer of the page mask of the land of a frame break, in
/// `Pipeline::set_page_mask`. It is not the ID of a layer.
pub const FRAME_BREAK_KEY: LayerId = LayerId(u32::MAX);

/// What the frame break region of a frame depends on, besides its source.
#[derive(Clone, PartialEq)]
struct FrameBreakKey {
    frame_break: FrameBreak,
    shape: FrameShape,
    center: LonLat,
    scale: f64,
    rotation: f64,
    spec: ProjectionSpec,
    radius_m: f64,
    coast_mm: f64,
    /// The mask of the layer of the area in the map.
    mask: Option<Mask>,
}

/// The mask that cuts the layer of the area of the frame break of `frame`
/// in its map: a raster or polygon mask of its style, when each fill of the
/// style applies it, or each stroke for a style with no fill. `None` if the
/// map does not show the layer, so the area is its whole polygons.
fn area_mask(doc: &Document, frame: &FrameRecord) -> Option<Mask> {
    let b = &frame.frame_break;
    if b.area == FrameBreakArea::Land {
        return None;
    }
    let layer = b.layer.filter(|l| doc.shown(frame.map, *l))?;
    let entry = doc.map_entry(Some(frame.map), layer)?;
    let style = &entry.style.style;
    let mask = style.mask.filter(|m| !matches!(m, Mask::Markers { .. }))?;
    let paints = |fill: bool| {
        (style.shown())
            .flat_map(|r| &r.symbolizers)
            .filter(move |s| match s {
                vale_style::Symbolizer::Fill { .. } => fill,
                vale_style::Symbolizer::Stroke(_) => !fill,
                _ => false,
            })
    };
    let fills = paints(true).count() > 0;
    paints(fills).all(|s| s.cut_by_mask()).then_some(mask)
}

/// Polygons, each an outer ring and its holes.
type Parts = Vec<Vec<Vec<Point>>>;

/// The polygons of a layer in projected meters, each with the UUID of its
/// feature.
struct FrameBreakLayer {
    spec: ProjectionSpec,
    radius_m: f64,
    polygons: Vec<(Uuid, Vec<Vec<Point>>)>,
}

/// The raster-masked layers of a frame, with their page masks. `None`: the
/// mask is not ready yet.
pub type FrameMasks = HashMap<LayerId, Option<Arc<PageMask>>>;

/// The geometry that a map frame draws.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum FrameDetail {
    /// The full geometry of each layer, for export and pick.
    Full,
    /// The level of detail of each layer for the pixels of a screen, with
    /// the number of pixels in one point of the target.
    Screen(f64),
}

/// The fonts that ship with the app.
pub fn fonts() -> anyhow::Result<Fonts> {
    crate::fonts::bundled()
}

fn extend_bbox(b: &mut Option<Rect>, p: Point) {
    *b = Some(match *b {
        None => Rect::new(p.x, p.y, p.x, p.y),
        Some(r) => Rect::new(r.x0.min(p.x), r.y0.min(p.y), r.x1.max(p.x), r.y1.max(p.y)),
    });
}

fn project_feature(projection: &Projection, geometry: &Geometry) -> Option<ProjFeature> {
    let mut points = Vec::new();
    let mut lines = Vec::new();
    let mut rings = Vec::new();
    match geometry {
        Geometry::Points(ps) => {
            points.extend(ps.iter().filter_map(|p| projection.forward(*p)));
        }
        Geometry::Lines(ls) => {
            for l in ls {
                lines.extend(projection.project_line(l));
            }
        }
        Geometry::Polygons(polys) => {
            for poly in polys {
                rings.extend(projection.project_polygon(poly));
                lines.extend(projection.project_outline_of(poly));
            }
        }
    }
    let mut bbox = None;
    for p in points
        .iter()
        .chain(lines.iter().flatten())
        .chain(rings.iter().flatten())
    {
        extend_bbox(&mut bbox, *p);
    }
    bbox.map(|bbox| ProjFeature {
        points,
        lines,
        rings,
        whole: None,
        bbox,
    })
}

/// The geometry of the part of a feature inside its mask. With `whole`, the
/// feature keeps the whole geometry too.
fn project_masked(
    projection: &Projection,
    part: &MaskedFeature,
    whole: Option<&Geometry>,
) -> Option<ProjFeature> {
    let rings: Vec<Vec<Point>> = (part.polygons.iter())
        .flat_map(|p| projection.project_polygon(p))
        .collect();
    let lines: Vec<Vec<Point>> = (part.lines.iter())
        .flat_map(|l| projection.project_line(l))
        .collect();
    let mut bbox = None;
    for p in lines.iter().chain(&rings).flatten() {
        extend_bbox(&mut bbox, *p);
    }
    let whole = whole.and_then(|g| project_feature(projection, g));
    if let Some(w) = &whole {
        extend_bbox(&mut bbox, Point::new(w.bbox.x0, w.bbox.y0));
        extend_bbox(&mut bbox, Point::new(w.bbox.x1, w.bbox.y1));
    }
    bbox.map(|bbox| ProjFeature {
        points: Vec::new(),
        lines,
        rings,
        whole: whole.map(|w| {
            Box::new(Whole {
                lines: w.lines,
                rings: w.rings,
            })
        }),
        bbox,
    })
}

fn meets(a: Rect, b: Rect) -> bool {
    a.x0 <= b.x1 && a.x1 >= b.x0 && a.y0 <= b.y1 && a.y1 >= b.y0
}

fn map_pts(vt: &ViewTransform, pts: &[Point]) -> Vec<Point> {
    pts.iter().map(|p| vt.to_page(*p)).collect()
}

fn add_polyline(path: &mut BezPath, pts: &[Point], close: bool) {
    let mut it = pts.iter();
    let Some(first) = it.next() else { return };
    path.move_to(*first);
    for p in it {
        path.line_to(*p);
    }
    if close {
        path.close_path();
    }
}

fn polylines_path<'a>(parts: impl IntoIterator<Item = &'a Vec<Point>>, close: bool) -> BezPath {
    let mut path = BezPath::new();
    for part in parts {
        add_polyline(&mut path, part, close);
    }
    path
}

fn page_feature(vt: &ViewTransform, index: usize, f: &ProjFeature) -> PageFeature {
    PageFeature {
        index,
        points: map_pts(vt, &f.points),
        lines: f.lines.iter().map(|l| map_pts(vt, l)).collect(),
        rings: f.rings.iter().map(|l| map_pts(vt, l)).collect(),
        whole: f.whole.as_ref().map(|w| {
            Box::new(Whole {
                lines: w.lines.iter().map(|l| map_pts(vt, l)).collect(),
                rings: w.rings.iter().map(|l| map_pts(vt, l)).collect(),
            })
        }),
        bbox: vt.page_bbox(f.bbox),
        flow: None,
    }
}

/// The layers that a map draws, in draw order. `None` is the legacy map,
/// which draws the visible layers.
fn drawn_layers(doc: &Document, map: Option<MapId>) -> Vec<LayerId> {
    match map {
        None => (doc.frame.entries.iter())
            .map(|e| e.layer)
            .filter(|id| doc.visible(*id))
            .collect(),
        Some(map) => doc.map_layers(map),
    }
}

/// The features of the layers that meet `area`, in page space, with the
/// styles of `map`.
#[allow(clippy::too_many_arguments)]
fn build_page_layers<'a>(
    doc: &'a Document,
    map: Option<MapId>,
    cache: &Cache,
    vt: &ViewTransform,
    area: Rect,
    ids: &[LayerId],
    scale: f64,
    nominal: f64,
    rasters: &'a RasterCache,
) -> Vec<PageLayer<'a>> {
    let page = area.inflate(8.0, 8.0);
    let mut out = Vec::new();
    for entry in ids.iter().filter_map(|id| doc.map_entry(map, *id)) {
        let (Some(layer), Some((_, feats))) = (
            doc.layer(entry.layer),
            cache.layers.get(&entry.layer).and_then(|c| c.first()),
        ) else {
            continue;
        };
        // A raster layer is not on the map.
        let Some(kind) = layer.geometry() else {
            continue;
        };
        let mut features: Vec<PageFeature> = feats
            .iter()
            .enumerate()
            .filter_map(|(i, f)| f.as_ref().map(|f| (i, f)))
            .filter(|(_, f)| meets(vt.page_bbox(f.bbox), page))
            .map(|(i, f)| page_feature(vt, i, f))
            .collect();
        let layer_rasters = rasters.for_layer(layer.id);
        let flow = kind == GeometryKind::Line && has_flow(&entry.style.style);
        // A map style with no height layer of its own reads the one of the globe style.
        let globe = doc
            .entry(entry.layer)
            .and_then(|e| e.style.flow_height.as_deref());
        let height = entry.style.flow_height.as_deref().or(globe);
        let mut largest_flow = None;
        if flow {
            for f in &mut features {
                let Some(geometry) = layer.features.get(f.index).map(|g| &g.geometry) else {
                    continue;
                };
                f.flow = layer_rasters
                    .flow_line(height, f.index, geometry)
                    .map(|line| {
                        (line.samples.iter())
                            .filter_map(|&(ll, area)| {
                                let p = cache.projection.forward(ll)?;
                                Some((vt.to_page(p), area))
                            })
                            .collect()
                    });
            }
            largest_flow = layer_rasters.flow_largest(height, &layer.features);
        }
        out.push(PageLayer {
            size: entry.style.size_factor(nominal),
            entry,
            layer,
            kind,
            features,
            scale,
            radius_km: doc.project.world.radius_km,
            rasters: Some(layer_rasters),
            largest_flow,
        });
    }
    out
}

/// True if a rule of the style has a Flow stroke.
pub fn has_flow(style: &vale_style::Style) -> bool {
    (style.shown().flat_map(|r| &r.symbolizers)).any(|s| {
        matches!(s, vale_style::Symbolizer::Stroke(s) if matches!(s.kind, StrokeKind::Flow { .. }))
    })
}

/// Km per point at the center of the view.
fn km_per_point(cache: &Cache, vt: &ViewTransform) -> f64 {
    let p = cache
        .projection
        .inverse(vt.view.center)
        .unwrap_or([cache.spec.lon0, cache.spec.lat0]);
    let local = cache.projection.local_scale(p).unwrap_or(1.0);
    1.0 / (vt.view.scale * local) / 1000.0
}

/// The features of a layer that one paint draws. `order` is the index of the rule and the index of the symbolizer.
#[derive(PartialEq)]
pub(crate) struct Batch {
    pub order: (usize, usize),
    pub paint: Paint,
    /// Indices in the features that `style_batches` takes.
    pub features: Vec<usize>,
    /// True if the mask of the style cuts the paint.
    pub masked: bool,
}

/// The bits of a paint, for grouping.
fn paint_key(paint: &Paint) -> [u64; 8] {
    let color = |c: Option<vale_render::Color>| {
        c.map_or(1 << 32, |c| {
            u64::from(u32::from_be_bytes([c.r, c.g, c.b, c.a]))
        })
    };
    let stroke = |s: Option<vale_style::Stroke>| {
        s.map_or([1 << 32, 0], |s| [color(Some(s.color)), s.width.to_bits()])
    };
    let name = |s: &str| {
        let mut h = DefaultHasher::new();
        s.hash(&mut h);
        h.finish()
    };
    match *paint {
        Paint::Fill(c) => [0, color(Some(c)), 0, 0, 0, 0, 0, 0],
        Paint::Stroke(s) => {
            let [c, w] = stroke(Some(s));
            let [k, a, b] = match s.kind {
                StrokeKind::Solid => [0, 0, 0],
                StrokeKind::Dashed(p) => {
                    let mut h = DefaultHasher::new();
                    p.round.hash(&mut h);
                    p.lengths().iter().for_each(|l| l.to_bits().hash(&mut h));
                    [1, h.finish(), 0]
                }
                StrokeKind::Brush => [2, 0, 0],
                StrokeKind::Taper { start } => [3, start.to_bits(), 0],
                StrokeKind::Flow { min } => [4, min.to_bits(), 0],
            };
            [1, c, w, k, a, b, 0, 0]
        }
        Paint::Marker {
            radius,
            shape,
            fill,
            hatch,
            stroke: st,
        } => {
            let [c, w] = stroke(st);
            let hatch = hatch.map_or(0, |h| {
                let mut s = DefaultHasher::new();
                (h.cross, h.angle.to_bits(), h.spacing.to_bits()).hash(&mut s);
                h.line_width.to_bits().hash(&mut s);
                s.finish() | 1
            });
            let shape = MarkerShape::ALL
                .iter()
                .position(|s| *s == shape)
                .unwrap_or(0) as u64;
            [2, radius.to_bits(), color(fill), c, w, shape, hatch, 0]
        }
        Paint::Symbol {
            ref symbol,
            size,
            rotation,
            tint,
        } => [
            3,
            name(symbol),
            size.to_bits(),
            rotation.to_bits(),
            color(tint),
            0,
            0,
            0,
        ],
        Paint::Scatter {
            ref symbol,
            size,
            spacing,
            size_jitter,
            rotation_jitter,
            tint,
        } => [
            4,
            name(symbol),
            size.to_bits(),
            spacing.to_bits(),
            size_jitter.to_bits(),
            rotation_jitter.to_bits(),
            color(tint),
            0,
        ],
    }
}

/// The batches of a layer, in draw order: rule by rule, and symbolizer by symbolizer. Features with the same paint share a batch, in the order of the features.
fn batches(pl: &PageLayer<'_>) -> Vec<Batch> {
    style_batches(
        &pl.entry.style.style,
        pl.scale,
        pl.size,
        pl.features.len(),
        |i| pl.context(pl.features[i].index),
    )
}

/// The batches of `count` features with `style` at the scale denominator `scale`, as `batches` gives them, with each size times `size`. `context` gives the style context of feature `i`.
///
/// The masked batches draw as one group, at the place of the first masked batch, so that one clip holds them.
pub(crate) fn style_batches<'a>(
    style: &vale_style::Style,
    scale: f64,
    size: f64,
    count: usize,
    context: impl Fn(usize) -> Context<'a>,
) -> Vec<Batch> {
    if let Some(paints) = style.constant_paints(scale) {
        let out = paints
            .into_iter()
            .enumerate()
            .map(|(i, (paint, masked))| Batch {
                order: (0, i),
                paint: paint.scaled(size),
                features: (0..count).collect(),
                masked,
            })
            .collect();
        return group_masked(out);
    }
    let mut out: Vec<Batch> = Vec::new();
    let mut index: HashMap<(usize, usize, [u64; 8]), usize> = HashMap::new();
    let rules: Vec<_> = style
        .rules
        .iter()
        .enumerate()
        .filter(|(_, r)| r.draws_at(scale))
        .collect();
    for i in 0..count {
        let ctx = context(i);
        for (r, rule) in &rules {
            if !rule.filter.matches(&ctx) {
                continue;
            }
            for (k, symbolizer) in rule.symbolizers.iter().enumerate() {
                let Some(paint) = symbolizer.resolve(&ctx) else {
                    continue;
                };
                let paint = paint.scaled(size);
                let at = *index.entry((*r, k, paint_key(&paint))).or_insert_with(|| {
                    out.push(Batch {
                        order: (*r, k),
                        paint,
                        features: Vec::new(),
                        masked: symbolizer.cut_by_mask() && style.mask.is_some(),
                    });
                    out.len() - 1
                });
                out[at].features.push(i);
            }
        }
    }
    out.sort_by_key(|b| b.order);
    group_masked(out)
}

/// Moves the masked batches of `batches`, which are in style order, to the
/// place of the first masked batch. The other batches keep their order.
fn group_masked(mut batches: Vec<Batch>) -> Vec<Batch> {
    if let Some(first) = batches.iter().find(|b| b.masked).map(|b| b.order) {
        batches.sort_by_key(|b| if b.masked { first } else { b.order });
    }
    batches
}

/// What the symbols of a map need.
struct SymbolDraw<'a> {
    symbols: &'a Symbols,
    scatter: &'a mut ScatterCache,
    projection: &'a Projection,
    vt: &'a ViewTransform,
    area: Rect,
    /// The nominal scale denominator of the view. It does not change with a
    /// pan. The spacing of a scatter fill follows it.
    scale: f64,
    /// Target points per point.
    unit: f64,
    /// The sphere radius in meters.
    radius: f64,
    /// Points on the sphere that `area` shows, made at the first scatter.
    view: Option<Vec<LonLat>>,
    /// The scatter symbols of the current layer.
    layer_count: usize,
    placed: Vec<PlacedSymbol>,
}

/// The box of a symbol in symbol units.
pub(crate) fn symbol_box(symbol: &Symbol) -> Rect {
    symbol
        .paths()
        .iter()
        .map(|p| p.path.bounding_box())
        .reduce(|a, b| a.union(b))
        .unwrap_or_default()
}

/// The radius of the dot that stands for a missing symbol, in symbol units.
pub(crate) const MISSING_DOT: f64 = 1.0 / 6.0;

impl SymbolDraw<'_> {
    fn view(&mut self) -> &[LonLat] {
        let (projection, vt, area) = (self.projection, self.vt, self.area);
        self.view.get_or_insert_with(|| {
            const N: usize = 9;
            let mut out = Vec::with_capacity(N * N);
            for i in 0..N {
                for j in 0..N {
                    let t = |k: usize| k as f64 / (N - 1) as f64;
                    let q = Point::new(
                        area.x0 + area.width() * t(i),
                        area.y0 + area.height() * t(j),
                    );
                    out.extend(projection.inverse(vt.from_page(q)));
                }
            }
            out
        })
    }

    /// Draws the instances of a symbol. A missing symbol draws a dot.
    fn push(
        &mut self,
        list: &mut DisplayList,
        name: &str,
        instances: Vec<(usize, Affine, Option<LonLat>)>,
        layer: LayerId,
        tint: Option<vale_render::Color>,
    ) {
        if instances.is_empty() {
            return;
        }
        let symbol = self.symbols.get(name);
        let unit_box = symbol.map_or(
            Rect::new(-MISSING_DOT, -MISSING_DOT, MISSING_DOT, MISSING_DOT),
            |s| symbol_box(s),
        );
        for (feature, a, lonlat) in &instances {
            self.placed.push(PlacedSymbol {
                layer,
                feature: *feature,
                center: *a * Point::ZERO,
                bounds: a.transform_rect_bbox(unit_box),
                lonlat: *lonlat,
            });
        }
        let affines: Vec<Affine> = instances.iter().map(|(_, a, _)| *a).collect();
        match symbol {
            Some(symbol) => list.items.extend(symbol_items(symbol, &affines, tint)),
            None => {
                let mut path = BezPath::new();
                for a in &affines {
                    path.extend(*a * Circle::new(Point::ZERO, MISSING_DOT).to_path(0.01));
                }
                list.push(Item::Fill {
                    path,
                    color: tint.unwrap_or(vale_render::Color::rgb(80, 80, 80)),
                    rule: FillRule::NonZero,
                });
            }
        }
    }
}

/// The affine that maps symbol units to target points: `size` points big,
/// turned `rotation` degrees clockwise, at `at`.
fn symbol_affine(at: Point, size: f64, rotation: f64) -> Affine {
    Affine::translate(at.to_vec2()) * Affine::rotate(rotation.to_radians()) * Affine::scale(size)
}

/// The pieces of a stroke whose width changes along the line: a taper, or
/// a flow from the drained area along feature `f`. A flow line with no flow
/// yet has its smallest width.
fn along_line(
    f: &PageFeature,
    parts: &[Vec<Point>],
    stroke: &Stroke,
    largest: Option<f64>,
) -> Vec<stroke::TaperPiece> {
    match stroke.kind {
        StrokeKind::Taper { start } => stroke::taper(parts, start * stroke.width, stroke.width),
        StrokeKind::Flow { .. } => {
            let samples: Vec<(Point, f64)> = match (&f.flow, largest) {
                (Some(flow), Some(largest)) if !flow.is_empty() => (flow.iter())
                    .map(|&(p, area)| (p, stroke.width_at(area, flow_range(largest))))
                    .collect(),
                _ => {
                    let w = stroke.width_at(0.0, (0.0, 0.0));
                    return stroke::varying(
                        &(parts.iter())
                            .map(|part| part.iter().map(|&p| (p, w)).collect())
                            .collect::<Vec<_>>(),
                    );
                }
            };
            stroke::varying(&stroke::sampled(parts, &samples))
        }
        _ => Vec::new(),
    }
}

/// The area of the smallest river and of the largest river of a layer, for
/// the width of a Flow stroke. A line below the river threshold has the
/// smallest width.
pub fn flow_range(largest: f64) -> (f64, f64) {
    (vale_terrain::RIVER_MIN_AREA, largest)
}

/// A paint that draws only the lines and the rings of the features: a Fill
/// of polygons, or a Stroke of the solid or dashed kind. A Taper or a Flow on
/// a polygon outline draws as a solid stroke.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Plain {
    /// One even-odd fill for each feature.
    Fill(vale_render::Color),
    /// One stroke of the lines of all features. `round` means round joins
    /// and caps. A dashed stroke cuts the lines of each feature by the
    /// pattern `dash`, in multiples of `width`.
    Stroke {
        color: vale_render::Color,
        width: f64,
        round: bool,
        dash: Option<DashPattern>,
    },
}

impl Plain {
    /// The plain paint of `paint` on a layer of `kind`. `None` if the paint
    /// is not plain or does not fit the kind.
    pub(crate) fn of(kind: GeometryKind, paint: &Paint) -> Option<Plain> {
        match (kind, paint) {
            (GeometryKind::Polygon, Paint::Fill(color)) => Some(Plain::Fill(*color)),
            (GeometryKind::Polygon | GeometryKind::Line, Paint::Stroke(s)) => {
                let line = kind == GeometryKind::Line;
                let (round, dash) = match s.kind {
                    StrokeKind::Dashed(p) => (p.round, Some(p)),
                    StrokeKind::Solid => (line, None),
                    StrokeKind::Taper { .. } | StrokeKind::Flow { .. } if !line => (false, None),
                    _ => return None,
                };
                Some(Plain::Stroke {
                    color: s.color,
                    width: s.width,
                    round,
                    dash,
                })
            }
            _ => None,
        }
    }
}

/// True if a piece of `stroke::dash` is a dot.
pub(crate) fn is_dot(piece: &[Point]) -> bool {
    piece.len() == 2 && piece[0].distance(piece[1]) <= 1.5 * stroke::DOT
}

/// Draws a plain paint. `rings` gives the rings of each feature for a fill,
/// and `lines` gives the lines of each feature for a stroke, in the units of
/// `list`.
pub(crate) fn draw_plain<'a>(
    list: &mut DisplayList,
    plain: &Plain,
    rings: impl Iterator<Item = &'a [Vec<Point>]>,
    lines: impl Iterator<Item = &'a [Vec<Point>]>,
) {
    match *plain {
        Plain::Fill(color) => {
            for r in rings.filter(|r| !r.is_empty()) {
                list.push(Item::Fill {
                    path: polylines_path(r, true),
                    color,
                    rule: FillRule::EvenOdd,
                });
            }
        }
        Plain::Stroke {
            color,
            width,
            round,
            dash,
        } => {
            let mut push = |path: BezPath, round: bool| {
                if !path.elements().is_empty() {
                    list.push(Item::Stroke {
                        path,
                        color,
                        width,
                        round,
                    });
                }
            };
            let Some(p) = dash else {
                push(polylines_path(lines.flatten(), false), round);
                return;
            };
            // The features share one pattern, so an edge of two features draws one time.
            let all: Vec<Vec<Point>> = lines.flatten().cloned().collect();
            let parts = stroke::dash(&stroke::join_shared(&all), &p.cut(width));
            if !round && p.has_dots() {
                // A dot is round with either end.
                let (dots, dashes): (Vec<_>, Vec<_>) = parts.into_iter().partition(|d| is_dot(d));
                push(polylines_path(&dashes, false), false);
                push(polylines_path(&dots, false), true);
            } else {
                push(polylines_path(&parts, false), round);
            }
        }
    }
}

/// Draws one batch. A paint that does not fit the kind of the layer draws nothing.
fn draw_batch(list: &mut DisplayList, pl: &PageLayer<'_>, batch: &Batch, sd: &mut SymbolDraw<'_>) {
    let features = || batch.features.iter().map(|&i| &pl.features[i]);
    let masked = batch.masked;
    if let Some(plain) = Plain::of(pl.kind, &batch.paint) {
        let rings = features().map(|f| f.rings_for(masked));
        draw_plain(list, &plain, rings, features().map(|f| f.lines_for(masked)));
        return;
    }
    match (pl.kind, batch.paint.clone()) {
        (GeometryKind::Polygon | GeometryKind::Line, Paint::Stroke(stroke)) => {
            let line = pl.kind == GeometryKind::Line;
            match stroke.kind {
                StrokeKind::Taper { .. } | StrokeKind::Flow { .. } if line => {
                    // One fill for the batch, so that the alpha does not build up where two lines overlap.
                    let mut path = BezPath::new();
                    for f in features().filter(|f| !f.lines_for(masked).is_empty()) {
                        // The swatch of a legend has no drainage, and shows a flow as a taper.
                        let stroke = match stroke.kind {
                            StrokeKind::Flow { min } if pl.rasters.is_none() => Stroke {
                                kind: StrokeKind::Taper { start: min },
                                ..stroke
                            },
                            _ => stroke,
                        };
                        let pieces = along_line(f, f.lines_for(masked), &stroke, pl.largest_flow);
                        path.extend(stroke::taper_path(&pieces));
                    }
                    if !path.elements().is_empty() {
                        list.push(Item::Fill {
                            path,
                            color: stroke.color,
                            rule: FillRule::NonZero,
                        });
                    }
                }
                StrokeKind::Brush => {
                    let mut items = Vec::new();
                    let mut bounds: Option<Rect> = None;
                    for f in features() {
                        for d in
                            stroke::brush_dabs(f.lines_for(masked), stroke.width, f.index as u64)
                        {
                            let circle = Circle::new(d.center, d.radius);
                            let b = circle.bounding_box();
                            bounds = Some(bounds.map_or(b, |r| r.union(b)));
                            // The dabs build up at full alpha, and the layer applies the alpha of the color once.
                            let mut color = stroke.color;
                            color.a = (255.0 * d.alpha).round() as u8;
                            items.push(Item::Fill {
                                path: circle.to_path(0.1),
                                color,
                                rule: FillRule::NonZero,
                            });
                        }
                    }
                    if let Some(bounds) = bounds {
                        let alpha = stroke.color.a;
                        let items = if alpha == 255 {
                            items
                        } else {
                            vec![Item::Layer {
                                alpha: f32::from(alpha) / 255.0,
                                items,
                            }]
                        };
                        list.push(Item::Rasterize { bounds, items });
                    }
                }
                _ => {}
            }
        }
        (
            GeometryKind::Point,
            Paint::Marker {
                radius,
                shape,
                fill,
                hatch,
                stroke,
            },
        ) if radius > 0.0 => {
            let points = || features().flat_map(|f| &f.points);
            let outline = |p: Point, r: f64| {
                let mut path = BezPath::new();
                if shape == MarkerShape::Circle {
                    path.extend(Circle::new(p, r).to_path(0.1));
                } else {
                    let ring = marker_outline(shape, p, radius);
                    let ring = if r > radius {
                        offset_ring(&ring, r - radius)
                    } else {
                        ring
                    };
                    path.extend(closed_path(&ring));
                }
                path
            };
            let shapes = |r: f64| {
                let mut path = BezPath::new();
                for p in points() {
                    path.extend(outline(*p, r));
                }
                path
            };
            match (fill, hatch) {
                (Some(color), None) => list.push(Item::Fill {
                    path: shapes(radius),
                    color,
                    rule: FillRule::NonZero,
                }),
                (Some(color), Some(hatch)) => {
                    let mut path = BezPath::new();
                    for p in points() {
                        let ring = marker_outline(shape, *p, radius);
                        for (a, b) in marker_hatch(&ring, &hatch, *p) {
                            path.move_to(a);
                            path.line_to(b);
                        }
                    }
                    if !path.elements().is_empty() {
                        list.push(Item::Stroke {
                            path,
                            color,
                            width: hatch.line_width,
                            round: false,
                        });
                    }
                }
                (None, _) => {}
            }
            if let Some(stroke) = stroke {
                list.push(Item::Stroke {
                    path: shapes(radius + stroke.width / 2.0),
                    color: stroke.color,
                    width: stroke.width,
                    round: shape == MarkerShape::Circle,
                });
            }
        }
        (
            GeometryKind::Point,
            Paint::Symbol {
                symbol,
                size,
                rotation,
                tint,
            },
        ) if size > 0.0 => {
            let size = size * sd.unit;
            let instances = features()
                .flat_map(|f| f.points.iter().map(move |p| (f.index, *p)))
                .map(|(i, p)| (i, symbol_affine(p, size, rotation), None))
                .collect();
            sd.push(list, &symbol, instances, pl.layer.id, tint);
        }
        (GeometryKind::Polygon, Paint::Scatter { symbol, tint, .. }) => {
            let Some(fill) = ScatterFill::of(&batch.paint) else {
                return;
            };
            // The spacing stays on the ground at the reference scale.
            let size = fill.size * sd.unit * pl.size;
            let reach = size / 2.0;
            let shown = sd.area.inflate(reach, reach);
            let (scale, radius) = (sd.scale * pl.size, sd.radius);
            let view = sd.view().to_vec();
            let mut instances = Vec::new();
            for f in features() {
                let Some(feature) = pl.layer.features.get(f.index) else {
                    continue;
                };
                let points =
                    sd.scatter
                        .get(pl.layer.id, f.index, feature, &fill, scale, radius, &view);
                for p in points.iter() {
                    if sd.layer_count >= scatter::MAX_POINTS {
                        break;
                    }
                    let Some(q) = sd.projection.forward(p.lonlat) else {
                        continue;
                    };
                    let q = sd.vt.to_page(q);
                    if !shown.contains(q) {
                        continue;
                    }
                    sd.layer_count += 1;
                    let a = symbol_affine(q, size * p.scale, p.rotation);
                    instances.push((f.index, a, Some(p.lonlat)));
                }
            }
            sd.push(list, &symbol, instances, pl.layer.id, tint);
        }
        _ => {}
    }
}

/// The outline of a marker of `shape` and `radius` at `center`, in page points.
pub fn marker_outline(shape: MarkerShape, center: Point, radius: f64) -> Vec<Point> {
    shape
        .unit_outline()
        .into_iter()
        .map(|(x, y)| Point::new(center.x + x * radius, center.y + y * radius))
        .collect()
}

/// The hatch lines inside the outline of a marker at `center`. One line goes through the center.
pub fn marker_hatch(outline: &[Point], hatch: &Hatch, center: Point) -> Vec<(Point, Point)> {
    let rings = [outline.to_vec()];
    let mut out = hatch_segments(&rings, hatch.angle, hatch.spacing, center);
    if hatch.cross {
        out.extend(hatch_segments(
            &rings,
            hatch.angle + 90.0,
            hatch.spacing,
            center,
        ));
    }
    out
}

/// A closed path through `ring`.
fn closed_path(ring: &[Point]) -> BezPath {
    let mut path = BezPath::new();
    for (i, p) in ring.iter().enumerate() {
        if i == 0 {
            path.move_to(*p);
        } else {
            path.line_to(*p);
        }
    }
    if !ring.is_empty() {
        path.close_path();
    }
    path
}

/// The footprints of the markers and the point symbols that the point
/// layer `pl` draws, grown by `gap` points. `unit` is the number of target
/// points per point of a symbol.
fn footprints(pl: &PageLayer<'_>, symbols: &Symbols, unit: f64, gap: f64) -> Vec<Vec<Point>> {
    let mut out = Vec::new();
    for batch in batches(pl) {
        let Some(mark) = Mark::of(&batch.paint, symbols) else {
            continue;
        };
        // A marker draws its radius in target points, as `draw_batch` does.
        let unit = match mark {
            Mark::Marker { .. } => 1.0,
            Mark::Symbol { .. } => unit,
        };
        let points = batch.features.iter().flat_map(|&i| &pl.features[i].points);
        out.extend(points.map(|p| footprint(mark, *p, unit, gap)));
    }
    out
}

/// Closes the clip that starts at item `at`. A clip with nothing in it goes.
fn close_clip(list: &mut DisplayList, at: Option<usize>) {
    match at {
        Some(at) if list.items.len() == at + 1 => {
            list.items.pop();
        }
        Some(_) => list.push(Item::PopClip),
        None => {}
    }
}

/// An opaque fill, for a mask.
pub const PAPER: vale_render::Color = vale_render::Color::rgb(255, 255, 255);

/// The color of the paper of a page.
pub fn paper_color(page: &PageRecord) -> vale_render::Color {
    let [r, g, b] = page.paper;
    vale_render::Color::rgb(r, g, b)
}

/// The graticule interval of a window view, in degrees. The lines are at
/// least 80 points apart. `None` when the graticule is off.
fn graticule_step(on: bool, view: &View, radius_m: f64) -> Option<f64> {
    let degrees_per_point = 1.0 / (view.scale * radius_m.to_radians());
    on.then(|| auto_interval(80.0 * degrees_per_point))
}

/// The smallest interval that has a graticule over the whole sphere.
const WORLD_GRATICULE_MIN: f64 = 1.0 - 1e-9;

/// The distance between two points of a parallel for labels, in degrees of longitude.
const PARALLEL_STEP: f64 = 0.5;

/// The part of the sphere that `area` shows, padded by one interval. The
/// longitudes are unwrapped about `center_lon`, so they can go past ±180.
/// A pole inside the area gives all longitudes. The window is empty when
/// the area shows no part of the sphere.
pub(crate) fn graticule_window(
    projection: &Projection,
    vt: &ViewTransform,
    area: Rect,
    center_lon: f64,
    interval: f64,
) -> ClipRect {
    const N: usize = 17;
    let mut w = ClipRect {
        lon_min: f64::INFINITY,
        lon_max: f64::NEG_INFINITY,
        lat_min: f64::INFINITY,
        lat_max: f64::NEG_INFINITY,
    };
    for i in 0..N {
        for j in 0..N {
            let t = |k: usize| k as f64 / (N - 1) as f64;
            let q = Point::new(
                area.x0 + area.width() * t(i),
                area.y0 + area.height() * t(j),
            );
            let Some([lon, lat]) = projection.inverse(vt.from_page(q)) else {
                continue;
            };
            let lon = center_lon + wrap180(lon - center_lon);
            w.lon_min = w.lon_min.min(lon);
            w.lon_max = w.lon_max.max(lon);
            w.lat_min = w.lat_min.min(lat);
            w.lat_max = w.lat_max.max(lat);
        }
    }
    if w.lon_min > w.lon_max {
        return w;
    }
    w.lon_min -= interval;
    w.lon_max += interval;
    w.lat_min = (w.lat_min - interval).max(-90.0);
    w.lat_max = (w.lat_max + interval).min(90.0);
    let shows = |lat: f64| {
        projection
            .forward([center_lon, lat])
            .is_some_and(|p| area.contains(vt.to_page(p)))
    };
    for (pole, south) in [(90.0, false), (-90.0, true)] {
        if shows(pole) {
            if south {
                w.lat_min = -90.0;
            } else {
                w.lat_max = 90.0;
            }
            w.lon_min = center_lon - 180.0;
            w.lon_max = center_lon + 180.0;
        }
    }
    w
}

/// A closed path through rings of page millimeters, in target points.
/// The stroke of the world outline of `frame`, if the frame shows it.
fn world_outline(frame: &FrameRecord) -> Option<Stroke> {
    let line = &frame.world_outline;
    let [r, g, b, a] = line.color;
    line.on
        .then(|| Stroke::solid(vale_render::Color::rgba(r, g, b, a), line.width))
}

fn shape_path(rings: &[Vec<[f64; 2]>], target: FrameTarget) -> BezPath {
    polylines_path(&target_rings(rings, target), true)
}

fn target_rings(rings: &[Vec<[f64; 2]>], target: FrameTarget) -> Vec<Vec<Point>> {
    rings
        .iter()
        .map(|r| {
            let points = r.iter().map(|&[x, y]| target.to_target(Point::new(x, y)));
            points.collect()
        })
        .collect()
}

impl Cache {
    /// Projects the graticule lines of an interval in the part of the
    /// sphere that `area` shows. An interval of 1° or more covers the
    /// whole sphere.
    fn ensure_graticule(
        &mut self,
        step: Option<f64>,
        vt: &ViewTransform,
        area: Rect,
        center_lon: f64,
    ) {
        let Some(step) = step else { return };
        if step >= WORLD_GRATICULE_MIN {
            if !self.graticules.contains_key(&step.to_bits()) {
                let lines = self.project_lines(&graticule(step));
                self.graticules.insert(step.to_bits(), lines);
            }
            return;
        }
        let window = graticule_window(&self.projection, vt, area, center_lon, step);
        if self
            .window_graticule
            .as_ref()
            .is_some_and(|w| w.interval == step && w.window == window)
        {
            return;
        }
        let lines = self.project_lines(&graticule_in(step, window));
        self.window_graticule = Some(WindowGraticule {
            interval: step,
            window,
            lines,
        });
    }

    fn project_lines(&self, lines: &[Vec<LonLat>]) -> Vec<Vec<Point>> {
        lines
            .iter()
            .flat_map(|l| self.projection.project_line(l))
            .collect()
    }

    /// The parallels of each degree from -89° to 89°, in projected meters. Each piece runs from
    /// west to east.
    fn parallels(&self) -> &[Vec<Point>] {
        self.parallels.get_or_init(|| {
            let n = (360.0 / PARALLEL_STEP).round() as usize;
            (-89..=89)
                .flat_map(|lat| {
                    let line: Vec<LonLat> = (0..=n)
                        .map(|i| [-180.0 + i as f64 * PARALLEL_STEP, f64::from(lat)])
                        .collect();
                    self.projection.project_line(&line)
                })
                .collect()
        })
    }

    /// The parallels on the page, for the labels of `classes`. None if no class follows the
    /// parallels. A piece that does not come near `area` is left out.
    fn page_parallels(
        &self,
        vt: &ViewTransform,
        area: Rect,
        classes: &[Vec<vale_style::LabelClass>],
    ) -> Vec<Vec<Point>> {
        let follows = |c: &vale_style::LabelClass| {
            c.graticule || c.placement == vale_style::LabelPlacement::Parallel
        };
        if !classes.iter().flatten().any(follows) {
            return Vec::new();
        }
        let near = area.inflate(area.width() / 4.0, area.height() / 4.0);
        self.parallels()
            .iter()
            .map(|l| l.iter().map(|p| vt.to_page(*p)).collect::<Vec<_>>())
            .filter(|l| {
                let mut b = None;
                l.iter().for_each(|p| extend_bbox(&mut b, *p));
                b.is_some_and(|b: Rect| {
                    b.x0 <= near.x1 && b.x1 >= near.x0 && b.y0 <= near.y1 && b.y1 >= near.y0
                })
            })
            .collect()
    }

    /// The projected graticule lines of an interval that `ensure_graticule` made.
    fn graticule_lines(&self, step: f64) -> Option<&[Vec<Point>]> {
        if step >= WORLD_GRATICULE_MIN {
            self.graticules.get(&step.to_bits()).map(Vec::as_slice)
        } else {
            let w = self.window_graticule.as_ref()?;
            (w.interval == step).then_some(w.lines.as_slice())
        }
    }

    /// The longitude at the center of a view.
    fn center_lon(&self, vt: &ViewTransform) -> f64 {
        self.projection
            .inverse(vt.view.center)
            .map_or(self.spec.lon0, |p| p[0])
    }
}

/// The layers that `draw_map` drew, its symbols, the ground size of one
/// point, and the item of the list at each cut.
struct DrawnMap<'a> {
    layers: Vec<PageLayer<'a>>,
    symbols: Vec<PlacedSymbol>,
    km_per_point: f64,
    cuts: Vec<usize>,
    /// The items of each layer in the list.
    spans: Vec<(LayerId, std::ops::Range<usize>)>,
}

/// The scale of the symbols of a map.
#[derive(Copy, Clone)]
struct SymbolScale {
    /// The nominal scale denominator of the view.
    nominal: f64,
    /// Target points per point.
    unit: f64,
}

/// The flattening tolerance of the label masks, in target points.
const MASK_TOLERANCE: f64 = 0.05;

/// Draws a map in `area`: the background if it has one, the water, the
/// layers, the graticule, and the outline. Each cut `i` marks the place
/// before the layer `ids[i]`, or after the layers for an `i` past the end.
/// At a cut, the list has no clip of its own open.
#[allow(clippy::too_many_arguments)]
fn draw_map<'a>(
    list: &mut DisplayList,
    doc: &'a Document,
    map: Option<MapId>,
    cache: &Cache,
    vt: &ViewTransform,
    area: Rect,
    background: bool,
    water: bool,
    (ids, cuts): (&[LayerId], &[usize]),
    graticule: Option<(&[Vec<Point>], Stroke)>,
    outline: Option<Stroke>,
    scatter: &mut ScatterCache,
    rasters: &'a RasterCache,
    symbol_scale: SymbolScale,
    masks: Option<(&FrameMasks, FrameTarget)>,
    shape: Option<(&BezPath, bool)>,
) -> DrawnMap<'a> {
    let style = &doc.frame.style;

    // 1 and 2: background and water.
    if background {
        list.push(Item::Fill {
            path: area.to_path(0.1),
            color: style.background,
            rule: FillRule::NonZero,
        });
    }
    let outline_path = polylines_path([&map_pts(vt, &cache.outline)], true);
    // The shape of a frame with a frame break clips the water.
    let push_shape = |list: &mut DisplayList| {
        if let Some((path, _)) = shape {
            list.push(Item::PushClip {
                path: path.clone(),
                rule: FillRule::EvenOdd,
            });
        }
    };
    let pop_shape = |list: &mut DisplayList| {
        if shape.is_some() {
            list.push(Item::PopClip);
        }
    };
    if water {
        push_shape(list);
        list.push(Item::Fill {
            path: outline_path.clone(),
            color: style.water,
            rule: FillRule::NonZero,
        });
        pop_shape(list);
    }

    // 3: layers.
    let km_per_point = km_per_point(cache, vt);
    let scale = scale_denominator(km_per_point * 1000.0);
    let page_layers = build_page_layers(
        doc,
        map,
        cache,
        vt,
        area,
        ids,
        scale,
        symbol_scale.nominal,
        rasters,
    );
    let mut sd = SymbolDraw {
        symbols: doc.symbols(),
        scatter,
        projection: &cache.projection,
        vt,
        area,
        scale: symbol_scale.nominal,
        unit: symbol_scale.unit,
        radius: cache.radius_m,
        view: None,
        layer_count: 0,
        placed: Vec::new(),
    };
    let mut cut_items = Vec::new();
    let mut spans = Vec::new();
    let mut cut_at = cuts.iter().peekable();
    for pl in &page_layers {
        let index = ids.iter().position(|id| *id == pl.layer.id);
        while cut_at
            .next_if(|&&c| index.is_some_and(|i| c <= i))
            .is_some()
        {
            cut_items.push(list.items.len());
        }
        sd.layer_count = 0;
        let start = list.items.len();
        // The page mask clips the masked batches of a line or polygon layer.
        // A layer whose page mask is not ready draws none of them. A markers
        // mask clips them with a hole at each marker that the map draws.
        let mask = match (masks, &pl.entry.style.style.mask) {
            _ if pl.kind == GeometryKind::Point => None,
            (_, Some(Mask::Markers { layer, gap })) => {
                let symbols = doc.symbols();
                (page_layers.iter())
                    .find(|p| p.layer.id == *layer && p.kind == GeometryKind::Point)
                    .map(|p| footprints(p, symbols, symbol_scale.unit, f64::from(*gap)))
                    .filter(|rings| !rings.is_empty())
                    .map(|rings| Some((knockout_path(area, &rings), FillRule::EvenOdd)))
            }
            (Some((masks, target)), _) => masks
                .get(&pl.layer.id)
                .map(|m| m.as_ref().map(|m| (m.path(target), FillRule::NonZero))),
            _ => None,
        };
        // The index of the open clip in the list.
        let mut open: Option<usize> = None;
        for batch in batches(pl) {
            match (&mask, batch.masked) {
                (Some(None), true) => continue,
                (Some(Some((path, rule))), true) if open.is_none() => {
                    open = Some(list.items.len());
                    list.push(Item::PushClip {
                        path: path.clone(),
                        rule: *rule,
                    });
                }
                (_, false) => close_clip(list, open.take()),
                _ => {}
            }
            draw_batch(list, pl, &batch, &mut sd);
        }
        close_clip(list, open);
        spans.push((pl.layer.id, start..list.items.len()));
    }
    cut_items.extend(cut_at.map(|_| list.items.len()));
    let symbols = sd.placed;

    // 4: graticule.
    if let Some((lines, stroke)) = graticule {
        let mut path = BezPath::new();
        for l in lines {
            let pts = map_pts(vt, l);
            let mut b = None;
            for p in &pts {
                extend_bbox(&mut b, *p);
            }
            if b.is_some_and(|b| meets(b, area)) {
                add_polyline(&mut path, &pts, false);
            }
        }
        if !path.elements().is_empty() {
            let clipped = shape.is_some_and(|(_, clip)| clip);
            if clipped {
                push_shape(list);
            }
            list.push(Item::Stroke {
                path,
                color: stroke.color,
                width: stroke.width,
                round: false,
            });
            if clipped {
                pop_shape(list);
            }
        }
    }

    // 5: outline.
    if let Some(outline) = outline {
        list.push(Item::Stroke {
            path: outline_path,
            color: outline.color,
            width: outline.width,
            round: false,
        });
    }

    DrawnMap {
        layers: page_layers,
        symbols,
        km_per_point,
        cuts: cut_items,
        spans,
    }
}

/// Puts the items of each layer of `spans` with a clip in `clips` between a push and a pop of
/// that clip, and moves `cuts` to the same items. A cut at the start of a span stays before
/// the push, so that the clip and its items stay in one group.
fn wrap_layers(
    list: &mut DisplayList,
    spans: &[(LayerId, std::ops::Range<usize>)],
    cuts: &mut [usize],
    clips: &HashMap<LayerId, BezPath>,
) {
    let wrapped: Vec<(&BezPath, &std::ops::Range<usize>)> = (spans.iter())
        .filter(|(_, span)| !span.is_empty())
        .filter_map(|(id, span)| Some((clips.get(id)?, span)))
        .collect();
    if wrapped.is_empty() {
        return;
    }
    for cut in cuts.iter_mut() {
        *cut += 2 * wrapped.iter().filter(|(_, span)| span.end <= *cut).count();
    }
    let old = std::mem::take(&mut list.items);
    let mut items = Vec::with_capacity(old.len() + 2 * wrapped.len());
    let mut next = wrapped.iter().peekable();
    for (i, item) in old.into_iter().enumerate() {
        if let Some((path, _)) = next.peek().filter(|(_, span)| span.start == i) {
            items.push(Item::PushClip {
                path: (*path).clone(),
                rule: FillRule::EvenOdd,
            });
        }
        items.push(item);
        if next.peek().is_some_and(|(_, span)| span.end == i + 1) {
            items.push(Item::PopClip);
            next.next();
        }
    }
    list.items = items;
}

impl Pipeline {
    pub fn new() -> Self {
        Pipeline::default()
    }

    /// Projects the features of a layer again at the next compose.
    pub fn forget(&mut self, id: LayerId) {
        for cache in &mut self.caches {
            cache.layers.remove(&id);
        }
        self.scatter.forget(id);
        self.masks.forget(id);
        self.globe.forget(id);
        self.lod.forget(id);
        self.rasters.forget(id);
        self.vtiles.forget(id);
        self.frame_break_layers.remove(&id);
        self.frame_breaks.retain(|_, (key, _)| {
            key.frame_break.layer != Some(id) && key.mask.is_none_or(|m| m.layer() != id)
        });
    }

    /// A pipeline with no kept geometry, that keeps the levels of detail
    /// and the page masks. Each layer compares its levels with its geometry
    /// at the next use. A page mask stays until its new capture arrives.
    pub fn reset(&mut self) {
        let mut lod = std::mem::take(&mut self.lod);
        lod.uncheck();
        let mut rasters = std::mem::take(&mut self.rasters);
        rasters.uncheck();
        let mut vtiles = std::mem::take(&mut self.vtiles);
        vtiles.uncheck();
        *self = Pipeline {
            lod,
            rasters,
            vtiles,
            page_masks: std::mem::take(&mut self.page_masks),
            frame_levels: std::mem::take(&mut self.frame_levels),
            ..Pipeline::default()
        };
    }

    /// The tiles of the vector layers that draw from tiles.
    pub fn vtiles(&self) -> &VectorTiles {
        &self.vtiles
    }

    pub fn vtiles_mut(&mut self) -> &mut VectorTiles {
        &mut self.vtiles
    }

    /// Draws layer `id` from tiles in this frame if it can: a visible line
    /// or polygon layer with more than `VectorTiles::min_points` points, no
    /// mask, and only the paints that tiles draw. True: it does.
    pub fn show_tiles(&mut self, doc: &Document, id: LayerId, pixels_per_point: f32) -> bool {
        let (Some(layer), Some(entry)) = (doc.layer(id), doc.entry(id)) else {
            return false;
        };
        let style = &entry.style.style;
        let lines = (layer.features.iter()).any(|f| !matches!(f.geometry, Geometry::Points(_)));
        if !layer.visible || !lines || style.mask.is_some() {
            return false;
        }
        if self.vtiles.points(layer) <= self.vtiles.min_points {
            return false;
        }
        let radius_km = doc.project.world.radius_km;
        let rasters = self.rasters.for_layer(id);
        let features = &layer.features;
        let paints = || {
            (0..LEVELS as u8)
                .map(|level| {
                    let scale = crate::vector_tiles::level_scale(
                        level,
                        radius_km * 1000.0,
                        pixels_per_point,
                    );
                    let size = entry.style.size_factor(scale);
                    let batches = style_batches(style, scale, size, features.len(), |i| Context {
                        attributes: &features[i].attributes,
                        scale,
                        geometry: features[i].geometry.kind(),
                        shape: Some(&features[i].geometry),
                        radius_km,
                        page: None,
                        rasters: Some(&rasters),
                        index: i,
                    });
                    crate::vector_tiles::tiles_draw(&batches).then_some(
                        crate::vector_tiles::TilePaints {
                            batches,
                            pixels_per_point,
                        },
                    )
                })
                .collect::<Option<Vec<_>>>()
        };
        let world = (pixels_per_point, radius_km * 1000.0);
        self.vtiles.show(layer, &entry.style, world, paints)
    }

    /// The levels of detail of the vector layers.
    pub fn lod(&self) -> &LodCache {
        &self.lod
    }

    pub fn lod_mut(&mut self) -> &mut LodCache {
        &mut self.lod
    }

    /// Takes the levels of detail that are ready. `block`: waits for each
    /// running build. True while a build runs or waits.
    pub fn poll_lod(&mut self, block: bool) -> bool {
        self.lod.poll(block)
    }

    /// The values of the raster layers under the features.
    pub fn rasters(&self) -> &RasterCache {
        &self.rasters
    }

    pub fn rasters_mut(&mut self) -> &mut RasterCache {
        &mut self.rasters
    }

    /// The levels inside the frames that the color keys read.
    pub fn frame_levels(&self) -> &crate::color_key::FrameLevels {
        &self.frame_levels
    }

    pub fn set_frame_levels(&mut self, levels: crate::color_key::FrameLevels) {
        self.frame_levels = levels;
    }

    /// Sets the raster mask of layer `layer` in frame `frame`, from the
    /// view of the frame. `None` removes it.
    pub fn set_page_mask(&mut self, frame: FrameId, layer: LayerId, mask: Option<PageMask>) {
        let area = |key: &FrameBreakKey| {
            layer == FRAME_BREAK_KEY
                || (key.frame_break.layer == Some(layer)
                    && matches!(key.mask, Some(Mask::Raster { .. })))
        };
        if self.frame_breaks.get(&frame).is_some_and(|(k, _)| area(k)) {
            self.frame_breaks.remove(&frame);
        }
        match mask {
            Some(mask) => {
                self.page_masks.insert((frame, layer), Arc::new(mask));
            }
            None => {
                self.page_masks.remove(&(frame, layer));
            }
        }
    }

    /// The raster mask of layer `layer` in frame `frame`.
    pub fn page_mask(&self, frame: FrameId, layer: LayerId) -> Option<&Arc<PageMask>> {
        self.page_masks.get(&(frame, layer))
    }

    /// Removes the raster masks of each layer in each frame.
    pub fn clear_page_masks(&mut self) {
        self.page_masks.clear();
        self.frame_breaks.clear();
    }

    /// The frame break region of `frame`. `None` if the frame break is off, it
    /// has no source, or no part of its area is outside the shape.
    pub fn frame_break(&mut self, doc: &Document, frame: &FrameRecord) -> Option<Arc<Region>> {
        let b = &frame.frame_break;
        if !b.on {
            return None;
        }
        let coast_mm = self.coast_mm(doc, frame);
        let key = FrameBreakKey {
            frame_break: b.clone(),
            shape: frame.shape.clone(),
            center: frame.center,
            scale: frame.scale,
            rotation: frame.rotation,
            spec: doc.projection(frame.map),
            radius_m: doc.project.world.radius_km * 1000.0,
            coast_mm,
            mask: area_mask(doc, frame),
        };
        if let Some((k, region)) = self.frame_breaks.get(&frame.id)
            && *k == key
        {
            return region.clone();
        }
        let region = (self.frame_break_parts(doc, frame))
            .filter(|(parts, _)| !parts.is_empty())
            .map(|(parts, keep)| {
                let shape = target_rings(&frame.shape.rings(), FrameTarget::MM);
                let spacing = frame_break::Spacing {
                    gap_mm: b.gap_mm,
                    coast_mm,
                };
                let rule = frame_break::Rule {
                    whole_features: b.whole_features,
                    whole_parts: b.whole_parts,
                };
                let distance = b.distance_mm;
                frame_break::region_in(&shape, distance, &parts, rule, spacing, keep.as_deref())
            })
            .filter(|r| !r.outside.is_empty())
            .map(Arc::new);
        self.frame_breaks.insert(frame.id, (key, region.clone()));
        region
    }

    /// Half the width of the stroke on the edge of the area of the frame
    /// break of `frame`, in millimeters. For the land, it is the line of the
    /// stop at 0 of the height layer. For a layer, it is the widest stroke of
    /// its style in the map. 0 if the map does not show the layer.
    pub fn coast_mm(&self, doc: &Document, frame: &FrameRecord) -> f64 {
        let b = &frame.frame_break;
        let layer = match b.area {
            FrameBreakArea::Land => crate::mask::frame::land_layer(doc, frame).map(|l| l.id),
            FrameBreakArea::Layer | FrameBreakArea::Features => b.layer,
        };
        let Some(layer) = layer.filter(|l| doc.shown(frame.map, *l)) else {
            return 0.0;
        };
        let style = doc.map_style(frame.map, layer);
        let weight_pt = match b.area {
            FrameBreakArea::Land => {
                let Some(mut record) = (doc.project.layer(layer))
                    .and_then(|l| l.raster())
                    .and_then(|r| doc.project.raster(r))
                    .cloned()
                else {
                    return 0.0;
                };
                if let Some(s) = style.as_ref().and_then(|s| s.raster_symbolizer()) {
                    crate::raster_style::apply_symbolizer(&mut record, s, true);
                }
                let bands = crate::session::bands_of(&record);
                let coast = (bands.stops().iter().enumerate())
                    .find(|(_, s)| s.value == 0.0)
                    .filter(|(i, s)| record.lines && s.line.on && bands.line_color(*i).is_some());
                coast.map_or(0.0, |(_, s)| f64::from(s.line.weight))
            }
            FrameBreakArea::Layer | FrameBreakArea::Features => {
                let Some(style) = style else {
                    return 0.0;
                };
                let widest = (style.style.shown())
                    .flat_map(|r| &r.symbolizers)
                    .filter_map(|s| match s {
                        vale_style::Symbolizer::Stroke(s) => Some(s.width.fallback),
                        _ => None,
                    })
                    .fold(0.0, f64::max);
                widest * style.size_factor(frame.scale)
            }
        };
        weight_pt / PT_PER_MM / 2.0
    }

    /// The layer of the page mask that the frame break region of `frame`
    /// comes from: `FRAME_BREAK_KEY` for the land, or the layer of the area
    /// if a raster mask cuts it. `None`: the region needs no page mask.
    pub fn frame_break_mask(doc: &Document, frame: &FrameRecord) -> Option<LayerId> {
        let b = &frame.frame_break;
        match b.area {
            _ if !b.on => None,
            FrameBreakArea::Land => Some(FRAME_BREAK_KEY),
            FrameBreakArea::Layer | FrameBreakArea::Features => {
                matches!(area_mask(doc, frame), Some(Mask::Raster { .. }))
                    .then_some(b.layer)
                    .flatten()
            }
        }
    }

    /// The polygons of the area of the frame break of `frame`, in page
    /// millimeters, with the mask that keeps a part of them. `None` while
    /// the page mask of the area is not ready.
    fn frame_break_parts(
        &mut self,
        doc: &Document,
        frame: &FrameRecord,
    ) -> Option<(Parts, Option<Arc<PageMask>>)> {
        let b = &frame.frame_break;
        if b.area == FrameBreakArea::Land {
            let mask = self.page_masks.get(&(frame.id, FRAME_BREAK_KEY))?;
            return Some((frame_break::parts(mask.rings()), None));
        }
        let id = b.layer?;
        let spec = doc.projection(frame.map);
        let radius_m = doc.project.world.radius_km * 1000.0;
        let projection = Projection::new(spec, radius_m).ok()?;
        let vt = atlas::frame_transform(&projection, frame, FrameTarget::MM);
        let keep = match area_mask(doc, frame) {
            Some(Mask::Raster { .. }) => Some(self.page_masks.get(&(frame.id, id))?.clone()),
            Some(Mask::Polygons { layer }) => {
                self.project_area_layer(doc, layer, &projection)?;
                let polygons: Parts = (self.frame_break_layers[&layer].polygons)
                    .iter()
                    .map(|(_, rings)| rings.iter().map(|r| map_pts(&vt, r)).collect())
                    .collect();
                Some(Arc::new(PageMask::new(frame_break::union_all(&polygons))))
            }
            _ => None,
        };
        self.project_area_layer(doc, id, &projection)?;
        let polygons = &self.frame_break_layers[&id].polygons;
        let chosen = |uuid: &Uuid| b.area == FrameBreakArea::Layer || b.features.contains(uuid);
        let parts = (polygons.iter())
            .filter(|(uuid, _)| chosen(uuid))
            .map(|(_, rings)| rings.iter().map(|r| map_pts(&vt, r)).collect())
            .collect();
        Some((parts, keep))
    }

    /// Keeps the polygons of layer `id` in the projected meters of
    /// `projection`, for a frame break.
    fn project_area_layer(
        &mut self,
        doc: &Document,
        id: LayerId,
        projection: &Projection,
    ) -> Option<()> {
        let layer = doc.layer(id)?;
        let (spec, radius_m) = (projection.spec(), projection.radius_m());
        let kept = self
            .frame_break_layers
            .get(&id)
            .is_some_and(|l| l.spec == spec && l.radius_m == radius_m);
        if !kept {
            let polygons = (layer.features.iter())
                .flat_map(|f| {
                    let polys = match &f.geometry {
                        Geometry::Polygons(polys) => polys.as_slice(),
                        _ => &[],
                    };
                    (polys.iter()).map(|poly| (f.uuid(), projection.project_polygon(poly)))
                })
                .filter(|(_, rings)| !rings.is_empty())
                .collect();
            let l = FrameBreakLayer {
                spec,
                radius_m,
                polygons,
            };
            self.frame_break_layers.insert(id, l);
        }
        Some(())
    }

    /// The layers of `ids` with a raster mask in the style of the map of
    /// `frame`, with their page masks.
    pub fn frame_masks(&self, doc: &Document, frame: &FrameRecord, ids: &[LayerId]) -> FrameMasks {
        (ids.iter())
            .filter(|id| {
                doc.map_entry(Some(frame.map), **id)
                    .is_some_and(|e| matches!(e.style.style.mask, Some(Mask::Raster { .. })))
            })
            .map(|id| (*id, self.page_masks.get(&(frame.id, *id)).cloned()))
            .collect()
    }

    /// The parts of the features of layer `id` at `detail` inside the mask
    /// of its style, or the polygons that the erase cuts. `None`: the layer
    /// draws whole.
    pub fn masked(
        &mut self,
        doc: &Document,
        id: LayerId,
        detail: Option<&Arc<lod::Detail>>,
    ) -> Option<Arc<MaskedLayer>> {
        let mask = doc.entry(id).and_then(|e| e.style.style.mask);
        // A layer with a mask shows the cut of a stroke at pen up.
        let count = doc.layer(id).map(|l| l.features.len());
        match &self.erase {
            Some((of, erase))
                if *of == id && mask.is_none() && count == Some(erase.features.len()) =>
            {
                Some(erase.clone())
            }
            _ => self.masks.layer(doc, id, mask, detail),
        }
    }

    /// Sets the polygons that a Subtract stroke of the Polygon brush cuts
    /// while the pen is down. `None` when the pen is up.
    pub fn set_erase(&mut self, erase: Option<(LayerId, Arc<MaskedLayer>)>) {
        self.erase = erase;
    }

    /// The polygons that a Subtract stroke of the Polygon brush cuts, and
    /// their layer.
    pub fn erase(&self) -> Option<&(LayerId, Arc<MaskedLayer>)> {
        self.erase.as_ref()
    }

    /// The scatters that the pipeline keeps.
    pub fn scatter_cache(&self) -> &ScatterCache {
        &self.scatter
    }

    pub fn scatter_cache_mut(&mut self) -> &mut ScatterCache {
        &mut self.scatter
    }

    /// The shapes of the vector layers that the globe keeps.
    pub fn globe_shapes(&self) -> &ShapeCache {
        &self.globe
    }

    /// The scatters and the shapes of the globe.
    pub fn globe_caches_mut(&mut self) -> (&mut ScatterCache, &mut ShapeCache) {
        (&mut self.scatter, &mut self.globe)
    }

    /// The number of projections that the pipeline keeps.
    pub fn cache_count(&self) -> usize {
        self.caches.len()
    }

    /// Brings the projection of a map and the projected geometry of the
    /// layers `ids` up to date with the document. The masks are the masks
    /// of the styles of `styled`, and `None` is the globe styles. With
    /// `pixel`, the size of a pixel in radians, an unmasked layer has the
    /// geometry of its level of detail for that pixel.
    fn ensure(
        &mut self,
        doc: &Document,
        map: MapId,
        styled: Option<MapId>,
        ids: &[LayerId],
        pixel: Option<f64>,
    ) -> anyhow::Result<&mut Cache> {
        let spec = doc.projection(map);
        let radius_m = doc.project.world.radius_km * 1000.0;
        let found = self
            .caches
            .iter()
            .position(|c| c.spec == spec && c.radius_m == radius_m);
        match found {
            Some(i) => {
                let cache = self.caches.remove(i);
                self.caches.insert(0, cache);
            }
            None => {
                let projection =
                    Projection::new(spec, radius_m).map_err(|e| anyhow!("projection: {e}"))?;
                let outline = projection.outline();
                let bounds = projection.bounds();
                let cache = Cache {
                    spec,
                    radius_m,
                    projection,
                    outline,
                    bounds,
                    layers: HashMap::new(),
                    graticules: HashMap::new(),
                    window_graticule: None,
                    parallels: OnceLock::new(),
                };
                self.caches.insert(0, cache);
                self.caches.truncate(MAX_CACHES);
            }
        }
        let exists = |id: LayerId| doc.project.layers().iter().any(|l| l.id == id);
        self.scatter.retain(exists);
        self.masks.retain(exists);
        let cache = &mut self.caches[0];
        cache.layers.retain(|id, _| exists(*id));
        for id in ids {
            let entry = doc.map_entry(styled, *id);
            let style = entry.as_ref().map(|e| &e.style.style);
            let mask = style.and_then(|s| s.mask);
            // A paint that does not apply the mask draws the whole geometry.
            let keep_whole = style.is_some_and(|s| {
                (s.shown())
                    .flat_map(|r| &r.symbolizers)
                    .any(|s| !s.cut_by_mask())
            });
            let detail = match (pixel, doc.layer(*id)) {
                (Some(pixel), Some(l)) => match self.lod.level_or_wait(l, pixel) {
                    Ok(detail) => detail,
                    // The map draws the layer when its first level is ready.
                    Err(lod::Wait) => {
                        cache.layers.remove(id);
                        continue;
                    }
                },
                _ => None,
            };
            let masked = self.masks.layer(doc, *id, mask, detail.as_ref());
            let generation = (
                masked.as_ref().map(|m| (m.generation, keep_whole)),
                lod::key(detail.as_ref()),
            );
            let cuts = cache.layers.entry(*id).or_default();
            if let Some(i) = cuts.iter().position(|c| c.0 == generation) {
                let cut = cuts.remove(i);
                cuts.insert(0, cut);
                continue;
            }
            if let Some(layer) = doc.layer(*id) {
                let feats = (layer.features.iter().enumerate())
                    .map(|(i, f)| {
                        let part = masked.as_ref().and_then(|m| m.features.get(i)?.as_ref());
                        match part {
                            Some(part) => project_masked(
                                &cache.projection,
                                part,
                                keep_whole
                                    .then(|| lod::geometry(detail.as_deref(), i, &f.geometry))
                                    .flatten(),
                            ),
                            None => lod::geometry(detail.as_deref(), i, &f.geometry)
                                .and_then(|g| project_feature(&cache.projection, g)),
                        }
                    })
                    .collect();
                let cuts = cache.layers.entry(*id).or_default();
                cuts.insert(0, (generation, feats));
                cuts.truncate(MAX_CUTS);
            }
        }
        Ok(cache)
    }

    pub fn resolve_view(&mut self, doc: &Document, size: (f64, f64)) -> anyhow::Result<View> {
        if let Some(v) = doc.frame.view {
            return Ok(v);
        }
        let cache = self.ensure(doc, doc.first_map(), None, &drawn_layers(doc, None), None)?;
        Ok(View::fit(cache.bounds, size.0, size.1, 24.0))
    }

    pub fn fit_scale(&mut self, doc: &Document, size: (f64, f64)) -> anyhow::Result<f64> {
        let cache = self.ensure(doc, doc.first_map(), None, &drawn_layers(doc, None), None)?;
        Ok(View::fit(cache.bounds, size.0, size.1, 24.0).scale)
    }

    /// The projected bounds of the projection of the first map, in meters.
    pub fn projection_bounds(&mut self, doc: &Document) -> anyhow::Result<Rect> {
        Ok(self.ensure(doc, doc.first_map(), None, &[], None)?.bounds)
    }

    /// The projection of a map.
    pub fn projection(&mut self, doc: &Document, map: MapId) -> anyhow::Result<&Projection> {
        Ok(&self.ensure(doc, map, None, &[], None)?.projection)
    }

    /// The projected position of a place, in meters. `None` when it is not visible.
    pub fn project_lonlat(&mut self, doc: &Document, p: LonLat) -> anyhow::Result<Option<Point>> {
        Ok(self
            .ensure(doc, doc.first_map(), None, &[], None)?
            .projection
            .forward(p))
    }

    pub fn lonlat_to_page(
        &mut self,
        doc: &Document,
        size: (f64, f64),
        p: LonLat,
    ) -> anyhow::Result<Option<Point>> {
        let view = self.resolve_view(doc, size)?;
        let vt = ViewTransform::new(view, size.0, size.1);
        Ok(self
            .ensure(doc, doc.first_map(), None, &[], None)?
            .projection
            .forward(p)
            .map(|q| vt.to_page(q)))
    }

    pub fn page_to_lonlat(
        &mut self,
        doc: &Document,
        size: (f64, f64),
        q: Point,
    ) -> anyhow::Result<Option<LonLat>> {
        let view = self.resolve_view(doc, size)?;
        let vt = ViewTransform::new(view, size.0, size.1);
        Ok(self
            .ensure(doc, doc.first_map(), None, &[], None)?
            .projection
            .inverse(vt.from_page(q)))
    }

    pub fn pick(
        &mut self,
        doc: &Document,
        size: (f64, f64),
        at: Point,
    ) -> anyhow::Result<Option<Selection>> {
        let view = self.resolve_view(doc, size)?;
        let vt = ViewTransform::new(view, size.0, size.1);
        let ids = drawn_layers(doc, None);
        self.ensure(doc, doc.first_map(), None, &ids, None)?;
        let cache = &self.caches[0];
        let scale = scale_denominator(km_per_point(cache, &vt) * 1000.0);
        let layers = build_page_layers(
            doc,
            None,
            cache,
            &vt,
            vt.page_rect(),
            &ids,
            scale,
            scale_denominator(1.0 / view.scale),
            &self.rasters,
        );
        Ok(pick::pick(&layers, at))
    }

    /// The map of the document at the size of a window, with a scale bar.
    pub fn compose(
        &mut self,
        doc: &Document,
        size: (f64, f64),
        fonts: &mut Fonts,
        quality: Quality,
    ) -> anyhow::Result<Composed> {
        let view = self.resolve_view(doc, size)?;
        let vt = ViewTransform::new(view, size.0, size.1);
        let page = vt.page_rect();
        let radius_m = doc.project.world.radius_km * 1000.0;
        let step = graticule_step(doc.frame.graticule, &view, radius_m);
        let ids = drawn_layers(doc, None);
        let cache = self.ensure(doc, doc.first_map(), None, &ids, None)?;
        let center_lon = cache.center_lon(&vt);
        cache.ensure_graticule(step, &vt, page, center_lon);
        let cache = &self.caches[0];
        let graticule = step
            .and_then(|s| cache.graticule_lines(s))
            .map(|lines| (lines, doc.frame.style.graticule));

        // The view scale is the nominal scale: it is the same after a pan.
        let symbol_scale = SymbolScale {
            nominal: scale_denominator(1.0 / view.scale),
            unit: 1.0,
        };
        let mut list = DisplayList::new(size.0, size.1);
        let drawn = draw_map(
            &mut list,
            doc,
            None,
            cache,
            &vt,
            page,
            true,
            true,
            (&ids, &[]),
            graticule,
            Some(doc.frame.style.outline),
            &mut self.scatter,
            &self.rasters,
            symbol_scale,
            None,
            None,
        );

        // 7 to 9: scale bar, labels.
        let (bar_items, bar_rect) =
            furniture::scale_bar(page, drawn.km_per_point, doc.project.world.units, fonts);
        let mut label_summary = LabelSummary::default();
        if doc.frame.labels {
            let classes: Vec<_> = (drawn.layers.iter())
                .map(|pl| doc.label_classes(None, pl.layer.id))
                .collect();
            let (items, summary, _) = labels::place(
                &drawn.layers,
                &classes,
                page,
                fonts,
                quality,
                &[bar_rect],
                &drawn.symbols,
                cache.page_parallels(&vt, page, &classes),
                &[vec![map_pts(&vt, &cache.outline)]],
            );
            list.items.extend(items);
            label_summary = summary;
        }
        list.items.extend(bar_items);
        let decor = list.items.len();

        Ok(Composed {
            list,
            symbols: drawn.symbols,
            view,
            labels: label_summary,
            km_per_point: drawn.km_per_point,
            graticule_step: step,
            decor,
            cuts: drawn.cuts,
        })
    }

    /// A map frame of a page, in a target. The list is the size of the page
    /// in the target. The frame draws the layers that its map shows, inside
    /// its shape, with no background.
    #[allow(clippy::too_many_arguments)]
    pub fn compose_frame(
        &mut self,
        doc: &Document,
        page: &PageRecord,
        frame: &FrameRecord,
        target: FrameTarget,
        fonts: &mut Fonts,
        quality: Quality,
    ) -> anyhow::Result<Composed> {
        let page_box = Rect::from_points(
            target.to_target(Point::ZERO),
            target.to_target(Point::new(page.width_mm, page.height_mm)),
        );
        self.compose_frame_part(
            doc,
            frame,
            target,
            page_box,
            fonts,
            quality,
            FrameDetail::Full,
        )
    }

    /// The size of a pixel in radians at the center of a map frame, for
    /// `detail`. `None`: the full geometry.
    fn frame_pixel(
        &mut self,
        doc: &Document,
        frame: &FrameRecord,
        target: FrameTarget,
        detail: FrameDetail,
    ) -> anyhow::Result<Option<f64>> {
        let FrameDetail::Screen(pixels_per_point) = detail else {
            return Ok(None);
        };
        let cache = self.ensure(doc, frame.map, Some(frame.map), &[], None)?;
        let vt = atlas::frame_transform(&cache.projection, frame, target);
        let center = (cache.projection)
            .inverse(vt.view.center)
            .unwrap_or(frame.center);
        let pixels = vt.view.scale * pixels_per_point;
        Ok(lod::projected_pixel(&cache.projection, center, pixels))
    }

    /// The parallels that the labeler gets for a map frame, in target points.
    pub fn label_parallels(
        &mut self,
        doc: &Document,
        frame: &FrameRecord,
        target: FrameTarget,
    ) -> anyhow::Result<Vec<Vec<Point>>> {
        let ids = drawn_layers(doc, Some(frame.map));
        let cache = self.ensure(doc, frame.map, Some(frame.map), &ids, None)?;
        let vt = atlas::frame_transform(&cache.projection, frame, target);
        let classes: Vec<_> = (ids.iter())
            .map(|id| doc.label_classes(Some(frame.map), *id))
            .collect();
        Ok(cache.page_parallels(&vt, draw_area(frame, target), &classes))
    }

    /// The part of a map frame in `part`, a box in target points. The list
    /// reaches to the bottom-right corner of `part`. The layers and the
    /// labels are only the ones in `part`.
    #[allow(clippy::too_many_arguments)]
    pub fn compose_frame_part(
        &mut self,
        doc: &Document,
        frame: &FrameRecord,
        target: FrameTarget,
        part: Rect,
        fonts: &mut Fonts,
        quality: Quality,
        detail: FrameDetail,
    ) -> anyhow::Result<Composed> {
        self.compose_frame_inner(doc, frame, target, part, fonts, quality, detail, true)
    }

    /// The water of a map frame, inside its shape. The raster layers of the
    /// frame go over it, and `compose_frame_over` goes over them.
    pub fn compose_frame_under(
        &mut self,
        doc: &Document,
        frame: &FrameRecord,
        target: FrameTarget,
        part: Rect,
    ) -> anyhow::Result<DisplayList> {
        let ids = drawn_layers(doc, Some(frame.map));
        let cache = self.ensure(doc, frame.map, Some(frame.map), &ids, None)?;
        let vt = atlas::frame_transform(&cache.projection, frame, target);
        let outline = polylines_path([&map_pts(&vt, &cache.outline)], true);
        let mut list = DisplayList::new(part.x1, part.y1);
        list.push(Item::PushClip {
            path: shape_path(&frame.shape.rings(), target),
            rule: FillRule::EvenOdd,
        });
        list.push(Item::Fill {
            path: outline,
            color: doc.frame.style.water,
            rule: FillRule::NonZero,
        });
        list.push(Item::PopClip);
        Ok(list)
    }

    /// The map of a frame in all of `part`, with no clip to its shape, no
    /// labels, and no decorations. It fills the shape while a gesture moves
    /// the map, until the next compose.
    pub fn compose_frame_spill(
        &mut self,
        doc: &Document,
        frame: &FrameRecord,
        target: FrameTarget,
        part: Rect,
        detail: FrameDetail,
    ) -> anyhow::Result<DisplayList> {
        let ids = drawn_layers(doc, Some(frame.map));
        let masks = self.frame_masks(doc, frame, &ids);
        let pixel = self.frame_pixel(doc, frame, target, detail)?;
        let cache = self.ensure(doc, frame.map, Some(frame.map), &ids, pixel)?;
        let vt = atlas::frame_transform(&cache.projection, frame, target);
        let step = atlas::graticule_interval(&cache.projection, frame);
        cache.ensure_graticule(step, &vt, part, frame.center[0]);
        let cache = &self.caches[0];
        let [r, g, b, a] = frame.graticule.color;
        let stroke = Stroke::solid(vale_render::Color::rgba(r, g, b, a), frame.graticule.width);
        let graticule = step
            .and_then(|s| cache.graticule_lines(s))
            .map(|lines| (lines, stroke));
        let symbol_scale = SymbolScale {
            nominal: frame.scale,
            unit: target.pts_per_mm / PT_PER_MM,
        };
        let mut list = DisplayList::new(part.x1, part.y1);
        draw_map(
            &mut list,
            doc,
            Some(frame.map),
            cache,
            &vt,
            part,
            false,
            true,
            (&ids, &[]),
            graticule,
            world_outline(frame),
            &mut self.scatter,
            &self.rasters,
            symbol_scale,
            Some((&masks, target)),
            None,
        );
        Ok(list)
    }

    /// A list that fills the shape of a map frame, or its frame break region
    /// from `Pipeline::frame_break`. A mask for the raster layers of the frame
    /// comes from it. The list is `size` points big.
    pub fn frame_mask(
        frame: &FrameRecord,
        region: Option<&Region>,
        target: FrameTarget,
        size: (f64, f64),
    ) -> DisplayList {
        let path = match region {
            Some(r) => polylines_path(&mm_rings(&r.region, target), true),
            None => shape_path(&frame.shape.rings(), target),
        };
        let mut list = DisplayList::new(size.0, size.1);
        list.push(Item::PushClip {
            path,
            rule: FillRule::EvenOdd,
        });
        list.push(Item::Fill {
            path: Rect::new(0.0, 0.0, size.0, size.1).to_path(0.1),
            color: PAPER,
            rule: FillRule::NonZero,
        });
        list.push(Item::PopClip);
        list
    }

    /// The part of a map frame over its raster layers: the same as
    /// `compose_frame_part` with no water.
    #[allow(clippy::too_many_arguments)]
    pub fn compose_frame_over(
        &mut self,
        doc: &Document,
        frame: &FrameRecord,
        target: FrameTarget,
        part: Rect,
        fonts: &mut Fonts,
        quality: Quality,
        detail: FrameDetail,
    ) -> anyhow::Result<Composed> {
        self.compose_frame_inner(doc, frame, target, part, fonts, quality, detail, false)
    }

    #[allow(clippy::too_many_arguments)]
    fn compose_frame_inner(
        &mut self,
        doc: &Document,
        frame: &FrameRecord,
        target: FrameTarget,
        part: Rect,
        fonts: &mut Fonts,
        quality: Quality,
        detail: FrameDetail,
        water: bool,
    ) -> anyhow::Result<Composed> {
        let ids = drawn_layers(doc, Some(frame.map));
        // The list with the water has no raster layers.
        let cuts = match water {
            true => Vec::new(),
            false => crate::raster_style::frame_cuts(doc, frame.map),
        };
        let masks = self.frame_masks(doc, frame, &ids);
        let region = self.frame_break(doc, frame);
        let pixel = self.frame_pixel(doc, frame, target, detail)?;
        let cache = self.ensure(doc, frame.map, Some(frame.map), &ids, pixel)?;
        let vt = atlas::frame_transform(&cache.projection, frame, target);
        let full = draw_area(frame, target);
        let area = full.intersect(part);
        let step = atlas::graticule_interval(&cache.projection, frame);
        cache.ensure_graticule(step, &vt, area, frame.center[0]);
        let cache = &self.caches[0];
        let [r, g, b, a] = frame.graticule.color;
        let stroke = Stroke::solid(vale_render::Color::rgba(r, g, b, a), frame.graticule.width);
        let graticule = step
            .and_then(|s| cache.graticule_lines(s))
            .map(|lines| (lines, stroke));

        let shape = shape_path(&frame.shape.rings(), target);
        // The map draws in the frame break region, the shape with a frame break.
        let clip_rings = match &region {
            Some(r) => mm_rings(&r.region, target),
            None => target_rings(&frame.shape.rings(), target),
        };
        let mut list = DisplayList::new(part.x1, part.y1);
        list.push(Item::PushClip {
            path: polylines_path(&clip_rings, true),
            rule: FillRule::EvenOdd,
        });
        // The frame scale is the nominal scale, in each target.
        let symbol_scale = SymbolScale {
            nominal: frame.scale,
            unit: target.pts_per_mm / PT_PER_MM,
        };
        let mut drawn = draw_map(
            &mut list,
            doc,
            Some(frame.map),
            cache,
            &vt,
            area,
            false,
            water,
            (&ids, &cuts),
            graticule,
            world_outline(frame),
            &mut self.scatter,
            &self.rasters,
            symbol_scale,
            Some((&masks, target)),
            region
                .as_ref()
                .map(|_| (&shape, !frame.frame_break.graticule)),
        );
        let edge = if step.is_some() {
            edge_labels::edge_labels(&cache.projection, frame, target, region.as_deref(), fonts)
        } else {
            Vec::new()
        };
        let mut label_summary = LabelSummary::default();
        if doc.frame.labels {
            // The labels come from the whole frame, so that each part of the
            // frame shows the same labels.
            let mut whole = (area != full).then(|| {
                draw_map(
                    &mut DisplayList::new(full.x1, full.y1),
                    doc,
                    Some(frame.map),
                    cache,
                    &vt,
                    full,
                    false,
                    false,
                    (&ids, &[]),
                    None,
                    None,
                    &mut self.scatter,
                    &self.rasters,
                    symbol_scale,
                    Some((&masks, target)),
                    None,
                )
            });
            let labeled = whole.as_mut().unwrap_or(&mut drawn);
            labels::clip_to_masks(&mut labeled.layers, &masks, target);
            let classes: Vec<_> = (labeled.layers.iter())
                .map(|pl| doc.label_classes(Some(frame.map), pl.layer.id))
                .collect();
            let obstacles: Vec<Rect> = (edge.iter())
                .filter(|l| !l.outside)
                .map(|l| edge_labels::quad_bounds(&l.quad))
                .collect();
            let (items, summary, label_masks) = labels::place(
                &labeled.layers,
                &classes,
                full,
                fonts,
                quality,
                &obstacles,
                &labeled.symbols,
                cache.page_parallels(&vt, full, &classes),
                &[vec![map_pts(&vt, &cache.outline)], clip_rings],
            );
            if !label_masks.is_empty() {
                // The outer edge of the clips holds all that the frame draws.
                let outer = full
                    .union(Rect::new(0.0, 0.0, list.width, list.height))
                    .inflate(1.0, 1.0);
                let clips = labels::mask_clips(&label_masks, outer, MASK_TOLERANCE);
                wrap_layers(&mut list, &drawn.spans, &mut drawn.cuts, &clips);
            }
            list.items.extend(items);
            label_summary = summary;
        }
        list.push(Item::PopClip);
        let decor = list.items.len();
        list.push(Item::PushClip {
            path: shape.clone(),
            rule: FillRule::EvenOdd,
        });
        list.items.extend(edge_labels::items(&edge, false));
        list.push(Item::PopClip);
        if frame.neatline.on {
            // The land of the frame break draws over the neatline.
            let cover = region.as_ref().map(|r| {
                let reach = (full.union(Rect::new(0.0, 0.0, list.width, list.height)))
                    .inflate(frame.neatline.width + 1.0, frame.neatline.width + 1.0);
                let mut path = reach.to_path(0.1);
                path.extend(polylines_path(&mm_rings(&r.cover, target), true));
                path
            });
            if let Some(path) = &cover {
                list.push(Item::PushClip {
                    path: path.clone(),
                    rule: FillRule::EvenOdd,
                });
            }
            let [r, g, b, a] = frame.neatline.color;
            list.push(Item::Stroke {
                path: shape.clone(),
                color: vale_render::Color::rgba(r, g, b, a),
                width: frame.neatline.width,
                round: false,
            });
            if cover.is_some() {
                list.push(Item::PopClip);
            }
        }
        let border =
            frame_border::items(&cache.projection, frame, target, region.as_deref(), fonts);
        list.items.extend(border);
        list.items.extend(edge_labels::items(&edge, true));

        Ok(Composed {
            list,
            symbols: drawn.symbols,
            view: vt.view,
            labels: label_summary,
            km_per_point: drawn.km_per_point,
            graticule_step: step,
            decor,
            cuts: drawn.cuts,
        })
    }

    /// A whole page in points: the paper, each frame from the bottom frame to
    /// the top frame, and then the furniture.
    pub fn compose_page(
        &mut self,
        doc: &Document,
        page: &PageRecord,
        fonts: &mut Fonts,
        quality: Quality,
    ) -> anyhow::Result<DisplayList> {
        let target = FrameTarget {
            origin: Point::ZERO,
            pts_per_mm: PT_PER_MM,
        };
        let size = target.to_target(Point::new(page.width_mm, page.height_mm));
        let mut list = DisplayList::new(size.x, size.y);
        list.push(Item::Fill {
            path: Rect::new(0.0, 0.0, size.x, size.y).to_path(0.1),
            color: paper_color(page),
            rule: FillRule::NonZero,
        });
        for frame in &page.frames {
            let composed = self.compose_frame(doc, page, frame, target, fonts, quality)?;
            list.items.extend(composed.list.items);
        }
        for rec in &page.furniture {
            let items = furniture::items(self, doc, rec, target, fonts, furniture::Purpose::Export);
            list.items.extend(items);
        }
        Ok(list)
    }
}

/// The scale denominator that the rules of the layers of a frame see: the
/// scale at the center of the frame.
pub(crate) fn frame_rule_scale(projection: &Projection, frame: &FrameRecord) -> f64 {
    let target = FrameTarget {
        origin: Point::ZERO,
        pts_per_mm: PT_PER_MM,
    };
    let vt = atlas::frame_transform(projection, frame, target);
    let p = projection.inverse(vt.view.center).unwrap_or(frame.center);
    let local = projection.local_scale(p).unwrap_or(1.0);
    scale_denominator(1.0 / (vt.view.scale * local))
}

/// The items of a legend swatch of a rule in `rect`, in target points: a
/// rectangle for a polygon layer, a zigzag for a line layer, and a point at
/// the middle for a point layer. An expression draws its fallback. A brush
/// stroke draws as a solid stroke, and a scatter fill draws one symbol.
#[allow(clippy::too_many_arguments)]
pub(crate) fn swatch(
    doc: &Document,
    entry: &LayerEntry,
    layer: &Layer,
    kind: GeometryKind,
    rule: &vale_style::Rule,
    rect: Rect,
    unit: f64,
    projection: &Projection,
) -> Vec<Item> {
    let c = rect.center();
    let ring = vec![
        Point::new(rect.x0, rect.y0),
        Point::new(rect.x1, rect.y0),
        Point::new(rect.x1, rect.y1),
        Point::new(rect.x0, rect.y1),
        Point::new(rect.x0, rect.y0),
    ];
    let zigzag = (0..=3)
        .map(|i| {
            let y = if i % 2 == 0 { rect.y1 } else { rect.y0 };
            Point::new(rect.x0 + rect.width() * f64::from(i) / 3.0, y)
        })
        .collect();
    let feature = PageFeature {
        index: usize::MAX,
        points: vec![c],
        lines: match kind {
            GeometryKind::Polygon => vec![ring.clone()],
            GeometryKind::Line => vec![zigzag],
            GeometryKind::Point => vec![],
        },
        rings: vec![ring],
        whole: None,
        bbox: rect,
        flow: None,
    };
    let pl = PageLayer {
        entry: Cow::Borrowed(entry),
        layer,
        kind,
        features: vec![feature],
        scale: 0.0,
        size: 1.0,
        radius_km: doc.project.world.radius_km,
        rasters: None,
        largest_flow: None,
    };
    let vt = ViewTransform::new(
        View {
            center: Point::ZERO,
            scale: 1.0,
            rotation: 0.0,
        },
        rect.width(),
        rect.height(),
    );
    let mut scatter = ScatterCache::default();
    let mut sd = SymbolDraw {
        symbols: doc.symbols(),
        scatter: &mut scatter,
        projection,
        vt: &vt,
        area: rect,
        scale: 0.0,
        unit,
        radius: 1.0,
        view: None,
        layer_count: 0,
        placed: Vec::new(),
    };
    let mut list = DisplayList::new(rect.x1, rect.y1);
    for (k, symbolizer) in rule.symbolizers.iter().enumerate() {
        let paint = match symbolizer.fallback() {
            Some(Paint::Stroke(s)) if s.kind == StrokeKind::Brush => Paint::Stroke(Stroke {
                kind: StrokeKind::Solid,
                ..s
            }),
            Some(Paint::Scatter {
                symbol, size, tint, ..
            }) if kind == GeometryKind::Polygon => {
                let size = (size * unit).min(rect.height());
                let a = symbol_affine(c, size, 0.0);
                sd.push(&mut list, &symbol, vec![(0, a, None)], layer.id, tint);
                continue;
            }
            Some(paint) => paint,
            None => continue,
        };
        let batch = Batch {
            order: (0, k),
            paint,
            features: vec![0],
            masked: false,
        };
        draw_batch(&mut list, &pl, &batch, &mut sd);
    }
    list.items
}

/// The box that the map of a frame draws in, in target points: the box of
/// the shape, grown by the frame break distance when the frame break is on.
pub(crate) fn draw_area(frame: &FrameRecord, target: FrameTarget) -> Rect {
    let area = frame_area(frame, target);
    match frame.frame_break.on {
        true => {
            let d = frame.frame_break.distance_mm * target.pts_per_mm;
            area.inflate(d, d)
        }
        false => area,
    }
}

/// Rings in page millimeters as rings in target points.
fn mm_rings(rings: &[Vec<Point>], target: FrameTarget) -> Vec<Vec<Point>> {
    (rings.iter())
        .map(|r| r.iter().map(|p| target.to_target(*p)).collect())
        .collect()
}

/// The box of the shape of a frame, in target points.
pub(crate) fn frame_area(frame: &FrameRecord, target: FrameTarget) -> Rect {
    let b = atlas::shape_bbox(&frame.shape);
    Rect::from_points(
        target.to_target(Point::new(b.x0, b.y0)),
        target.to_target(Point::new(b.x1, b.y1)),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_label_mask_wraps_its_layer_and_keeps_the_cuts_at_the_same_items() {
        let fill = |c: u8| Item::Fill {
            path: Rect::new(0.0, 0.0, 1.0, 1.0).to_path(0.1),
            color: vale_render::Color::rgb(c, 0, 0),
            rule: FillRule::NonZero,
        };
        let clip = Rect::new(0.0, 0.0, 9.0, 9.0).to_path(0.1);
        let mut list = DisplayList::new(10.0, 10.0);
        list.items = vec![fill(0), fill(1), fill(2), fill(3), fill(4), fill(5)];
        let (a, b, c) = (LayerId(1), LayerId(2), LayerId(3));
        let spans = vec![(a, 0..2), (b, 2..4), (c, 4..6)];
        // A raster layer goes before b, and another after c.
        let mut cuts = vec![2, 6];
        let clips = HashMap::from([(a, clip.clone()), (c, clip.clone())]);
        wrap_layers(&mut list, &spans, &mut cuts, &clips);
        let push = || Item::PushClip {
            path: clip.clone(),
            rule: FillRule::EvenOdd,
        };
        assert_eq!(
            list.items,
            vec![
                push(),
                fill(0),
                fill(1),
                Item::PopClip,
                fill(2),
                fill(3),
                push(),
                fill(4),
                fill(5),
                Item::PopClip,
            ]
        );
        assert_eq!(cuts, vec![4, 10]);
    }
    use vale_style::expr::Property;
    use vale_style::{Color, Rule, StrokeSymbolizer, Symbolizer};

    fn fill(c: u8, apply_mask: bool) -> Symbolizer {
        Symbolizer::Fill {
            color: Property::constant(Color::rgb(c, 0, 0)),
            apply_mask,
        }
    }

    fn stroke(c: u8, apply_mask: bool) -> Symbolizer {
        let mut s = StrokeSymbolizer::constant(Stroke::solid(Color::rgb(0, c, 0), 1.0));
        s.apply_mask = apply_mask;
        Symbolizer::Stroke(s)
    }

    fn style(symbolizers: Vec<Symbolizer>, filter: &str) -> vale_style::Style {
        let mut rule = Rule::new("Default", symbolizers);
        rule.filter = vale_style::expr::Filter::new(filter);
        vale_style::Style {
            mask: Some(Mask::Polygons { layer: LayerId(1) }),
            rules: vec![rule],
        }
    }

    /// The order and the mask flag of the batches of one feature.
    fn order(style: &vale_style::Style) -> Vec<(usize, bool)> {
        let none = BTreeMap::new();
        let batches = style_batches(style, 1.0, 1.0, 1, |i| Context {
            attributes: &none,
            scale: 1.0,
            geometry: GeometryKind::Polygon,
            shape: None,
            radius_km: 1.0,
            page: None,
            rasters: None,
            index: i,
        });
        batches.iter().map(|b| (b.order.1, b.masked)).collect()
    }

    #[test]
    fn the_masked_batches_draw_as_one_group_at_the_first_masked_batch() {
        let symbolizers = vec![
            stroke(1, false),
            fill(2, true),
            stroke(3, false),
            fill(4, true),
            stroke(5, false),
        ];
        let want = vec![(0, false), (1, true), (3, true), (2, false), (4, false)];
        // The constant path and the path of each feature.
        for filter in ["", "1 = 1"] {
            assert_eq!(
                order(&style(symbolizers.clone(), filter)),
                want,
                "{filter:?}"
            );
        }
    }

    #[test]
    fn a_style_with_no_mask_has_no_masked_batch() {
        for filter in ["", "1 = 1"] {
            let mut style = style(
                vec![stroke(1, false), fill(2, true), stroke(3, true)],
                filter,
            );
            style.mask = None;
            assert_eq!(order(&style), vec![(0, false), (1, false), (2, false)]);
        }
    }
}
