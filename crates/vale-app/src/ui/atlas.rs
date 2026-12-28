//! The canvas of the Atlas workspace: the open page and its map frames.
//! The iPad layout and the desktop layout use the same canvas.

use std::collections::HashMap;
use std::hash::{DefaultHasher, Hash, Hasher};

use eframe::egui::{self, Color32, Pos2, Rect, TextureFilter, pos2, vec2};
use kurbo::{Point, Vec2};
use vale_sphere::{Projection, ProjectionKind, ProjectionSpec};
use vale_store::{
    Border, BorderStyle, CoordFormat, EdgeLabels, FrameBreak, FrameBreakArea, FrameId, FrameRecord,
    FrameShape, Furniture, FurnitureId, FurnitureRecord, FurnitureText, GeometryKind, Graticule,
    LayerId, LegendItem, MapId, MapStyleId, Neatline, NorthArrowItem, PageId, PageRecord,
    PageUnits, Rgb, Rgba, ScaleBarItem, TextItem,
};

use std::sync::Arc;

use vale_store::RasterId;

use super::AppState;
use super::frame_tiles::{FrameLists, FramePaint, Layer, Screen, Shown, Spill, Tiles};
use super::map_texture::{self, MapTexture};
use super::pad::list::ListState;
use crate::atlas::{self as math, FrameTarget, Handle, PT_PER_MM, PagePreset, Vertex};
use crate::distortion::ScaleError;
use crate::document::Document;
use crate::frame_break::Region as FrameBreakRegion;
use crate::globe::Canvas;
use crate::globe::flat::FlatMesh;
use crate::globe::gpu::Mask;
use crate::globe::nav::Nav;
use crate::globe::select::Pointer;
use crate::globe::{FrameDraw, FrameItem, FramePlace, RasterLook, RasterMask};
use crate::mask::frame::frame_raster_masks;
use crate::page_snap;
use crate::pipeline::{FrameDetail, Pipeline, Quality};
use crate::region::{Region, RegionKind, fit, suggest};
use crate::view::ViewTransform;
use vale_style::{LabelFallback, LabelPosition};

pub mod clip;
pub mod features;
pub mod measure;
mod shown;

/// The side of the square that takes the touch of a handle.
pub const HANDLE_TARGET: f32 = 44.0;
/// The radius of the circle of a handle.
const HANDLE_RADIUS: f32 = 6.0;
/// A wheel zoom is part of one gesture until the wheel rests this long, in
/// seconds.
const WHEEL_REST: f64 = 0.25;
/// Two taps less than this time apart are a double tap, in seconds.
const DOUBLE_TAP: f64 = 0.4;
/// The color of the paper of a page.
fn paper(page: &PageRecord) -> Color32 {
    let [r, g, b] = page.paper;
    Color32::from_rgb(r, g, b)
}
/// The color of the snap guides.
const GUIDE: Color32 = Color32::from_rgb(240, 70, 160);
/// The smallest and the largest side of a page, in millimeters.
const PAGE_SIDE: (f64, f64) = (10.0, 2000.0);
/// The smallest and the largest zoom of the page, relative to the page
/// that fits the screen.
pub const PAGE_ZOOM: (f64, f64) = (0.25, 40.0);
/// The part of the page that stays on the screen, in points.
const PAGE_KEEP: f32 = 48.0;

/// The thing that the panel of the Atlas workspace shows.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum AtlasSelection {
    #[default]
    None,
    Page,
    Frame(FrameId),
    /// An item of furniture.
    Item(FurnitureId),
}

/// The kind of a new item of furniture.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ItemKind {
    Text,
    Legend,
    ScaleBar,
    NorthArrow,
    ColorKey,
}

impl ItemKind {
    pub const ALL: [ItemKind; 5] = [
        ItemKind::Text,
        ItemKind::Legend,
        ItemKind::ColorKey,
        ItemKind::ScaleBar,
        ItemKind::NorthArrow,
    ];

    pub fn of(item: &Furniture) -> ItemKind {
        match item {
            Furniture::Text(_) => ItemKind::Text,
            Furniture::Legend(_) => ItemKind::Legend,
            Furniture::ScaleBar(_) => ItemKind::ScaleBar,
            Furniture::NorthArrow(_) => ItemKind::NorthArrow,
            Furniture::ColorKey(_) => ItemKind::ColorKey,
        }
    }

    /// The name of the kind in the list of the Furniture cell and in the
    /// title of its panel.
    pub fn name(self) -> &'static str {
        match self {
            ItemKind::Text => "Text",
            ItemKind::Legend => "Legend",
            ItemKind::ScaleBar => "Scale bar",
            ItemKind::NorthArrow => "North arrow",
            ItemKind::ColorKey => "Color key",
        }
    }

    /// The width and the height of a new item, in millimeters.
    pub fn size(self) -> (f64, f64) {
        match self {
            ItemKind::Text => (80.0, 15.0),
            ItemKind::Legend => (50.0, 40.0),
            ItemKind::ScaleBar => (60.0, 12.0),
            ItemKind::NorthArrow => (12.0, 18.0),
            ItemKind::ColorKey => (90.0, 32.0),
        }
    }
}

/// A part of an item of furniture with its own text style.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum TextPart {
    /// The text of a text item.
    Text,
    /// The title of a legend.
    Title,
    /// The entries of a legend.
    Entries,
    /// The numbers of a scale bar.
    Numbers,
    /// The unit labels of a scale bar.
    Units,
    /// The letter N of a north arrow.
    Letter,
    /// The values, the unit, and the text of a list of a color key.
    Values,
    /// The values of a color key in its second unit.
    SecondUnit,
    /// The band names inside the boxes of a color key.
    BoxNames,
}

impl TextPart {
    pub const ALL: [TextPart; 9] = [
        TextPart::Text,
        TextPart::Title,
        TextPart::Entries,
        TextPart::Numbers,
        TextPart::Units,
        TextPart::Letter,
        TextPart::Values,
        TextPart::SecondUnit,
        TextPart::BoxNames,
    ];

    /// The style of the part in an item, if the item has the part.
    pub fn of(self, item: &Furniture) -> Option<&FurnitureText> {
        match (self, item) {
            (TextPart::Text, Furniture::Text(i)) => Some(&i.style),
            (TextPart::Title, Furniture::Legend(i)) => Some(&i.title_style),
            (TextPart::Entries, Furniture::Legend(i)) => Some(&i.entry_style),
            (TextPart::Title, Furniture::ColorKey(i)) => Some(&i.title_style),
            (TextPart::Values, Furniture::ColorKey(i)) => Some(&i.value_style),
            (TextPart::SecondUnit, Furniture::ColorKey(i)) => Some(&i.second_unit_style),
            (TextPart::BoxNames, Furniture::ColorKey(i)) => Some(&i.box_text_style),
            (TextPart::Numbers, Furniture::ScaleBar(i)) => Some(&i.number_style),
            (TextPart::Units, Furniture::ScaleBar(i)) => Some(&i.unit_style),
            (TextPart::Letter, Furniture::NorthArrow(i)) => Some(&i.letter_style),
            _ => None,
        }
    }

    pub fn of_mut(self, item: &mut Furniture) -> Option<&mut FurnitureText> {
        match (self, item) {
            (TextPart::Text, Furniture::Text(i)) => Some(&mut i.style),
            (TextPart::Title, Furniture::Legend(i)) => Some(&mut i.title_style),
            (TextPart::Entries, Furniture::Legend(i)) => Some(&mut i.entry_style),
            (TextPart::Title, Furniture::ColorKey(i)) => Some(&mut i.title_style),
            (TextPart::Values, Furniture::ColorKey(i)) => Some(&mut i.value_style),
            (TextPart::SecondUnit, Furniture::ColorKey(i)) => Some(&mut i.second_unit_style),
            (TextPart::BoxNames, Furniture::ColorKey(i)) => Some(&mut i.box_text_style),
            (TextPart::Numbers, Furniture::ScaleBar(i)) => Some(&mut i.number_style),
            (TextPart::Units, Furniture::ScaleBar(i)) => Some(&mut i.unit_style),
            (TextPart::Letter, Furniture::NorthArrow(i)) => Some(&mut i.letter_style),
            _ => None,
        }
    }

    /// The page of the panel that holds the Text section of the part.
    /// `None`: the top of the panel.
    pub fn page(self) -> Option<ItemPage> {
        match self {
            TextPart::Text | TextPart::Letter => None,
            TextPart::Title
            | TextPart::Entries
            | TextPart::Values
            | TextPart::SecondUnit
            | TextPart::BoxNames => Some(ItemPage::Text(self)),
            TextPart::Numbers => Some(ItemPage::Bar(BarPage::Numbers)),
            TextPart::Units => Some(ItemPage::Bar(BarPage::Units)),
        }
    }
}

/// A page of the panel of a scale bar.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BarPage {
    /// The gallery of the kinds of scale bar.
    Style,
    Units,
    Divisions,
    Bar,
    Marks,
    Numbers,
}

impl BarPage {
    pub const ALL: [BarPage; 6] = [
        BarPage::Style,
        BarPage::Units,
        BarPage::Divisions,
        BarPage::Bar,
        BarPage::Marks,
        BarPage::Numbers,
    ];

    /// The row that opens the page, and the title of the page.
    pub fn name(self) -> &'static str {
        match self {
            BarPage::Style => "Style",
            BarPage::Units => "Units",
            BarPage::Divisions => "Divisions",
            BarPage::Bar => "Bar",
            BarPage::Marks => "Marks",
            BarPage::Numbers => "Numbers",
        }
    }
}

/// A list of choices of a scale bar, on its own page.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum BarPick {
    Unit,
    SecondUnit,
    UnitLabel,
    UnitPosition,
    Fit,
    MarkFrequency,
    NumberFrequency,
    Decimals,
}

impl BarPick {
    /// The row that opens the page, and the title of the page.
    pub fn name(self) -> &'static str {
        match self {
            BarPick::Unit => "Unit",
            BarPick::SecondUnit => "Second unit",
            BarPick::UnitLabel => "Unit label",
            BarPick::UnitPosition => "Label position",
            BarPick::Fit => "Fit",
            BarPick::MarkFrequency | BarPick::NumberFrequency => "Frequency",
            BarPick::Decimals => "Decimals",
        }
    }

    /// The page that holds the row of the choice.
    pub fn parent(self) -> BarPage {
        match self {
            BarPick::Unit | BarPick::SecondUnit | BarPick::UnitLabel | BarPick::UnitPosition => {
                BarPage::Units
            }
            BarPick::Fit => BarPage::Divisions,
            BarPick::MarkFrequency => BarPage::Marks,
            BarPick::NumberFrequency | BarPick::Decimals => BarPage::Numbers,
        }
    }
}

/// A page under the Grid labels page.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum GridPage {
    Faces,
    Cases,
}

/// A setting of a frame that has a page of its own under the Frame tab: the
/// rotation, or a line feature.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FrameFeature {
    Rotation,
    Graticule,
    Neatline,
    WorldOutline,
    Border,
    ReferenceGrid,
}

/// A page of the frame break of a frame, under the Frame tab.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FrameBreakPage {
    /// The settings of the frame break.
    Main,
    /// The polygon layers, to choose the layer of the area.
    Layer,
}

/// A page of the panel of an item of furniture.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ItemPage {
    /// The frames of the page, to link the item to.
    Frame,
    /// The faces of the font of a text part.
    Face(TextPart),
    /// The cases of a text part.
    Case(TextPart),
    /// The text of a part of a legend: the title or the entries.
    Text(TextPart),
    /// The name of an entry of a legend, by its key.
    Entry(LayerId, String),
    Bar(BarPage),
    Pick(BarPick),
    /// The first fill of a scale bar (`false`) or the second fill (`true`).
    Fill(bool),
    /// The raster layers that a color key can show.
    KeyLayer,
    /// The second unit of a color key.
    KeyUnit,
    /// The name of a band of a color key, by its key.
    Band(String),
    /// The lines around the boxes of a color key.
    KeyBorder,
}

impl ItemPage {
    /// The page that the Back button goes to. `None`: the top of the panel.
    pub fn parent(&self) -> Option<ItemPage> {
        match self {
            ItemPage::Frame
            | ItemPage::Text(_)
            | ItemPage::Bar(_)
            | ItemPage::KeyLayer
            | ItemPage::KeyUnit
            | ItemPage::KeyBorder => None,
            ItemPage::Face(part) | ItemPage::Case(part) => part.page(),
            ItemPage::Entry(..) | ItemPage::Band(_) => Some(ItemPage::Text(TextPart::Entries)),
            ItemPage::Pick(pick) => Some(ItemPage::Bar(pick.parent())),
            ItemPage::Fill(_) => Some(ItemPage::Bar(BarPage::Bar)),
        }
    }
}

/// The tool of a pen, a finger, and the mouse on the page.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum AtlasTool {
    /// A drag pans the page, and a tap selects nothing.
    #[default]
    Pan,
    /// A tap selects a frame or an item, and a drag moves it or a handle.
    Frame,
    /// A tap selects a frame or an item, and a drag moves it or a handle.
    /// In an entered frame, a tap selects the feature under it, and a pen
    /// or the mouse selects the features in a box.
    Select,
    /// A tap on a frame shows its vertices. A tap and a box select vertices,
    /// a drag of a handle moves them, and a tap on an edge adds a vertex.
    Vertex,
    /// A drag moves the map in a frame.
    Move,
    /// A tap in a frame adds a point to the path of the Measure tool, and a
    /// drag moves the page.
    Measure,
    /// A tap on the page puts an item of this kind at its default size,
    /// with its top-left corner at the tap. A drag on the page puts it in
    /// the rectangle of the drag.
    Furniture(ItemKind),
}

/// A tab of the panel of a frame.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum FrameTab {
    #[default]
    Frame,
    Projection,
    Layers,
    Labels,
}

/// A page of the panel of a label class.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClassPage {
    /// The layers that the class can label.
    Layer,
    /// The placements of the feature type of the layer.
    Placement,
    /// The orientations of a line class.
    Orientation,
    /// The positions along the line of a line class.
    LinePosition,
    /// The faces of the font family of the class.
    Style,
    /// The cases of the text.
    Case,
    /// The ranked positions of a point class.
    Positions,
    /// The numeric fields that can give the angle of a point label.
    AngleField,
    /// The choices for a point label that is nearer to another point.
    Ambiguous,
    /// The ranked zones inside and outside the polygons of a polygon class.
    Zones,
    /// The start and the style of the leader line of a label outside its polygon.
    LeaderLine,
    /// The ranked fallbacks of a label that does not fit, and their numbers.
    Fallbacks,
    /// The words and the short forms of the fallback "Abbreviation".
    Abbreviations,
    /// The layers that the labels of the class cut.
    MaskedLayers,
}

/// A segment of the panel of a label class.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum ClassSegment {
    /// The text, the filter, and the font.
    #[default]
    Text,
    /// Where the labels go on their features.
    Placement,
    /// How the labels keep apart.
    Conflicts,
}

/// A color of a label class that a picker page edits.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash)]
pub enum ClassColor {
    Text,
    Halo,
    /// The leader line of a label outside its polygon.
    LeaderLine,
    LeaderHalo,
    EdgeText,
    EdgeHalo,
    /// The text of a part of an item of furniture.
    ItemText(TextPart),
    /// The halo of a part of an item of furniture.
    ItemHalo(TextPart),
    /// The first fill of a scale bar.
    Fill1,
    Fill2,
    /// The outline of a scale bar.
    Outline,
    /// The arrow of a north arrow.
    Arrow,
    /// The background of the hatch of the first or the second fill of a
    /// scale bar.
    Background(bool),
    /// The paper of a page.
    Paper,
    /// The lines of the layout grid.
    LayoutGrid,
    /// The first or the second color of the border of a frame.
    Border(bool),
    /// The stroke of the border of a frame.
    BorderStroke,
    /// The lines around the boxes of a color key.
    KeyBorder,
    /// The text of the reference grid of a frame.
    GridText,
    /// The halo of the reference grid of a frame.
    GridHalo,
}

/// The pan and the zoom of the page on the screen.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PageView {
    /// The zoom, relative to the page that fits the screen.
    pub zoom: f64,
    /// The middle of the page from the middle of the page that fits, in
    /// points.
    pub offset: egui::Vec2,
}

impl Default for PageView {
    fn default() -> PageView {
        PageView {
            zoom: 1.0,
            offset: egui::Vec2::ZERO,
        }
    }
}

/// The place of the page on the screen.
#[derive(Copy, Clone, Debug, PartialEq)]
pub struct PagePlace {
    pub rect: Rect,
    pub pts_per_mm: f64,
}

impl PagePlace {
    /// The page at its true proportions, as large as fits in `free`, in the
    /// middle of it.
    pub fn fit(page: &PageRecord, free: Rect) -> PagePlace {
        let (w, h) = (page.width_mm.max(1.0), page.height_mm.max(1.0));
        let scale = (f64::from(free.width()) / w)
            .min(f64::from(free.height()) / h)
            .max(1e-3);
        let size = vec2((w * scale) as f32, (h * scale) as f32);
        PagePlace {
            rect: Rect::from_center_size(free.center(), size),
            pts_per_mm: scale,
        }
    }

    /// The fitted page with a pan and a zoom.
    pub fn viewed(&self, view: PageView) -> PagePlace {
        if view == PageView::default() {
            return *self;
        }
        let size = self.rect.size() * view.zoom as f32;
        PagePlace {
            rect: Rect::from_center_size(self.rect.center() + view.offset, size),
            pts_per_mm: self.pts_per_mm * view.zoom,
        }
    }

    /// The place moved so that the top-left corner of the page is on a
    /// whole pixel, with `pixels_per_point` pixels in one point of the
    /// screen. The tiles of the frames then land on whole pixels.
    pub fn snapped(self, pixels_per_point: f32) -> PagePlace {
        let min = (self.rect.min.to_vec2() * pixels_per_point).round() / pixels_per_point;
        PagePlace {
            rect: Rect::from_min_size(min.to_pos2(), self.rect.size()),
            ..self
        }
    }

    /// Pixels of the screen in one point of the page, with
    /// `pixels_per_point` pixels in one point of the screen.
    pub fn pixels_per_page_point(&self, pixels_per_point: f32) -> f32 {
        (self.pts_per_mm / PT_PER_MM) as f32 * pixels_per_point
    }

    pub fn target(&self) -> FrameTarget {
        FrameTarget {
            origin: Point::new(f64::from(self.rect.min.x), f64::from(self.rect.min.y)),
            pts_per_mm: self.pts_per_mm,
        }
    }

    /// A screen position to page millimeters.
    pub fn to_mm(&self, p: Pos2) -> Point {
        self.target()
            .from_target(Point::new(f64::from(p.x), f64::from(p.y)))
    }

    /// Page millimeters to a screen position.
    pub fn to_screen(&self, p: Point) -> Pos2 {
        let q = self.target().to_target(p);
        pos2(q.x as f32, q.y as f32)
    }

    /// A box in page millimeters to the screen.
    pub fn rect_to_screen(&self, r: kurbo::Rect) -> Rect {
        Rect::from_min_max(
            self.to_screen(Point::new(r.x0, r.y0)),
            self.to_screen(Point::new(r.x1, r.y1)),
        )
    }
}

/// What a drag on the page changes.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Drag {
    /// A handle of a frame, with the distance from the pointer to the handle
    /// in millimeters.
    Handle(FrameId, Handle, Vec2),
    /// The whole frame, with the distance from the pointer to the top-left
    /// corner of its box in millimeters.
    Body(FrameId, Vec2),
    /// The map in the frame.
    Pan(FrameId),
    /// The page on the screen.
    Page,
    /// The map in the frame turns about the anchor. The angle of the pointer
    /// in the last frame, in degrees.
    Rotate(FrameId, f64),
    /// A handle of an item of furniture, with the distance from the pointer
    /// to the handle in millimeters.
    ItemHandle(FurnitureId, usize, Vec2),
    /// The whole item, with the distance from the pointer to the top-left
    /// corner of its box in millimeters.
    Item(FurnitureId, Vec2),
    /// A box that selects vertices, from this screen position to the
    /// pointer.
    Box(Pos2),
    /// A rectangle on the paper for a new frame or a new item of
    /// furniture, from this screen position to the pointer.
    Draw(Pos2),
    /// Nothing.
    Idle,
}

/// What a gesture of two fingers changes.
#[derive(Copy, Clone, Debug, PartialEq)]
enum Pinch {
    /// The map in the selected frame.
    Frame(FrameId),
    Page,
}

pub struct AtlasState {
    /// The open page.
    pub page: PageId,
    pub selection: AtlasSelection,
    /// The frame that the Select tool entered. It is the selected frame.
    pub entered: Option<FrameId>,
    /// The selected vertices of the selected frame in the Vertex tool.
    pub vertices: Vec<Vertex>,
    pub tool: AtlasTool,
    pub tab: FrameTab,
    /// The list of the page sizes of the panel of the page is open.
    pub sizes: bool,
    /// The list of the projections of the Projection tab is open.
    pub kinds: bool,
    /// The Tissot circles show while the Projection tab is open.
    pub tissot: bool,
    /// The map frames and the furniture show at the resolution of the page.
    pub pixel_preview: bool,
    /// The text of the name field of the custom projections.
    pub preset_name: String,
    /// The gestures of the rows of the custom projections, by place.
    pub preset_list: crate::ui::pad::list::ListState<usize>,
    /// The panels of a frame of the iPad layout show their pages at the same
    /// time, so the pages of a tab do not wait for the tab.
    pub every_tab: bool,
    /// The dock of the iPad layout, or its sheet, in the last frame.
    pub panel_rect: Option<Rect>,
    /// The page on the screen in the last frame.
    pub place: Option<PagePlace>,
    /// The pan and the zoom of the open page.
    pub view: PageView,
    /// The page of `view`.
    view_of: Option<PageId>,
    /// Frames snap to the layout of the page.
    pub snap: bool,
    /// The suggested projection of the last frame of a region.
    pub suggestion: Option<Suggestion>,
    /// The guides of the snaps of the drag, in page millimeters.
    pub guides: Vec<page_snap::Guide>,
    /// Shift or a second finger locks the angle of the edges of a vertex.
    lock: bool,
    /// A second finger joined the drag of a vertex. The fingers do not pinch
    /// until all of them are up.
    held: bool,
    /// The page that fits the screen, and the canvas, in the last frame.
    fit: Option<(PagePlace, Rect)>,
    /// The handles of the selected frame in the last frame, with their
    /// touch areas.
    pub handles: Vec<(Handle, Rect)>,
    /// The count of the frame composes.
    pub composes: u64,
    /// The layer whose panel the Layers tab of this frame shows.
    pub layer: Option<(FrameId, LayerId)>,
    /// The page of the panel of `layer`.
    pub layer_page: Option<super::pad::Page>,
    /// The page of the color stops of `layer` shows all bands, not only
    /// the bands that the frame shows.
    pub stops_all: bool,
    /// The cards of the Layers tab.
    pub map_cards: super::pad::collection::Cards,
    /// The bands that the frame shows on the page of the color stops.
    pub stops_window: Option<super::pad::stops::FrameWindow>,
    /// The label class whose panel the Labels tab of this frame shows: its
    /// layer and its place in the classes of the layer.
    pub label: Option<(FrameId, LayerId, usize)>,
    /// The page of the panel of `label`.
    pub label_page: Option<ClassPage>,
    /// The frame whose Weights page the Labels tab shows.
    pub label_weights: Option<FrameId>,
    /// The frame whose Map style page the Frame tab shows.
    pub map_styles: Option<FrameId>,
    /// The gestures of the map styles of the Map style page.
    pub map_style_list: crate::ui::pad::list::ListState<MapStyleId>,
    /// The map style that the user renames on the Map style page, and the
    /// text of its name field.
    pub map_style_name: Option<(MapStyleId, String)>,
    /// The segment of the panel of `label`.
    pub label_segment: ClassSegment,
    /// The list of the label classes of the Labels tab.
    pub label_list: ListState<(MapId, LayerId, usize)>,
    /// The list of the Positions page.
    pub position_list: ListState<LabelPosition>,
    /// The list of the Fallbacks page.
    pub fallback_list: ListState<LabelFallback>,
    /// The list of the Abbreviations page.
    pub abbreviation_list: ListState<usize>,
    /// The frame whose Edge labels page the Frame tab shows.
    pub edge: Option<FrameId>,
    /// The set of edge labels that the page shows.
    pub edge_set: EdgeSet,
    /// The list of the faces of the font of the set is open.
    pub edge_styles: bool,
    /// The frame whose Grid labels page the Frame tab shows.
    pub grid: Option<FrameId>,
    /// The frame and the feature whose page the Frame tab shows.
    pub feature: Option<(FrameId, FrameFeature)>,
    /// The page of the faces or of the cases of the grid labels, in place of
    /// the Grid labels page.
    pub grid_page: Option<GridPage>,
    /// The panel shows the distance of each side of the border.
    pub border_sides: bool,
    /// The frame whose frame break page the Frame tab shows, and the page.
    pub frame_break: Option<(FrameId, FrameBreakPage)>,
    /// The panel of this selection and tab showed in the last frame, and
    /// whether it was the inspector.
    pub(crate) shown: Option<(AtlasSelection, FrameTab, bool)>,
    /// The page of the panel of the selected item of furniture.
    pub item_page: Option<ItemPage>,
    /// The copied frame or item of furniture.
    pub clip: Option<clip::Clip>,
    /// The thumbnails of the kinds of scale bar in the style gallery: the
    /// key of what each shows, and its texture.
    bar_previews: HashMap<vale_store::ScaleBarKind, (u64, egui::TextureHandle)>,
    /// The text of the name field of the entry page of a legend.
    pub entry_name: String,
    /// The selection of `handles`.
    handles_of: Option<AtlasSelection>,
    /// The display lists of the frames and their tiles.
    tiles: Tiles,
    /// The most tiles with a texture.
    pub tile_cap: usize,
    /// The textures of the items of furniture.
    item_images: HashMap<FurnitureId, ItemImage>,
    /// The shape of each frame as a mask for its raster layers: the key of
    /// what it shows, and the mask.
    masks: HashMap<FrameId, (u64, Arc<Mask>)>,
    mask_count: u64,
    /// The raster masks of the layers in the frames of the page.
    raster_masks: super::frame_masks::FrameMasks,
    /// The meshes of the projections of the maps, on a sphere of radius 1.
    meshes: Vec<(ProjectionSpec, Arc<FlatMesh>)>,
    drag: Option<Drag>,
    /// The pointer at the last step of the drag.
    drag_last: Pos2,
    /// The kind of the pointer that last came down.
    pointer: Pointer,
    /// What the two-finger gesture changes.
    pinch: Option<Pinch>,
    /// More than one finger touched the screen since the first finger came
    /// down. A drag of one finger then does nothing.
    fingers: bool,
    /// The touches of the Select tool, for a finger that holds still as
    /// Shift.
    press: crate::globe::select::SelectPress,
    /// A finger held as Shift since all touches were up. Its release is
    /// not a tap.
    chorded: bool,
    /// The time of the last wheel zoom.
    wheel_at: Option<f64>,
    /// The time and the place of the last tap.
    last_tap: Option<(f64, Pos2)>,
    /// Finds the taps of two and three fingers, which undo and redo.
    nav: Nav,
    /// The press of the Measure tool that can be a tap.
    measure_press: crate::measure::TapPress,
}

impl AtlasState {
    /// Frees the tiles of the map frames and the masks of their raster
    /// layers. The next pass of the Atlas workspace makes them again.
    pub fn free_caches(&mut self) {
        self.tiles = Tiles::default();
        self.raster_masks = Default::default();
    }

    /// The number of masks of the raster layers of the frames.
    pub fn mask_count(&self) -> usize {
        self.raster_masks.count()
    }

    /// The pages of the tab show.
    fn on(&self, tab: FrameTab) -> bool {
        self.every_tab || self.tab == tab
    }

    /// The layer whose panel the Layers tab of the selected frame shows.
    pub fn open_layer(&self) -> Option<LayerId> {
        match (self.selection, self.on(FrameTab::Layers), self.layer) {
            (AtlasSelection::Frame(f), true, Some((of, layer))) if f == of => Some(layer),
            _ => None,
        }
    }

    /// The frame whose Map style page the Frame tab shows.
    pub fn open_map_styles(&self) -> Option<FrameId> {
        match (self.selection, self.on(FrameTab::Frame), self.map_styles) {
            (AtlasSelection::Frame(f), true, Some(of)) if f == of => Some(f),
            _ => None,
        }
    }

    /// The frame whose Grid labels page the Frame tab shows.
    pub fn open_grid(&self) -> Option<FrameId> {
        match (self.selection, self.on(FrameTab::Frame), self.grid) {
            (AtlasSelection::Frame(f), true, Some(of)) if f == of => Some(f),
            _ => None,
        }
    }

    /// The feature whose page the Frame tab shows.
    pub fn open_feature(&self) -> Option<FrameFeature> {
        match (self.selection, self.on(FrameTab::Frame), self.feature) {
            (AtlasSelection::Frame(f), true, Some((of, feature))) if f == of => Some(feature),
            _ => None,
        }
    }

    /// The frame whose frame break page the Frame tab shows, and the page.
    pub fn open_frame_break(&self) -> Option<(FrameId, FrameBreakPage)> {
        match (self.selection, self.on(FrameTab::Frame), self.frame_break) {
            (AtlasSelection::Frame(f), true, Some((of, page))) if f == of => Some((f, page)),
            _ => None,
        }
    }

    /// The frame whose Edge labels page the Frame tab shows.
    pub fn open_edge(&self) -> Option<FrameId> {
        match (self.selection, self.on(FrameTab::Frame), self.edge) {
            (AtlasSelection::Frame(f), true, Some(of)) if f == of => Some(f),
            _ => None,
        }
    }

    /// The frame whose Weights page the Labels tab shows.
    pub fn open_weights(&self) -> Option<FrameId> {
        match (
            self.selection,
            self.on(FrameTab::Labels),
            self.label_weights,
        ) {
            (AtlasSelection::Frame(f), true, Some(of)) if f == of => Some(f),
            _ => None,
        }
    }

    /// The label class whose panel the Labels tab of the selected frame
    /// shows.
    pub fn open_class(&self) -> Option<(LayerId, usize)> {
        match (self.selection, self.on(FrameTab::Labels), self.label) {
            (AtlasSelection::Frame(f), true, Some((of, layer, i))) if f == of => Some((layer, i)),
            _ => None,
        }
    }

    /// The screen rectangle of the map tiles of each frame in the last
    /// frame, where they are at rest.
    pub fn texture_rects(&self) -> Vec<Rect> {
        self.tiles
            .painted
            .values()
            .filter_map(|p| p.texture)
            .collect()
    }

    /// The screen rectangle of the map tiles of frame `id` in the last
    /// frame, where they are at rest.
    pub fn texture_rect(&self, id: FrameId) -> Option<Rect> {
        self.tiles.painted.get(&id).and_then(|p| p.texture)
    }

    /// The screen rectangles of the map, the spill, and the decorations of
    /// frame `id` in the last frame.
    pub fn painted_rects(&self, id: FrameId) -> [Option<Rect>; 3] {
        let p = self.tiles.painted.get(&id);
        p.map(|p| [p.map, p.spill, p.decor]).unwrap_or_default()
    }

    /// What the canvas painted of frame `id` in the last frame.
    pub fn frame_paint(&self, id: FrameId) -> Option<&FramePaint> {
        self.tiles.painted.get(&id)
    }

    /// The number of tiles of the frames that rendered.
    pub fn tile_renders(&self) -> u64 {
        self.tiles.renders
    }

    /// The number of tiles of the frames with a texture.
    pub fn tile_count(&self) -> usize {
        self.tiles.textures()
    }

    /// The screen rectangle that the lists of frame `id` draw in.
    pub fn list_bounds(&self, id: FrameId) -> Option<Rect> {
        let (lists, place) = (self.tiles.lists(id)?, self.place?);
        let zoom = (place.pts_per_mm / PT_PER_MM) as f32;
        let b = lists.bounds;
        let at = |x: f64, y: f64| place.rect.min + vec2(x as f32, y as f32) * zoom;
        Some(Rect::from_min_max(at(b.x0, b.y0), at(b.x1, b.y1)))
    }
}

impl Default for AtlasState {
    fn default() -> AtlasState {
        AtlasState {
            page: PageId(0),
            selection: AtlasSelection::None,
            entered: None,
            vertices: Vec::new(),
            tool: AtlasTool::Pan,
            tab: FrameTab::Frame,
            sizes: false,
            kinds: false,
            tissot: true,
            pixel_preview: false,
            preset_name: String::new(),
            preset_list: Default::default(),
            every_tab: false,
            panel_rect: None,
            place: None,
            view: PageView::default(),
            view_of: None,
            fit: None,
            handles: Vec::new(),
            composes: 0,
            layer: None,
            layer_page: None,
            stops_all: false,
            map_cards: Default::default(),
            stops_window: None,
            label: None,
            label_page: None,
            label_weights: None,
            map_styles: None,
            map_style_list: Default::default(),
            map_style_name: None,
            label_segment: ClassSegment::Text,
            label_list: ListState::default(),
            position_list: ListState::default(),
            fallback_list: ListState::default(),
            abbreviation_list: ListState::default(),
            edge: None,
            edge_set: EdgeSet::Meridians,
            edge_styles: false,
            grid: None,
            feature: None,
            grid_page: None,
            border_sides: false,
            frame_break: None,
            shown: None,
            item_page: None,
            clip: None,
            bar_previews: HashMap::new(),
            entry_name: String::new(),
            handles_of: None,
            tiles: Tiles::default(),
            tile_cap: if cfg!(target_os = "ios") { 256 } else { 512 },
            item_images: HashMap::new(),
            masks: HashMap::new(),
            mask_count: 0,
            raster_masks: Default::default(),
            meshes: Vec::new(),
            snap: true,
            suggestion: None,
            guides: Vec::new(),
            lock: false,
            held: false,
            drag: None,
            drag_last: Pos2::ZERO,
            pointer: Pointer::Mouse,
            pinch: None,
            fingers: false,
            press: Default::default(),
            chorded: false,
            wheel_at: None,
            last_tap: None,
            nav: Nav::default(),
            measure_press: Default::default(),
        }
    }
}

impl AtlasState {
    /// The number of frames with display lists.
    pub fn image_count(&self) -> usize {
        self.tiles.frame_count()
    }

    /// True if the frame has display lists.
    pub fn has_image(&self, id: FrameId) -> bool {
        self.tiles.lists(id).is_some()
    }

    /// The size of a texture of a tile of a frame, in pixels.
    pub fn image_size(&self, id: FrameId) -> Option<[usize; 2]> {
        self.tiles.texture_size(id)
    }

    /// The number of the frames with textures and of the items that the
    /// GPU drew.
    pub fn gpu_textures(&self) -> usize {
        let items = self.item_images.values().map(|i| &i.texture);
        let items = items.filter(|t| matches!(t, MapTexture::Gpu(_))).count();
        self.tiles.gpu_frames() + items
    }

    /// The selected frame.
    /// The key of what a frame showed when its lists were built last.
    pub fn frame_content(&self, id: FrameId) -> Option<u64> {
        self.tiles.lists(id).map(|l| l.content)
    }

    pub fn frame(&self) -> Option<FrameId> {
        match self.selection {
            AtlasSelection::Frame(id) => Some(id),
            _ => None,
        }
    }

    /// The selected item of furniture.
    pub fn item(&self) -> Option<FurnitureId> {
        match self.selection {
            AtlasSelection::Item(id) => Some(id),
            _ => None,
        }
    }

    /// True if the item has a texture.
    /// The number of thumbnails of the style gallery of a scale bar.
    pub fn bar_preview_count(&self) -> usize {
        self.bar_previews.len()
    }

    pub fn has_item_image(&self, id: FurnitureId) -> bool {
        self.item_images.contains_key(&id)
    }

    /// The size of an item in millimeters when its texture was drawn.
    pub fn item_drawn_size(&self, id: FurnitureId) -> Option<(f64, f64)> {
        self.item_images.get(&id).map(|i| i.size)
    }

    /// The screen rectangle of the texture of an item.
    pub fn item_rect(&self, id: FurnitureId) -> Option<Rect> {
        self.item_images.get(&id).map(|i| i.rect)
    }
}

/// The texture of an item of furniture.
struct ItemImage {
    texture: MapTexture,
    /// The key of what the item shows.
    content: u64,
    /// The key of what the item shows, other than the scale of the texture.
    look: u64,
    /// The size of the item in millimeters when the texture was drawn.
    size: (f64, f64),
    /// The texture on the screen at the last paint.
    rect: Rect,
}

/// Makes the open page, the selection, and the selected vertices valid for
/// the atlas of the document and the tool.
pub fn sync(state: &mut AppState) {
    let layers = state.selectable_layers();
    state.prune_feature_selection_to(&layers);
    let atlas = &state.doc.project.atlas;
    let a = &mut state.atlas;
    if atlas.page(a.page).is_none() {
        a.page = atlas.pages[0].id;
        a.selection = AtlasSelection::None;
    }
    let page = atlas.page(a.page).expect("the open page is in the atlas");
    let frame = a
        .frame()
        .and_then(|id| page.frames.iter().find(|f| f.id == id));
    if a.frame().is_some() && frame.is_none() {
        a.selection = AtlasSelection::None;
    }
    let item = a
        .item()
        .is_some_and(|id| page.furniture.iter().any(|f| f.id == id));
    if a.item().is_some() && !item {
        a.selection = AtlasSelection::None;
    }
    if a.item().is_none() {
        a.item_page = None;
    }
    // Only the Select tool has an entered frame, and it is the selected
    // frame.
    if a.entered
        .is_some_and(|id| a.tool != AtlasTool::Select || a.selection != AtlasSelection::Frame(id))
    {
        a.entered = None;
    }
    let rings = frame.map(|f| f.shape.rings()).unwrap_or_default();
    let vertex_ok = |&(r, i): &Vertex| rings.get(r).is_some_and(|ring| i < ring.len());
    if a.tool == AtlasTool::Vertex {
        a.vertices.retain(vertex_ok);
    } else {
        a.vertices.clear();
    }
    let suggested = a.suggestion.as_ref().is_some_and(|s| {
        a.selection == AtlasSelection::Frame(s.frame)
            && a.tab == FrameTab::Projection
            && atlas.frame(s.frame).is_some_and(|f| f.map == s.map)
            && atlas.map(s.map).is_some_and(|m| m.projection == s.proj)
    });
    if !suggested {
        a.suggestion = None;
    }
    a.tiles.retain(|id| atlas.frame(id).is_some());
    a.item_images
        .retain(|id, _| page.furniture.iter().any(|f| f.id == *id));
}

/// The place of the open page in the atlas order, from 0, and the number
/// of pages.
pub fn page_index(state: &AppState) -> (usize, usize) {
    let atlas = &state.doc.project.atlas;
    (
        atlas.page_index(state.atlas.page).unwrap_or(0),
        atlas.pages.len(),
    )
}

/// The open page.
pub fn open_page(state: &AppState) -> &PageRecord {
    let atlas = &state.doc.project.atlas;
    atlas.page(state.atlas.page).unwrap_or(&atlas.pages[0])
}

/// Opens the page before (`-1`) or after (`1`) the open page.
pub fn go_to_page(state: &mut AppState, step: isize) {
    let (index, count) = page_index(state);
    let next = index as isize + step;
    if (0..count as isize).contains(&next) {
        state.atlas.page = state.doc.project.atlas.pages[next as usize].id;
        if state.atlas.frame().is_some() || state.atlas.item().is_some() {
            state.atlas.selection = AtlasSelection::None;
        }
        state.atlas.vertices.clear();
    }
}

/// The map of the selected frame, or the first map if no frame is
/// selected.
pub fn selected_map(state: &AppState) -> MapId {
    let frame = state.atlas.frame();
    let frame = frame.and_then(|id| state.doc.project.atlas.frame(id));
    frame.map_or_else(|| state.doc.first_map(), |f| f.map)
}

/// Selects a frame of the list of the map frames, so its panel opens.
pub fn open_frame(state: &mut AppState, id: FrameId) {
    let a = &mut state.atlas;
    a.selection = AtlasSelection::Frame(id);
}

/// Adds a frame to the open page and selects it. The frame shows a new
/// map, or a map that no frame shows.
pub fn add_frame(state: &mut AppState) -> Option<FrameId> {
    let (id, _) = place_frame(state, |_, _, frame| frame)?;
    state.atlas.tab = FrameTab::Frame;
    Some(id)
}

/// Adds a frame in a rectangle of the open page, in millimeters, and selects
/// it. The rectangle is cut to the page, and each side is at least
/// `MIN_SIZE_MM`. The whole map fits in the frame.
pub fn add_frame_in(state: &mut AppState, rect: [f64; 4]) -> Option<FrameId> {
    let rect = page_rect(open_page(state), rect);
    let (id, _) = place_frame(state, |doc, pipeline, mut frame| {
        frame.shape = FrameShape::Rectangle(rect);
        if let Ok(projection) = pipeline.projection(doc, frame.map) {
            let (w, h) = (rect[2] - rect[0], rect[3] - rect[1]);
            frame.scale = math::fit_scale(projection.bounds(), w, h);
        }
        frame
    })?;
    state.atlas.tab = FrameTab::Frame;
    Some(id)
}

/// A rectangle in millimeters cut to the page, with each side at least
/// `MIN_SIZE_MM`.
fn page_rect(page: &PageRecord, [x0, y0, x1, y1]: [f64; 4]) -> [f64; 4] {
    let (pw, ph) = (page.width_mm, page.height_mm);
    let side = |a: f64, b: f64, most: f64| {
        let (a, b) = (a.min(b).clamp(0.0, most), a.max(b).clamp(0.0, most));
        let size = (b - a).max(math::MIN_SIZE_MM).min(most);
        let a = a.min(most - size);
        (a, a + size)
    };
    let (x0, x1) = side(x0, x1, pw);
    let (y0, y1) = side(y0, y1, ph);
    [x0, y0, x1, y1]
}

/// Adds a frame of a new map, or of a map that no frame shows, to the open
/// page, and selects it. `setup` gives the map its projection and changes
/// the new frame.
fn place_frame(
    state: &mut AppState,
    setup: impl FnOnce(&mut Document, &mut Pipeline, FrameRecord) -> FrameRecord,
) -> Option<(FrameId, MapId)> {
    let page = open_page(state).clone();
    let atlas = &mut state.doc.project.atlas;
    let map_id = atlas.unshown_map().unwrap_or_else(|| atlas.add_map());
    let frame = {
        let map = state.doc.project.atlas.map(map_id)?.clone();
        let base = match state.pipeline.projection(&state.doc, map_id) {
            Ok(p) => math::new_frame(&page, &map, p),
            Err(e) => {
                state.status = format!("{e:#}");
                return None;
            }
        };
        setup(&mut state.doc, &mut state.pipeline, base)
    };
    let id = state.doc.project.atlas.add_frame(page.id, frame)?;
    state.atlas.selection = AtlasSelection::Frame(id);
    state.atlas.vertices.clear();
    Some((id, map_id))
}

/// The projection that the app suggested for a new frame of a region. It
/// lasts until the frame or its Projection tab closes, or the projection
/// changes. It is not saved.
#[derive(Clone, Debug, PartialEq)]
pub struct Suggestion {
    pub frame: FrameId,
    pub map: MapId,
    pub kind: RegionKind,
    /// The suggested projection, as the map stores it.
    proj: String,
}

/// Adds a frame of a new map to the open page, with the suggested
/// projection of `region` and the region in view. The frame opens on the
/// Projection tab.
pub fn add_region_map(state: &mut AppState, region: &Region) -> Option<FrameId> {
    let (kind, spec) = suggest(region);
    let (id, map) = place_frame(state, |doc, pipeline, mut frame| {
        doc.set_projection(frame.map, spec);
        if let Ok(projection) = pipeline.projection(doc, frame.map) {
            let shape = math::shape_bbox(&frame.shape);
            let (center, scale) = fit(projection, region, kind, shape.width(), shape.height());
            frame.center = center;
            frame.scale = scale;
        }
        frame
    })?;
    state.atlas.tab = FrameTab::Projection;
    state.atlas.suggestion = Some(Suggestion {
        frame: id,
        map,
        kind,
        proj: spec.to_proj(),
    });
    Some(id)
}

/// The reason for the projection of a frame, if the app suggested it.
pub fn suggestion_reason(state: &AppState, id: FrameId) -> Option<&'static str> {
    let s = state.atlas.suggestion.as_ref().filter(|s| s.frame == id)?;
    Some(s.kind.reason())
}

/// Changes a frame with the projection of its map. The frame changes only
/// if `edit` returns true. Returns that value.
pub fn edit_frame(
    state: &mut AppState,
    id: FrameId,
    edit: impl FnOnce(&mut FrameRecord, &Projection) -> bool,
) -> bool {
    let Some(mut frame) = state.doc.project.atlas.frame(id).cloned() else {
        return false;
    };
    let Ok(projection) = state.pipeline.projection(&state.doc, frame.map) else {
        return false;
    };
    if !edit(&mut frame, projection) {
        return false;
    }
    if let Some(slot) = state.doc.project.atlas.frame_mut(id) {
        *slot = frame;
    }
    true
}

/// Adds an item of furniture to the open page, inside the margin of the
/// page, and selects it. The item links to the largest frame of the page.
pub fn add_item(state: &mut AppState, kind: ItemKind) -> Option<FurnitureId> {
    put_item(state, kind, None)
}

/// Adds an item of furniture at its default size, with its top-left corner
/// at `at` on the open page, in millimeters, and selects it. The item stays
/// on the page.
pub fn add_item_at(state: &mut AppState, kind: ItemKind, at: [f64; 2]) -> Option<FurnitureId> {
    let page = open_page(state);
    let (w, h) = kind.size();
    let (w, h) = (w.min(page.width_mm), h.min(page.height_mm));
    let x = at[0].min(page.width_mm - w).max(0.0);
    let y = at[1].min(page.height_mm - h).max(0.0);
    put_item(state, kind, Some([x, y, x + w, y + h]))
}

/// Adds an item of furniture in a rectangle of the open page, in
/// millimeters, and selects it. The rectangle is cut to the page, and each
/// side is at least `MIN_SIZE_MM`.
pub fn add_item_in(state: &mut AppState, kind: ItemKind, rect: [f64; 4]) -> Option<FurnitureId> {
    let rect = page_rect(open_page(state), rect);
    put_item(state, kind, Some(rect))
}

/// Adds an item of furniture in `rect`, or at its default place inside the
/// margin of the page, and selects it.
fn put_item(state: &mut AppState, kind: ItemKind, rect: Option<[f64; 4]>) -> Option<FurnitureId> {
    let page = open_page(state);
    let frame = largest_frame(page);
    let m = math::MARGIN_MM;
    let (w, h) = kind.size();
    let (w, h) = (
        w.min(page.width_mm - 2.0 * m).max(math::MIN_SIZE_MM),
        h.min(page.height_mm - 2.0 * m).max(math::MIN_SIZE_MM),
    );
    let (left, top) = (m, m);
    let (right, bottom) = (page.width_mm - m - w, page.height_mm - m - h);
    let (x, y, item) = match kind {
        ItemKind::Text => {
            let item = TextItem {
                frame,
                ..TextItem::default()
            };
            (left, top, Furniture::Text(item))
        }
        ItemKind::Legend => {
            let item = LegendItem {
                frame,
                ..LegendItem::default()
            };
            (right, top, Furniture::Legend(item))
        }
        ItemKind::ScaleBar => {
            let item = ScaleBarItem {
                frame,
                unit: vale_store::ScaleUnit::for_units(state.doc.project.world.units),
                ..ScaleBarItem::default()
            };
            (left, bottom, Furniture::ScaleBar(item))
        }
        ItemKind::NorthArrow => {
            let item = NorthArrowItem {
                frame,
                ..NorthArrowItem::default()
            };
            (right, bottom, Furniture::NorthArrow(item))
        }
        ItemKind::ColorKey => {
            let item = vale_store::ColorKeyItem {
                frame,
                layer: frame.and_then(|f| default_key_layer(&state.doc, f)),
                ..vale_store::ColorKeyItem::default()
            };
            (left, bottom, Furniture::ColorKey(item))
        }
    };
    let page = page.id;
    let rect = rect.unwrap_or([x, y, x + w, y + h]);
    let id = state.doc.project.atlas.add_furniture(page, rect, item)?;
    state.atlas.selection = AtlasSelection::Item(id);
    state.atlas.vertices.clear();
    state.atlas.item_page = None;
    Some(id)
}

/// The raster layers that the map of a frame shows, from the top layer
/// down.
pub fn key_layers(doc: &Document, frame: FrameId) -> Vec<LayerId> {
    let Some(map) = doc.project.atlas.frame(frame).map(|f| f.map) else {
        return Vec::new();
    };
    (doc.project.layers().iter().rev())
        .filter(|l| l.raster().is_some() && doc.shown(map, l.id))
        .map(|l| l.id)
        .collect()
}

/// The layer of a new color key of a frame: the height layer that the map
/// of the frame shows, or else the top raster layer that it shows.
pub fn default_key_layer(doc: &Document, frame: FrameId) -> Option<LayerId> {
    let shown = key_layers(doc, frame);
    let is_height = |id: &LayerId| {
        let raster = doc.project.layer(*id).and_then(|l| l.raster());
        raster
            .and_then(|r| doc.project.raster(r))
            .is_some_and(crate::ui::is_height)
    };
    let height = shown.iter().copied().find(is_height);
    height.or(shown.first().copied())
}

/// The frame of a page with the largest area.
pub fn largest_frame(page: &PageRecord) -> Option<FrameId> {
    let area = |f: &FrameRecord| -> f64 {
        let rings = f.shape.rings();
        let ring_area = |ring: &Vec<[f64; 2]>| {
            let n = ring.len();
            let twice: f64 = (0..n)
                .map(|i| {
                    let (a, b) = (ring[i], ring[(i + 1) % n]);
                    a[0] * b[1] - b[0] * a[1]
                })
                .sum();
            twice.abs() / 2.0
        };
        let mut rings = rings.iter();
        let outer = rings.next().map_or(0.0, ring_area);
        outer - rings.map(ring_area).sum::<f64>()
    };
    let largest = page.frames.iter().map(|f| (f.id, area(f)));
    let largest = largest.max_by(|a, b| a.1.total_cmp(&b.1).then(b.0.cmp(&a.0)));
    largest.map(|(id, _)| id)
}

/// Changes an item of furniture. The item changes only if `edit` returns
/// true.
pub fn edit_item(
    state: &mut AppState,
    id: FurnitureId,
    edit: impl FnOnce(&mut FurnitureRecord) -> bool,
) -> bool {
    let Some(mut rec) = state.doc.project.atlas.furniture(id).cloned() else {
        return false;
    };
    if !edit(&mut rec) || state.doc.project.atlas.furniture(id) == Some(&rec) {
        return false;
    }
    if let Some(slot) = state.doc.project.atlas.furniture_mut(id) {
        *slot = rec;
    }
    true
}

/// `edit_item` as one undo step.
pub fn item_step(
    state: &mut AppState,
    id: FurnitureId,
    edit: impl FnOnce(&mut FurnitureRecord) -> bool,
) {
    state.save_edit();
    if edit_item(state, id, edit) {
        state.save_edit();
    }
}

/// Changes the text style of a part of an item of furniture. With `step`,
/// the change is one undo step.
pub fn edit_text(
    state: &mut AppState,
    id: FurnitureId,
    part: TextPart,
    step: bool,
    edit: impl FnOnce(&mut FurnitureText),
) {
    let edit = |rec: &mut FurnitureRecord| match part.of_mut(&mut rec.item) {
        Some(style) => {
            edit(style);
            true
        }
        None => false,
    };
    if step {
        item_step(state, id, edit);
    } else {
        edit_item(state, id, edit);
    }
}

/// Changes the first fill or the second fill of a scale bar. With `step`,
/// the change is one undo step.
pub fn edit_fill(
    state: &mut AppState,
    id: FurnitureId,
    second: bool,
    step: bool,
    edit: impl FnOnce(&mut vale_store::FillPattern),
) {
    edit_bar(state, id, step, |b| {
        edit(if second { &mut b.fill2 } else { &mut b.fill1 });
    });
}

/// Changes a scale bar. With `step`, the change is one undo step.
pub fn edit_bar(
    state: &mut AppState,
    id: FurnitureId,
    step: bool,
    edit: impl FnOnce(&mut ScaleBarItem),
) {
    let edit = |rec: &mut FurnitureRecord| match &mut rec.item {
        Furniture::ScaleBar(bar) => {
            edit(bar);
            true
        }
        _ => false,
    };
    if step {
        item_step(state, id, edit);
    } else {
        edit_item(state, id, edit);
    }
}

/// The units of a scale bar as the page draws them, with the division
/// values that the bar picks. Nothing for a bar with no frame.
pub fn bar_rows(state: &mut AppState, id: FurnitureId) -> Vec<crate::scale_bar::BarRow> {
    let atlas = &state.doc.project.atlas;
    let Some(rec) = atlas.furniture(id).cloned() else {
        return Vec::new();
    };
    let Furniture::ScaleBar(bar) = &rec.item else {
        return Vec::new();
    };
    let Some(frame) = bar.frame.and_then(|f| atlas.frame(f)).cloned() else {
        return Vec::new();
    };
    let radius = state.doc.project.world.radius_km;
    let Ok(p) = state.pipeline.projection(&state.doc, frame.map) else {
        return Vec::new();
    };
    let Some(km_per_mm) = crate::furniture::scale_at_center(p, &frame, radius) else {
        return Vec::new();
    };
    let mm = crate::furniture::rect_of(&rec);
    let rect = kurbo::Rect::new(0.0, 0.0, mm.width() * PT_PER_MM, mm.height() * PT_PER_MM);
    let km_per_point = km_per_mm / PT_PER_MM;
    crate::scale_bar::draw(bar, rect, 1.0, km_per_point, &mut state.fonts).rows
}

/// The size of a thumbnail of the style gallery of a scale bar, in
/// millimeters.
pub const PREVIEW_MM: (f64, f64) = (60.0, 12.0);

/// The thumbnail of a scale bar in the style `kind`, `width` points wide
/// on the screen. The texture renders again when the bar changes.
pub fn bar_preview(
    ctx: &egui::Context,
    state: &mut AppState,
    bar: &ScaleBarItem,
    kind: vale_store::ScaleBarKind,
    width: f32,
) -> Option<egui::TextureId> {
    let ppp = ctx.pixels_per_point();
    let scale = f64::from(ppp * width) / (PREVIEW_MM.0 * PT_PER_MM);
    let shown = ScaleBarItem {
        frame: None,
        ..bar.clone()
    };
    let key = hash_of((&shown, kind, scale.to_bits()));
    if let Some((k, texture)) = state.atlas.bar_previews.get(&kind)
        && *k == key
    {
        return Some(texture.id());
    }
    let (w, h) = PREVIEW_MM;
    let img = crate::scale_bar::preview_rgba(&shown, kind, w, h, scale, &mut state.fonts).ok()?;
    let image = egui::ColorImage::from_rgba_premultiplied([img.width, img.height], &img.data);
    let options = egui::TextureOptions::LINEAR;
    let texture = match state.atlas.bar_previews.remove(&kind) {
        Some((_, mut old)) => {
            old.set(image, options);
            old
        }
        None => ctx.load_texture(format!("bar-preview-{}", kind.id()), image, options),
    };
    let id = texture.id();
    state.atlas.bar_previews.insert(kind, (key, texture));
    Some(id)
}

/// Changes the template of a text item. A text with no frame links to the
/// largest frame of its page when the template starts to use a frame value.
pub fn set_template(state: &mut AppState, id: FurnitureId, template: String) -> bool {
    let atlas = &state.doc.project.atlas;
    let page = atlas.page_of_furniture(id).and_then(|p| atlas.page(p));
    let largest = page.and_then(largest_frame);
    edit_item(state, id, |rec| match &mut rec.item {
        Furniture::Text(t) => {
            if t.frame.is_none() && crate::furniture::uses_frame(&template) {
                t.frame = largest;
            }
            t.template = template;
            true
        }
        _ => false,
    })
}

/// Links an item of furniture to a frame.
pub fn set_item_frame(state: &mut AppState, id: FurnitureId, frame: Option<FrameId>) {
    edit_item(state, id, |rec| {
        rec.item.set_frame(frame);
        true
    });
}

/// Changes an entry of a legend. An entry with no change goes away.
pub fn edit_entry(
    state: &mut AppState,
    id: FurnitureId,
    key: (LayerId, String),
    edit: impl FnOnce(&mut vale_store::LegendEntry),
) {
    edit_item(state, id, |rec| {
        let Furniture::Legend(legend) = &mut rec.item else {
            return false;
        };
        let mut entry = legend.entries.get(&key).cloned().unwrap_or_default();
        edit(&mut entry);
        if entry == vale_store::LegendEntry::default() {
            legend.entries.remove(&key);
        } else {
            legend.entries.insert(key, entry);
        }
        true
    });
}

/// Changes a color key. With `step`, the change is one undo step.
pub fn edit_key(
    state: &mut AppState,
    id: FurnitureId,
    step: bool,
    edit: impl FnOnce(&mut vale_store::ColorKeyItem),
) {
    let edit = |rec: &mut FurnitureRecord| match &mut rec.item {
        Furniture::ColorKey(key) => {
            edit(key);
            true
        }
        _ => false,
    };
    if step {
        item_step(state, id, edit);
    } else {
        edit_item(state, id, edit);
    }
}

/// Changes a band of a color key. A band with no change goes away.
pub fn edit_band(
    state: &mut AppState,
    id: FurnitureId,
    key: String,
    step: bool,
    edit: impl FnOnce(&mut vale_store::LegendEntry),
) {
    edit_key(state, id, step, |k| {
        let mut entry = k.bands.get(&key).cloned().unwrap_or_default();
        edit(&mut entry);
        if entry == vale_store::LegendEntry::default() {
            k.bands.remove(&key);
        } else {
            k.bands.insert(key, entry);
        }
    });
}

/// The bands of a color key, or `None` if its frame does not show its
/// layer.
pub fn key_data(
    state: &AppState,
    key: &vale_store::ColorKeyItem,
) -> Option<crate::color_key::KeyData> {
    let frame = state.doc.project.atlas.frame(key.frame?)?;
    crate::color_key::data(&state.doc, frame, key, state.pipeline.frame_levels())
}

/// Gives the pipeline the levels inside the frames of the color keys of
/// `pages` that show the bands of their frame. A count of the levels starts
/// only if not `wait`, and with `block` it runs to its end. The levels of a
/// running count are the old levels. True while a count runs.
pub fn update_key_levels(
    state: &mut AppState,
    pages: &[PageRecord],
    wait: bool,
    block: bool,
) -> bool {
    let doc = &state.doc;
    let radius = doc.project.world.radius_km * 1000.0;
    let mut jobs = Vec::new();
    for rec in pages.iter().flat_map(|p| &p.furniture) {
        let Furniture::ColorKey(key) = &rec.item else {
            continue;
        };
        let frame = key.frame.and_then(|f| doc.project.atlas.frame(f));
        let raster = (key.layer.and_then(|l| doc.project.layer(l))).and_then(|l| l.raster());
        if let (false, Some(frame), Some(raster)) = (key.all_bands, frame, raster) {
            let spec = doc.projection(frame.map);
            let key = crate::areas::FrameKey::new(frame, spec, radius);
            jobs.push((frame.id, raster, key));
        }
    }
    let mut levels = crate::color_key::FrameLevels::new();
    for (frame, raster, key) in jobs {
        let Some(map) = state.globe.value_map(raster) else {
            continue;
        };
        let bins = match block && !wait {
            true => state.areas.frame_bins_now(frame, raster, key, map),
            false => state.areas.frame_bins(frame, raster, key, map, wait),
        };
        if let Some(b) = bins.filter(|b| !b.is_empty()) {
            levels.insert((frame, raster), (b.lo, b.hi));
        }
    }
    state.pipeline.set_frame_levels(levels);
    let atlas = &state.doc.project.atlas;
    let project = &state.doc.project;
    state
        .areas
        .retain_frames(|f, r| atlas.frame(f).is_some() && project.raster(r).is_some());
    state.areas.poll(false)
}

/// The rows of a legend, or nothing for a legend with no frame.
pub fn legend_rows(state: &mut AppState, legend: &LegendItem) -> Vec<crate::furniture::LegendRow> {
    let atlas = &state.doc.project.atlas;
    let Some(frame) = legend.frame.and_then(|f| atlas.frame(f)).cloned() else {
        return Vec::new();
    };
    match state.pipeline.projection(&state.doc, frame.map) {
        Ok(p) => crate::furniture::legend_rows(&state.doc, p, &frame, legend),
        Err(_) => Vec::new(),
    }
}

/// Deletes the selected item of furniture and clears the selection.
pub fn delete_item(state: &mut AppState) {
    let Some(id) = state.atlas.item() else {
        return;
    };
    state.doc.project.atlas.remove_furniture(id);
    state.atlas.selection = AtlasSelection::None;
    state.atlas.item_page = None;
    state.atlas.item_images.remove(&id);
}

/// The frames of the open page and their names: the name of the map, with
/// a number if more than one frame shows the map.
pub fn frame_names(state: &AppState) -> Vec<(FrameId, String)> {
    let atlas = &state.doc.project.atlas;
    let page = open_page(state);
    let name = |f: &FrameRecord| {
        atlas
            .map(f.map)
            .map_or_else(String::new, |m| m.name.clone())
    };
    let mut out = Vec::new();
    for (i, f) in page.frames.iter().enumerate() {
        let same = |g: &&FrameRecord| g.map == f.map;
        let count = page.frames.iter().filter(same).count();
        let text = if count > 1 {
            let n = page.frames[..=i].iter().filter(same).count();
            format!("{} {n}", name(f))
        } else {
            name(f)
        };
        out.push((f.id, text));
    }
    out
}

/// The top item of furniture of a page that holds a point in millimeters.
fn item_at(page: &PageRecord, p: Point) -> Option<FurnitureId> {
    let mut items = page.furniture.iter().rev();
    let found = items.find(|f| crate::furniture::rect_of(f).contains(p));
    found.map(|f| f.id)
}

/// The top frame of a page that holds a point in millimeters.
fn frame_at(page: &PageRecord, p: Point) -> Option<FrameId> {
    let mut frames = page.frames.iter().rev();
    frames.find(|f| math::contains(&f.shape, p)).map(|f| f.id)
}

/// The handle of the selected frame whose touch area holds a screen
/// position, and the true screen position of the handle. The nearest handle
/// wins.
fn handle_at(state: &AppState, pos: Pos2) -> Option<(Handle, Pos2)> {
    if state.atlas.handles_of != Some(state.atlas.selection) {
        return None;
    }
    // Inside a small item, the touch areas of the handles cover the body.
    // There a handle takes only a touch near its circle, so the body moves.
    let body = state.atlas.item().and_then(|id| {
        let rec = state.doc.project.atlas.furniture(id)?;
        Some(
            state
                .atlas
                .place?
                .rect_to_screen(crate::furniture::rect_of(rec)),
        )
    });
    let inside = body.is_some_and(|r| r.contains(pos));
    let near = state.atlas.handles.iter().filter(|(_, r)| {
        r.contains(pos) && (!inside || r.center().distance(pos) <= 2.0 * HANDLE_RADIUS)
    });
    let best = near.min_by(|(_, a), (_, b)| {
        let (da, db) = (a.center().distance(pos), b.center().distance(pos));
        da.total_cmp(&db)
    });
    best.map(|(h, r)| (*h, handle_point(state, *h).unwrap_or(r.center())))
}

/// The selected frame if it is the top frame at a screen position.
fn selected_at(
    state: &AppState,
    page: &PageRecord,
    place: PagePlace,
    pos: Pos2,
) -> Option<FrameId> {
    let id = state.atlas.frame()?;
    (frame_at(page, place.to_mm(pos)) == Some(id)).then_some(id)
}

/// The frame whose map a gesture of two fingers and the wheel change: the
/// selected frame under a screen position, with the Move tool. With the
/// other tools, the gestures change the page.
fn frame_gesture(
    state: &AppState,
    page: &PageRecord,
    place: PagePlace,
    pos: Pos2,
) -> Option<FrameId> {
    let moving = state.atlas.tool == AtlasTool::Move;
    selected_at(state, page, place, pos).filter(|_| moving)
}

/// Moves the page on the screen by `d` points.
fn pan_page(state: &mut AppState, d: egui::Vec2) {
    state.atlas.view.offset += d;
    keep_page(state);
}

/// Zooms the page about a screen position.
pub(crate) fn zoom_page(state: &mut AppState, at: Pos2, factor: f64) {
    let Some((fit, _)) = state.atlas.fit else {
        return;
    };
    let view = &mut state.atlas.view;
    let zoom = (view.zoom * factor).clamp(PAGE_ZOOM.0, PAGE_ZOOM.1);
    let f = (zoom / view.zoom) as f32;
    let center = fit.rect.center() + view.offset;
    view.offset = at + (center - at) * f - fit.rect.center();
    view.zoom = zoom;
    keep_page(state);
}

/// Moves the page so that a part of it stays on the canvas.
fn keep_page(state: &mut AppState) {
    let Some((fit, area)) = state.atlas.fit else {
        return;
    };
    let r = fit.viewed(state.atlas.view).rect;
    let keep = |lo: f32, hi: f32, min: f32, max: f32| {
        let k = PAGE_KEEP.min(hi - lo);
        (min + k - hi).max(0.0) + (max - k - lo).min(0.0)
    };
    state.atlas.view.offset += vec2(
        keep(r.left(), r.right(), area.left(), area.right()),
        keep(r.top(), r.bottom(), area.top(), area.bottom()),
    );
}

fn hash_of(value: impl std::fmt::Debug) -> u64 {
    let mut hasher = DefaultHasher::new();
    format!("{value:?}").hash(&mut hasher);
    hasher.finish()
}

/// Draws the open page in the middle of `free` and takes the touches, the
/// pen, and the mouse in `area`.
pub fn canvas(ui: &mut egui::Ui, state: &mut AppState, area: Rect, free: Rect, back: Color32) {
    sync(state);
    let resp = ui.interact(
        area,
        ui.id().with("atlas-canvas"),
        egui::Sense::click_and_drag(),
    );
    state.canvas_size = (f64::from(area.width()), f64::from(area.height()));
    // The pen queue of the globe is not for the page.
    if let Some(queue) = &state.globe.pen.queue {
        queue.take();
    }
    if state.atlas.view_of != Some(state.atlas.page) {
        state.atlas.view = PageView::default();
        state.atlas.view_of = Some(state.atlas.page);
    }
    let fit = PagePlace::fit(open_page(state), free);
    state.atlas.fit = Some((fit, area));
    let ppp = ui.ctx().pixels_per_point();
    let place = fit.viewed(state.atlas.view).snapped(ppp);
    state.atlas.place = Some(place);
    super::globe::measure_keys(ui, state);
    state.atlas.nav.track_taps(ui, area);
    input(ui, state, &resp, place);
    match super::globe::history_input(ui, &mut state.atlas.nav) {
        Some(true) => state.redo(),
        Some(false) => state.undo(),
        None => {}
    }
    sync(state);
    let place = (PagePlace::fit(open_page(state), free).viewed(state.atlas.view)).snapped(ppp);
    state.atlas.place = Some(place);

    let painter = ui.painter_at(area);
    painter.rect_filled(area, 0.0, back);
    let shadow = egui::Shadow {
        offset: [0, 4],
        blur: 18,
        spread: 0,
        color: Color32::from_black_alpha(90),
    };
    painter.add(shadow.as_shape(place.rect, 0.0));
    painter.rect_filled(place.rect, 0.0, paper(open_page(state)));
    frames(ui, state, place, area);
    items(ui, state, place, area);
    layout_grid(ui, state, place, area);
    tissot(ui, state, place, area);
    selection(ui, state, place, area);
    features::paint(ui, state, place, area);
    guides(ui, state, place, area);
    measure::overlay(ui, state, place, area);
}

/// True while a gesture moves the maps, so the frames show their last
/// textures.
pub(crate) fn gesture(ctx: &egui::Context, state: &AppState) -> bool {
    let (down, fingers, now) =
        ctx.input(|i| (i.pointer.any_down(), i.multi_touch().is_some(), i.time));
    let wheel = state.atlas.wheel_at.is_some_and(|t| now - t < WHEEL_REST);
    down || fingers || wheel
}

fn input(ui: &egui::Ui, state: &mut AppState, resp: &egui::Response, place: PagePlace) {
    let page = open_page(state).clone();
    let (any_down, now, alt, shift) = ui.input(|i| {
        let m = i.modifiers;
        (i.pointer.any_down(), i.time, m.alt, m.shift)
    });
    // A touch with a force is a pen. A press with no touch is the mouse.
    ui.input(|i| {
        for event in &i.events {
            match event {
                egui::Event::Touch {
                    phase: egui::TouchPhase::Start,
                    force,
                    ..
                } => {
                    state.atlas.pointer = match force {
                        Some(_) => Pointer::Pen,
                        None => Pointer::Finger,
                    };
                }
                egui::Event::PointerButton { pressed: true, .. } if !i.any_touches() => {
                    state.atlas.pointer = Pointer::Mouse;
                }
                _ => {}
            }
        }
    });
    // A double tap and drag zooms the page where a drag pans it, and a
    // double tap of two fingers zooms the page out. The finger of the drag
    // does nothing else after it moves.
    if let (Some(id), Some(pos)) = (state.atlas.nav.zoom_finger(), state.atlas.nav.zoom_start())
        && !drag_pans_page(state, &page, place, pos)
    {
        state.atlas.nav.forget(id);
    }
    if let Some((at, factor)) = state.atlas.nav.take_zoom() {
        zoom_page(state, at, factor);
    }
    if state.atlas.nav.zooming() {
        state.atlas.drag = None;
        return;
    }
    let mut fingers = ui.input(|i| i.multi_touch());
    let touches = fingers.is_some();
    // In the entered frame of the Select tool, a finger that holds still
    // acts as Shift for the taps of the pen and of the other fingers, and
    // the fingers do not pinch.
    if state.atlas.tool == AtlasTool::Select && state.atlas.entered.is_some() {
        let press = &mut state.atlas.press;
        press.time = now;
        ui.input(|i| {
            for event in &i.events {
                let egui::Event::Touch {
                    id,
                    phase,
                    pos,
                    force,
                    ..
                } = event
                else {
                    continue;
                };
                let pointer = match force {
                    Some(_) => Pointer::Pen,
                    None => Pointer::Finger,
                };
                match phase {
                    egui::TouchPhase::Start if resp.rect.contains(*pos) => {
                        press.down(id.0, *pos, pointer)
                    }
                    egui::TouchPhase::Start => {}
                    egui::TouchPhase::Move => press.moved(id.0, *pos),
                    egui::TouchPhase::End => press.up(id.0, *pos),
                    egui::TouchPhase::Cancel => press.cancel(id.0),
                }
            }
        });
        if press.held().is_some() {
            state.atlas.chorded = true;
        }
        let events = std::mem::take(&mut state.atlas.press.events);
        for event in events {
            if let crate::globe::select::SelectEvent::Tap { pos, add: true, .. } = event
                && let Some(id) = entered_at(state, &page, place, pos)
            {
                features::tap(state, &page, place, pos, true, id);
            }
        }
    }
    if state.atlas.chorded {
        fingers = None;
        if !any_down && !ui.input(|i| i.any_touches()) {
            state.atlas.chorded = false;
        }
    }
    // A second finger on the canvas during the drag of a vertex locks the
    // angle of its edges, and it does not pinch.
    let vertex_drag = matches!(
        state.atlas.drag,
        Some(Drag::Handle(_, Handle::Vertex(_), _))
    );
    if vertex_drag && fingers.is_some() && !state.atlas.fingers {
        state.atlas.held = true;
    }
    state.atlas.lock = shift || (vertex_drag && state.atlas.held && fingers.is_some());
    if state.atlas.held {
        if !any_down && fingers.is_none() {
            state.atlas.held = false;
        }
        fingers = None;
    }
    if fingers.is_some() {
        state.atlas.fingers = true;
    } else {
        state.atlas.pinch = None;
        if !any_down {
            state.atlas.fingers = false;
        }
    }

    // With the Move tool, two fingers move and zoom the map of the selected
    // frame below them. Elsewhere, they move and zoom the page.
    if let Some(touch) = fingers {
        let pinch = match state.atlas.pinch {
            Some(pinch) => Some(pinch),
            None if resp.rect.contains(touch.center_pos) => {
                Some(match frame_gesture(state, &page, place, touch.center_pos) {
                    Some(id) => Pinch::Frame(id),
                    None => Pinch::Page,
                })
            }
            None => None,
        };
        state.atlas.pinch = pinch;
        state.atlas.drag = None;
        if pinch == Some(Pinch::Page) {
            pan_page(state, touch.translation_delta);
            zoom_page(state, touch.center_pos, f64::from(touch.zoom_delta));
        }
        if let Some(Pinch::Frame(id)) = pinch {
            let at = place.to_mm(touch.center_pos);
            let d = touch.translation_delta;
            let d = Vec2::new(f64::from(d.x), f64::from(d.y)) / place.pts_per_mm;
            let factor = f64::from(touch.zoom_delta);
            edit_frame(state, id, |frame, projection| {
                let panned = d != Vec2::ZERO && math::pan(frame, projection, d);
                let zoomed =
                    (factor - 1.0).abs() > 1e-6 && math::zoom(frame, projection, at, factor);
                panned || zoomed
            });
        }
    }

    // The wheel and a pinch of the trackpad zoom the map of the selected
    // frame with the Move tool, or the page, about the pointer.
    if !touches && let Some(pos) = resp.hover_pos() {
        let (scroll, pinch) = ui.input(|i| (i.smooth_scroll_delta.y, i.zoom_delta()));
        let factor = (f64::from(scroll) * 0.002).exp() * f64::from(pinch);
        let at = place.to_mm(pos);
        if (factor - 1.0).abs() > 1e-4 {
            match frame_gesture(state, &page, place, pos) {
                Some(id) => {
                    if edit_frame(state, id, |f, p| math::zoom(f, p, at, factor)) {
                        state.atlas.wheel_at = Some(now);
                    }
                }
                None => {
                    zoom_page(state, pos, factor);
                    state.atlas.wheel_at = Some(now);
                }
            }
        }
        state.cursor_lonlat = frame_at(&page, at).and_then(|id| {
            let frame = page.frames.iter().find(|f| f.id == id)?;
            let projection = state.pipeline.projection(&state.doc, frame.map).ok()?;
            let vt = math::frame_transform(projection, frame, place.target());
            let q = Point::new(f64::from(pos.x), f64::from(pos.y));
            projection.inverse(vt.from_page(q))
        });
    } else {
        state.cursor_lonlat = None;
    }
    if let Some(at) = state.atlas.wheel_at
        && now - at < WHEEL_REST
    {
        ui.ctx()
            .request_repaint_after(std::time::Duration::from_secs_f64(WHEEL_REST));
    }

    if resp.drag_started() {
        let origin = ui.input(|i| i.pointer.press_origin());
        state.atlas.drag = origin.map(|pos| start_drag(state, &page, place, pos, alt));
        state.atlas.drag_last = origin.unwrap_or_default();
    }
    if resp.dragged()
        && fingers.is_none()
        && !state.atlas.fingers
        && let Some(drag) = state.atlas.drag
        && let Some(pos) = resp.interact_pointer_pos()
        // The release of the first finger can come after the second finger
        // is up, so a step with no move keeps the last position.
        && pos != state.atlas.drag_last
    {
        let d = pos - std::mem::replace(&mut state.atlas.drag_last, pos);
        if drag == Drag::Page {
            pan_page(state, d);
        } else {
            let d = Vec2::new(f64::from(d.x), f64::from(d.y)) / place.pts_per_mm;
            drag_to(state, drag, place, pos, d);
        }
    }
    if resp.drag_stopped() || !any_down || state.atlas.drag.is_none() {
        if let Some(Drag::Draw(start)) = state.atlas.drag {
            draw_end(state, place, start, state.atlas.drag_last);
        }
        if let Some(Drag::Box(start)) = state.atlas.drag {
            let rect = Rect::from_two_pos(start, state.atlas.drag_last);
            if state.atlas.tool == AtlasTool::Select {
                if let Some(id) = state.atlas.entered {
                    let add = shift || state.select_add;
                    features::select_box(state, &page, place, id, rect, add);
                }
            } else {
                select_box(state, place, rect);
            }
        }
        state.atlas.drag = None;
        state.atlas.guides.clear();
    }

    // A second quick tap off the page fits the page to the screen. With the
    // Select tool, a second quick tap on a frame enters it.
    if state.atlas.tool == AtlasTool::Measure {
        measure::input(ui, state, resp, &page, place);
    } else if resp.clicked()
        && !state.atlas.chorded
        && let Some(pos) = resp.interact_pointer_pos()
    {
        let last = state.atlas.last_tap.replace((now, pos));
        let quick = last.is_some_and(|(t, _)| now - t < DOUBLE_TAP);
        let again = quick && last.is_some_and(|(_, p)| p.distance(pos) < 12.0);
        let before = state.atlas.selection;
        tap(state, &page, place, pos, shift);
        let at = place.to_mm(pos);
        if again && !place.rect.contains(pos) {
            state.atlas.view = PageView::default();
            state.atlas.last_tap = None;
        // The first tap can open the panel of the frame and move the page,
        // so the second tap needs only to be quick and on the same frame.
        } else if quick
            && state.atlas.selection == before
            && state.atlas.tool == AtlasTool::Select
            && state.atlas.entered.is_none()
            && let Some(id) = state.atlas.frame()
            && item_at(&page, at).is_none()
            && frame_at(&page, at) == Some(id)
        {
            enter_frame(state, id);
            features::tap(state, &page, place, pos, shift || state.select_add, id);
            state.atlas.last_tap = None;
        }
    }

    let typing = ui.ctx().memory(|m| m.focused().is_some());
    let delete =
        ui.input(|i| i.key_pressed(egui::Key::Delete) || i.key_pressed(egui::Key::Backspace));
    let escape = ui.input(|i| i.key_pressed(egui::Key::Escape));
    match state.atlas.tool {
        _ if typing => {}
        AtlasTool::Frame | AtlasTool::Furniture(_) => {
            clip::keys(ui, state);
            if delete {
                delete_selection(state);
            }
            if escape {
                clear_selection(state);
            }
        }
        AtlasTool::Pan | AtlasTool::Move if escape => clear_selection(state),
        // In an entered frame, Delete and Backspace do nothing, because the
        // Atlas workspace does not edit the features.
        AtlasTool::Select if state.atlas.entered.is_some() => {
            if escape {
                exit_frame(state);
            }
        }
        AtlasTool::Select => {
            clip::keys(ui, state);
            if delete {
                delete_selection(state);
            }
            if escape {
                deselect(state);
            }
        }
        AtlasTool::Vertex => {
            if delete {
                delete_vertices(state);
            }
            if escape {
                deselect(state);
            }
        }
        _ => {}
    }
}

/// The end of a drag on the paper: a frame with the Frame tool, or an item
/// of furniture with a furniture tool, in the rectangle of the drag.
fn draw_end(state: &mut AppState, place: PagePlace, start: Pos2, end: Pos2) {
    let (a, b) = (place.to_mm(start), place.to_mm(end));
    let rect = [a.x, a.y, b.x, b.y];
    match state.atlas.tool {
        AtlasTool::Frame => {
            add_frame_in(state, rect);
        }
        AtlasTool::Furniture(kind) => {
            add_item_in(state, kind, rect);
        }
        _ => {}
    }
}

/// Selects the vertices of the selected frame inside a screen rectangle.
fn select_box(state: &mut AppState, place: PagePlace, rect: Rect) {
    let Some(frame) = state
        .atlas
        .frame()
        .and_then(|id| state.doc.project.atlas.frame(id))
    else {
        return;
    };
    let inside = math::vertex_handles(&frame.shape).into_iter();
    let inside = inside.filter_map(|(handle, p)| match handle {
        Handle::Vertex(v) if rect.contains(place.to_screen(p)) => Some(v),
        _ => None,
    });
    state.atlas.vertices = inside.collect();
}

/// Clears the selected vertices, or else the selection. With the Select
/// tool, it clears the selected frame or item, and then the selected
/// features. In an entered frame, it clears the selected features.
pub fn deselect(state: &mut AppState) {
    if state.atlas.tool == AtlasTool::Select {
        if state.atlas.entered.is_some() || state.atlas.selection == AtlasSelection::None {
            state.set_feature_selection(Vec::new());
        } else {
            state.atlas.selection = AtlasSelection::None;
        }
    } else if state.atlas.vertices.is_empty() {
        state.atlas.selection = AtlasSelection::None;
    } else {
        state.atlas.vertices.clear();
    }
}

/// True if a frame or an item of furniture is selected.
pub fn has_selection(state: &AppState) -> bool {
    state.atlas.frame().is_some() || state.atlas.item().is_some()
}

/// Clears the selection and the selected vertices.
pub fn clear_selection(state: &mut AppState) {
    state.atlas.selection = AtlasSelection::None;
    state.atlas.vertices.clear();
}

/// Selects a frame and enters it with the Select tool.
pub fn enter_frame(state: &mut AppState, id: FrameId) {
    state.atlas.selection = AtlasSelection::Frame(id);
    state.atlas.entered = Some(id);
    state.atlas.vertices.clear();
}

/// Exits the entered frame. The frame stays selected.
pub fn exit_frame(state: &mut AppState) {
    state.atlas.entered = None;
    state.pad.selectable = false;
}

/// The entered frame, if it is the top element at `pos`.
fn entered_at(state: &AppState, page: &PageRecord, place: PagePlace, pos: Pos2) -> Option<FrameId> {
    let at = place.to_mm(pos);
    let id = state.atlas.entered?;
    (item_at(page, at).is_none() && frame_at(page, at) == Some(id)).then_some(id)
}

/// Deletes the selected frame or the selected item of furniture.
pub fn delete_selection(state: &mut AppState) {
    if state.atlas.frame().is_some() {
        delete_frame(state);
    } else {
        delete_item(state);
    }
}

/// Deletes the selected frame and clears the selection. The items of
/// furniture of the frame link to the largest frame that stays on the page.
pub fn delete_frame(state: &mut AppState) {
    let Some(id) = state.atlas.frame() else {
        return;
    };
    let atlas = &mut state.doc.project.atlas;
    let page = atlas.page_of_frame(id);
    atlas.remove_frame(id);
    if let Some(page) = page {
        let to = atlas.page(page).and_then(largest_frame);
        atlas.relink_furniture(page, id, to);
    }
    state.doc.project.atlas.prune_maps();
    state.atlas.selection = AtlasSelection::None;
    state.atlas.vertices.clear();
    state.atlas.tiles.retain(|f| f != id);
}

/// True if "Delete vertex" can delete the selected vertices: the outer
/// ring keeps 3 vertices.
pub fn can_delete_vertices(state: &AppState) -> bool {
    let frame = state.atlas.frame();
    let frame = frame.and_then(|id| state.doc.project.atlas.frame(id));
    let vertices = &state.atlas.vertices;
    frame.is_some_and(|f| math::can_remove_vertices(&f.shape, vertices))
}

/// Deletes the selected vertices of the selected frame. A rectangle
/// becomes a polygon in the same edit.
pub fn delete_vertices(state: &mut AppState) -> bool {
    let Some(id) = state.atlas.frame() else {
        return false;
    };
    let vertices = state.atlas.vertices.clone();
    let deleted = edit_frame(state, id, |f, _| {
        let mut shape = math::to_polygon(&f.shape);
        let deleted = math::remove_vertices(&mut shape, &vertices);
        f.shape = shape;
        deleted
    });
    if deleted {
        state.atlas.vertices.clear();
    }
    deleted
}

/// The drag of the Frame tool and of the Select tool. A drag on a handle of
/// the selected element resizes it, and a drag on an element selects it
/// and moves it. With `draw`, a drag on the empty paper draws a frame, and
/// else it moves the page.
fn element_drag(
    state: &mut AppState,
    page: &PageRecord,
    place: PagePlace,
    pos: Pos2,
    draw: bool,
) -> Drag {
    let at = place.to_mm(pos);
    if let (Some(id), Some((handle, center))) = (state.atlas.item(), handle_at(state, pos)) {
        return match handle {
            Handle::Resize(i) => Drag::ItemHandle(id, i, place.to_mm(center) - at),
            _ => Drag::Idle,
        };
    }
    if let Some(rec) = item_at(page, at).and_then(|id| page.furniture.iter().find(|f| f.id == id)) {
        state.atlas.selection = AtlasSelection::Item(rec.id);
        state.atlas.vertices.clear();
        let grab = crate::furniture::rect_of(rec).origin() - at;
        return Drag::Item(rec.id, grab);
    }
    if let (Some(id), Some((handle, center))) = (state.atlas.frame(), handle_at(state, pos)) {
        return Drag::Handle(id, handle, place.to_mm(center) - at);
    }
    match frame_at(page, at) {
        Some(id) => {
            if state.atlas.frame() != Some(id) {
                state.atlas.vertices.clear();
            }
            state.atlas.selection = AtlasSelection::Frame(id);
            let corner = page.frames.iter().find(|f| f.id == id);
            let corner = corner.map_or(at, |f| math::shape_bbox(&f.shape).origin());
            Drag::Body(id, corner - at)
        }
        // A drag on the empty paper draws a frame.
        None if draw && place.rect.contains(pos) => Drag::Draw(pos),
        None => Drag::Page,
    }
}

/// True if a drag of a finger from `pos` pans the page, as `start_drag`
/// decides.
fn drag_pans_page(state: &AppState, page: &PageRecord, place: PagePlace, pos: Pos2) -> bool {
    let at = place.to_mm(pos);
    let handle = handle_at(state, pos).is_some();
    match state.atlas.tool {
        AtlasTool::Move => selected_at(state, page, place, pos).is_none(),
        AtlasTool::Pan | AtlasTool::Measure => true,
        AtlasTool::Select if state.atlas.entered.is_some() => true,
        AtlasTool::Select => {
            let selected = match state.atlas.selection {
                AtlasSelection::Item(id) => item_at(page, at) == Some(id),
                AtlasSelection::Frame(id) => {
                    item_at(page, at).is_none() && frame_at(page, at) == Some(id)
                }
                _ => false,
            };
            !selected && !handle
        }
        AtlasTool::Vertex => !handle,
        AtlasTool::Frame | AtlasTool::Furniture(_) => !handle && !place.rect.contains(pos),
    }
}

fn start_drag(
    state: &mut AppState,
    page: &PageRecord,
    place: PagePlace,
    pos: Pos2,
    alt: bool,
) -> Drag {
    if state.atlas.fingers {
        return Drag::Idle;
    }
    let at = place.to_mm(pos);
    let under = frame_at(page, at);
    match state.atlas.tool {
        AtlasTool::Move => match selected_at(state, page, place, pos) {
            Some(id) if alt => {
                let frame = page.frames.iter().find(|f| f.id == id);
                let anchor = frame.map_or(at, |f| math::anchor(&f.shape));
                Drag::Rotate(id, angle(anchor, at))
            }
            Some(id) => Drag::Pan(id),
            None => Drag::Page,
        },
        AtlasTool::Pan | AtlasTool::Measure => Drag::Page,
        AtlasTool::Select if state.atlas.entered.is_some() => match state.atlas.pointer {
            Pointer::Finger => Drag::Page,
            Pointer::Pen | Pointer::Mouse => Drag::Box(pos),
        },
        // A finger moves only the selected element, and else it pans the
        // page.
        AtlasTool::Select if state.atlas.pointer == Pointer::Finger => {
            let selected = match state.atlas.selection {
                AtlasSelection::Item(id) => item_at(page, at) == Some(id),
                AtlasSelection::Frame(id) => item_at(page, at).is_none() && under == Some(id),
                _ => false,
            };
            if selected || handle_at(state, pos).is_some() {
                element_drag(state, page, place, pos, false)
            } else {
                Drag::Page
            }
        }
        AtlasTool::Select => element_drag(state, page, place, pos, false),
        AtlasTool::Vertex => {
            let grabbed = handle_at(state, pos);
            if let (Some(id), Some((Handle::Vertex(v), center))) = (state.atlas.frame(), grabbed) {
                // A selected vertex moves the selection, and another vertex
                // moves alone.
                if !state.atlas.vertices.contains(&v) {
                    state.atlas.vertices = vec![v];
                }
                return Drag::Handle(id, Handle::Vertex(v), place.to_mm(center) - at);
            }
            match state.atlas.pointer {
                Pointer::Finger => Drag::Page,
                Pointer::Pen | Pointer::Mouse => Drag::Box(pos),
            }
        }
        AtlasTool::Frame => element_drag(state, page, place, pos, true),
        AtlasTool::Furniture(_) => {
            // A handle of the selected item resizes it.
            if let (Some(id), Some((Handle::Resize(i), center))) =
                (state.atlas.item(), handle_at(state, pos))
            {
                return Drag::ItemHandle(id, i, place.to_mm(center) - at);
            }
            if place.rect.contains(pos) {
                Drag::Draw(pos)
            } else {
                Drag::Page
            }
        }
    }
}

/// The snap targets of the open page for a drag of a frame or an item of
/// furniture. `None` if snapping is off.
fn snap_targets(
    state: &AppState,
    moving: impl Into<page_snap::Dragged>,
) -> Option<page_snap::Targets> {
    if !state.atlas.snap {
        return None;
    }
    let grid = &state.doc.project.atlas.grid;
    let spacing = grid.on.then_some(grid.spacing_mm);
    Some(page_snap::targets(open_page(state), moving, None, spacing))
}

/// The vertices of a shape other than `moving`.
fn other_vertices(shape: &FrameShape, moving: &[Vertex]) -> Vec<Point> {
    let rings = shape.rings();
    let all = rings.iter().enumerate().flat_map(|(r, ring)| {
        let ring = ring.iter().enumerate();
        ring.map(move |(i, &[x, y])| ((r, i), Point::new(x, y)))
    });
    all.filter(|(at, _)| !moving.contains(at))
        .map(|(_, p)| p)
        .collect()
}

/// The vertices before and after a vertex in its ring.
fn neighbors(shape: &FrameShape, (r, i): Vertex) -> Vec<Point> {
    let rings = shape.rings();
    let Some(ring) = rings.get(r).filter(|ring| ring.len() > 1 && i < ring.len()) else {
        return Vec::new();
    };
    let n = ring.len();
    let at = |k: usize| Point::new(ring[k][0], ring[k][1]);
    vec![at((i + n - 1) % n), at((i + 1) % n)]
}

/// The angle of a point about a center, in degrees clockwise on the page.
fn angle(center: Point, p: Point) -> f64 {
    (p.y - center.y).atan2(p.x - center.x).to_degrees()
}

fn drag_to(state: &mut AppState, drag: Drag, place: PagePlace, pos: Pos2, d: Vec2) {
    let at = place.to_mm(pos);
    match drag {
        Drag::Handle(id, handle, grab) => {
            let to = at + grab;
            let targets = snap_targets(state, id);
            let reach = state.globe.snap.distance / place.pts_per_mm;
            let lock = state.atlas.lock;
            let moving = match handle {
                Handle::Vertex(v) if state.atlas.vertices.contains(&v) => {
                    state.atlas.vertices.clone()
                }
                Handle::Vertex(v) => vec![v],
                Handle::Resize(_) => Vec::new(),
            };
            let mut guides = Vec::new();
            edit_frame(state, id, |f, _| match handle {
                Handle::Resize(i) => {
                    let mut raw = f.shape.clone();
                    math::resize(&mut raw, i, to);
                    let Some(t) = &targets else {
                        return math::resize(&mut f.shape, i, to);
                    };
                    let b = math::shape_bbox(&raw);
                    let (r, g) = page_snap::snap_rect(b, page_snap::Moving::Handle(i), t, reach);
                    guides = g;
                    let snapped = FrameShape::Rectangle([r.x0, r.y0, r.x1, r.y1]);
                    let corner = math::handles(&snapped)[i].1;
                    math::resize(&mut f.shape, i, corner)
                }
                Handle::Vertex(v) => {
                    // The first edit of a rectangle makes it a polygon.
                    let mut shape = math::to_polygon(&f.shape);
                    let near = neighbors(&shape, v);
                    let targets = targets.clone().map(|mut t| {
                        t.align = other_vertices(&shape, &moving);
                        t
                    });
                    let (to, g) = match (&targets, lock && !near.is_empty()) {
                        (t, true) => page_snap::lock_angle(to, &near, t.as_ref(), reach),
                        (Some(t), false) => page_snap::snap_point(to, t, reach),
                        (None, false) => (to, Vec::new()),
                    };
                    guides = g;
                    let rings = shape.rings();
                    let Some(&[x, y]) = rings.get(v.0).and_then(|ring| ring.get(v.1)) else {
                        return false;
                    };
                    // Only the dragged vertex snaps, and the others move by
                    // the same distance.
                    let d = to - Point::new(x, y);
                    if d == Vec2::ZERO {
                        return false;
                    }
                    for &(r, i) in &moving {
                        if let Some(&[x, y]) = rings.get(r).and_then(|ring| ring.get(i)) {
                            math::move_vertex(&mut shape, (r, i), Point::new(x, y) + d);
                        }
                    }
                    f.shape = shape;
                    true
                }
            });
            state.atlas.guides = guides;
        }
        Drag::Body(id, grab) => {
            let targets = snap_targets(state, id);
            let reach = state.globe.snap.distance / place.pts_per_mm;
            let mut guides = Vec::new();
            edit_frame(state, id, |f, _| {
                let b = math::shape_bbox(&f.shape);
                let raw = b.with_origin(at + grab);
                let r = match &targets {
                    Some(t) => {
                        let (r, g) = page_snap::snap_rect(raw, page_snap::Moving::Body, t, reach);
                        guides = g;
                        r
                    }
                    None => raw,
                };
                let d = r.origin() - b.origin();
                math::move_shape(&mut f.shape, d);
                d != Vec2::ZERO
            });
            state.atlas.guides = guides;
        }
        Drag::Pan(id) => {
            if d != Vec2::ZERO {
                edit_frame(state, id, |f, p| math::pan(f, p, d));
            }
        }
        Drag::Rotate(id, last) => {
            let Some(anchor) = state
                .doc
                .project
                .atlas
                .frame(id)
                .map(|f| math::anchor(&f.shape))
            else {
                return;
            };
            let now = angle(anchor, at);
            let degrees = (now - last + 180.0).rem_euclid(360.0) - 180.0;
            edit_frame(state, id, |f, p| math::rotate(f, p, anchor, degrees));
            state.atlas.drag = Some(Drag::Rotate(id, now));
        }
        Drag::ItemHandle(id, i, grab) => {
            let targets = snap_targets(state, id);
            let reach = state.globe.snap.distance / place.pts_per_mm;
            let mut guides = Vec::new();
            edit_item(state, id, |rec| {
                let mut shape = FrameShape::Rectangle(rec.rect);
                let mut to = at + grab;
                if let Some(t) = &targets {
                    let mut raw = shape.clone();
                    math::resize(&mut raw, i, to);
                    let b = math::shape_bbox(&raw);
                    let (r, g) = page_snap::snap_rect(b, page_snap::Moving::Handle(i), t, reach);
                    guides = g;
                    let snapped = FrameShape::Rectangle([r.x0, r.y0, r.x1, r.y1]);
                    to = math::handles(&snapped)[i].1;
                }
                let done = math::resize(&mut shape, i, to);
                if let FrameShape::Rectangle(r) = shape {
                    rec.rect = r;
                }
                done
            });
            state.atlas.guides = guides;
        }
        Drag::Item(id, grab) => {
            let targets = snap_targets(state, id);
            let reach = state.globe.snap.distance / place.pts_per_mm;
            let mut guides = Vec::new();
            edit_item(state, id, |rec| {
                let b = crate::furniture::rect_of(rec);
                let raw = b.with_origin(at + grab);
                let r = match &targets {
                    Some(t) => {
                        let (r, g) = page_snap::snap_rect(raw, page_snap::Moving::Body, t, reach);
                        guides = g;
                        r
                    }
                    None => raw,
                };
                let d = r.origin() - b.origin();
                if d == Vec2::ZERO {
                    return false;
                }
                rec.rect = [b.x0 + d.x, b.y0 + d.y, b.x1 + d.x, b.y1 + d.y];
                true
            });
            state.atlas.guides = guides;
        }
        Drag::Page | Drag::Box(_) | Drag::Draw(_) | Drag::Idle => {}
    }
}

/// A tap of the Vertex tool selects a vertex of the selected frame, adds a
/// vertex on an edge, or selects a frame. A tap on empty page clears the
/// selected vertices, and a second tap clears the selection.
fn vertex_tap(state: &mut AppState, page: &PageRecord, place: PagePlace, pos: Pos2) {
    state.atlas.sizes = false;
    let at = place.to_mm(pos);
    if let Some(id) = state.atlas.frame() {
        if let Some((Handle::Vertex(v), _)) = handle_at(state, pos) {
            state.atlas.vertices = vec![v];
            return;
        }
        let shape = page.frames.iter().find(|f| f.id == id).map(|f| &f.shape);
        let reach = f64::from(HANDLE_TARGET / 2.0) / place.pts_per_mm;
        if let Some((v, on)) = shape.and_then(|s| math::edge_at(s, at, reach)) {
            let mut new = None;
            edit_frame(state, id, |f, _| {
                let mut shape = math::to_polygon(&f.shape);
                new = math::insert_vertex(&mut shape, v, on);
                f.shape = shape;
                new.is_some()
            });
            if let Some(v) = new {
                state.atlas.vertices = vec![v];
            }
            return;
        }
    }
    match frame_at(page, at) {
        Some(id) => {
            state.atlas.selection = AtlasSelection::Frame(id);
            state.atlas.vertices.clear();
        }
        None => deselect(state),
    }
}

/// A tap selects an item, a frame, the page, or nothing. In the entered
/// frame of the Select tool, it selects the feature under it, and with
/// Shift it adds the feature to the selection or takes it out. With a
/// furniture tool, a tap on the page puts an item there. With the Pan tool,
/// a tap does not select the page.
fn tap(state: &mut AppState, page: &PageRecord, place: PagePlace, pos: Pos2, shift: bool) {
    if state.atlas.tool == AtlasTool::Select {
        if let Some(id) = entered_at(state, page, place, pos) {
            let add = shift || state.select_add;
            features::tap(state, page, place, pos, add, id);
            return;
        }
        state.atlas.entered = None;
    }
    if state.atlas.tool == AtlasTool::Vertex {
        vertex_tap(state, page, place, pos);
        return;
    }
    let places = matches!(
        state.atlas.tool,
        AtlasTool::Frame | AtlasTool::Select | AtlasTool::Furniture(_)
    );
    if places && handle_at(state, pos).is_some() {
        return;
    }
    let at = place.to_mm(pos);
    if let AtlasTool::Furniture(kind) = state.atlas.tool {
        if place.rect.contains(pos) {
            add_item_at(state, kind, [at.x, at.y]);
        }
        return;
    }
    state.atlas.vertices.clear();
    state.atlas.sizes = false;
    if let Some(id) = item_at(page, at) {
        state.atlas.selection = AtlasSelection::Item(id);
        return;
    }
    state.atlas.selection = match frame_at(page, at) {
        Some(id) => AtlasSelection::Frame(id),
        None if place.rect.contains(pos) && state.atlas.tool != AtlasTool::Pan => {
            AtlasSelection::Page
        }
        None => AtlasSelection::None,
    };
}

/// The layers that a map draws, from the bottom, as
/// `raster_style::frame_items` gives them, and `true` if the globe holds
/// one of its raster layers or image layers.
fn map_items(state: &AppState, map: MapId) -> (Vec<FrameItem>, bool) {
    let items = crate::raster_style::frame_items(&state.doc, map);
    let held = items.iter().any(|item| match item {
        FrameItem::Raster(id, _) => state.globe.holds(*id),
        FrameItem::Image(id, _) => state.globe.holds_image(*id),
        FrameItem::Cut => false,
    });
    (items, held)
}

/// A rectangle grown to whole physical pixels. A texture on whole pixels
/// stays sharp, so a line has the same width at each angle.
fn snap(rect: Rect, ppp: f32) -> Rect {
    let to_points = |v: f32| v / ppp;
    Rect::from_min_max(
        pos2(
            to_points((rect.min.x * ppp).floor()),
            to_points((rect.min.y * ppp).floor()),
        ),
        pos2(
            to_points((rect.max.x * ppp).ceil()),
            to_points((rect.max.y * ppp).ceil()),
        ),
    )
}

/// The pixels of the part of a frame on the canvas: the left, the top, the
/// width, and the height. The pixels cover `shown`.
fn pixel_rect(shown: Rect, ppp: f32) -> [u32; 4] {
    let (x0, y0) = ((shown.min.x * ppp).round(), (shown.min.y * ppp).round());
    let (x1, y1) = ((shown.max.x * ppp).round(), (shown.max.y * ppp).round());
    let side = |a: f32, b: f32| (b - a).clamp(1.0, 8192.0) as u32;
    [
        x0.max(0.0) as u32,
        y0.max(0.0) as u32,
        side(x0, x1),
        side(y0, y1),
    ]
}

/// The mesh of the projection of a map, on a sphere of radius 1.
fn mesh_of(state: &mut AppState, spec: ProjectionSpec) -> Option<Arc<FlatMesh>> {
    if let Some((_, mesh)) = state.atlas.meshes.iter().find(|(of, _)| *of == spec) {
        return Some(mesh.clone());
    }
    let projection = Projection::new(spec, 1.0).ok()?;
    let mesh = Arc::new(FlatMesh::new(&projection));
    if state.atlas.meshes.len() >= 8 {
        state.atlas.meshes.remove(0);
    }
    state.atlas.meshes.push((spec, mesh.clone()));
    Some(mesh)
}

/// The shape of a frame as pixels of coverage, for the target of the frame.
/// A target inside the shape needs no mask.
fn shape_mask(
    state: &mut AppState,
    frame: &FrameRecord,
    (region, frame_break): (Option<&FrameBreakRegion>, u64),
    place: PagePlace,
    rect: [u32; 4],
    ppp: f32,
) -> Option<Arc<Mask>> {
    let [x, y, w, h] = rect;
    let to_pixels = |p: &[f64; 2]| {
        let q = place.to_screen(Point::new(p[0], p[1])) * ppp;
        Point::new(f64::from(q.x), f64::from(q.y))
    };
    let rings: Vec<Vec<Point>> = match region {
        Some(r) => (r.region.iter())
            .map(|r| r.iter().map(|p| to_pixels(&[p.x, p.y])).collect())
            .collect(),
        None => (frame.shape.rings().iter())
            .map(|r| r.iter().map(to_pixels).collect())
            .collect(),
    };
    let target = kurbo::Rect::new(
        f64::from(x),
        f64::from(y),
        f64::from(x + w),
        f64::from(y + h),
    );
    // The antialiased edge of the shape is one pixel wide.
    if covers(&rings, target.inflate(1.0, 1.0)) {
        state.atlas.masks.remove(&frame.id);
        return None;
    }
    let key = hash_of((
        &frame.shape,
        place.target(),
        rect,
        ppp.to_bits(),
        frame_break,
    ));
    if let Some((of, mask)) = state.atlas.masks.get(&frame.id)
        && *of == key
    {
        return Some(mask.clone());
    }
    let top_left = vec2(x as f32, y as f32) / ppp;
    let origin = place.rect.min - top_left;
    let target = FrameTarget {
        origin: Point::new(f64::from(origin.x), f64::from(origin.y)),
        pts_per_mm: place.pts_per_mm,
    };
    let size = (f64::from(w) / f64::from(ppp), f64::from(h) / f64::from(ppp));
    let list = crate::pipeline::Pipeline::frame_mask(frame, region, target, size);
    let image = vale_render::render_rgba(&list, f64::from(ppp)).ok()?;
    let alpha: Vec<u8> = image
        .data
        .as_chunks::<4>()
        .0
        .iter()
        .map(|px| px[3])
        .collect();
    let size = [image.width as u32, image.height as u32];
    state.atlas.mask_count += 1;
    let mask = Arc::new(Mask {
        id: state.atlas.mask_count,
        size,
        alpha,
    });
    state.atlas.masks.insert(frame.id, (key, mask.clone()));
    Some(mask)
}

/// Whether the rings cover the whole rectangle, with the even-odd rule.
fn covers(rings: &[Vec<Point>], rect: kurbo::Rect) -> bool {
    let edges = || {
        let pairs = rings
            .iter()
            .flat_map(|r| r.iter().zip(r.iter().cycle().skip(1)));
        pairs.map(|(a, b)| (*a, *b))
    };
    // When no edge goes into the rectangle, the rectangle is all inside or
    // all outside, as its middle is.
    if edges().any(|(a, b)| segment_touches(a, b, rect)) {
        return false;
    }
    let c = rect.center();
    let crossings = edges()
        .filter(|(a, b)| (a.y > c.y) != (b.y > c.y))
        .filter(|(a, b)| c.x < a.x + (c.y - a.y) / (b.y - a.y) * (b.x - a.x))
        .count();
    crossings % 2 == 1
}

/// Whether a part of the segment from `a` to `b` is in the rectangle.
fn segment_touches(a: Point, b: Point, rect: kurbo::Rect) -> bool {
    // The part of the segment `a + t * (b - a)` in the rectangle has `t`
    // from `t0` to `t1`.
    let d = b - a;
    let (mut t0, mut t1) = (0.0f64, 1.0f64);
    for (p, q) in [
        (-d.x, a.x - rect.x0),
        (d.x, rect.x1 - a.x),
        (-d.y, a.y - rect.y0),
        (d.y, rect.y1 - a.y),
    ] {
        if p == 0.0 {
            if q < 0.0 {
                return false;
            }
            continue;
        }
        let t = q / p;
        if p < 0.0 {
            t0 = t0.max(t);
        } else {
            t1 = t1.min(t);
        }
    }
    t0 <= t1
}

/// Composes the display lists of the frames that changed, renders their
/// missing tiles, and paints each frame of the page.
fn frames(ui: &egui::Ui, state: &mut AppState, place: PagePlace, area: Rect) {
    let page = open_page(state).clone();
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let moving = gesture(ui.ctx(), state);
    let primary = state.atlas.frame().or(page.frames.first().map(|f| f.id));
    let target = place.target();
    let painter = ui.painter_at(area);
    // The copies of the raster layers arrive on the GPU while the globe
    // advances.
    if state.globe.advance(std::time::Instant::now()) {
        ctx.request_repaint();
    }
    if state.atlas.raster_masks.poll(&mut state.pipeline) {
        ctx.request_repaint();
    }
    let radius = state.doc.project.world.radius_km * 1000.0;
    let mut placed: Vec<Shown> = Vec::new();
    let mut draws: Vec<FrameDraw> = Vec::new();
    let mut masked: Vec<MaskedFrame> = Vec::new();
    for frame in &page.frames {
        let Some(map) = state.doc.project.atlas.map(frame.map) else {
            continue;
        };
        let (layers, layered) = map_items(state, frame.map);
        let cuts = match layered {
            true => crate::raster_style::frame_cuts(&state.doc, frame.map),
            false => Vec::new(),
        };
        let masks: Vec<_> = (frame_raster_masks(&state.doc, frame).into_iter())
            .filter(|(_, mask)| state.globe.holds(mask.raster))
            .collect();
        let region = state.pipeline.frame_break(&state.doc, frame);
        let frame_break = frame_break_key(frame, region.as_deref());
        let content = hash_of((
            map,
            state.map_generation,
            frame.map,
            &frame.graticule,
            (
                neatline_key(&frame.neatline),
                neatline_key(&frame.world_outline),
            ),
            &frame.border,
            page.paper,
            ppp.to_bits(),
            (layered, &cuts, frame_break),
            state.atlas.raster_masks.number(frame.id),
            state.pipeline.lod().arrived(),
            state.pipeline.rasters().arrived(),
        ));
        // The neatline reaches out of the shape by half its width, and a
        // sharp corner reaches further. The edge labels outside the shape
        // reach further. The reach is in page points.
        let neatline = if frame.neatline.on {
            frame.neatline.width
        } else {
            0.0
        };
        let labels = crate::edge_labels::outside_reach(frame, &mut state.fonts);
        let band = crate::frame_border::reach(frame);
        let mut reach = neatline.max(labels).max(band);
        if region.is_some() {
            reach = reach.max(frame.frame_break.distance_mm * PT_PER_MM);
        }
        let on_screen = (reach * place.pts_per_mm / PT_PER_MM) as f32;
        let shown = snap(
            place
                .rect_to_screen(math::shape_bbox(&frame.shape))
                .expand(on_screen)
                .intersect(area),
            ppp,
        );
        if !shown.is_positive() {
            continue;
        }
        let geometry = hash_of((&frame.shape, frame.center, frame.scale, frame.rotation));
        let Ok(projection) = state.pipeline.projection(&state.doc, frame.map) else {
            continue;
        };
        let vt = math::frame_transform(projection, frame, target);
        let in_page = math::frame_transform(projection, frame, PAGE_POINTS);
        // While a gesture moves a frame or its map, the frame keeps its
        // lists, and its tiles move with the map.
        let rebuild = state
            .atlas
            .tiles
            .lists(frame.id)
            .is_none_or(|l| l.content != content || (l.geometry != geometry && !moving));
        if rebuild {
            let keys = (content, geometry);
            let primary = primary == Some(frame.id);
            // The lists stay at each zoom, so the vector layers have the
            // level for the highest zoom of the page.
            let fit = place.pts_per_mm / state.atlas.view.zoom;
            let finest = f64::from(ppp) * fit * PAGE_ZOOM.1 / PT_PER_MM;
            let detail = FrameDetail::Screen(finest);
            build_lists(
                state,
                frame,
                keys,
                reach,
                in_page,
                detail,
                (primary, layered),
            );
        }
        let spec = state.doc.projection(frame.map);
        let mesh = if layered || !masks.is_empty() {
            mesh_of(state, spec)
        } else {
            None
        };
        if let Some(mesh) = mesh {
            if !masks.is_empty() {
                let hidden = crate::raster_style::hidden_looks(&state.doc, frame.map);
                let looks = (layers.clone(), hidden);
                let needed = place.pixels_per_page_point(ppp);
                let capture = mask_capture(state, frame, in_page, mesh.clone(), looks, needed);
                let masks = (masks.into_iter())
                    .map(|(layer, mask)| {
                        let key = mask_key(state, frame, &mask);
                        (layer, mask, key)
                    })
                    .collect();
                masked.push((frame.clone(), capture, masks));
            }
            if layered {
                let rect = pixel_rect(shown, ppp);
                let mask = shape_mask(
                    state,
                    frame,
                    (region.as_deref(), frame_break),
                    place,
                    rect,
                    ppp,
                );
                let [x, y, ..] = rect;
                let center = vt.origin;
                let units = vt.view.scale * radius;
                let scale = frame.scale;
                draws.push(FrameDraw {
                    id: frame.id.0,
                    place: FramePlace {
                        center: [
                            center.x as f32 * ppp - x as f32,
                            center.y as f32 * ppp - y as f32,
                        ],
                        map_center: [
                            (vt.view.center.x / radius) as f32,
                            (vt.view.center.y / radius) as f32,
                        ],
                        units_to_pixels: (units * f64::from(ppp)) as f32,
                        rotation: vt.view.rotation,
                        points_per_radian: radius * crate::atlas::PT_PER_MM * 1000.0 / scale,
                        pixels_per_page_point: place.pixels_per_page_point(ppp),
                    },
                    rect,
                    mesh,
                    mask,
                    layers,
                    mask_looks: Vec::new(),
                });
            }
        }
        let inside = shape_triangles(frame, region.as_deref(), place);
        let shown = Shown {
            id: frame.id,
            vt: in_page,
            shown,
            inside,
        };
        placed.push(shown);
    }
    let (scale, filter) = page_pixels(state, &page, place.pixels_per_page_point(ppp));
    state.atlas.tiles.set_filter(filter);
    let screen = Screen {
        origin: place.rect.min,
        zoom: (place.pts_per_mm / PT_PER_MM) as f32,
        scale,
        moving,
    };
    let renderer = state.map_renderer.as_mut();
    let cap = state.atlas.tile_cap;
    // Tests render a fixed number of tiles in each pass, so that they do
    // not depend on the time.
    let timed = !state.headless;
    match (state.atlas.tiles).fill(&ctx, renderer, screen, &placed, cap, timed) {
        Ok(true) => ctx.request_repaint(),
        Ok(false) => {}
        Err(e) => state.status = e,
    }
    // One spill each frame, after the tiles of its frame are ready.
    if !moving
        && let Some(s) = placed.iter().find(|s| state.atlas.tiles.wants_spill(s.id))
        && let Some(frame) = page.frames.iter().find(|f| f.id == s.id)
    {
        compose_spill(&ctx, state, frame, screen.scale);
        ctx.request_repaint();
    }
    let canvas = Canvas {
        background: paper(&page),
        pixels_per_point: ppp,
    };
    // The tiles of the detail maps arrive while the frames ask for them. A
    // capture of a mask asks for its tiles while it waits.
    let mut wanted = draws.clone();
    if !moving {
        let waits = |(frame, capture, masks): &&MaskedFrame| {
            let wants = |(layer, _, key): &(LayerId, RasterMask, u64)| {
                (state.atlas.raster_masks).wants(frame.id, *layer, *key, capture.scale)
            };
            masks.iter().any(wants)
        };
        let waiting = masked.iter().filter(waits);
        wanted.extend(waiting.map(|(_, capture, _)| capture.draw.clone()));
    }
    state.want_frames(wanted);
    if state.globe.details_loading() {
        ctx.request_repaint();
    }
    let mut callbacks: HashMap<u32, Vec<_>> = if draws.is_empty() {
        HashMap::new()
    } else {
        // With the pixel preview, the squares of the pixels of the page.
        let side = match filter {
            TextureFilter::Nearest => place.pixels_per_page_point(ppp) / scale,
            TextureFilter::Linear => 0.0,
        };
        let grid = [place.rect.min.x * ppp, place.rect.min.y * ppp, side];
        let painted = state.globe.paint_frames(canvas, draws, grid);
        painted.unwrap_or_default().into_iter().collect()
    };
    capture_masks(state, &painter, (canvas, area), masked, moving);
    let tiles = &mut state.atlas.tiles;
    tiles.painted.clear();
    for s in &placed {
        let clipped = painter.with_clip_rect(s.shown);
        tiles.paint(&clipped, screen, s, &[Layer::Under], true);
        // Each run of raster layers goes over the vector group below it.
        tiles.paint(&clipped, screen, s, &[Layer::Map(0)], false);
        let runs = callbacks.remove(&s.id.0).unwrap_or_default();
        for (k, callback) in runs.into_iter().enumerate() {
            if let Some(callback) = callback {
                painter.add(eframe::egui_wgpu::Callback::new_paint_callback(
                    area, callback,
                ));
            }
            let above = Layer::Map(u8::try_from(k + 1).unwrap_or(u8::MAX));
            tiles.paint(&clipped, screen, s, &[above], false);
        }
        tiles.paint(&clipped, screen, s, &[Layer::Decor], false);
        tiles.finish(s.id);
    }
    tiles.evict(state.atlas.tile_cap, screen.scale);
}

/// The target of the display lists of the frames: page points, with the page
/// at 0, 0.
const PAGE_POINTS: FrameTarget = FrameTarget {
    origin: Point::ZERO,
    pts_per_mm: PT_PER_MM,
};

/// Composes the display lists of a frame in page points, over its box and
/// `reach` page points around it. `vt` is the view of the map in page
/// points, and `detail` is the geometry of its vector layers.
fn build_lists(
    state: &mut AppState,
    frame: &FrameRecord,
    keys: (u64, u64),
    reach: f64,
    vt: ViewTransform,
    detail: FrameDetail,
    (primary, layered): (bool, bool),
) {
    let b = math::shape_bbox(&frame.shape);
    let bounds = kurbo::Rect::new(b.x0, b.y0, b.x1, b.y1).scale_from_origin(PT_PER_MM);
    let bounds = bounds.inflate(reach, reach);
    // A frame with raster layers has the water below them and the rest
    // above them. The GPU draws them between the two.
    let (doc, fonts) = (&state.doc, &mut state.fonts);
    let composed = if layered {
        let quality = Quality::Final;
        (state.pipeline).compose_frame_over(doc, frame, PAGE_POINTS, bounds, fonts, quality, detail)
    } else {
        let quality = Quality::Final;
        (state.pipeline).compose_frame_part(doc, frame, PAGE_POINTS, bounds, fonts, quality, detail)
    };
    state.atlas.composes += 1;
    let composed = match composed {
        Ok(c) => c,
        Err(e) => {
            state.status = format!("{e:#}");
            return;
        }
    };
    let under = if layered {
        let under = (state.pipeline).compose_frame_under(&state.doc, frame, PAGE_POINTS, bounds);
        match under {
            Ok(list) => Some(list),
            Err(e) => {
                state.status = format!("{e:#}");
                None
            }
        }
    } else {
        None
    };
    let decor = vale_render::DisplayList {
        items: composed.list.items[composed.decor..].to_vec(),
        ..composed.list.clone()
    };
    let clips = |list: &vale_render::DisplayList| {
        list.items.iter().all(|item| {
            matches!(
                item,
                vale_render::Item::PushClip { .. } | vale_render::Item::PopClip
            )
        })
    };
    let decor = (!clips(&decor)).then_some(decor);
    let groups = composed.vector_groups();
    let maps = groups.iter().map(|g| (!clips(g)).then_some(g)).collect();
    let lists = (under.as_ref(), maps, decor.as_ref());
    match FrameLists::new(keys, lists, bounds, vt) {
        Ok(lists) => state.atlas.tiles.replace(frame.id, lists),
        Err(e) => state.status = e,
    }
    if primary {
        state.composed = Some(composed);
    }
}

/// A frame with raster masks, with the capture of its masks, and each mask
/// with its key.
type MaskedFrame = (FrameRecord, MaskCapture, Vec<(LayerId, RasterMask, u64)>);

/// The largest side of the capture of a raster mask, in pixels.
const MASK_PIXELS: f64 = 2048.0;

/// The pixels around the box of a frame in the capture of a mask.
const MASK_MARGIN: f64 = 2.0;

/// The draws of the captures of the masks have this bit in their numbers.
const MASK_DRAW: u32 = 1 << 30;

/// A draw of a whole frame for the captures of its raster masks, in page
/// space at a scale of its own.
struct MaskCapture {
    draw: FrameDraw,
    /// Pixels in one page point.
    scale: f32,
    /// Page millimeters to the pixels of the capture.
    at: FrameTarget,
}

/// The draw of the captures of the masks of `frame`. `vt` is the view of
/// the map in page points. The scale is the power of 2 at or above
/// `needed` pixels in one page point, and the capture has at most
/// `MASK_PIXELS` on a side.
fn mask_capture(
    state: &AppState,
    frame: &FrameRecord,
    vt: ViewTransform,
    mesh: Arc<FlatMesh>,
    (layers, mask_looks): (Vec<FrameItem>, Vec<(RasterId, RasterLook)>),
    needed: f32,
) -> MaskCapture {
    // The masks reach as far as the frame break.
    let bounds = crate::pipeline::draw_area(frame, PAGE_POINTS);
    let largest = (state.globe.max_face_size() as f64).min(MASK_PIXELS);
    let side = bounds.width().max(bounds.height()).max(1.0);
    let cap = (largest - 2.0 * MASK_MARGIN - 2.0) / side;
    let pow2 = 2f64.powf(f64::from(needed).log2().ceil());
    let scale = pow2.min(cap);
    let x0 = (bounds.x0 * scale).floor() - MASK_MARGIN;
    let y0 = (bounds.y0 * scale).floor() - MASK_MARGIN;
    let x1 = (bounds.x1 * scale).ceil() + MASK_MARGIN;
    let y1 = (bounds.y1 * scale).ceil() + MASK_MARGIN;
    let radius = state.doc.project.world.radius_km * 1000.0;
    let draw = FrameDraw {
        id: frame.id.0 | MASK_DRAW,
        place: FramePlace {
            center: [
                (vt.origin.x * scale - x0) as f32,
                (vt.origin.y * scale - y0) as f32,
            ],
            map_center: [
                (vt.view.center.x / radius) as f32,
                (vt.view.center.y / radius) as f32,
            ],
            units_to_pixels: (vt.view.scale * radius * scale) as f32,
            rotation: vt.view.rotation,
            points_per_radian: radius * PT_PER_MM * 1000.0 / frame.scale,
            pixels_per_page_point: scale as f32,
        },
        rect: [0, 0, (x1 - x0) as u32, (y1 - y0) as u32],
        mesh,
        mask: None,
        layers: (layers.into_iter())
            .filter(|item| !matches!(item, FrameItem::Image(..)))
            .collect(),
        mask_looks,
    };
    MaskCapture {
        draw,
        scale: scale as f32,
        at: FrameTarget {
            origin: Point::new(-x0, -y0),
            pts_per_mm: PT_PER_MM * scale,
        },
    }
}

/// Starts the captures of the raster masks of the frames of the page whose
/// keys changed or that need a finer scale. While a gesture moves the page,
/// each frame keeps its masks.
fn capture_masks(
    state: &mut AppState,
    painter: &egui::Painter,
    (canvas, area): (Canvas, Rect),
    masked: Vec<MaskedFrame>,
    moving: bool,
) {
    let mut keep = std::collections::HashSet::new();
    let mut rasters = Vec::new();
    for (frame, capture, masks) in masked {
        let MaskCapture { draw, scale, at } = capture;
        for (index, (layer, mask, key)) in masks.iter().enumerate() {
            keep.insert((frame.id, *layer));
            rasters.push(mask.raster);
            let wants = (state.atlas.raster_masks).wants(frame.id, *layer, *key, scale);
            if moving || !wants || !state.globe.mask_ready(&draw, mask) {
                continue;
            }
            if !state.globe.captures_ready() {
                painter.ctx().request_repaint();
                continue;
            }
            let index = index as u16;
            let Some((callback, receiver)) =
                state.globe.capture_frame_mask(canvas, &draw, mask, index)
            else {
                continue;
            };
            (state.atlas.raster_masks).start(frame.id, *layer, (*key, scale), receiver, at);
            painter.add(eframe::egui_wgpu::Callback::new_paint_callback(
                area, callback,
            ));
            painter.ctx().request_repaint();
        }
    }
    state.set_screen_mask_rasters(rasters);
    (state.atlas.raster_masks).retain(&mut state.pipeline, |f, l| keep.contains(&(f, l)));
}

/// What the capture of a raster mask in a frame comes from, other than its
/// scale.
fn mask_key(state: &AppState, frame: &FrameRecord, mask: &RasterMask) -> u64 {
    let doc = &state.doc;
    let mut layers = doc.project.layers().iter();
    let layer = layers
        .find(|l| l.raster() == Some(mask.raster))
        .map(|l| l.id);
    let style = layer.and_then(|l| doc.map_style(frame.map, l));
    let look = style.as_ref().and_then(|s| s.raster_symbolizer());
    let shown = layer.is_some_and(|l| doc.shown(frame.map, l));
    let reach = (frame.frame_break.on, frame.frame_break.distance_mm);
    hash_of((
        (
            &frame.shape,
            frame.center,
            frame.scale,
            frame.rotation,
            reach,
        ),
        doc.projection(frame.map),
        (mask, look, shown),
        state.globe.raster_edits(mask.raster),
    ))
}

/// The largest side of the texture of an item of furniture, in pixels.
const ITEM_PIXELS: f64 = 4096.0;

/// Draws the items of furniture of the open page over the frames. While a
/// gesture moves the page, an item shows its last texture.
fn items(ui: &egui::Ui, state: &mut AppState, place: PagePlace, area: Rect) {
    let page = open_page(state).clone();
    let ctx = ui.ctx().clone();
    let ppp = ctx.pixels_per_point();
    let moving = gesture(ui.ctx(), state);
    // A color key shows the bands of its frame again when the frame stops.
    let block = state.headless;
    if update_key_levels(state, std::slice::from_ref(&page), moving, block) {
        ctx.request_repaint_after(std::time::Duration::from_millis(50));
    } else if moving {
        ctx.request_repaint_after(std::time::Duration::from_millis(200));
    }
    let painter = ui.painter_at(area);
    let zoom = place.pts_per_mm / PT_PER_MM;
    for rec in &page.furniture {
        let mm = crate::furniture::rect_of(rec);
        let outer = mm.inflate(
            crate::furniture::RENDER_MARGIN_MM,
            crate::furniture::RENDER_MARGIN_MM,
        );
        let side = outer.width().max(outer.height()) * PT_PER_MM;
        let (pixels, filter) = page_pixels(state, &page, (f64::from(ppp) * zoom) as f32);
        let scale = f64::from(pixels).min(ITEM_PIXELS / side.max(1.0));
        let atlas = &state.doc.project.atlas;
        let frame = rec.item.frame().and_then(|f| atlas.frame(f));
        let map = frame.and_then(|f| atlas.map(f.map));
        // A color key follows the style and the range of its layer.
        let key = match (&rec.item, frame) {
            (Furniture::ColorKey(k), Some(f)) => {
                crate::color_key::data(&state.doc, f, k, state.pipeline.frame_levels())
            }
            _ => None,
        };
        // The page values of a text item.
        let world = &state.doc.project.world;
        let pages = (atlas.pages.iter())
            .map(|p| (p.id, p.name.as_str()))
            .collect::<Vec<_>>();
        let page_values = matches!(rec.item, Furniture::Text(_)).then(|| {
            let units = world.units == vale_store::Units::Metric;
            (
                pages,
                units,
                world.radius_km.to_bits(),
                crate::furniture::today(),
            )
        });
        let look = hash_of((
            &rec.item,
            key,
            mm.width().to_bits(),
            mm.height().to_bits(),
            frame,
            map,
            state.map_generation,
            page_values,
        ));
        let content = hash_of((look, scale.to_bits(), filter == TextureFilter::Nearest));
        let old = state
            .atlas
            .item_images
            .get(&rec.id)
            .map(|i| (i.content, i.look));
        // While a gesture pans or zooms the page, an item keeps its texture
        // at the old scale. A change of the item draws it again.
        let keep = moving && old.is_some_and(|(_, l)| l == look);
        if old.map(|(c, _)| c) != Some(content) && !keep {
            let (list, _) = crate::furniture::list(
                &mut state.pipeline,
                &state.doc,
                rec,
                &mut state.fonts,
                crate::furniture::Purpose::Screen,
            );
            let old = state.atlas.item_images.remove(&rec.id).map(|i| i.texture);
            let name = || format!("item-{}", rec.id.0);
            let renderer = state.map_renderer.as_mut();
            let texture = match map_texture::draw(&ctx, renderer, old, name, &list, (scale, filter))
            {
                Ok((texture, _)) => texture,
                Err(e) => {
                    state.status = e;
                    continue;
                }
            };
            let rect = Rect::NOTHING;
            state.atlas.item_images.insert(
                rec.id,
                ItemImage {
                    texture,
                    content,
                    look,
                    size: (mm.width(), mm.height()),
                    rect,
                },
            );
        }
        if let Some(image) = state.atlas.item_images.get_mut(&rec.id) {
            image.rect = place.rect_to_screen(outer);
            let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
            painter.image(image.texture.id(), image.rect, uv, Color32::WHITE);
        }
    }
}

/// The pixels in one page point of the map frames and the items on the screen, and their
/// sampling, at `screen` pixels per page point. With the pixel preview, the page shows no more
/// pixels than its raster export has, and each of them is a square.
pub fn page_pixels(state: &AppState, page: &PageRecord, screen: f32) -> (f32, TextureFilter) {
    let export = crate::atlas_export::pixel_ratio(page.dpi) as f32;
    if state.atlas.pixel_preview && export < screen {
        (export, TextureFilter::Nearest)
    } else {
        (screen, TextureFilter::Linear)
    }
}

/// The resolution of a spill, as a part of the resolution of the screen.
const SPILL_RESOLUTION: f64 = 0.5;
/// The longest side of a spill, in pixels.
const SPILL_PIXELS: f64 = 4096.0;

/// Composes the spill of a frame: the map in its box and a margin of half
/// its larger side, at half of `scale` pixels per page point.
fn compose_spill(ctx: &egui::Context, state: &mut AppState, frame: &FrameRecord, scale: f32) {
    let b = math::shape_bbox(&frame.shape);
    let b = kurbo::Rect::new(b.x0, b.y0, b.x1, b.y1).scale_from_origin(PT_PER_MM);
    let margin = 0.5 * b.width().max(b.height());
    let rect = b.inflate(margin, margin);
    let side = rect.width().max(rect.height()).max(1e-6);
    let most = SPILL_PIXELS.min(ctx.input(|i| i.max_texture_side) as f64);
    let scale = (SPILL_RESOLUTION * f64::from(scale)).min((most - 1.0) / side);
    let target = FrameTarget {
        origin: Point::new(-rect.x0, -rect.y0),
        pts_per_mm: PT_PER_MM,
    };
    let part = kurbo::Rect::from_origin_size(Point::ZERO, rect.size());
    let list = state.pipeline.compose_frame_spill(
        &state.doc,
        frame,
        target,
        part,
        FrameDetail::Screen(scale),
    );
    let drawn = list.map_err(|e| format!("{e:#}")).and_then(|list| {
        let name = || format!("spill-{}", frame.id.0);
        let renderer = state.map_renderer.as_mut();
        map_texture::draw(
            ctx,
            renderer,
            None,
            name,
            &list,
            (scale, TextureFilter::Linear),
        )
    });
    match drawn {
        Ok((texture, _)) => (state.atlas.tiles).set_spill(frame.id, Some(Spill { texture, rect })),
        Err(e) => {
            state.status = e;
            state.atlas.tiles.set_spill(frame.id, None);
        }
    }
}

/// The triangles of the shape of a frame on the screen, or of its frame break
/// region.
fn shape_triangles(
    frame: &FrameRecord,
    region: Option<&FrameBreakRegion>,
    place: PagePlace,
) -> Vec<[Pos2; 3]> {
    let polygons = match region {
        Some(r) => crate::frame_break::parts(&r.region),
        None => {
            let rings = frame.shape.rings();
            let ring = |r: &Vec<[f64; 2]>| r.iter().map(|&[x, y]| Point::new(x, y)).collect();
            vec![rings.iter().map(ring).collect()]
        }
    };
    let mut triangles = Vec::new();
    for polygon in &polygons {
        let mut points: Vec<[f64; 2]> = Vec::new();
        let mut starts = Vec::new();
        for (i, ring) in polygon.iter().enumerate() {
            if i > 0 {
                starts.push(points.len() as u32);
            }
            points.extend(ring.iter().map(|&p| {
                let p = place.to_screen(p);
                [f64::from(p.x), f64::from(p.y)]
            }));
        }
        let mut indices: Vec<u32> = Vec::new();
        earcut::Earcut::new().earcut(points.iter().copied(), &starts, &mut indices);
        let at = |i: u32| {
            let [x, y] = points[i as usize];
            pos2(x as f32, y as f32)
        };
        triangles.extend(indices.as_chunks::<3>().0.iter().map(|t| t.map(at)));
    }
    triangles
}

/// What the frame break of a frame draws from: its settings and its region.
fn frame_break_key(frame: &FrameRecord, region: Option<&FrameBreakRegion>) -> u64 {
    let b = &frame.frame_break;
    let mut hasher = DefaultHasher::new();
    (b.on, b.distance_mm.to_bits(), b.area, b.layer).hash(&mut hasher);
    (&b.features, b.whole_features, b.whole_parts, b.graticule).hash(&mut hasher);
    for ring in region.iter().flat_map(|r| &r.region) {
        ring.len().hash(&mut hasher);
        for p in ring {
            (p.x.to_bits(), p.y.to_bits()).hash(&mut hasher);
        }
    }
    hasher.finish()
}

/// The lines of the layout grid on the page. A grid that is denser than 4
/// points on the screen does not show.
fn layout_grid(ui: &egui::Ui, state: &AppState, place: PagePlace, area: Rect) {
    let grid = &state.doc.project.atlas.grid;
    let step = grid.spacing_mm * place.pts_per_mm;
    if !grid.on || step < 4.0 {
        return;
    }
    let painter = ui.painter_at(area.intersect(place.rect));
    let [r, g, b, a] = grid.color;
    let stroke = egui::Stroke::new(1.0, Color32::from_rgba_unmultiplied(r, g, b, a));
    let page = open_page(state);
    let (w, h) = (page.width_mm, page.height_mm);
    let mut x = grid.spacing_mm;
    while x < w {
        let a = place.to_screen(Point::new(x, 0.0));
        let b = place.to_screen(Point::new(x, h));
        painter.line_segment([a, b], stroke);
        x += grid.spacing_mm;
    }
    let mut y = grid.spacing_mm;
    while y < h {
        let a = place.to_screen(Point::new(0.0, y));
        let b = place.to_screen(Point::new(w, y));
        painter.line_segment([a, b], stroke);
        y += grid.spacing_mm;
    }
}

/// The guide lines of the snaps that hold.
fn guides(ui: &egui::Ui, state: &AppState, place: PagePlace, area: Rect) {
    let painter = ui.painter_at(area);
    let stroke = egui::Stroke::new(1.0, GUIDE);
    for guide in &state.atlas.guides {
        match *guide {
            page_snap::Guide::Line(a, b) => {
                painter.line_segment([place.to_screen(a), place.to_screen(b)], stroke);
            }
            page_snap::Guide::Point(p) => {
                painter.circle_stroke(place.to_screen(p), 11.0, egui::Stroke::new(2.0, GUIDE));
            }
        }
    }
}

/// Paints the outline of the selected page, item, or frame and the handles
/// of the selected item or frame. Outside an entered frame, the canvas is
/// darker.
fn selection(ui: &egui::Ui, state: &mut AppState, place: PagePlace, area: Rect) {
    state.atlas.handles.clear();
    state.atlas.handles_of = Some(state.atlas.selection);
    // The Measure tool does not edit the frames, so the selection does not
    // show.
    if state.atlas.tool == AtlasTool::Measure {
        return;
    }
    let painter = ui.painter();
    let stroke = egui::Stroke::new(2.0, super::pad::theme::outline());
    if let Some(Drag::Box(start) | Drag::Draw(start)) = state.atlas.drag {
        let rect = Rect::from_two_pos(start, state.atlas.drag_last);
        let (line, fill) = super::pad::theme::marquee();
        painter.rect(rect, 0.0, fill, line, egui::StrokeKind::Inside);
    }
    match state.atlas.selection {
        AtlasSelection::None => {}
        AtlasSelection::Page => {
            let rect = place.rect.shrink(1.0);
            painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Inside);
        }
        AtlasSelection::Item(id) => {
            let Some(rec) = state.doc.project.atlas.furniture(id) else {
                return;
            };
            let rect = place.rect_to_screen(crate::furniture::rect_of(rec));
            painter.rect_stroke(rect, 0.0, stroke, egui::StrokeKind::Middle);
            // The Vertex tool does not resize an item.
            if state.atlas.tool == AtlasTool::Vertex {
                return;
            }
            let dark = egui::Stroke::new(1.5, Color32::from_rgb(11, 31, 26));
            let shape = FrameShape::Rectangle(rec.rect);
            for (handle, center) in resize_handles(&shape, place) {
                painter.circle(center, HANDLE_RADIUS, super::pad::theme::accent(), dark);
                let size = vec2(HANDLE_TARGET, HANDLE_TARGET);
                let touch = Rect::from_center_size(center, size);
                state.atlas.handles.push((handle, touch));
            }
        }
        AtlasSelection::Frame(id) => {
            let Some(frame) = state.doc.project.atlas.frame(id) else {
                return;
            };
            let entered = state.atlas.tool == AtlasTool::Select && state.atlas.entered == Some(id);
            if entered {
                ui.painter_at(area).add(veil(frame, place, area));
            }
            let stroke = if entered {
                egui::Stroke::new(3.0, super::pad::theme::outline())
            } else {
                stroke
            };
            for ring in frame.shape.rings() {
                let mut points: Vec<Pos2> = ring
                    .iter()
                    .map(|&[x, y]| place.to_screen(Point::new(x, y)))
                    .collect();
                if let Some(&first) = points.first() {
                    points.push(first);
                }
                if frame.neatline.on && !entered {
                    // The neatline shows between the dashes.
                    painter.extend(egui::Shape::dashed_line(&points, stroke, 6.0, 5.0));
                } else {
                    painter.add(egui::Shape::line(points, stroke));
                }
            }
            let dark = egui::Stroke::new(1.5, Color32::from_rgb(11, 31, 26));
            let mut handles = Vec::new();
            // The entered frame shows no handles.
            let shown = match state.atlas.tool {
                _ if entered => Vec::new(),
                AtlasTool::Vertex => math::vertex_handles(&frame.shape)
                    .into_iter()
                    .map(|(handle, p)| (handle, place.to_screen(p)))
                    .collect(),
                _ => resize_handles(&frame.shape, place),
            };
            for (handle, center) in shown {
                let on = matches!(handle, Handle::Vertex(v) if state.atlas.vertices.contains(&v));
                if on {
                    painter.circle(
                        center,
                        HANDLE_RADIUS + 2.0,
                        Color32::WHITE,
                        egui::Stroke::new(2.0, super::pad::theme::accent()),
                    );
                } else {
                    painter.circle(center, HANDLE_RADIUS, super::pad::theme::accent(), dark);
                }
                let size = vec2(HANDLE_TARGET, HANDLE_TARGET);
                handles.push((handle, Rect::from_center_size(center, size)));
            }
            state.atlas.handles = handles;
        }
    }
}

/// The frame that shows its Tissot circles: the selected frame while its
/// Projection tab is the tab of the frame that the user looks at, and the
/// circles are on. In the iPad layout, the user chose the Projection panel
/// last of the panels of the frame, and its pane is open.
pub fn tissot_frame(state: &AppState) -> Option<FrameId> {
    let id = state.atlas.frame()?;
    let dock = &state.pad.docks.atlas;
    let panel = super::pad::Panel::Projection;
    let open = state.atlas.tab == FrameTab::Projection
        && (state.layout != super::Layout::Pad
            || (dock.shows(panel) && !dock.folded(panel) && !dock.collapsed));
    (open && state.atlas.tissot).then_some(id)
}

/// The scale error at the corners and the center of a frame.
pub fn frame_errors(state: &mut AppState, id: FrameId) -> [Option<ScaleError>; 5] {
    let Some(frame) = state.doc.project.atlas.frame(id).cloned() else {
        return [None; 5];
    };
    match state.pipeline.projection(&state.doc, frame.map) {
        Ok(projection) => crate::distortion::frame_errors(projection, &frame),
        Err(_) => [None; 5],
    }
}

/// The Tissot circles of the frame of `tissot_frame`.
fn tissot(ui: &egui::Ui, state: &mut AppState, place: PagePlace, area: Rect) {
    let Some(id) = tissot_frame(state) else {
        return;
    };
    let Some(frame) = state.doc.project.atlas.frame(id).cloned() else {
        return;
    };
    let Ok(projection) = state.pipeline.projection(&state.doc, frame.map) else {
        return;
    };
    let circles = crate::distortion::tissot_circles(projection, &frame);
    let clip = place.rect_to_screen(math::shape_bbox(&frame.shape));
    let painter = ui.painter_at(clip.intersect(area));
    let fill = Color32::from_rgba_unmultiplied(194, 56, 43, 36);
    let stroke = egui::Stroke::new(1.5, Color32::from_rgb(156, 36, 21));
    for ring in circles {
        let points = ring.iter().map(|p| place.to_screen(*p)).collect();
        painter.add(egui::Shape::convex_polygon(points, fill, stroke));
    }
}

/// The dark fill of the canvas outside an entered frame: the canvas less the
/// outer ring of the frame, and the holes of the frame.
fn veil(frame: &FrameRecord, place: PagePlace, area: Rect) -> egui::Mesh {
    let rings: Vec<Vec<Pos2>> = (frame.shape.rings().iter())
        .map(|ring| {
            (ring.iter())
                .map(|&[x, y]| place.to_screen(Point::new(x, y)))
                .collect()
        })
        .collect();
    let mut outer = area;
    for p in rings.iter().flatten() {
        outer.extend_with(*p);
    }
    let outer = outer.expand(1.0);
    let corners = [
        outer.left_top(),
        outer.right_top(),
        outer.right_bottom(),
        outer.left_bottom(),
    ];
    let mut polygons: Vec<(Vec<Pos2>, Vec<u32>)> = Vec::new();
    if let Some(ring) = rings.first() {
        polygons.push(([corners.as_slice(), ring].concat(), vec![4]));
    }
    polygons.extend(rings.iter().skip(1).map(|ring| (ring.clone(), Vec::new())));
    let color = Color32::from_black_alpha(80);
    let mut mesh = egui::Mesh::default();
    for (points, starts) in polygons {
        let mut indices: Vec<u32> = Vec::new();
        let coords = points.iter().map(|p| [f64::from(p.x), f64::from(p.y)]);
        earcut::Earcut::new().earcut(coords, &starts, &mut indices);
        let base = mesh.vertices.len() as u32;
        for p in &points {
            mesh.colored_vertex(*p, color);
        }
        mesh.indices.extend(indices.iter().map(|i| base + i));
    }
    mesh
}

/// The resize handles of a shape on the screen. Two handles are never
/// closer than `HANDLE_TARGET`. A box narrower than two targets has no
/// handles at the middle of its top and bottom edges, and a box shorter than
/// two targets has none at the middle of its left and right edges. A box
/// smaller than one target has its handles on a box of that size around its
/// center.
fn resize_handles(shape: &FrameShape, place: PagePlace) -> Vec<(Handle, Pos2)> {
    let all: Vec<_> = (math::handles(shape).into_iter())
        .map(|(handle, p)| (handle, place.to_screen(p)))
        .collect();
    let rect = Rect::from_two_pos(all[0].1, all[4].1);
    let center = rect.center();
    let size = rect.size();
    let grow = vec2(
        HANDLE_TARGET.max(size.x) / size.x.max(f32::EPSILON),
        HANDLE_TARGET.max(size.y) / size.y.max(f32::EPSILON),
    );
    let narrow = size.x < 2.0 * HANDLE_TARGET;
    let short = size.y < 2.0 * HANDLE_TARGET;
    all.into_iter()
        .filter(|(handle, _)| match handle {
            Handle::Resize(1 | 5) => !narrow,
            Handle::Resize(3 | 7) => !short,
            _ => true,
        })
        .map(|(handle, p)| (handle, center + (p - center) * grow))
        .collect()
}

/// The true screen position of a resize handle of the selection. A handle
/// of a small box shows away from this position.
fn handle_point(state: &AppState, handle: Handle) -> Option<Pos2> {
    let Handle::Resize(i) = handle else {
        return None;
    };
    let atlas = &state.doc.project.atlas;
    let shape = match state.atlas.selection {
        AtlasSelection::Frame(id) => atlas.frame(id)?.shape.clone(),
        AtlasSelection::Item(id) => FrameShape::Rectangle(atlas.furniture(id)?.rect),
        _ => return None,
    };
    let point = math::handles(&shape).get(i)?.1;
    Some(state.atlas.place?.to_screen(point))
}

/// Makes the shape of a frame a polygon or a rectangle.
pub fn set_polygon(state: &mut AppState, id: FrameId, polygon: bool) {
    edit_frame(state, id, |f, _| {
        f.shape = if polygon {
            math::to_polygon(&f.shape)
        } else {
            math::to_rectangle(&f.shape)
        };
        true
    });
    state.atlas.vertices.clear();
}

/// Adds a hole to a polygon frame.
pub fn add_hole(state: &mut AppState, id: FrameId) {
    edit_frame(state, id, |f, _| {
        math::add_hole(&mut f.shape);
        true
    });
}

/// Changes a frame with the projection of its map in one undo step.
fn frame_step(
    state: &mut AppState,
    id: FrameId,
    edit: impl FnOnce(&mut FrameRecord, &Projection) -> bool,
) {
    state.save_edit();
    if edit_frame(state, id, edit) {
        state.save_edit();
    }
}

/// Puts the outline of the projection in the middle of a frame.
pub fn center_map(state: &mut AppState, id: FrameId) {
    frame_step(state, id, math::center_map);
}

/// Fits the outline of the projection in a frame.
pub fn fit_map(state: &mut AppState, id: FrameId) {
    frame_step(state, id, math::fit_map);
}

/// Moves the edges of a frame to the outline of the projection.
pub fn fit_frame(state: &mut AppState, id: FrameId) {
    frame_step(state, id, math::fit_frame);
}

/// Sets the scale of a frame, in the range of the scales.
pub fn set_scale(state: &mut AppState, id: FrameId, scale: f64) {
    let scale = scale.clamp(math::SCALE_RANGE.0, math::SCALE_RANGE.1);
    edit_frame(state, id, |f, _| {
        f.scale = scale;
        true
    });
}

/// Sets the longitude of the center of a frame, in degrees.
pub fn set_longitude(state: &mut AppState, id: FrameId, lon: f64) {
    let lon = (lon + 180.0).rem_euclid(360.0) - 180.0;
    edit_frame(state, id, |f, _| {
        f.center[0] = lon;
        true
    });
}

/// Sets the latitude of the center of a frame, in degrees. A latitude past
/// a pole does nothing.
pub fn set_latitude(state: &mut AppState, id: FrameId, lat: f64) {
    if lat.abs() <= 90.0 {
        edit_frame(state, id, |f, _| {
            f.center[1] = lat;
            true
        });
    }
}

/// Sets the rotation of the map in a frame, in degrees.
pub fn set_rotation(state: &mut AppState, id: FrameId, degrees: f64) {
    edit_frame(state, id, |f, _| {
        f.rotation = degrees;
        true
    });
}

/// The parts of a neatline as a hash key.
fn neatline_key(b: &Neatline) -> (bool, Rgba, u64) {
    (b.on, b.color, b.width.to_bits())
}

/// Turns the graticule of a frame on or off.
pub fn set_graticule(state: &mut AppState, id: FrameId, on: bool) {
    edit_frame(state, id, |f, _| {
        f.graticule.on = on;
        true
    });
}

/// Sets the graticule interval of a frame, in degrees. `None` makes the
/// interval follow the scale.
pub fn set_graticule_interval(state: &mut AppState, id: FrameId, interval: Option<f64>) {
    let interval = interval.filter(|i| i.is_finite() && *i > 0.0);
    edit_frame(state, id, |f, _| {
        f.graticule.interval = interval;
        true
    });
}

pub fn set_graticule_color(state: &mut AppState, id: FrameId, color: Rgba) {
    edit_frame(state, id, |f, _| {
        f.graticule.color = color;
        true
    });
}

/// The edge labels of one kind of graticule line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum EdgeSet {
    #[default]
    Meridians,
    Parallels,
}

impl EdgeSet {
    pub const ALL: [EdgeSet; 2] = [EdgeSet::Meridians, EdgeSet::Parallels];

    pub fn of(self, g: &Graticule) -> &EdgeLabels {
        match self {
            EdgeSet::Meridians => &g.meridians,
            EdgeSet::Parallels => &g.parallels,
        }
    }

    pub fn of_mut(self, g: &mut Graticule) -> &mut EdgeLabels {
        match self {
            EdgeSet::Meridians => &mut g.meridians,
            EdgeSet::Parallels => &mut g.parallels,
        }
    }
}

/// Changes a set of edge labels of a frame. The change is one undo step.
pub fn edit_edge_labels(
    state: &mut AppState,
    id: FrameId,
    set: EdgeSet,
    change: impl FnOnce(&mut EdgeLabels),
) {
    edit_frame(state, id, |f, _| {
        let labels = set.of_mut(&mut f.graticule);
        let before = labels.clone();
        change(labels);
        *labels != before
    });
}

pub fn set_graticule_format(state: &mut AppState, id: FrameId, format: CoordFormat) {
    edit_frame(state, id, |f, _| {
        f.graticule.format = format;
        true
    });
}

/// The graticule interval that a frame draws, and the interval from its
/// scale, in degrees. With the graticule off, the first is the second.
pub fn graticule_intervals(state: &mut AppState, id: FrameId) -> Option<(f64, f64)> {
    let frame = state.doc.project.atlas.frame(id)?.clone();
    let projection = state.pipeline.projection(&state.doc, frame.map).ok()?;
    let auto = math::auto_graticule_interval(projection, &frame);
    let drawn = math::graticule_interval(projection, &frame).unwrap_or(auto);
    Some((drawn, auto))
}

/// Sets the graticule line width of a frame, in points, rounded to 0.1.
pub fn set_graticule_width(state: &mut AppState, id: FrameId, width: f64) {
    if !width.is_finite() {
        return;
    }
    let range = Graticule::WIDTHS;
    let width = ((width.clamp(*range.start(), *range.end()) * 10.0).round() / 10.0)
        .clamp(*range.start(), *range.end());
    edit_frame(state, id, |f, _| {
        f.graticule.width = width;
        true
    });
}

/// The map of a frame.
fn map_of(state: &AppState, id: FrameId) -> Option<vale_store::MapId> {
    state.doc.project.atlas.frame(id).map(|f| f.map)
}

/// Changes the projection of the map of a frame.
pub fn edit_projection(state: &mut AppState, id: FrameId, edit: impl FnOnce(&mut ProjectionSpec)) {
    let Some(map) = map_of(state, id) else {
        return;
    };
    let before = state.doc.projection(map);
    let mut spec = before;
    edit(&mut spec);
    state.doc.set_projection(map, spec);
    if state.doc.projection(map).to_proj() != before.to_proj() {
        state.touch();
    }
}

/// Sets the kind of the projection of the map of a frame and keeps its
/// center.
pub fn set_projection_kind(state: &mut AppState, id: FrameId, kind: ProjectionKind) {
    edit_projection(state, id, |s| *s = s.with_kind(kind));
}

/// Sets the center, the parallels, and the azimuth of the projection.
pub fn set_projection(state: &mut AppState, id: FrameId, spec: vale_sphere::ProjectionSpec) {
    edit_projection(state, id, |s| *s = spec);
}

/// Sets the central meridian, or the longitude of the center.
pub fn set_projection_longitude(state: &mut AppState, id: FrameId, lon: f64) {
    edit_projection(state, id, |s| s.lon0 = lon);
}

/// Sets the latitude of origin, or the latitude of the center.
pub fn set_projection_latitude(state: &mut AppState, id: FrameId, lat: f64) {
    edit_projection(state, id, |s| s.lat0 = lat);
}

/// Sets the standard parallels of a conic projection.
pub fn set_parallels(state: &mut AppState, id: FrameId, lat1: f64, lat2: f64) {
    edit_projection(state, id, |s| (s.lat1, s.lat2) = (lat1, lat2));
}

/// Turns the oblique aspect on or off.
pub fn set_oblique(state: &mut AppState, id: FrameId, on: bool) {
    edit_projection(state, id, |s| {
        s.azimuth = on.then_some(s.azimuth.unwrap_or(OBLIQUE_AZIMUTH));
    });
}

/// Sets the azimuth of the center line of an oblique aspect.
pub fn set_azimuth(state: &mut AppState, id: FrameId, azimuth: f64) {
    edit_projection(state, id, |s| s.azimuth = Some(azimuth));
}

/// The azimuth of a new oblique aspect. A tilt of 45 degrees shows well.
pub const OBLIQUE_AZIMUTH: f64 = 45.0;

/// Saves the projection of the map of a frame under the typed name. Returns
/// false if the name is empty.
pub fn save_preset(state: &mut AppState, id: FrameId) -> bool {
    let Some(map) = map_of(state, id) else {
        return false;
    };
    let name = state.atlas.preset_name.trim().to_string();
    let saved = state.doc.save_preset(map, &name);
    if saved {
        state.atlas.preset_name = name;
    }
    saved
}

/// Gives the map of a frame the projection of a custom projection, and puts
/// its name in the name field.
pub fn apply_preset(state: &mut AppState, id: FrameId, name: &str) {
    let Some(map) = map_of(state, id) else {
        return;
    };
    let before = state.doc.projection(map).to_proj();
    if state.doc.apply_preset(map, name) {
        state.atlas.preset_name = name.to_string();
        if state.doc.projection(map).to_proj() != before {
            state.touch();
        }
    }
}

/// Deletes the custom projection with the name in the name field.
pub fn delete_preset(state: &mut AppState) {
    let name = state.atlas.preset_name.clone();
    delete_preset_named(state, &name);
}

/// Deletes the custom projection `name`. The name field clears if it has
/// that name.
pub fn delete_preset_named(state: &mut AppState, name: &str) {
    if state.doc.remove_preset(name) && state.atlas.preset_name == name {
        state.atlas.preset_name.clear();
    }
}

/// Gives the custom projection `from` the name `to`. An empty name or the
/// name of another custom projection does not apply.
pub fn rename_preset(state: &mut AppState, from: &str, to: &str) -> bool {
    let to = to.trim();
    let presets = &mut state.doc.project.atlas.presets;
    if to.is_empty() || presets.iter().any(|p| p.name == to) {
        return false;
    }
    let Some(preset) = presets.iter_mut().find(|p| p.name == from) else {
        return false;
    };
    preset.name = to.to_string();
    if state.atlas.preset_name == from {
        state.atlas.preset_name = to.to_string();
    }
    true
}

/// The custom projection that has the projection of the map of a frame.
pub fn current_preset(state: &AppState, id: FrameId) -> Option<String> {
    let now = state.doc.projection(map_of(state, id)?).to_proj();
    let same = |p: &&vale_store::ProjectionPreset| {
        ProjectionSpec::from_proj(&p.projection).is_some_and(|s| s.to_proj() == now)
    };
    state
        .doc
        .presets()
        .iter()
        .find(same)
        .map(|p| p.name.clone())
}

/// Moves the center of the projection of the map of a frame to the center
/// of the frame. A projection that is not azimuthal keeps its latitude.
pub fn center_projection(state: &mut AppState, id: FrameId) {
    let Some(frame) = state.doc.project.atlas.frame(id) else {
        return;
    };
    let [lon, lat] = frame.center;
    let map = frame.map;
    let mut spec = state.doc.projection(map);
    spec.lon0 = lon;
    if spec.kind.is_azimuthal() || spec.azimuth.is_some() {
        spec.lat0 = lat;
    }
    state.doc.set_projection(map, spec);
    state.touch();
}

/// Changes the open page.
pub fn edit_page(state: &mut AppState, edit: impl FnOnce(&mut PageRecord)) {
    let id = open_page(state).id;
    if let Some(page) = state.doc.project.atlas.page_mut(id) {
        edit(page);
    }
}

/// Gives the open page the size of a preset and keeps its orientation.
pub fn set_page_preset(state: &mut AppState, preset: &PagePreset) {
    edit_page(state, |page| {
        let (w, h) = (preset.width_mm, preset.height_mm);
        let (w, h) = if page.width_mm > page.height_mm {
            (h, w)
        } else {
            (w, h)
        };
        page.width_mm = w;
        page.height_mm = h;
    });
}

/// Turns the open page between portrait and landscape.
pub fn turn_page(state: &mut AppState) {
    edit_page(state, |p| std::mem::swap(&mut p.width_mm, &mut p.height_mm));
}

/// A length of a page from the text of a field, in millimeters. A length
/// outside the sides of a page is `None`.
pub fn parse_length(text: &str, units: PageUnits) -> Option<f64> {
    let factor = match units {
        PageUnits::Mm => 1.0,
        PageUnits::In => 25.4,
    };
    super::pad::raster::parse_value(text)
        .map(|v| v * factor)
        .filter(|mm| (PAGE_SIDE.0..=PAGE_SIDE.1).contains(mm))
}

/// Adds a page after the open page, with its size, units, and paper, and
/// opens it with the page selected.
pub fn add_page(state: &mut AppState) {
    let page = open_page(state);
    let (id, w, h, units) = (page.id, page.width_mm, page.height_mm, page.units);
    let paper = page.paper;
    let new = state.doc.project.atlas.add_page(Some(id), w, h, units);
    if let Some(page) = state.doc.project.atlas.page_mut(new) {
        page.paper = paper;
    }
    state.atlas.page = new;
    state.atlas.selection = AtlasSelection::Page;
}

/// Deletes the open page and opens the page before it, or else the page
/// after it. The last page stays.
pub fn delete_page(state: &mut AppState) {
    let id = open_page(state).id;
    let atlas = &mut state.doc.project.atlas;
    let index = atlas.page_index(id).unwrap_or(0);
    if atlas.remove_page(id).is_some() {
        atlas.prune_maps();
        let open = index.saturating_sub(1).min(atlas.pages.len() - 1);
        state.atlas.page = atlas.pages[open].id;
        state.atlas.selection = AtlasSelection::Page;
    }
}

/// Gives the map of a frame a new name.
pub fn rename_map(state: &mut AppState, id: FrameId, name: &str) {
    let atlas = &mut state.doc.project.atlas;
    let Some(map) = atlas.frame(id).map(|f| f.map) else {
        return;
    };
    if let Some(record) = atlas.map_mut(map) {
        record.name = name.to_string();
    }
}

/// Renames a map style. Returns false if the name is empty or the name of
/// another map style.
pub fn rename_map_style(state: &mut AppState, id: MapStyleId, name: &str) -> bool {
    state.doc.rename_map_style(id, name)
}

/// The canvas of the desktop layout, in the space between the panels. The
/// keys H, F, V, and A choose the Pan tool, the Frame tool, the Select tool,
/// and the Vertex tool.
pub fn desktop(ui: &mut egui::Ui, state: &mut AppState) {
    let typing = ui.ctx().memory(|m| m.focused().is_some());
    if !typing {
        let key = |k| ui.input(|i| i.key_pressed(k) && !i.modifiers.command);
        let (f, a, h) = (key(egui::Key::F), key(egui::Key::A), key(egui::Key::H));
        if f {
            state.atlas.tool = AtlasTool::Frame;
        }
        if key(egui::Key::V) {
            state.atlas.tool = AtlasTool::Select;
        }
        if a {
            state.atlas.tool = AtlasTool::Vertex;
        }
        if h {
            state.atlas.tool = AtlasTool::Pan;
        }
    }
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE)
        .show(ui, |ui| {
            let area = ui.available_rect_before_wrap();
            let back = Color32::from_rgb(58, 62, 68);
            canvas(ui, state, area, area.shrink(24.0), back);
        });
}

/// Turns the neatline of a frame on or off.
pub fn set_neatline(state: &mut AppState, id: FrameId, on: bool) {
    edit_frame(state, id, |f, _| {
        f.neatline.on = on;
        true
    });
}

pub fn set_neatline_color(state: &mut AppState, id: FrameId, color: Rgba) {
    edit_frame(state, id, |f, _| {
        f.neatline.color = color;
        true
    });
}

/// Sets the neatline width of a frame, in points, rounded to 0.05.
pub fn set_neatline_width(state: &mut AppState, id: FrameId, width: f64) {
    if !width.is_finite() {
        return;
    }
    let range = Neatline::WIDTHS;
    let width = stepped(width, range, 0.05);
    edit_frame(state, id, |f, _| {
        f.neatline.width = width;
        true
    });
}

/// Turns the world outline of a frame on or off.
pub fn set_world_outline(state: &mut AppState, id: FrameId, on: bool) {
    edit_frame(state, id, |f, _| {
        f.world_outline.on = on;
        true
    });
}

pub fn set_world_outline_color(state: &mut AppState, id: FrameId, color: Rgba) {
    edit_frame(state, id, |f, _| {
        f.world_outline.color = color;
        true
    });
}

/// Sets the world outline width of a frame, in points, rounded to 0.05.
pub fn set_world_outline_width(state: &mut AppState, id: FrameId, width: f64) {
    if !width.is_finite() {
        return;
    }
    let width = stepped(width, Neatline::WIDTHS, 0.05);
    edit_frame(state, id, |f, _| {
        f.world_outline.width = width;
        true
    });
}

/// A resolution in dots per inch that a page can have.
pub fn parse_dpi(text: &str) -> Option<u32> {
    let dpi = text.trim().parse().ok()?;
    vale_store::DPI_RANGE.contains(&dpi).then_some(dpi)
}

/// Sets the paper color of the open page.
pub fn set_paper(state: &mut AppState, color: Rgb) {
    edit_page(state, |p| p.paper = color);
}

/// Changes the layout grid of the pages.
pub fn edit_grid(state: &mut AppState, change: impl FnOnce(&mut vale_store::LayoutGrid)) {
    change(&mut state.doc.project.atlas.grid);
}

/// Changes the border of a frame.
pub fn edit_border(state: &mut AppState, id: FrameId, change: impl FnOnce(&mut Border)) {
    edit_frame(state, id, |f, _| {
        let before = f.border.clone();
        change(&mut f.border);
        f.border != before
    });
}

/// Turns the border of a frame on or off. The reference grid turns off
/// with the border, because its labels sit in the band.
pub fn set_border(state: &mut AppState, id: FrameId, on: bool) {
    edit_border(state, id, |b| {
        b.on = on;
        b.grid &= on;
    });
}

pub fn set_border_style(state: &mut AppState, id: FrameId, style: BorderStyle) {
    edit_border(state, id, |b| b.style = style);
}

/// Sets the first color of the border of a frame, or the second color of a
/// graduated border.
pub fn set_border_color(state: &mut AppState, id: FrameId, second: bool, color: Rgba) {
    edit_border(state, id, |b| {
        if second {
            b.color2 = color;
        } else {
            b.color = color;
        }
    });
}

/// `v` in `range`, rounded to `step`, which divides 1.
fn stepped(v: f64, range: std::ops::RangeInclusive<f64>, step: f64) -> f64 {
    let (lo, hi) = (*range.start(), *range.end());
    // A division by a whole number gives the nearest decimal.
    let per = (1.0 / step).round();
    ((v.clamp(lo, hi) * per).round() / per).clamp(lo, hi)
}

/// Sets the band width of the border of a frame, in millimeters, rounded
/// to 0.05.
pub fn set_border_width(state: &mut AppState, id: FrameId, width: f64) {
    if width.is_finite() {
        let width = stepped(width, Border::WIDTHS, 0.05);
        edit_border(state, id, |b| b.width_mm = width);
    }
}

/// Sets the distance of the border of a frame from its box, in
/// millimeters, rounded to 0.5: of one side, in the order top, right,
/// bottom, left, or of all sides for `None`.
pub fn set_border_distance(state: &mut AppState, id: FrameId, side: Option<usize>, distance: f64) {
    if distance.is_finite() {
        let distance = stepped(distance, Border::DISTANCES, 0.5);
        edit_border(state, id, |b| match side {
            Some(i) => b.distances_mm[i % 4] = distance,
            None => b.distances_mm = [distance; 4],
        });
    }
}

/// Sets the gap of the border of a frame around the shape, in
/// millimeters, rounded to 0.25.
pub fn set_border_gap(state: &mut AppState, id: FrameId, gap: f64) {
    if gap.is_finite() {
        let gap = stepped(gap, Border::GAPS, 0.25);
        edit_border(state, id, |b| b.gap_mm = gap);
    }
}

/// Sets the labels of the columns of the reference grid of a frame.
pub fn set_grid_columns(state: &mut AppState, id: FrameId, columns: vale_store::GridColumns) {
    edit_border(state, id, |b| b.grid_columns = columns);
}

/// Whether the panel shows the distance of each side of the border of a
/// frame: the user asked for it, or the sides differ.
pub fn border_by_side(state: &AppState, b: &Border) -> bool {
    let d = b.distances_mm;
    state.atlas.border_sides || d.iter().any(|x| *x != d[0])
}

/// Shows or hides the distance of each side of the border of a frame. To
/// hide them, all sides take the distance of the top.
pub fn set_border_by_side(state: &mut AppState, id: FrameId, on: bool) {
    state.atlas.border_sides = on;
    if !on {
        edit_border(state, id, |b| b.distances_mm = [b.distances_mm[0]; 4]);
    }
}

/// Turns the reference grid of a frame on or off. The border turns on with
/// the grid, because the labels sit in the band.
pub fn set_border_grid(state: &mut AppState, id: FrameId, on: bool) {
    edit_border(state, id, |b| {
        b.grid = on;
        b.on |= on;
    });
}

/// Changes the text style of the reference grid of a frame. With `step`,
/// the change is one undo step.
pub fn edit_grid_text(
    state: &mut AppState,
    id: FrameId,
    step: bool,
    edit: impl FnOnce(&mut FurnitureText),
) {
    if step {
        state.save_edit();
    }
    edit_border(state, id, |b| edit(&mut b.grid_text));
    if step {
        state.save_edit();
    }
}

/// Turns the stroke of the border of a frame on or off.
pub fn set_border_stroke(state: &mut AppState, id: FrameId, on: bool) {
    edit_border(state, id, |b| b.stroke = on);
}

pub fn set_border_stroke_color(state: &mut AppState, id: FrameId, color: Rgba) {
    edit_border(state, id, |b| b.stroke_color = color);
}

/// Sets the stroke width of the border of a frame, in points, rounded to
/// 0.05.
pub fn set_border_stroke_width(state: &mut AppState, id: FrameId, width: f64) {
    if width.is_finite() {
        let width = stepped(width, Border::STROKE_WIDTHS, 0.05);
        edit_border(state, id, |b| b.stroke_width = width);
    }
}

/// Changes the frame break of a frame.
pub fn edit_frame_break(state: &mut AppState, id: FrameId, change: impl FnOnce(&mut FrameBreak)) {
    edit_frame(state, id, |f, _| {
        let before = f.frame_break.clone();
        change(&mut f.frame_break);
        f.frame_break != before
    });
}

/// The polygon layers of the project, in the order of the Layers panel.
pub fn polygon_layers(state: &AppState) -> Vec<LayerId> {
    (state.doc.project.layers().iter())
        .filter(|l| l.geometry() == Some(GeometryKind::Polygon))
        .map(|l| l.id)
        .collect()
}

/// The project has a height layer, for a frame break of the land.
pub fn has_height_layer(state: &AppState) -> bool {
    let p = &state.doc.project;
    (p.layers().iter())
        .filter_map(|l| p.raster(l.raster()?))
        .any(super::is_height)
}

/// Turns the frame break of a frame on or off.
pub fn set_frame_break(state: &mut AppState, id: FrameId, on: bool) {
    edit_frame_break(state, id, |b| b.on = on);
}

/// Sets the frame break distance of a frame, in millimeters, rounded to 0.5.
pub fn set_frame_break_distance(state: &mut AppState, id: FrameId, distance: f64) {
    if distance.is_finite() {
        let distance = stepped(distance, FrameBreak::DISTANCES, 0.5);
        edit_frame_break(state, id, |b| b.distance_mm = distance);
    }
}

/// Sets the gap around the frame break of a frame, in millimeters, rounded
/// to its step.
pub fn set_frame_break_gap(state: &mut AppState, id: FrameId, gap: f64) {
    if gap.is_finite() {
        let gap = stepped(gap, FrameBreak::GAPS, FrameBreak::GAP_STEP);
        edit_frame_break(state, id, |b| b.gap_mm = gap);
    }
}

/// Sets the area of the frame break of a frame. An area of a layer with no
/// layer takes the first polygon layer. The chosen features stay.
pub fn set_frame_break_area(state: &mut AppState, id: FrameId, area: FrameBreakArea) {
    let first = polygon_layers(state).first().copied();
    edit_frame_break(state, id, |b| {
        b.area = area;
        if area != FrameBreakArea::Land && b.layer.is_none() {
            b.layer = first;
        }
    });
}

/// Sets the polygon layer of the frame break of a frame. The chosen features
/// of another layer go.
pub fn set_frame_break_layer(state: &mut AppState, id: FrameId, layer: LayerId) {
    edit_frame_break(state, id, |b| {
        if b.layer != Some(layer) {
            b.layer = Some(layer);
            b.features.clear();
        }
    });
}

/// Sets the chosen features of the frame break of a frame.
pub fn set_frame_break_features(
    state: &mut AppState,
    id: FrameId,
    features: std::collections::BTreeSet<vale_store::Uuid>,
) {
    edit_frame_break(state, id, |b| b.features = features);
}

pub fn set_frame_break_whole_features(state: &mut AppState, id: FrameId, on: bool) {
    edit_frame_break(state, id, |b| b.whole_features = on);
}

pub fn set_frame_break_whole_parts(state: &mut AppState, id: FrameId, on: bool) {
    edit_frame_break(state, id, |b| b.whole_parts = on);
}

pub fn set_frame_break_graticule(state: &mut AppState, id: FrameId, on: bool) {
    edit_frame_break(state, id, |b| b.graticule = on);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ring(points: &[(f64, f64)]) -> Vec<Point> {
        points.iter().map(|&(x, y)| Point::new(x, y)).collect()
    }

    #[test]
    fn a_shape_covers_a_rectangle_inside_it_only() {
        let square = vec![ring(&[
            (0.0, 0.0),
            (100.0, 0.0),
            (100.0, 100.0),
            (0.0, 100.0),
        ])];
        assert!(covers(&square, kurbo::Rect::new(10.0, 10.0, 90.0, 90.0)));
        // A rectangle across the edge, around the shape, and outside it.
        assert!(!covers(&square, kurbo::Rect::new(50.0, 50.0, 150.0, 90.0)));
        assert!(!covers(
            &square,
            kurbo::Rect::new(-10.0, -10.0, 110.0, 110.0)
        ));
        assert!(!covers(
            &square,
            kurbo::Rect::new(200.0, 200.0, 300.0, 300.0)
        ));
    }

    #[test]
    fn a_hole_or_a_notch_in_a_rectangle_is_not_covered() {
        let holed = vec![
            ring(&[(0.0, 0.0), (100.0, 0.0), (100.0, 100.0), (0.0, 100.0)]),
            ring(&[(40.0, 40.0), (60.0, 40.0), (60.0, 60.0), (40.0, 60.0)]),
        ];
        assert!(!covers(&holed, kurbo::Rect::new(10.0, 10.0, 90.0, 90.0)));
        assert!(covers(&holed, kurbo::Rect::new(10.0, 10.0, 30.0, 90.0)));
        // An L shape: the notch is in the box of the shape.
        let l = vec![ring(&[
            (0.0, 0.0),
            (100.0, 0.0),
            (100.0, 50.0),
            (50.0, 50.0),
            (50.0, 100.0),
            (0.0, 100.0),
        ])];
        assert!(!covers(&l, kurbo::Rect::new(10.0, 10.0, 90.0, 90.0)));
        assert!(covers(&l, kurbo::Rect::new(10.0, 10.0, 40.0, 90.0)));
    }
}
