//! The iPad layout of the world workspace: a full-screen canvas with
//! floating cards.

use eframe::egui::{self, Order, Rect, Vec2, pos2, vec2};
use vale_sphere::LonLat;
use vale_store::{CollectionId, GeometryKind, ImageId, Layer, LayerId, LayerKind, MapId, RasterId};
use vale_terrain::{FOLDS_TAPER_LENGTH, Mode, TRENCH_DIP_DEG};

pub use super::LayerRef;
use super::about;
use super::atlas::{AtlasTool, FrameTab};
use super::block::{Block, Need};
use super::export_form;
use super::raster_form::{self, RasterForm};
use super::select;
use super::settings_page;
use super::taper;
use super::world_form::{self, WorldForm};
use super::{Action, AppState, Note, SaveMark, Workspace, globe, is_height, panels};
use crate::globe::brush::{
    ABYSSAL_RATE_MM, BASIN_AGE, BASIN_DENSITY, BASIN_DEPOSITION, BASIN_LAKES, BASIN_RIVER_CUT,
    BRANCHING, CHANNEL_KM, COAST_KM, COAST_WIDTH_KM, DEPOSITION, EROSION, FLATTEN_RATE,
    FLOODPLAIN_WIDTH_KM, FLOOR_AGE_MYR, FLOW, FOLDS_SKEW, FOLDS_UNEVEN, HILL_BEND, HILL_LENGTH,
    HILL_SCALE, HOTSPOT_CHAIN_AGE, HOTSPOT_SPACING_LIMITS, HOTSPOT_SPEED, INLET_WIDTH_KM,
    IRREGULARITY, LAND_ROUGHNESS_LIMITS, LAND_SHELF_NOISE_LIMITS, LEVELS_FEATHER_LIMITS,
    NOISE_GRAIN, RIDGE_HILLS, RIDGE_MAGMA, RIDGE_OFFSET_KM, RIDGE_SEGMENT_KM, RIDGE_SPREAD_MM,
    RIVER_SIZE, SCALE_KM, SCARP_DROP, SCARP_STEP_COUNT, SCARP_WIDTH, SEAMOUNT_DENSITY, SEED, SHAPE,
    TALUS_DEG, TERRACE_STEP_M, TILT_ANGLES, TRENCH_BEND, TRENCH_DEPTH_M, TRENCH_GAP_KM, WARP_KM,
    needs_height, range_spacing_limits, shape_text,
};
use crate::globe::brush::{AreaPaint, BrushSettings, brush_radius};
use crate::globe::combine::PolygonMode;
use crate::globe::line::{DEFAULT_SMOOTHING, LineSettings};
use crate::globe::snap;
use crate::globe::sweep;
use crate::globe::{Finish, Tool};
use crate::session::{WorldFile, named_worlds};
use crate::strip::{self, Slider};
use crate::world;

pub mod atlas;
pub mod browser;
pub mod cases;
pub mod chip_popover;
pub mod classify;
pub mod collection;
pub mod collection_choice;
pub mod color_page;
pub mod compile_card;
pub mod copy_style;
pub mod dock_ui;
pub mod edge_labels;
pub mod expression;
pub mod eyedropper;
pub mod fields;
pub mod filter;
pub mod flyout;
pub mod font_picker;
pub mod fonts;
pub mod frame_break;
pub mod furniture;
pub mod geometry;
pub mod grid_labels;
pub mod height_fit;
pub mod height_range;
pub mod label_text;
pub mod labels;
pub mod list;
pub mod manage;
pub mod map_card;
pub mod number;
pub mod panels_menu;
pub mod panes;
pub mod point_card;
pub mod popover;
pub mod ramp_editor;
pub mod raster;
pub mod readout;
pub mod rock;
pub mod rules;
pub mod selectable;
pub mod stops;
pub mod table;
pub mod text_style;
pub mod toolbox;
pub mod value;
pub mod widgets;

use vale_shell::compact::{self, SheetState};
pub use vale_shell::pad::{icons, motion, theme};

use flyout::{Choice, Flyout, Flyouts};
use geometry::{
    BrushCard, ColumnInput, Input, MEASURE_CELLS, PAD, ROW, Rects, SELECT_CELLS, TOOLS, TOUCH,
    VERTEX_CELLS, WidthClass,
};
use icons::Icon;
use number::{Number, Scale};
use widgets::{BODY_PAD, Controls, panel_row};

/// The tool that moves and zooms the view, in both workspaces.
pub const PAN: &str = "Pan";
/// The cell of the tool strip with the tools of the selected vector layer.
pub const VECTOR: &str = "Vector";
/// The tool that draws in a line layer.
pub const LINE: &str = "Line";
/// The tool that draws in a polygon layer.
pub const POLYGON: &str = "Polygon";
/// The tool that paints in a polygon layer with a round brush.
pub const POLYGON_BRUSH: &str = "Polygon brush";
/// The slider of the radius of the Polygon brush.
pub const POLYGON_BRUSH_SIZE: &str = "Size";
/// The slider of the radius of the Polygon brush in the Brush panel.
pub const POLYGON_BRUSH_PANEL_SIZE: &str = "Polygon brush size";
/// The tool that places points in a point layer.
pub const POINT: &str = "Point";
/// The tool that splits lines and polygons along a stroke.
pub const SPLIT: &str = "Split";
/// The tool that edits the vertices of lines and polygons.
pub const VERTEX: &str = "Vertex";
/// The switch of the Vertex tool that moves the vertices at one position in
/// all features together.
pub const MOVE_SHARED: &str = "Move shared vertices";
/// The button of the Vertex tool that deletes the selected vertices.
pub const DELETE_VERTEX: &str = "Delete vertex";
/// The button of the Vertex tool that smooths the selected part.
pub const SMOOTH_VERTICES: &str = "Smooth vertices";

/// A tool of the Vector cell.
pub struct VectorTool {
    pub tool: Tool,
    pub name: &'static str,
    pub icon: Icon,
    /// The kinds of the layers that the tool works in.
    pub kinds: &'static [GeometryKind],
    /// The tool draws new features, and the others edit features.
    pub draws: bool,
}

/// The tools of the Vector cell.
pub const VECTOR_TOOLS: [VectorTool; 6] = [
    VectorTool {
        tool: Tool::Line,
        name: LINE,
        icon: Icon::Line,
        kinds: &[GeometryKind::Line],
        draws: true,
    },
    VectorTool {
        tool: Tool::Polygon,
        name: POLYGON,
        icon: Icon::Polygon,
        kinds: &[GeometryKind::Polygon],
        draws: true,
    },
    VectorTool {
        tool: Tool::PolygonBrush,
        name: POLYGON_BRUSH,
        icon: Icon::PolygonBrush,
        kinds: &[GeometryKind::Polygon],
        draws: true,
    },
    VectorTool {
        tool: Tool::Point,
        name: POINT,
        icon: Icon::Point,
        kinds: &[GeometryKind::Point],
        draws: true,
    },
    VectorTool {
        tool: Tool::Vertex,
        name: VERTEX,
        icon: Icon::Vertex,
        kinds: &[GeometryKind::Line, GeometryKind::Polygon],
        draws: false,
    },
    VectorTool {
        tool: Tool::Split,
        name: SPLIT,
        icon: Icon::Split,
        kinds: &[GeometryKind::Line, GeometryKind::Polygon],
        draws: false,
    },
];

/// The tools of the Vector cell for a kind of layer: the tool that draws,
/// and then the tools that edit.
pub fn vector_tools(kind: GeometryKind) -> Vec<&'static VectorTool> {
    let of = |draws: bool| {
        (VECTOR_TOOLS.iter()).filter(move |t| t.draws == draws && t.kinds.contains(&kind))
    };
    of(true).chain(of(false)).collect()
}
/// The slider of the smoothing of the line tool and the polygon tool.
pub const SMOOTHING: &str = "Smoothing";
/// The button of the brush card that turns all snapping on and off.
pub const SNAP: &str = "Snap";
/// The button of the brush card that turns the terrain fit of the line
/// tool on and off.
pub const TERRAIN_FIT: &str = "Terrain fit";
/// The switch of the sheet that turns the terrain fit on and off.
pub const TERRAIN_FIT_SWITCH: &str = "Line terrain fit";
/// The button that makes a stroke from an outline reshape the feature.
pub const RESHAPE: &str = "Reshape";
/// The cell of the brush card that opens the flyout of the modes of the
/// polygon tool.
pub const POLYGON_MODE: &str = "Polygon mode";
/// The modes of the polygon tool.
pub const POLYGON_MODES: [(&str, Icon, PolygonMode); 3] = [
    ("New", Icon::Polygon, PolygonMode::New),
    ("Add", Icon::PolygonAdd, PolygonMode::Add),
    ("Subtract", Icon::PolygonSubtract, PolygonMode::Subtract),
];
/// The cell of the brush card that opens the flyout of the area paint of
/// the Mountains mode and the Basin mode.
pub const AREA_PAINT: &str = "Area paint";
/// The choices of the area paint. The Mountains mode has the first two.
pub const AREA_PAINTS: [(&str, Icon, AreaPaint); 3] = [
    ("Add", Icon::PolygonAdd, AreaPaint::Add),
    ("Subtract", Icon::PolygonSubtract, AreaPaint::Subtract),
    ("River", Icon::River, AreaPaint::River),
];
/// The cell of the context strip that clears the selection.
pub const DESELECT: &str = "Deselect";
/// The name of the Reshape switch of the Brush panel.
pub const RESHAPE_SWITCH: &str = "Reshape switch";
/// The switch that makes a reshape of a polygon also reshape the polygons
/// that share its border.
pub const SHARED_BORDERS_SWITCH: &str = "Shared borders switch";
/// The slider of the balance between the sketch and the terrain.
pub const TERRAIN_BALANCE: &str = "Terrain fit balance";
/// The cell of the tool strip that chooses the Measure tool.
pub const MEASURE: &str = "Measure";
/// The cell of the card of the Measure tool that clears the path.
pub const CLEAR_PATH: &str = "Clear path";
/// The cell of the context strip that chooses the Cross section tool.
pub const SECTION: &str = "Cross section";
/// The cell of the Cross section tool that clears its line.
pub const CLEAR_LINE: &str = "Clear line";
/// The switch of the sheet that turns all snapping on and off.
pub const SNAPPING: &str = "Snapping";
/// The slider of the snap distance, in points.
pub const SNAP_DISTANCE: &str = "Snap distance";
/// The cell of the tool strip with the modes that shape the height freely.
pub const SCULPT: &str = "Sculpt";
/// The cell of the tool strip with the modes that model the terrain. They
/// paint a height layer only.
pub const TERRAIN: &str = "Terrain";
/// The modes of the Sculpt cell.
pub const SCULPT_MODES: [(&str, Icon, Mode); 8] = [
    ("Raise", Icon::Raise, Mode::Raise),
    ("Lower", Icon::Lower, Mode::Lower),
    ("Smooth", Icon::Smooth, Mode::Smooth),
    ("Flatten", Icon::Flatten, Mode::Flatten),
    ("Paint", Icon::Paint, Mode::Paint),
    ("Warp", Icon::Warp, Mode::Warp),
    ("Push", Icon::Push, Mode::Push),
    ("Noise", Icon::Noise, Mode::Noise),
];
/// The modes of the Terrain cell, by section: land, erosion, and sea floor.
pub const TERRAIN_MODES: [(&str, Icon, Mode); 26] = [
    (panels::MOUNTAINS, Icon::Mountains, Mode::Mountains),
    (panels::RANGE, Icon::Range, Mode::Range),
    (panels::FOLDS, Icon::Folds, Mode::Folds),
    (panels::TILT, Icon::Tilt, Mode::Tilt),
    ("Uplift", Icon::Uplift, Mode::Uplift),
    (panels::BASIN, Icon::Basin, Mode::Basin),
    (panels::ISLAND, Icon::Island, Mode::Island),
    (panels::LEVELS, Icon::Levels, Mode::Levels),
    (panels::LAND, Icon::Continent, Mode::Land),
    (panels::COASTLINE, Icon::Coastline, Mode::Coastline),
    ("Erode", Icon::Erode, Mode::Erode),
    ("Carve", Icon::Carve, Mode::Carve),
    ("Ridge", Icon::Ridge, Mode::Ridge),
    ("Deposit", Icon::Deposit, Mode::Deposit),
    ("Weather", Icon::Weather, Mode::Weather),
    ("Shape", Icon::Shape, Mode::Shape),
    ("Terrace", Icon::Terrace, Mode::Terrace),
    (panels::MARGIN, Icon::Margin, Mode::Margin),
    (panels::OCEAN_RIDGE, Icon::OceanRidge, Mode::OceanRidge),
    (
        panels::ABYSSAL_HILLS,
        Icon::AbyssalHills,
        Mode::AbyssalHills,
    ),
    (panels::TRENCH, Icon::Trench, Mode::Trench),
    (panels::PLATEAU, Icon::Plateau, Mode::Plateau),
    (panels::SCARP, Icon::Scarp, Mode::Scarp),
    (panels::SEAMOUNTS, Icon::Seamounts, Mode::Seamounts),
    (panels::HOTSPOT, Icon::Hotspot, Mode::Hotspot),
    (panels::ISLAND_CHAIN, Icon::IslandChain, Mode::IslandChain),
];
/// The sections of the flyout of the Terrain cell: the name that the
/// tooltip shows, the name of the control, the icon, and the modes in
/// `TERRAIN_MODES`. Each section opens a submenu.
pub const TERRAIN_SECTIONS: [Section; 3] = [
    ("Land", "Land modes", Icon::Land, 0..10),
    ("Erosion", "Erosion modes", Icon::Erosion, 10..17),
    ("Sea floor", "Sea floor modes", Icon::SeaFloor, 17..26),
];
/// A section of the flyout of a brush cell.
pub type Section = (&'static str, &'static str, Icon, std::ops::Range<usize>);

/// A cell of the tool strip that chooses the brush, and the group of the
/// modes in its flyout.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum ModeGroup {
    Sculpt,
    Terrain,
}

impl ModeGroup {
    pub const ALL: [ModeGroup; 2] = [ModeGroup::Sculpt, ModeGroup::Terrain];

    /// The name of the cell.
    pub fn name(self) -> &'static str {
        match self {
            ModeGroup::Sculpt => SCULPT,
            ModeGroup::Terrain => TERRAIN,
        }
    }

    pub fn modes(self) -> &'static [(&'static str, Icon, Mode)] {
        match self {
            ModeGroup::Sculpt => &SCULPT_MODES,
            ModeGroup::Terrain => &TERRAIN_MODES,
        }
    }

    /// The group of a mode. The modes that need a height layer are Terrain.
    pub fn of(mode: Mode) -> ModeGroup {
        if needs_height(mode) {
            ModeGroup::Terrain
        } else {
            ModeGroup::Sculpt
        }
    }

    fn index(self) -> usize {
        self as usize
    }

    /// The sections of the flyout. A group with no sections lists all its
    /// modes.
    pub fn sections(self) -> &'static [Section] {
        match self {
            ModeGroup::Sculpt => &[],
            ModeGroup::Terrain => &TERRAIN_SECTIONS,
        }
    }

    /// The section of the mode at `index` in `modes`.
    pub fn section_of(self, index: usize) -> usize {
        (self.sections().iter())
            .position(|(.., range)| range.contains(&index))
            .unwrap_or(0)
    }

    pub fn first(self) -> Mode {
        self.modes()[0].2
    }
}

/// The name and the icon of a brush mode.
pub fn mode_face(mode: Mode) -> (&'static str, Icon) {
    ModeGroup::of(mode)
        .modes()
        .iter()
        .find(|(_, _, m)| *m == mode)
        .map_or(("Raise", Icon::Raise), |&(name, icon, _)| (name, icon))
}

/// The name of the row that opens the properties of the world.
pub const WORLD_PROPERTIES: &str = "World properties";
/// The row of the menu of the worlds that saves the open project.
pub const SAVE: &str = "Save";
/// The button that opens the menu of the worlds.
pub const WORLDS: &str = "Worlds";
/// The row of the workspace menu that opens the menu of the worlds.
pub const WORLDS_ROW: &str = "Worlds…";
/// The width that the Worlds button and its line add to the workspace card.
const WORLDS_LEAD: f32 = TOUCH + 9.0;
/// The number of worlds that the menu keeps on a short screen.
const MIN_WORLD_ROWS: usize = 2;
/// The name of the row that imports a heightmap into a height layer.
pub const IMPORT_HEIGHTMAP: &str = "Import heightmap…";
pub use crate::ui::raster_export_form::EXPORT_LAYER;

/// The button of the Layers panel that opens the menu of the new layers.
pub const ADD_LAYER: &str = "Add layer";
/// The field of the panel of a vector layer with the name of the layer.
pub const LAYER_NAME: &str = "Layer name";
/// The slider of the panel of a raster layer that sets its opacity.
pub const OPACITY: &str = "Layer opacity";
/// The row of the menu of the new layers that opens the form of a new raster
/// layer.
pub const NEW_RASTER: &str = "Raster…";
/// The row of the menu of the new layers that adds an image layer from a
/// file.
pub const NEW_IMAGE: &str = "Reference image…";
/// The row of the menu of the new layers that adds vector layers from a
/// GeoJSON file.
pub const NEW_GEOJSON: &str = "GeoJSON…";
/// The row of the menu of the new layers that opens the form of a new
/// height layer with a heightmap file.
pub const NEW_HEIGHTMAP: &str = "Heightmap…";
/// The heading of the rows of the menu of the new layers that make an empty
/// layer.
pub const NEW_SECTION: &str = "New";
/// The heading of the rows of the menu of the new layers that read a file.
pub const IMPORT_SECTION: &str = "Import";
/// The height of a heading of the menu of the new layers.
const MENU_HEADING: f32 = 28.0;

/// The section of the import and the export of a raster layer.
pub const FILE: &str = "File";
/// The rows of the menu of the new vector layers.
const NEW_LAYERS: [(&str, GeometryKind); 3] = [
    ("Lines", GeometryKind::Line),
    ("Points", GeometryKind::Point),
    ("Polygons", GeometryKind::Polygon),
];
/// The width of the menu of the new layers.
const ADD_WIDTH: f32 = 220.0;
/// The width of the menu of the new layers while it shows the picker of
/// its Collection row.
const PICK_WIDTH: f32 = 320.0;
pub use list::{HOLD_SLOP, HOLD_TIME};

/// A panel that a button of the layout opens.
#[derive(Copy, Clone, Debug, PartialEq, Eq, Hash, clap::ValueEnum)]
pub enum Panel {
    Brush,
    /// The snap settings, and the snap targets of the active layer.
    Snap,
    /// The layers of the world, or in the Atlas the layers of the map of
    /// the selected frame.
    Layers,
    Toolbox,
    Attributes,
    /// The settings of the selected map frame or item of the page.
    Properties,
    /// The projection of the map of the selected frame.
    Projection,
    /// The label classes of the map of the selected frame.
    Labels,
    /// The open page of the atlas.
    Pages,
    /// The fit of an imported heightmap. It is open while the fit is.
    #[value(skip)]
    Fit,
}

impl Panel {
    fn key(self) -> &'static str {
        match self {
            Panel::Brush => "pad-brush",
            Panel::Snap => "pad-snap",
            Panel::Layers => "pad-layers",
            Panel::Toolbox => "pad-toolbox",
            Panel::Attributes => "pad-attributes",
            Panel::Properties => "pad-properties",
            Panel::Projection => "pad-projection",
            Panel::Labels => "pad-labels",
            Panel::Pages => "pad-pages",
            Panel::Fit => "pad-fit",
        }
    }

    /// The tab of the panel of a frame of the desktop layout that holds the
    /// same rows.
    pub fn frame_tab(self) -> Option<FrameTab> {
        match self {
            Panel::Properties => Some(FrameTab::Frame),
            Panel::Projection => Some(FrameTab::Projection),
            Panel::Layers => Some(FrameTab::Layers),
            Panel::Labels => Some(FrameTab::Labels),
            _ => None,
        }
    }
}

impl From<FrameTab> for Panel {
    fn from(tab: FrameTab) -> Panel {
        match tab {
            FrameTab::Frame => Panel::Properties,
            FrameTab::Projection => Panel::Projection,
            FrameTab::Layers => Panel::Layers,
            FrameTab::Labels => Panel::Labels,
        }
    }
}

/// A page of a panel. A raster layer has the pages of its style, a vector
/// layer has the pages of its fields, and the Brush panel has the page of
/// the taper.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Page {
    Ramps,
    Stops,
    Hillshade,
    /// The smoothing of a raster layer.
    Smoothing,
    /// The rivers of a height layer.
    Rivers,
    Blend,
    /// The elevation range of a height layer.
    Range,
    /// The rock layers of a height layer.
    Rock,
    /// The field with this index.
    Field(usize),
    NewField,
    /// The rule with this index.
    Rule(usize),
    /// The rules that the Style section selects.
    Rules,
    /// The symbols that the rule with this index can pick.
    Symbols(usize),
    /// The shapes of the marker of the rule with this index.
    MarkerShape(usize),
    /// The fill of the marker of the rule with this index.
    MarkerFill(usize),
    /// The attribute table of the layer.
    Table,
    /// The form that replaces the rules with a rule for each class.
    Classify,
    /// The labels of the colors of the ramp with this index.
    RampLabels(usize),
    /// The editor of a new ramp, which `AppState::ramp_draft` holds.
    RampEditor,
    /// The mask of the style of the layer.
    Mask,
    /// The label text of the layer.
    LabelText,
    /// The height layer of the Flow lines of the layer, from the rule with
    /// this index, or from the selected rules.
    FlowHeight(Option<usize>),
    /// The dash pattern of the rule with this index, or of the selected rules.
    DashPattern(Option<usize>),
    /// The collections of the layer.
    Collections,
    /// The maps and the map styles that the globe style can copy from.
    CopyStyle,
    /// The taper of the Folds mode, in the Brush panel.
    Taper,
    /// The profile of the Coastline mode, in the Brush panel.
    Profile,
}

/// The state of the iPad layout.
#[derive(Default)]
pub struct PadState {
    /// The dock of each workspace.
    pub docks: panes::Docks,
    /// The workspace of the dock that the methods of the panels use.
    pub workspace: Workspace,
    /// The dock on the screen: its drag, its place in the last frame, the
    /// menu of a tab, and the heights of the pages.
    pub dock_ui: dock_ui::DockUi<Panel>,
    /// The edit of the elevation range of a height layer.
    pub range: Option<height_range::RangeEdit>,
    /// The edit of the rock layers of a height layer.
    pub rock: Option<rock::RockEdit>,
    /// The range on the card of the fit of a heightmap.
    pub fit: Option<height_fit::FitDraft>,
    /// The card of the fit of a heightmap in the last frame.
    pub fit_card: Option<Rect>,
    /// The selection of the Atlas in the last frame.
    pub atlas_selection: Option<crate::ui::atlas::AtlasSelection>,
    /// The tab of the frame of the Atlas in the last frame.
    pub atlas_tab: Option<FrameTab>,
    /// The page of the panel of the layer of `layer` that the Layers panel
    /// shows.
    pub page: Option<Page>,
    /// The page of a setting of the mode that the Brush panel shows.
    pub brush_page: Option<Page>,
    /// The page and the search of the Toolbox panel.
    pub toolbox: toolbox::ToolboxState,
    /// The texts of the open page of a field.
    field: Option<fields::Draft>,
    /// The layer that the Layers panel shows. `None`: the panel shows the
    /// list of the layers.
    pub layer: Option<LayerRef>,
    /// The menu of the new layers is open.
    pub add: bool,
    /// The choice of the Collection row of the menu of the new layers.
    pub add_collection: Option<crate::ui::collection_choice::CollectionChoice>,
    /// The menu of the new layers shows the picker of its Collection row.
    pub add_picking: bool,
    /// The picker of the Collection row of a form.
    pub collection_picker: collection_choice::Picker,
    /// The menu of the new layers in the last frame.
    pub add_rect: Option<Rect>,
    /// The button of this frame that opens the menu of the new layers.
    pub(in crate::ui) add_button: Option<Rect>,
    /// The cards of the checked collections in the Layers panel.
    pub cards: collection::Cards,
    /// The collection popover of the Layers panel is open.
    pub collections_menu: bool,
    /// The button of this frame that opens the collection popover.
    pub collections_button: Option<Rect>,
    /// The card of the collection menu in the last frame.
    pub collections_rect: Option<Rect>,
    /// The gestures of the list of the collections in the collection menu.
    pub collection_list: list::ListState<CollectionId>,
    /// The Maps side of the collection menu shows.
    pub maps_side: bool,
    /// The gestures of the list of the maps in the collection menu.
    pub map_list: list::ListState<MapId>,
    /// The gestures of the list of the Collections page of a layer.
    pub layer_collections: list::ListState<CollectionId>,
    /// The text of the search field of the Collections page of a layer.
    pub collection_search: String,
    /// The pages of the collections.
    pub manage: manage::ManageState,
    /// The list of the fields of a vector layer. A key is a layer and the
    /// index of a field.
    pub field_list: list::ListState<(LayerId, usize)>,
    /// The text of the name field of the panel of a vector layer.
    name: Option<(LayerRef, String)>,
    /// The card that a row of the View popover opened.
    pub view_list: Option<ViewList>,
    /// The place of that card in the last frame.
    pub view_list_rect: Option<Rect>,
    /// The row that opened that card, if the last frame drew it.
    pub view_list_row: Option<Rect>,
    /// The card of the View button and the scale bar of the readout in the
    /// last frame.
    pub view_rect: Option<Rect>,
    /// The View button of the readout in the last frame.
    view_button: Option<Rect>,
    /// The View popover is open.
    pub view_menu: bool,
    /// The View popover in the last frame.
    pub view_menu_rect: Option<Rect>,
    /// The card of the place above the readout in the last frame.
    pub place_rect: Option<Rect>,
    /// The capsule of the scale bar of a compact screen in the last frame.
    pub scale_rect: Option<Rect>,
    /// A finger, the pen, or the mouse button is down on the canvas.
    pub canvas_down: bool,
    /// The pen hovers over the canvas.
    pub pen_hover: bool,
    /// The last time that `canvas_down` or `pen_hover` was true.
    last_down: Option<std::time::Instant>,
    /// The banner of the last frame: a save that failed, or a raster layer
    /// that does not fit in the memory.
    pub banner: Option<Rect>,
    /// The card of the map on the globe in the last frame.
    pub map_card: Option<Rect>,
    /// The label at the end of the scale bar of the readout in the last
    /// frame.
    pub readout_scale: Option<String>,
    /// The workspace menu is open.
    pub menu: bool,
    /// The Panels menu is open.
    pub panels_menu: bool,
    /// The Panels menu in the last frame.
    pub panels_menu_rect: Option<Rect>,
    /// The worlds of the open menu of the worlds. `None`: the menu is closed.
    pub worlds: Option<Vec<WorldFile>>,
    /// The menu of the worlds in the last frame.
    pub worlds_rect: Option<Rect>,
    /// The cells with a flyout, and the open flyout.
    pub flyouts: Flyouts,
    /// The list of the Selectable cell of the Select tool is open.
    pub selectable: bool,
    /// The last mode that was chosen in each group, by `ModeGroup::ALL`.
    /// `None`: the first mode of the group.
    group_modes: [Option<Mode>; 2],
    /// The open section of the flyout of a brush cell.
    pub section: Option<usize>,
    /// The last tool that was chosen in the Vector cell.
    vector_tool: Option<Tool>,
    /// The last kind that was chosen in the Furniture cell of the Atlas.
    furniture_kind: Option<crate::ui::atlas::ItemKind>,
    /// The name of the tool that the Vector cell shows, while it is on.
    pub vector_face: Option<&'static str>,
    /// The offset of the sheet of a compact screen.
    pub sheet: SheetState,
    /// The controls of the last frame.
    pub controls: Controls,
    /// The places of the cards in the last frame.
    pub rects: Option<Rects>,
    /// The region that the system reserves around a camera at the top of
    /// the screen, in points.
    pub camera: Option<Rect>,
    /// The folding region of a partially folded device, in points.
    pub fold: Option<Rect>,
    /// The pane of each open tab of the last frame, by its panel.
    pub panels: Vec<(Panel, Rect)>,
    /// The workspace menu of the last frame.
    pub menu_rect: Option<Rect>,
    /// The label and the icon of each brush cell in the last frame, by
    /// `ModeGroup::ALL`.
    pub brush_faces: [Option<(&'static str, Icon)>; 2],
    /// The Style section of the panel of a raster layer.
    pub style: raster::StyleState,
    /// The Style section of the panel of a vector layer.
    pub rules: rules::RulesState,
    /// The picker page of a color.
    pub color_page: color_page::ColorPages,
}

impl PadState {
    /// The dock of the workspace.
    pub fn dock(&self) -> &panes::Dock {
        match self.workspace {
            Workspace::Globe => &self.docks.world,
            Workspace::Atlas => &self.docks.atlas,
        }
    }

    pub fn dock_mut(&mut self) -> &mut panes::Dock {
        match self.workspace {
            Workspace::Globe => &mut self.docks.world,
            Workspace::Atlas => &mut self.docks.atlas,
        }
    }

    /// The panel is a tab of a pane of the dock.
    pub fn is_open(&self, panel: Panel) -> bool {
        self.dock().is_open(panel)
    }

    /// The panel is the open tab of its pane. On a compact screen, it is
    /// the panel of the sheet.
    pub fn shows(&self, panel: Panel) -> bool {
        match self.rects.is_some_and(|r| r.class == WidthClass::Compact) {
            true => self.sheet_panel() == Some(panel),
            false => self.dock().shows(panel),
        }
    }

    /// Shows a panel in the dock.
    pub fn open(&mut self, panel: Panel) {
        if !self.dock().shows(panel) {
            self.sheet.offset = 0.0;
        }
        self.dock_mut().open(panel);
        for list in self.cards.lists.values_mut() {
            list.open = None;
        }
    }

    pub fn close(&mut self, panel: Panel) {
        self.dock_mut().close(panel);
    }

    /// Closes a panel that shows, and else shows it. A panel in a folded
    /// pane shows.
    pub fn toggle(&mut self, panel: Panel) {
        if self.shows(panel) && !self.dock().folded(panel) {
            self.close(panel);
        } else {
            self.open(panel);
        }
    }

    /// The panel that a sheet shows: the panel of the last focus, or else
    /// the open tab of the last pane.
    pub fn sheet_panel(&self) -> Option<Panel> {
        self.dock().sheet_panel()
    }
}

pub const WORKSPACES: [&str; 2] = ["World", "Atlas"];
/// The Toolbox panel and its tile in the Panels menu.
pub const TOOLBOX: &str = "Toolbox";
/// The Layers panel and its tile in the Panels menu.
pub const LAYERS: &str = "Layers";
/// The button that opens the Panels menu.
pub const PANELS: &str = "Panels";
/// The button that hides and shows the dock.
pub const DOCK: &str = "Dock";
/// The button of the readout that opens the View popover.
pub const VIEW: &str = "View";
/// The segments of the globe and of the flat view, in the View popover.
pub const VIEWS: [&str; 2] = ["Globe", "Flat"];
/// The action that makes the place at the middle of the canvas the center of
/// the projection of the flat view.
pub const RECENTER: &str = "Recenter";
/// The action that puts the center of the projection and the view back.
pub const RESET: &str = "Reset view";
/// The row that opens the list of the projections.
pub const PROJECTION: &str = "Projection";
/// The switch of the View popover that shows the graticule.
pub const GRATICULE: &str = "Graticule";
/// The switch of the colors of the rock at the surface.
pub const ROCK_OVERLAY: &str = "Rock overlay";
/// The row that goes back from a card to the View popover.
pub const BACK_TO_VIEW: &str = "Back to View";
/// The row that opens the settings of the rock overlay.
pub const OVERLAY_SETTINGS: &str = "Overlay settings";
/// The slider of the opacity of the rock overlay.
pub const OVERLAY_OPACITY: &str = "Overlay opacity";
/// The switch of the color of plain rock in the rock overlay.
pub const PLAIN_ROCK: &str = "Plain rock";

/// A card that a row of the View popover opens beside the popover.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ViewList {
    /// The projections of the flat view.
    Projections,
    /// The settings of the rock overlay.
    Overlay,
}
/// The width of the space of a divider in a row of buttons.
pub(super) const DIVIDER: f32 = 9.0;

/// The text of the position readout.
/// `value` is the value of the raster layer at the place, with its unit.
pub fn readout_text(lonlat: Option<LonLat>, value: Option<&str>) -> String {
    let Some([lon, lat]) = lonlat else {
        return "–".to_owned();
    };
    let east = if lon < 0.0 { 'W' } else { 'E' };
    let north = if lat < 0.0 { 'S' } else { 'N' };
    let place = format!("{:.1}°{east} {:.1}°{north}", lon.abs(), lat.abs());
    match value {
        Some(value) => format!("{place}{}{value}", crate::world::VALUE_GAP),
        None => place,
    }
}

/// The text of the readout: the place and the value, or the result of the
/// Measure tool.
pub fn readout_line(state: &AppState) -> String {
    if let Some(text) = state.measure_readout() {
        return text;
    }
    let value = state.readout_value();
    readout_text(state.cursor_lonlat, value.as_deref())
}

pub fn draw(ui: &mut egui::Ui, state: &mut AppState) {
    let ctx = ui.ctx().clone();
    state.pad.workspace = Workspace::Globe;
    widgets::set_backdrop(&ctx, state.globe.backdrop());
    let screen = ctx.viewport_rect();
    // The globe paints after the panels, so a change in a panel shows in
    // the same frame. The dock floats over the canvas.
    let bands = geometry::bands(&ctx);
    let canvas = ui.scope_builder(egui::UiBuilder::new().max_rect(screen), |ui| {
        ui.set_clip_rect(screen);
        globe::canvas_input(ui, state, theme::canvas())
    });

    let class = WidthClass::of(screen.width());
    pin_sheet(&mut state.pad);
    let mut input = Input {
        screen,
        bands,
        workspace_width: workspace_width(ui, class, WORKSPACES[0]),
        panel: has_sheet(state, class),
        sheet_offset: state.pad.sheet.offset,
        cells: card_cells(&state.globe),
        strip: has_strip(&state.globe),
        extra: extra_cells(state),
        tools: TOOLS,
        row: class == WidthClass::Compact,
        column: column_input(state),
        dock_width: state.pad.docks.world.width,
        camera: state.pad.camera,
        fold: state.pad.fold,
        glass: state.globe.backdrop().is_some(),
        keyboard: ctx.egui_wants_keyboard_input(),
        top_view: class == WidthClass::Compact,
    };
    let mut rects = geometry::layout(&input);
    state.pad.sheet.offset = input
        .sheet_offset
        .clamp(-rects.sheet_rise, rects.sheet_travel);
    if input.panel {
        input.sheet_offset = state.pad.sheet.offset;
        rects = geometry::layout(&input);
    }

    let mut controls = std::mem::take(&mut state.pad.controls);
    controls.clear();
    state.pad.panels.clear();
    state.pad.flyouts.begin_frame();
    state.pad.menu_rect = None;
    state.pad.add_button = None;
    if !state.globe.brushing() || state.globe.brush.mode != Mode::Flatten {
        state.globe.pick_level = false;
    }
    let blocks = state.blocks();
    let flyouts = &mut state.pad.flyouts;
    if let Some(Flyout::Brush(group)) = flyouts.open
        && blocks.brush(group.first()).is_some()
    {
        flyouts.open = None;
    }
    let one_tool = vector_kind(&state.globe).is_none_or(|k| vector_tools(k).len() < 2);
    if one_tool && flyouts.open == Some(Flyout::Vector) {
        flyouts.open = None;
    }
    if area_paints(&state.globe).is_none() && flyouts.open == Some(Flyout::AreaPaint) {
        flyouts.open = None;
    }

    top_row(&ctx, state, &mut controls, &rects);
    if rects.row {
        let closing = closing_sheet(&ctx, &input, &rects);
        bottom_bar(&ctx, state, &mut controls, &rects, &mut footer, closing);
    } else {
        rail_closing(&ctx, state, &rects, closing_sheet(&ctx, &input, &rects));
        tool_column(&ctx, state, &mut controls, &rects);
    }
    // A button above can open or close a panel. The panels use the new state.
    input.panel = has_sheet(state, class);
    input.cells = card_cells(&state.globe);
    input.column = column_input(state);
    input.sheet_offset = state.pad.sheet.offset;
    rects = geometry::layout(&input);
    if input.panel {
        input.sheet_offset = state.pad.sheet.shown_offset(&ctx, rects.sheet_closed);
        rects = geometry::layout(&input);
    }
    table::check(state);
    table::widen(state, &mut rects);
    popover::set_layout(&ctx, &rects);
    expression::widen(state, &mut rects);
    state.sync_selection_form(state.pad.shows(Panel::Attributes));
    select::drop_focus(&ctx, state);
    state.pad.collections_rect = None;
    state.pad.collections_button = None;
    height_fit::sync_panel(state);
    dock_ui::show(&ctx, state, &mut controls, &rects, &mut footer);
    height_fit::pad(&ctx, state, &mut controls);
    super::new_feature::keep_in_view(&ctx, state, &rects);
    expire_notes(&ctx, state);
    let room = raster::CardRoom::pad(&rects);
    raster::band_card(&ctx, state, &mut controls, &room);
    color_page::frame(&ctx, state);
    raster::reset_card(&ctx, state, &mut controls, &room);
    raster::ramp_card(&ctx, state, &mut controls, &room, None);
    readout::readout(&ctx, state, &mut controls, &rects);
    let free = compile_card::free_part(state, &rects);
    compile_card::globe(&ctx, state, free);
    let room = super::section::pad_room(state, free, &rects);
    super::section::card(&ctx, state, &mut controls, room);
    held_card(&ctx, state, &mut controls, &rects);
    readout::view_menu(&ctx, state, &mut controls, &rects);
    if state.pad.menu && class == WidthClass::Compact {
        menu(&ctx, state, &mut controls, &rects);
    } else {
        state.pad.menu = false;
    }
    flyout::tooltip(&ctx, state.globe.backdrop(), &mut state.pad.flyouts, &rects);
    state.pad.panels_menu_rect = None;
    if state.pad.panels_menu {
        let groups = panels_menu::world(state);
        panels_menu::show(&ctx, state, &mut controls, &rects, &groups);
    }
    match state.pad.flyouts.open {
        Some(Flyout::Brush(group)) => brush_flyout(&ctx, state, &mut controls, &rects, group),
        Some(Flyout::PolygonMode) => polygon_flyout(&ctx, state, &mut controls, &rects),
        Some(Flyout::AreaPaint) => area_flyout(&ctx, state, &mut controls, &rects),
        Some(Flyout::Vector) => vector_flyout(&ctx, state, &mut controls, &rects),
        // The cells of the Atlas are not here.
        Some(Flyout::Frame | Flyout::Furniture) => state.pad.flyouts.open = None,
        None => {}
    }
    state.pad.add_rect = None;
    match state.pad.add_button {
        Some(button) if state.pad.add => add_menu(&ctx, state, &mut controls, &rects, button),
        _ => state.pad.add = false,
    }
    state.pad.worlds_rect = None;
    if state.pad.worlds.is_some() {
        worlds_menu(&ctx, state, &mut controls, &rects);
    }
    world_form::pad(&ctx, state, &mut controls, &rects);
    settings_page::pad(&ctx, state, &mut controls, &rects);
    about::pad(&ctx, state, &mut controls, &rects);
    raster_form::pad(&ctx, state, &mut controls, &rects);
    crate::ui::export_form::pad(&ctx, state, &mut controls, &rects);
    crate::ui::raster_export_form::pad(&ctx, state, &mut controls, &rects);
    super::region::pad(&ctx, state, &mut controls, &rects);
    readout::banner(&ctx, state, &rects);
    map_card::show(&ctx, state, &mut controls, &rects);
    dock_ui::handle(&ctx, state, &mut controls, &rects);
    if let Some(rect) = canvas.inner {
        globe::paint_canvas(ui, state, rect, theme::canvas());
    }

    state.pad.controls = controls;
    state.pad.rects = Some(rects);
}

/// A sheet at its full height or at its title row stays there when the
/// rows of the tools change, and with them the places of the sheet.
pub(super) fn pin_sheet(pad: &mut PadState) {
    let last = pad.rects.filter(|r| r.sheet.is_some()).map(|r| r.detents());
    pad.sheet.pin(last);
}

/// True if a panel is open. On a compact screen, a panel is a sheet, and
/// the card of a new point takes the place of the sheet of the inspector.
fn has_sheet(state: &AppState, class: WidthClass) -> bool {
    let open = !state.pad.dock().panes.is_empty();
    open && !super::new_feature::point_card(state, class)
}

/// The width of the workspace card: the Worlds button, a divider, and the
/// buttons of the two workspaces. The compact layout has the button of the
/// workspace menu, which holds the Worlds row.
pub(super) fn workspace_width(ui: &egui::Ui, class: WidthClass, current: &str) -> f32 {
    match class {
        WidthClass::Compact => widgets::menu_button_width(ui, current),
        _ => WORLDS_LEAD + 2.0 * TOUCH + 2.0 * PAD,
    }
}

/// The workspace card at the left end of the top row.
pub(super) fn workspace_card(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
) {
    let current = state.workspace;
    widgets::edge_card(
        ctx,
        state.globe.backdrop(),
        "pad-workspace",
        rects.workspace,
        rects,
        |ui| {
            let card = ui.max_rect();
            if rects.class == WidthClass::Compact {
                let label = match current {
                    Workspace::Globe => WORKSPACES[0],
                    Workspace::Atlas => WORKSPACES[1],
                };
                let open = state.pad.menu;
                let menu = widgets::menu_button(ui, controls, "Workspace", label, open);
                if menu.clicked() {
                    state.pad.menu = !open;
                    state.pad.worlds = None;
                }
                save_mark(ui, state, menu.rect);
                return;
            }
            let at = |x: f32| {
                Rect::from_min_size(pos2(card.left() + x, card.top() + PAD), vec2(TOUCH, TOUCH))
            };
            let open = state.pad.worlds.is_some();
            let worlds =
                widgets::icon_button_at(ui, controls, at(PAD), WORLDS, Icon::Folder, open, true);
            if worlds.clicked() {
                toggle_worlds(state);
            }
            save_mark(ui, state, worlds.rect);
            let line = Rect::from_center_size(
                pos2(card.left() + PAD + TOUCH + 4.5, card.center().y),
                vec2(1.0, 24.0),
            );
            ui.painter().rect_filled(line, 0.0, theme::divider());
            let workspaces = [
                (WORKSPACES[0], Icon::World, Workspace::Globe),
                (WORKSPACES[1], Icon::Book, Workspace::Atlas),
            ];
            for (i, (name, icon, workspace)) in workspaces.into_iter().enumerate() {
                let rect = at(WORLDS_LEAD + PAD + i as f32 * TOUCH);
                let flyouts = &mut state.pad.flyouts;
                let on = current == workspace;
                let place = flyout::Place::Below;
                if flyout::button(
                    ui,
                    controls,
                    flyouts,
                    rect,
                    (name, name),
                    icon,
                    on,
                    true,
                    place,
                ) {
                    state.workspace = workspace;
                }
            }
        },
    );
}

/// The names of the states of the save mark.
pub const SAVING: &str = "Saving";
pub const NOT_SAVED: &str = "Not saved";
/// The side of the save mark.
const SAVE_MARK: f32 = 14.0;

/// The save mark at the bottom-right corner of a button: a spinner while a
/// change waits, and a warning sign after a save that failed. When the file
/// holds each change, the button has no mark.
fn save_mark(ui: &mut egui::Ui, state: &AppState, button: Rect) {
    let mark = state.save_mark(std::time::Instant::now());
    let Some(mark) = mark.filter(|&m| m != SaveMark::Saved) else {
        return;
    };
    let center = button.right_bottom() - vec2(SAVE_MARK / 2.0 + 2.0, SAVE_MARK / 2.0 + 2.0);
    let rect = Rect::from_center_size(center, vec2(SAVE_MARK, SAVE_MARK));
    let painter = ui.painter();
    painter.circle_filled(center, SAVE_MARK / 2.0 + 1.0, theme::menu());
    let name = match mark {
        // A test has no clock, so there the mark does not turn.
        SaveMark::Saving if !state.headless => {
            let spin = egui::Spinner::new()
                .size(SAVE_MARK - 4.0)
                .color(theme::mute());
            ui.put(rect.shrink(2.0), spin);
            SAVING
        }
        SaveMark::Saving | SaveMark::Saved => SAVING,
        SaveMark::Failed => {
            readout::paint_warning(painter, rect.shrink(1.0), theme::warn());
            NOT_SAVED
        }
    };
    let id = ui.id().with("save-mark");
    let resp = ui.interact(rect, id, egui::Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Label, true, name));
}

fn top_row(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    workspace_card(ctx, state, controls, rects);
    widgets::edge_card(
        ctx,
        state.globe.backdrop(),
        "pad-actions",
        rects.actions,
        rects,
        |ui| {
            let card = ui.max_rect();
            let inset = geometry::actions_inset(rects.class);
            let at = |x: f32| {
                let min = pos2(card.left() + inset + x, card.top() + PAD);
                Rect::from_min_size(min, vec2(TOUCH, TOUCH))
            };
            let step = TOUCH + PAD;
            let divider = |ui: &egui::Ui, x: f32| {
                let at = pos2(card.left() + inset + x + 4.5, card.center().y);
                let line = Rect::from_center_size(at, vec2(1.0, 24.0));
                ui.painter().rect_filled(line, 0.0, theme::divider());
            };
            let mut x = 0.0;
            // A compact screen has the View button at the left end, before
            // a divider. It has no readout card.
            if rects.class == WidthClass::Compact {
                let view = at(0.0);
                let flat = state.globe.world_view == crate::globe::WorldView::Flat;
                readout::view_button(ui, state, controls, view, flat);
                state.pad.view_rect = Some(view);
                state.pad.view_button = Some(view);
                divider(ui, step);
                x = step + geometry::DIVIDER_WIDTH;
            }
            let can_undo = state.can_undo();
            let undo =
                widgets::icon_button_at(ui, controls, at(x), "Undo", Icon::Undo, false, can_undo);
            if undo.clicked() {
                state.undo();
            }
            let can_redo = state.can_redo();
            let redo = widgets::icon_button_at(
                ui,
                controls,
                at(x + step),
                "Redo",
                Icon::Redo,
                false,
                can_redo,
            );
            if redo.clicked() {
                state.redo();
            }
            divider(ui, x + 2.0 * step);
            let x = x + 2.0 * step + geometry::DIVIDER_WIDTH;
            panels_button(ui, state, controls, at(x));
            if rects.class != WidthClass::Compact {
                dock_button(ui, state, controls, at(x + step));
            }
        },
    );
}

/// The button that hides and shows the dock. It has the accent color while
/// the dock shows, and it is off while the dock has no panes.
pub(super) fn dock_button(
    ui: &egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    rect: Rect,
) {
    let dock = state.pad.dock();
    let enabled = !dock.panes.is_empty();
    let shown = enabled && !dock.collapsed;
    let sense = egui::Sense::click();
    let resp = widgets::hit(ui, controls, rect, DOCK, sense, enabled, Some(shown));
    let start = widgets::press_start(ui);
    let painter = ui.painter();
    let inner = rect.shrink(widgets::HIGHLIGHT_INSET);
    let radius = widgets::control_radius(inner);
    if shown {
        let fill = theme::pick();
        painter.rect_filled(inner, radius, fill);
    }
    if resp.is_pointer_button_down_on() {
        painter.rect_filled(inner, radius, theme::raise());
    }
    let color = if shown {
        theme::text_color()
    } else {
        theme::mute()
    };
    let color = widgets::fade(color, enabled);
    icons::paint(painter, rect, Icon::Dock, widgets::ICON, color);
    widgets::press_end(ui, &resp, start);
    if resp.clicked() {
        let dock = state.pad.dock_mut();
        dock.collapsed = !dock.collapsed;
    }
}

/// The button that opens the Panels menu.
pub(super) fn panels_button(
    ui: &egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    rect: Rect,
) {
    let open = state.pad.panels_menu;
    let button = widgets::icon_button_at(ui, controls, rect, PANELS, Icon::Panels, open, true);
    if button.clicked() {
        state.pad.panels_menu = !open;
    }
}

/// Chooses the Measure tool, or goes back from it to Pan.
pub fn toggle_measure(state: &mut AppState) {
    let measuring = state.measuring();
    match state.workspace {
        Workspace::Globe => {
            state.globe.tool = if measuring { Tool::Pan } else { Tool::Measure };
        }
        Workspace::Atlas => {
            state.atlas.tool = if measuring {
                AtlasTool::Pan
            } else {
                AtlasTool::Measure
            };
        }
    }
    state.pad.flyouts.open = None;
}

/// The tool has a context strip: the card below the tool strip with the
/// controls of the tool. The Measure tool has its own card.
pub(crate) fn has_strip(globe: &crate::globe::Globe) -> bool {
    globe.brushing() || globe.editing()
}

/// The number of cells of the card of a tool with a card of cells in the
/// place of the context strip.
fn card_cells(globe: &crate::globe::Globe) -> usize {
    if globe.measuring() {
        MEASURE_CELLS
    } else if globe.vertexing() {
        VERTEX_CELLS
    } else if globe.selecting() {
        SELECT_CELLS
    } else {
        0
    }
}

/// The number of cells that `common_cells` adds.
fn extra_cells(state: &AppState) -> usize {
    usize::from(shows_section_cell(state))
        + usize::from(shows_section_cell(state) && state.globe.sectioning())
        + usize::from(!state.feature_selection.is_empty())
}

/// The Cross section cell is there in each tool while the rock overlay shows.
fn shows_section_cell(state: &AppState) -> bool {
    state.workspace == Workspace::Globe && state.globe.rock_overlay()
}

/// The cells that each tool can have: Cross section, Clear line, and Deselect.
pub(crate) fn common_cells(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    if shows_section_cell(state) {
        let on = state.globe.sectioning();
        let cell = widgets::tool_cell(ui, controls, SECTION, "Section", Icon::Section, on, true);
        if cell.clicked() {
            state.globe.tool = if on { Tool::Pan } else { Tool::Section };
            state.pad.flyouts.open = None;
        }
        if on {
            let line = !state.globe.section.is_empty();
            let name = CLEAR_LINE;
            let cell = widgets::tool_cell(ui, controls, name, "Clear", Icon::Close, false, line);
            if cell.clicked() {
                state.globe.section.clear();
            }
        }
    }
    deselect_cell(ui, state, controls);
}

/// The cell that clears the selection.
fn deselect_cell(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    if state.feature_selection.is_empty() {
        return;
    }
    if widgets::tool_cell(ui, controls, DESELECT, DESELECT, Icon::Close, false, true).clicked() {
        state.set_feature_selection(Vec::new());
    }
}

/// The child of a card, inside the padding of the card. In a `row`, the
/// cells go from left to right.
fn padded_in(ui: &mut egui::Ui, row: bool) -> egui::Ui {
    let rect = ui.max_rect().shrink(PAD);
    let layout = if row {
        egui::Layout::left_to_right(egui::Align::Min)
    } else {
        egui::Layout::top_down(egui::Align::Min)
    };
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
    ui
}

/// The cells of the tool strip, in a row that fills `ui`.
fn strip_cells(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let mut ui = row_in(ui, rects.grid, 0);
    if rects.tool_cells < TOOLS {
        egui::ScrollArea::horizontal()
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut ui, |ui| tool_cells(ui, state, controls));
    } else {
        tool_cells(&mut ui, state, controls);
    }
}

/// A row of cells on the columns of `grid`, from column `start`: a child
/// of `ui` with the cells from left to right, with the space between two
/// columns. Without a grid, the cells are `PAD` inside `ui`.
pub(super) fn row_in(ui: &mut egui::Ui, grid: Option<geometry::Grid>, start: usize) -> egui::Ui {
    let Some(grid) = grid else {
        return padded_in(ui, true);
    };
    // The cells of the rows of a phone are icons alone, as in the tool
    // column. `footer` puts the style back.
    let style = match grid.segment {
        true => widgets::CellStyle::Segment,
        false => widgets::CellStyle::Icon,
    };
    widgets::set_cell_style(ui.ctx(), style);
    widgets::set_segment_width(ui.ctx(), grid.cell_width());
    let outer = ui.max_rect();
    let rect = Rect::from_min_max(
        pos2(grid.cell_left(start), outer.top() + PAD),
        pos2(outer.right(), outer.bottom() - PAD),
    );
    let layout = egui::Layout::left_to_right(egui::Align::Min);
    let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout));
    ui.spacing_mut().item_spacing = vec2(grid.spacing(), 0.0);
    ui
}

/// The floating card of the rows of a compact screen with no sheet: the
/// rows of the tools at the place of the footer of the sheet, so a sheet
/// grows up from the card and no cell moves. `closing` is the place of a
/// sheet that closes: the card is there, with no panel, until it reaches
/// the place of the rows.
pub(super) fn bottom_bar(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    footer: dock_ui::Footer<'_>,
    closing: Option<Rect>,
) {
    let backdrop = state.globe.backdrop();
    compact::sheet::bar(ctx, backdrop, &rects.sheet_layout(), closing, |ui| {
        footer(ui, state, controls, rects);
    });
}

/// The sheet beside the rail as it closes, with no panel, down to its
/// title row.
pub(super) fn rail_closing(
    ctx: &egui::Context,
    state: &AppState,
    rects: &Rects,
    closing: Option<Rect>,
) {
    let backdrop = state.globe.backdrop();
    compact::sheet::rail_closing(ctx, backdrop, &rects.sheet_layout(), closing);
}

/// The place of a sheet that closes. It follows the spring of the sheet
/// down to the floating card of the rows, or beside the rail down to its
/// title row. None if no sheet closes.
pub(super) fn closing_sheet(ctx: &egui::Context, input: &Input, rects: &Rects) -> Option<Rect> {
    let can_close = !input.panel && (rects.bar.is_some() || rects.rail);
    let offset = compact::sheet::closing_offset(ctx, can_close, rects.sheet_closed)?;
    let input = Input {
        panel: true,
        sheet_offset: offset,
        ..*input
    };
    geometry::layout(&input).sheet
}

/// A child of `ui` at `rect`, for a row of the footer of the sheet.
pub(super) fn row_at(ui: &mut egui::Ui, rect: Rect) -> egui::Ui {
    let layout = egui::Layout::top_down(egui::Align::Min);
    ui.new_child(egui::UiBuilder::new().max_rect(rect).layout(layout))
}

/// The rows of the tools in the footer of the sheet: the controls of the
/// tool above the tool strip.
pub(super) fn footer(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
) {
    if let Some(rect) = rects.brush {
        if rects.card_cells > 0 {
            cell_card_in(ui, state, controls, rects);
        } else {
            brush_cells(&mut row_at(ui, rect), state, controls, rects);
        }
    }
    strip_cells(&mut row_at(ui, rects.tools), state, controls, rects);
    widgets::set_cell_style(ui.ctx(), widgets::CellStyle::default());
}

/// The cells of the tools: Sculpt, Terrain, Vector, Select, Move, and
/// Measure.
fn tool_cells(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    for group in ModeGroup::ALL {
        brush_cell(ui, state, controls, group);
    }
    vector_cell(ui, state, controls);
    let globe = &state.globe;
    let pan = globe.panning();
    for (name, label, icon, tool, active) in [
        (
            select::TOOL,
            select::TOOL,
            Icon::Select,
            Tool::Select,
            globe.selecting(),
        ),
        (PAN, PAN, Icon::Hand, Tool::Pan, pan),
        (
            MEASURE,
            MEASURE,
            Icon::Measure,
            Tool::Measure,
            globe.measuring(),
        ),
    ] {
        let flyouts = &mut state.pad.flyouts;
        if flyout::tool(ui, controls, flyouts, None, name, label, icon, active, None) {
            state.globe.tool = tool;
            state.pad.flyouts.open = None;
        }
    }
}

/// The contents of the tool column for the tool of the globe.
fn column_input(state: &AppState) -> ColumnInput {
    let globe = &state.globe;
    let (cells, sliders, brush_button) = if card_cells(globe) > 0 {
        (card_cells(globe), 0, false)
    } else if has_strip(globe) {
        let (cells, sliders) = strip_counts(state);
        (cells, sliders, true)
    } else {
        (0, 0, false)
    };
    // The cell of the polygon modes and the cell of the area paint are
    // above the sliders.
    let strip = card_cells(globe) == 0 && has_strip(globe);
    let vector = globe.stroking() || globe.placing();
    let area = area_paints(globe).is_some();
    ColumnInput {
        tools: TOOLS,
        cells: cells + extra_cells(state),
        lead: usize::from(strip && (vector && globe.filling() || area)),
        sliders,
        brush_button,
    }
}

/// The number of cells and of sliders that `strip_controls` adds.
fn strip_counts(state: &AppState) -> (usize, usize) {
    let globe = &state.globe;
    if globe.sweeping() {
        // The mode cell, and the Smoothing slider and the Size slider.
        (1, 2)
    } else if globe.stroking() || globe.placing() {
        let cells = 1
            + usize::from(globe.filling())
            + usize::from(globe.drawing())
            + usize::from(globe.lining());
        (cells, usize::from(globe.stroking()))
    } else if globe.brushing() {
        let area = usize::from(area_paints(globe).is_some());
        (area, strip_sliders(state).len())
    } else {
        (0, 0)
    }
}

/// Shows the tool column card at `rects.tools` with the contents that
/// `add_contents` adds from the top, as icon cells. The contents scroll if
/// they are longer than the card.
pub(super) fn column_card(
    ctx: &egui::Context,
    backdrop: Option<eframe::egui_wgpu::wgpu::TextureFormat>,
    rects: &Rects,
    add_contents: impl FnOnce(&mut egui::Ui),
) {
    let rect = rects.tools;
    // The rail reaches into the bottom band, and its controls stay above it.
    let content = rects.tools_content();
    let scroll = rects.column_content > content.height() + 0.5;
    let inset = geometry::COLUMN_INSET;
    let gap = rects.column_gap.filter(|_| !scroll);
    let card_gap = gap.map(|g| egui::Rangef::new(g.min + inset, g.max - inset));
    widgets::split_edge_card(ctx, backdrop, "pad-tools", rect, card_gap, rects, |ui| {
        let mut inner = ui.max_rect();
        inner.max.y = inner.max.y.min(content.bottom());
        let inner = inner.shrink(geometry::COLUMN_INSET);
        let layout = egui::Layout::top_down(egui::Align::Min);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
        ui.set_clip_rect(content.shrink2(vec2(0.0, geometry::COLUMN_INSET)));
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        widgets::with_cell_style(&mut ui, widgets::CellStyle::Icon, |ui| {
            if scroll {
                egui::ScrollArea::vertical()
                    .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
                    .show(ui, add_contents);
            } else {
                widgets::set_column_gap(ui.ctx(), gap);
                add_contents(ui);
                widgets::set_column_gap(ui.ctx(), None);
            }
        });
    });
}

/// The line between the tools and the controls of the tool in the tool
/// column.
pub(super) fn column_divider(ui: &mut egui::Ui) {
    widgets::skip_fold(ui, geometry::COLUMN_DIVIDER);
    let size = vec2(ui.available_width(), geometry::COLUMN_DIVIDER);
    let (rule, _) = ui.allocate_exact_size(size, egui::Sense::hover());
    let line = Rect::from_center_size(rule.center(), vec2(rule.width() - 4.0, 1.0));
    ui.painter().rect_filled(line, 0.0, theme::divider());
}

/// The tool column: the tool cells, and below a divider the controls of
/// the tool.
fn tool_column(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let mut merge_cell = None;
    let mut selectable_cell = None;
    let backdrop = state.globe.backdrop();
    let context = rects.column_context;
    // In the rail, the controls of the tool are above the tools, so the
    // tool cells at the bottom never move.
    column_card(ctx, backdrop, rects, |ui| {
        if !rects.rail {
            tool_cells(ui, state, controls);
        }
        if !context {
            if rects.rail {
                tool_cells(ui, state, controls);
            }
            return;
        }
        if !rects.rail {
            column_divider(ui);
        }
        if state.globe.vertexing() {
            vertex_cells(ui, state, controls);
        } else if state.globe.selecting() {
            selectable_cell = Some(selectable::cell(ui, state, controls));
            merge_cell = select_cells(ui, state, controls);
        } else if state.globe.measuring() {
            measure_cells(ui, state, controls);
        } else if has_strip(&state.globe) {
            let slide = match rects.brush_card {
                BrushCard::Full(track) => Slide::Column(track),
                BrushCard::Bare(track) if rects.rail => {
                    Slide::Bare(track, geometry::RAIL_SLIDER_GAP)
                }
                BrushCard::Bare(track) => Slide::Bare(track, geometry::SLIDER_GAP),
                _ => Slide::Column(0.0),
            };
            strip_controls(ui, state, controls, slide);
            common_cells(ui, state, controls);
            brush_button(ui, state, controls);
        } else {
            common_cells(ui, state, controls);
        }
        if rects.rail {
            column_divider(ui);
            tool_cells(ui, state, controls);
        }
    });
    match merge_cell {
        Some(cell) if state.merging => merge_menu(ctx, state, controls, rects, cell),
        _ => state.merging = false,
    }
    match selectable_cell {
        Some(cell) if state.pad.selectable => selectable::menu(ctx, state, controls, rects, cell),
        _ => state.pad.selectable = false,
    }
}

/// A brush cell. It shows the mode of the brush while that mode is in its
/// group, and else the last mode that was chosen in its group. A tap chooses
/// the brush in that mode, and a tap while the cell is on or a hold opens the
/// flyout of the modes of the group.
fn brush_cell(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, group: ModeGroup) {
    let block = state.blocks().brush(group.first());
    let globe = &mut state.globe;
    let current = ModeGroup::of(globe.brush.mode) == group;
    if current {
        state.pad.group_modes[group.index()] = Some(globe.brush.mode);
    }
    let mode = state.pad.group_modes[group.index()].unwrap_or(group.first());
    if !matches!(state.pad.flyouts.open, Some(Flyout::Brush(_))) {
        state.pad.section = None;
    }
    let (label, icon) = mode_face(mode);
    // With no raster layer to paint, the tool is Move.
    let active = globe.brushing() && current;
    let name = group.name();
    let key = Flyout::Brush(group);
    let flyouts = &mut state.pad.flyouts;
    let tapped = flyout::tool(
        ui,
        controls,
        flyouts,
        Some(key),
        name,
        label,
        icon,
        active,
        block,
    );
    state.pad.brush_faces[group.index()] = Some((label, icon));
    if tapped {
        if active {
            flyouts.toggle(key);
        } else {
            globe.tool = Tool::Brush;
            globe.brush.mode = mode;
            flyouts.open = None;
        }
    }
}

/// The kind of the selected vector layer, if the globe can edit it.
fn vector_kind(globe: &crate::globe::Globe) -> Option<GeometryKind> {
    if globe.lineable {
        Some(GeometryKind::Line)
    } else if globe.fillable {
        Some(GeometryKind::Polygon)
    } else if globe.pointable {
        Some(GeometryKind::Point)
    } else {
        None
    }
}

/// The Vector cell. It shows the tool while the tool is in its list, and
/// else the last tool that was chosen in it, or the tool that draws. A tap
/// chooses that tool, and a tap while the cell is on or a hold opens the
/// flyout of the tools. With one tool, the cell has no flyout.
fn vector_cell(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let block = state.blocks().vector();
    let globe = &mut state.globe;
    let flyouts = &mut state.pad.flyouts;
    state.pad.vector_face = None;
    let Some(kind) = vector_kind(globe) else {
        let block = block.unwrap_or(Block::Select(Need::Vector));
        let (name, icon) = (VECTOR, Icon::Line);
        flyout::tool(
            ui,
            controls,
            flyouts,
            None,
            name,
            name,
            icon,
            false,
            Some(block),
        );
        return;
    };
    let tools = vector_tools(kind);
    let current = tools.iter().find(|t| t.tool == globe.tool);
    if let Some(t) = current {
        state.pad.vector_tool = Some(t.tool);
    }
    let last = tools.iter().find(|t| Some(t.tool) == state.pad.vector_tool);
    let face = current.or(last).unwrap_or(&tools[0]);
    state.pad.vector_face = Some(face.name);
    let active = current.is_some();
    let modes = (tools.len() >= 2).then_some(Flyout::Vector);
    let tapped = flyout::tool(
        ui, controls, flyouts, modes, VECTOR, face.name, face.icon, active, None,
    );
    if tapped {
        if active && tools.len() >= 2 {
            flyouts.toggle(Flyout::Vector);
        } else {
            globe.tool = face.tool;
            flyouts.open = None;
        }
    }
}

/// The size of the brush on the ground, in the display units of the world.
pub fn brush_size_text(state: &AppState) -> String {
    let world = &state.doc.project.world;
    let globe = &state.globe;
    let km = globe.brush.radius_km(globe.radius(), world.radius_km);
    world::distance(km, world.units)
}

/// Shows the size of the brush on the ground with `control`, and sets the
/// size that it returns. During a drag, a circle shows the brush.
fn brush_size<'a>(
    state: &mut AppState,
    name: &'a str,
    control: impl FnOnce(Number<'a>) -> Option<f64>,
) {
    let world = &state.doc.project.world;
    let (world_km, units) = (world.radius_km, world.units);
    let globe_radius = state.globe.radius();
    let brush = &state.globe.brush;
    let range = brush.radius_km_range(globe_radius, world_km);
    let km = brush.radius_km(globe_radius, world_km);
    let (unit_km, symbol) = world::large_unit(units);
    let mut number = Number::new(name, km, range.clone())
        .label("Size")
        .log()
        .shown(1.0 / unit_km, symbol)
        .text(move |km| world::distance(km, units))
        .preview(move |km| (km / world_km * globe_radius) as f32);
    if brush.size_is_fixed() {
        number = number.default(*range.end());
    } else if brush.lock.is_none() {
        let points = BrushSettings::default().size_points;
        number = number.default((brush_radius(points, globe_radius) * world_km).min(*range.end()));
    }
    if let Some(km) = control(number) {
        state.globe.brush.set_radius_km(km, globe_radius, world_km);
    }
}

/// A number from 0 to 1 in whole percents.
/// The slider of the radius of the Polygon brush, in points. During a
/// drag, a circle shows the brush.
fn polygon_brush_size(state: &AppState, name: &'static str) -> Number<'static> {
    let (lo, hi) = (*sweep::SIZE.start(), *sweep::SIZE.end());
    let size = f64::from(state.globe.line.brush_size);
    Number::new(name, size, f64::from(lo)..=f64::from(hi))
        .log()
        .step(1.0)
        .unit("pt")
        .default(f64::from(sweep::DEFAULT_SIZE))
        .preview(|points| points as f32)
}

fn percent(name: &str, value: f64) -> Number<'_> {
    Number::new(name, value, 0.0..=1.0).percent()
}

/// The controls of the tool, in a row that fills `ui`. A tool with no
/// context strip has the extra cells alone.
fn brush_cells(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let mut ui = row_in(ui, rects.row_grid, 0);
    if !has_strip(&state.globe) {
        common_cells(&mut ui, state, controls);
        return;
    }
    if let BrushCard::Full(pitch) = rects.brush_card {
        let spans = rects.slider_spans;
        strip_controls(&mut ui, state, controls, Slide::Row { pitch, spans });
    }
    common_cells(&mut ui, state, controls);
    brush_button(&mut ui, state, controls);
}

/// The length of the sliders of the controls of the brush and of the
/// vector tools.
#[derive(Clone, Copy)]
pub(crate) enum Slide {
    /// The row layout: each slider spans whole columns of this pitch, the
    /// first slider the first number of columns and each later slider the
    /// second number.
    Row { pitch: f32, spans: [usize; 2] },
    /// The tool column, with tracks of this length. Zero: the Brush panel
    /// holds the sliders.
    Column(f32),
    /// The tool column, with tracks of this length and no values and no
    /// names, and this space above and below each track in all.
    Bare(f32, f32),
}

/// The controls of the brush and of the vector tools. Each control shows
/// while the tool can use it.
pub(crate) fn strip_controls(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    slide: Slide,
) {
    // `slide` adds slider number `i` of the row.
    let slide =
        |number: Number<'_>, ui: &mut egui::Ui, controls: &mut Controls, i: usize| match slide {
            Slide::Row { pitch, spans } => {
                let k = spans[i.min(1)].max(1);
                let width = (k - 1) as f32 * pitch + geometry::ROW_CELL;
                number.horizontal_bare(ui, controls, width)
            }
            Slide::Column(track) if track > 0.0 => {
                number.vertical(ui, controls, track + geometry::slider_text())
            }
            Slide::Column(_) => None,
            Slide::Bare(track, space) => number.vertical_bare(ui, controls, track + space, space),
        };
    let paint = state.globe.brushing();
    let line = state.globe.drawing();
    let stroke = state.globe.stroking();
    let vector = stroke || state.globe.placing();
    // The tools of a vector layer have the snap button. The line tool, the
    // polygon tool, and Split also have the smoothing. The line tool and
    // the polygon tool also have the reshape button. The line tool also
    // has the terrain fit button, and the polygon tool has its modes.
    let fit = state.globe.lining();
    let fill = state.globe.filling();
    // The Polygon brush has the modes, the smoothing, and the size, and it
    // does not snap.
    let sweep = state.globe.sweeping();
    if vector {
        if fill || sweep {
            let mode = state.globe.line.polygon_mode;
            let (label, icon, _) = POLYGON_MODES
                .into_iter()
                .find(|m| m.2 == mode)
                .expect("a mode");
            let key = Flyout::PolygonMode;
            let flyouts = &mut state.pad.flyouts;
            let on = mode != PolygonMode::New;
            if flyout::cell(
                ui,
                controls,
                flyouts,
                key,
                POLYGON_MODE,
                label,
                icon,
                on,
                true,
            ) {
                flyouts.toggle(key);
            }
        }
        if sweep {
            let smoothing = &mut state.globe.line.smoothing;
            let number = percent(SMOOTHING, *smoothing).default(DEFAULT_SMOOTHING);
            if let Some(value) = slide(number, ui, controls, 0) {
                *smoothing = value;
            }
            if let Some(value) = slide(
                polygon_brush_size(state, POLYGON_BRUSH_SIZE),
                ui,
                controls,
                1,
            ) {
                state.globe.line.brush_size = value as f32;
            }
            return;
        }
        if stroke {
            let smoothing = &mut state.globe.line.smoothing;
            let number = percent(SMOOTHING, *smoothing).default(DEFAULT_SMOOTHING);
            if let Some(value) = slide(number, ui, controls, 0) {
                *smoothing = value;
            }
        }
        snap_cell(ui, state, controls);
        if line {
            // Reshape works in the New mode of the polygon tool.
            let new = state.globe.line.polygon_mode == PolygonMode::New;
            let enabled = !fill || new;
            let on = &mut state.globe.line.reshape;
            let cell = widgets::tool_cell(
                ui,
                controls,
                RESHAPE,
                RESHAPE,
                Icon::Reshape,
                *on && enabled,
                enabled,
            );
            if cell.clicked() {
                *on = !*on;
            }
        }
        if fit {
            let terrain = state.globe.fit_layer.is_some();
            let on = &mut state.globe.line.fit;
            let active = *on && terrain;
            let cell = widgets::tool_cell(
                ui,
                controls,
                TERRAIN_FIT,
                "Fit",
                Icon::Range,
                active,
                terrain,
            );
            if cell.clicked() {
                *on = !*on;
            }
        }
    } else if paint {
        area_cell(ui, state, controls);
        for (i, slider) in strip_sliders(state).into_iter().enumerate() {
            let mut control = |number: Number<'_>, ui: &mut egui::Ui, controls: &mut Controls| {
                slide(number, ui, controls, i)
            };
            brush_slider(ui, controls, state, slider, &mut Place::Strip(&mut control));
        }
    }
}

/// The choices of the area paint of the brush: the first two of
/// `AREA_PAINTS` in the Mountains, Island, Levels, Tilt, and Land modes, all three in
/// the Basin mode, and none in the other modes and the other tools.
fn area_paints(globe: &crate::globe::Globe) -> Option<&'static [(&'static str, Icon, AreaPaint)]> {
    match globe.brush.mode {
        _ if !globe.brushing() => None,
        Mode::Mountains | Mode::Island | Mode::Levels | Mode::Tilt | Mode::Land => {
            Some(&AREA_PAINTS[..2])
        }
        Mode::Basin => Some(&AREA_PAINTS[..]),
        _ => None,
    }
}

/// The index of the current area paint in `paints`. A mode with no rivers
/// paints River as Add.
fn area_index(globe: &crate::globe::Globe, paints: &[(&str, Icon, AreaPaint)]) -> usize {
    let paint = globe.brush.area_paint;
    paints.iter().position(|p| p.2 == paint).unwrap_or(0)
}

/// The cell of the area paint, while the brush paints an area.
fn area_cell(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let Some(paints) = area_paints(&state.globe) else {
        return;
    };
    let i = area_index(&state.globe, paints);
    let (label, icon, _) = paints[i];
    let key = Flyout::AreaPaint;
    let flyouts = &mut state.pad.flyouts;
    if flyout::cell(
        ui,
        controls,
        flyouts,
        key,
        AREA_PAINT,
        label,
        icon,
        i > 0,
        true,
    ) {
        flyouts.toggle(key);
    }
}

/// The sliders of the brush that the strip shows.
fn strip_sliders(state: &AppState) -> Vec<Slider> {
    let globe = &state.globe;
    state.tools.pins.strip(globe.brush.mode, globe.is_height())
}

/// The card of cells in the footer of the sheet, at `rects.brush`.
pub(super) fn cell_card_in(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
) {
    let Some(rect) = rects.brush.filter(|_| rects.card_cells > 0) else {
        return;
    };
    let cells = card_cells_in(&mut row_at(ui, rect), state, controls, rects);
    cell_menus(&ui.ctx().clone(), state, controls, rects, cells);
}

/// The cells of the card of cells, in a row or a column that fills `ui`.
/// Returns the places of the Merge cell and the Selectable cell.
fn card_cells_in(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
) -> (Option<Rect>, Option<Rect>) {
    let mut merge_cell = None;
    let mut selectable_cell = None;
    let mut ui = if rects.row {
        row_in(ui, rects.row_grid, 0)
    } else {
        padded_in(ui, false)
    };
    let globe = state.workspace == Workspace::Globe;
    let vertexing = state.globe.vertexing() && globe;
    let selecting = state.globe.selecting() && globe;
    let own = if vertexing {
        VERTEX_CELLS
    } else if selecting {
        SELECT_CELLS
    } else {
        MEASURE_CELLS
    };
    let all = own + extra_cells(state);
    let mut cells = |ui: &mut egui::Ui| {
        if vertexing {
            vertex_cells(ui, state, controls);
        } else if selecting {
            selectable_cell = Some(selectable::cell(ui, state, controls));
            merge_cell = select_cells(ui, state, controls);
        } else {
            measure_cells(ui, state, controls);
        }
    };
    if rects.card_cells < all {
        egui::ScrollArea::new([rects.row, !rects.row])
            .scroll_bar_visibility(egui::scroll_area::ScrollBarVisibility::AlwaysHidden)
            .show(&mut ui, cells);
    } else {
        cells(&mut ui);
    }
    (merge_cell, selectable_cell)
}

/// The lists of the Merge cell and the Selectable cell, while they are open.
fn cell_menus(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    (merge_cell, selectable_cell): (Option<Rect>, Option<Rect>),
) {
    match merge_cell {
        Some(cell) if state.merging => merge_menu(ctx, state, controls, rects, cell),
        _ => state.merging = false,
    }
    match selectable_cell {
        Some(cell) if state.pad.selectable => selectable::menu(ctx, state, controls, rects, cell),
        _ => state.pad.selectable = false,
    }
}

/// The list of Merge, at the right of its cell: one row for each selected
/// feature, the largest first. A tap on a row merges the selection into
/// that feature. A touch outside the list closes it.
pub(crate) fn merge_menu<'a>(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    room: impl Into<flyout::Room<'a>>,
    cell: Rect,
) {
    let choices = state.merge_choices();
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    let font = theme::body();
    let widest = (choices.iter().map(|c| c.1.as_str()))
        .chain([select::MERGE_TITLE])
        .map(|t| {
            ctx.fonts_mut(|f| f.layout_no_wrap(t.to_owned(), font.clone(), theme::text_color()))
        })
        .map(|g| g.size().x)
        .fold(0.0, f32::max);
    let width = (widest + 2.0 * widgets::BODY_PAD + 16.0).clamp(220.0, 360.0);
    let room = room.into();
    let height = 2.0 * room.inset().y + (choices.len() + 1) as f32 * room.row();
    let rects = match room {
        flyout::Room::Pad(rects) => rects,
        flyout::Room::Desk(desk) => {
            let rect = desk.beside(cell, vec2(width, height));
            return merge_list(ctx, state, controls, room, rect, cell, choices, pressed);
        }
    };
    let screen = rects.screen.shrink(PAD);
    // In the row layout, the list is above its cell.
    let rect = if rects.row {
        let height = height.min(cell.top() - 8.0 - rects.column_top);
        let left = cell.right() - width;
        let left = left.min(screen.right() - width).max(screen.left());
        Rect::from_min_size(pos2(left, cell.top() - 8.0 - height), vec2(width, height))
    } else {
        let top = cell.top().min(screen.bottom() - height).max(screen.top());
        // The list of a cell of the rail is at the left of the cell.
        let x = match rects.rail {
            true => cell.left() - 2.0 * PAD - 8.0 - width,
            false => cell.right() + 2.0 * PAD + 8.0,
        };
        Rect::from_min_size(pos2(x, top), vec2(width, height))
    };
    let rect = geometry::off_fold(rect, cell, rects.fold, screen);
    merge_list(ctx, state, controls, room, rect, cell, choices, pressed);
}

/// The list of Merge at `rect`. A press outside the list and its cell
/// closes it.
#[allow(clippy::too_many_arguments)]
fn merge_list(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    room: flyout::Room,
    rect: Rect,
    cell: Rect,
    choices: Vec<(vale_store::Uuid, String)>,
    pressed: Option<egui::Pos2>,
) {
    if choices.is_empty() || pressed.is_some_and(|p| !rect.contains(p) && !cell.contains(p)) {
        state.merging = false;
        return;
    }
    let mut keep = None;
    let radius = room.radius();
    let backdrop = state.globe.backdrop();
    widgets::card_from(
        ctx,
        backdrop,
        "pad-merge",
        rect,
        Order::Foreground,
        radius,
        cell.center().clamp(rect.min, rect.max),
        |ui| {
            let inner = rect.shrink2(room.inset());
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            let (title, _) =
                ui.allocate_exact_size(vec2(inner.width(), room.row()), egui::Sense::hover());
            let lead = if room.desk() {
                widgets::MENU_ITEM_PAD
            } else {
                0.0
            };
            ui.painter().text(
                title.left_center() + vec2(lead, 0.0),
                egui::Align2::LEFT_CENTER,
                select::MERGE_TITLE,
                theme::body(),
                theme::mute(),
            );
            if room.desk() {
                widgets::menu_rows(&mut ui, |ui| {
                    for (uuid, name) in &choices {
                        if widgets::text_row(ui, controls, name, 0.0, false, true).clicked() {
                            keep = Some(*uuid);
                        }
                    }
                });
                return;
            }
            let rows: Vec<list::Row<usize>> = (choices.iter().enumerate())
                .map(|(i, (_, name))| list::Row::new(i, name.clone()))
                .collect();
            let mut taps = list::ListState::default();
            let spec = list::Spec::default();
            let events = list::show(
                &mut ui,
                controls,
                &mut taps,
                spec,
                &rows,
                |ui, c, cell, i| {
                    let look = list::Look {
                        text: &rows[i].name,
                        ..list::Look::default()
                    };
                    list::draw(ui, c, cell, &look)
                },
            );
            for event in events {
                if let list::Event::Tap(i) = event {
                    keep = Some(choices[i].0);
                }
            }
        },
    );
    if let Some(uuid) = keep {
        state.merge_selection(uuid);
    }
}

/// The cells of the card of the Vertex tool: Snap, the switch of the move
/// of shared vertices, Delete vertex, Smooth vertices, and the Brush button.
pub(crate) fn vertex_cells(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    snap_cell(ui, state, controls);
    let shared = &mut state.globe.vertex.shared;
    if widgets::tool_cell(
        ui,
        controls,
        MOVE_SHARED,
        "Shared",
        Icon::Shared,
        *shared,
        true,
    )
    .clicked()
    {
        *shared = !*shared;
    }
    let can = state.can_delete_vertices();
    if widgets::tool_cell(
        ui,
        controls,
        DELETE_VERTEX,
        "Delete",
        Icon::Delete,
        false,
        can,
    )
    .clicked()
    {
        state.delete_vertices();
    }
    let can = state.can_smooth_vertices();
    if widgets::tool_cell(
        ui,
        controls,
        SMOOTH_VERTICES,
        "Smooth",
        Icon::Smooth,
        false,
        can,
    )
    .clicked()
    {
        state.smooth_vertices();
    }
    common_cells(ui, state, controls);
    brush_button(ui, state, controls);
}

/// The cells of the card of the Select tool after Selectable: Add, Delete
/// selection, Merge, Subtract, and Deselect. Returns the place of the Merge
/// cell.
pub(crate) fn select_cells(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
) -> Option<Rect> {
    let add = state.select_add;
    let name = select::ADD_TO_SELECTION;
    if widgets::tool_cell(ui, controls, name, "Add", Icon::Plus, add, true).clicked() {
        state.select_add = !add;
    }
    let (name, any) = (select::DELETE, !state.feature_selection.is_empty());
    if widgets::tool_cell(ui, controls, name, "Delete", Icon::Trash, false, any).clicked() {
        state.delete_selection();
    }
    let (open, can) = (state.merging, state.can_merge());
    let merge = widgets::tool_cell(ui, controls, select::MERGE, "Merge", Icon::Merge, open, can);
    if merge.clicked() {
        if open {
            state.merging = false;
        } else {
            state.start_merge();
        }
    }
    let (name, can) = (select::SUBTRACT, state.can_subtract());
    if widgets::tool_cell(ui, controls, name, name, Icon::Subtract, false, can).clicked() {
        state.subtract_selection();
    }
    common_cells(ui, state, controls);
    Some(merge.rect)
}

/// The cells of the card of the Measure tool: Snap, the Clear path cell,
/// and the Brush button.
pub(crate) fn measure_cells(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    snap_cell(ui, state, controls);
    let path = &mut state.measure;
    let filled = !path.is_empty();
    if widgets::tool_cell(
        ui,
        controls,
        CLEAR_PATH,
        "Clear",
        Icon::Close,
        false,
        filled,
    )
    .clicked()
    {
        path.clear();
    }
    common_cells(ui, state, controls);
    brush_button(ui, state, controls);
}

/// The Snap cell of a card. A tap turns snapping on and off, and a hold
/// opens the Snap panel.
fn snap_cell(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let on = state.globe.snap.on;
    let cell = widgets::tool_cell_with(ui, controls, SNAP, SNAP, Icon::Magnet, on, true, false);
    match flyout::press(ui, &mut state.pad.flyouts, &cell, SNAP) {
        flyout::Press::Tap => state.globe.snap.on = !on,
        flyout::Press::Long => open_panel(state, Panel::Snap),
        flyout::Press::None => {}
    }
    if cell.secondary_clicked() {
        open_panel(state, Panel::Snap);
    }
}

/// The panel of the desktop layout that shows `panel` of the iPad layout.
fn desk_panel(panel: Panel) -> Option<crate::ui::desk::docks::PanelId> {
    use crate::ui::desk::docks::PanelId;
    match panel {
        Panel::Brush => Some(PanelId::Tool),
        Panel::Snap => Some(PanelId::Snap),
        Panel::Toolbox => Some(PanelId::Toolbox),
        _ => None,
    }
}

/// Opens `panel` in the dock of the layout.
fn open_panel(state: &mut AppState, panel: Panel) {
    match (state.layout, desk_panel(panel)) {
        (crate::ui::Layout::Desktop, Some(id)) => crate::ui::desk::docks::open(state, id),
        _ => state.pad.open(panel),
    }
}

/// True if the dock of the layout shows `panel`.
fn panel_shown(state: &AppState, panel: Panel) -> bool {
    match (state.layout, desk_panel(panel)) {
        (crate::ui::Layout::Desktop, Some(id)) => crate::ui::desk::docks::visible(state, id),
        _ => state.pad.is_open(panel),
    }
}

/// The Brush button of a card of cells, which opens the Brush panel. On
/// the desktop, it opens the Tool panel.
fn brush_button(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let open = panel_shown(state, Panel::Brush);
    let button = widgets::tool_cell(
        ui,
        controls,
        "Brush settings",
        "Brush",
        Icon::Brush,
        open,
        true,
    );
    if button.clicked() {
        match state.layout {
            crate::ui::Layout::Desktop => open_panel(state, Panel::Brush),
            _ => state.pad.toggle(Panel::Brush),
        }
    }
}

/// The title of a panel in its header and in its tile.
pub fn panel_name(state: &AppState, panel: Panel) -> &'static str {
    match panel {
        Panel::Brush if !brush_settings(state) => panels_menu::BRUSH,
        Panel::Brush if state.measuring() => MEASURE,
        Panel::Brush if state.globe.lining() => LINE,
        Panel::Brush if state.globe.filling() => POLYGON,
        Panel::Brush if state.globe.sweeping() => POLYGON_BRUSH,
        Panel::Brush if state.globe.placing() => POINT,
        Panel::Brush if state.globe.splitting() => SPLIT,
        Panel::Brush if state.globe.vertexing() => VERTEX,
        Panel::Brush => panels_menu::BRUSH,
        Panel::Snap => SNAP,
        Panel::Layers => LAYERS,
        Panel::Toolbox => TOOLBOX,
        Panel::Attributes => select::ATTRIBUTES,
        Panel::Properties => atlas::PROPERTIES,
        Panel::Projection => atlas::FRAME_TABS[1],
        Panel::Labels => atlas::FRAME_TABS[3],
        Panel::Pages => panels_menu::PAGES,
        Panel::Fit => height_fit::TITLE,
    }
}

pub fn panel_icon(panel: Panel) -> Icon {
    match panel {
        Panel::Brush => Icon::Brush,
        Panel::Snap => Icon::Magnet,
        Panel::Layers => Icon::Layers,
        Panel::Toolbox => Icon::Toolbox,
        Panel::Attributes => Icon::Attributes,
        Panel::Properties => Icon::Properties,
        Panel::Projection => Icon::Projection,
        Panel::Labels => Icon::Tag,
        Panel::Pages => Icon::Pages,
        Panel::Fit => Icon::Raster,
    }
}

/// The rows of a page of a panel that the page made itself.
pub(super) type Rows = Box<dyn FnOnce(&mut egui::Ui, &mut AppState, &mut Controls)>;
/// What the back button of a page does.
pub(super) type Back = Box<dyn FnOnce(&mut AppState)>;

/// A page of a panel of the Atlas: what its back button does, its rows that
/// do not scroll, and its body. Each part runs one time.
pub(super) struct View {
    pub back: Option<Back>,
    pub top: Option<Rows>,
    pub body: Option<Rows>,
}

/// The icon buttons of a page, with their names, and what a tap on one of
/// them does.
pub(super) type PageButtons = vale_shell::dock::PageButtons<AppState>;

/// The parts of a page of a panel of the Atlas.
pub(super) struct PageParts {
    pub key: &'static str,
    pub title: String,
    pub back: Option<String>,
    pub scroll: egui::scroll_area::ScrollSource,
}

impl PageParts {
    pub fn new(key: &'static str, title: &str, back: Option<&str>) -> PageParts {
        PageParts {
            key,
            title: title.to_owned(),
            back: back.map(str::to_owned),
            scroll: egui::scroll_area::ScrollSource::default(),
        }
    }

    /// The head of the page in the pane of `panel`.
    pub fn head(
        self,
        panel: Panel,
        back: impl FnOnce(&mut AppState) + 'static,
        top: impl FnOnce(&mut egui::Ui, &mut AppState, &mut Controls) + 'static,
        body: impl FnOnce(&mut egui::Ui, &mut AppState, &mut Controls) + 'static,
    ) -> Head {
        Head {
            key: self.key,
            panel,
            title: self.title,
            back: self.back,
            summary: None,
            action: None,
            scroll: self.scroll,
            buttons: None,
            page: HeadParts {
                layer: None,
                page: None,
                view: Some(View {
                    back: Some(Box::new(back)),
                    top: Some(Box::new(top)),
                    body: Some(Box::new(body)),
                }),
                inner: None,
            },
        }
    }
}

/// The page of a panel that its pane shows, with the parts of its header.
/// The summary is the text at the right of the title of a pane with one
/// tab, such as the name of the map of the selected frame.
pub(super) type Head = vale_shell::dock::Head<AppState>;

/// The parts of a page of a panel that the dock does not use.
pub struct HeadParts {
    layer: Option<LayerRef>,
    page: Option<Page>,
    /// The parts of a page of a panel of the Atlas.
    view: Option<View>,
    /// The page under the picker page of a color.
    inner: Option<Box<Head>>,
}

/// Finds the page that a panel shows, and closes a page that is gone.
pub(super) fn panel_head(state: &mut AppState, panel: Panel) -> Head {
    if panel == Panel::Fit {
        return height_fit::head(state);
    }
    if state.pad.workspace == Workspace::Atlas
        && let Some(head) = atlas::head(state, panel)
    {
        return head;
    }
    let shown = state.pad.layer.and_then(|layer| state.layer_of(layer));
    let name = shown.map(|layer| layer.name.clone());
    let field_count = shown.map_or(0, |layer| layer.fields.len());
    let field_name = match state.pad.page {
        Some(Page::Field(i)) => shown.and_then(|layer| layer.fields.get(i)),
        _ => None,
    }
    .map(|field| field.name.clone());
    let rules = match state.pad.layer {
        Some(LayerRef::Vector(id)) => state.doc.entry(id).map(|e| &e.style.style.rules),
        _ => None,
    };
    let rule_count = rules.map_or(0, Vec::len);
    let rule_name = match state.pad.page {
        Some(
            Page::Rule(i)
            | Page::Symbols(i)
            | Page::MarkerShape(i)
            | Page::MarkerFill(i)
            | Page::FlowHeight(Some(i))
            | Page::DashPattern(Some(i)),
        ) => rules.and_then(|r| r.get(i)).map(|r| r.name.clone()),
        Some(Page::Rules | Page::FlowHeight(None) | Page::DashPattern(None)) => {
            match state.pad.layer {
                Some(LayerRef::Vector(id)) => Some(rules::selection_title(state, id)),
                _ => None,
            }
        }
        _ => None,
    };
    if name.is_none() {
        state.pad.layer = None;
    }
    let layer = state.pad.layer.filter(|_| panel == Panel::Layers);
    let manage_head = match (panel, layer) {
        (Panel::Layers, None) => manage::head(state),
        _ => None,
    };
    let layer_back = manage::layer_back(state);
    let fits = match (layer, state.pad.page) {
        (Some(_), Some(Page::Collections | Page::CopyStyle)) => true,
        (
            Some(LayerRef::Raster(_)),
            Some(
                Page::Ramps
                | Page::Stops
                | Page::Hillshade
                | Page::Smoothing
                | Page::Rivers
                | Page::Blend
                | Page::Range
                | Page::Rock
                | Page::RampLabels(_),
            ),
        ) => true,
        (Some(LayerRef::Image(_)), Some(Page::Blend)) => true,
        (
            Some(LayerRef::Vector(_)),
            Some(
                Page::NewField
                | Page::Table
                | Page::Classify
                | Page::Ramps
                | Page::RampLabels(_)
                | Page::Mask
                | Page::LabelText,
            ),
        ) => true,
        (Some(LayerRef::Vector(_)), Some(Page::Field(i))) => i < field_count,
        (
            Some(LayerRef::Vector(_)),
            Some(Page::Rule(i) | Page::Symbols(i) | Page::MarkerShape(i) | Page::MarkerFill(i)),
        ) => i < rule_count,
        (
            Some(LayerRef::Vector(id)),
            Some(Page::Rules | Page::FlowHeight(None) | Page::DashPattern(None)),
        ) => !state.pad.rules.picked(id).is_empty(),
        (
            Some(LayerRef::Vector(_)),
            Some(Page::FlowHeight(Some(i)) | Page::DashPattern(Some(i))),
        ) => i < rule_count,
        (Some(LayerRef::Raster(_) | LayerRef::Vector(_)), Some(Page::RampEditor)) => {
            state.ramp_draft.is_some()
        }
        _ => false,
    };
    if panel == Panel::Layers && !fits {
        if state.pad.page == Some(Page::RampEditor) {
            state.ramp_draft = None;
        }
        state.pad.page = None;
    }
    if state
        .pad
        .brush_page
        .is_some_and(|page| !has_brush_page(state, page))
    {
        state.pad.brush_page = None;
    }
    let page = match panel {
        Panel::Layers => state.pad.page,
        Panel::Brush => state.pad.brush_page,
        _ => None,
    };
    if panel == Panel::Layers && page != Some(Page::Ramps) {
        state.pad.style.ramp_list = list::ListState::default();
    }
    if panel == Panel::Layers && !matches!(page, Some(Page::Field(_) | Page::NewField)) {
        state.pad.field = None;
    }
    // The panel of a raster layer or of an image layer has the controls of
    // the selected layer.
    if let Some(LayerRef::Raster(_) | LayerRef::Image(_)) = layer
        && state.selected_layer != layer
    {
        state.select(layer);
    }
    let name = name.as_deref().unwrap_or_default();
    let (key, title, back): (&'static str, &str, Option<&str>) = match (panel, layer) {
        (Panel::Brush, _) if page == Some(Page::Taper) => {
            ("pad-taper", TAPER_PAGE, Some(panel_name(state, panel)))
        }
        (Panel::Brush, _) if page == Some(Page::Profile) => (
            "pad-profile",
            panels::PROFILE,
            Some(panel_name(state, panel)),
        ),
        (Panel::Brush, _) => (panel.key(), panel_name(state, panel), None),
        (Panel::Layers, Some(_)) if page == Some(Page::Collections) => {
            ("pad-collections", collection::COLLECTIONS, Some(name))
        }
        (Panel::Layers, Some(_)) if page == Some(Page::CopyStyle) => {
            ("pad-copy-style", copy_style::TITLE, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Raster(_))) if page == Some(Page::Ramps) => {
            ("pad-ramps", raster::COLOR_RAMPS, Some(raster::COLOR_STOPS))
        }
        (Panel::Layers, Some(LayerRef::Raster(_) | LayerRef::Vector(_)))
            if matches!(page, Some(Page::RampLabels(_))) =>
        {
            ("pad-ramp-labels", raster::LABELS, Some(raster::COLOR_RAMPS))
        }
        (Panel::Layers, Some(LayerRef::Raster(_) | LayerRef::Vector(_)))
            if page == Some(Page::RampEditor) =>
        {
            let back = ramp_editor::back_page(state).1;
            ("pad-ramp-editor", ramp_editor::title(state), Some(back))
        }
        (Panel::Layers, Some(LayerRef::Raster(_))) if page == Some(Page::Stops) => {
            ("pad-stops", raster::COLOR_STOPS, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Raster(_))) if page == Some(Page::Hillshade) => {
            ("pad-hillshade", raster::HILLSHADE, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Raster(_))) if page == Some(Page::Smoothing) => {
            ("pad-smoothing", raster::SMOOTHING, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Raster(_))) if page == Some(Page::Rivers) => {
            ("pad-rivers", raster::RIVERS, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Raster(_))) if page == Some(Page::Blend) => {
            ("pad-blend", raster::BLEND, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Raster(_))) if page == Some(Page::Range) => {
            ("pad-range", height_range::RANGE, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Raster(_))) if page == Some(Page::Rock) => {
            ("pad-rock", rock::ROCK_LAYERS, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Raster(_))) => (
            "pad-layer",
            name,
            Some(layer_back.as_deref().unwrap_or("Layers")),
        ),
        (Panel::Layers, Some(LayerRef::Image(_))) if page == Some(Page::Blend) => {
            ("pad-blend", raster::BLEND, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Image(_))) => (
            "pad-image",
            name,
            Some(layer_back.as_deref().unwrap_or("Layers")),
        ),
        (Panel::Layers, Some(LayerRef::Vector(_))) if page == Some(Page::Table) => {
            ("pad-table", table::TITLE, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Vector(_))) if page == Some(Page::Ramps) => {
            ("pad-ramps", raster::COLOR_RAMPS, Some(classify::TITLE))
        }
        (Panel::Layers, Some(LayerRef::Vector(_))) if page == Some(Page::Classify) => {
            ("pad-classify", classify::TITLE, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Vector(_))) if page == Some(Page::Mask) => {
            ("pad-mask", rules::MASK, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Vector(_))) if matches!(page, Some(Page::FlowHeight(_))) => {
            ("pad-flow-height", rules::HEIGHT_LAYER, rule_name.as_deref())
        }
        (Panel::Layers, Some(LayerRef::Vector(_)))
            if matches!(page, Some(Page::DashPattern(_))) =>
        {
            ("pad-dash-pattern", rules::PATTERN, rule_name.as_deref())
        }
        (Panel::Layers, Some(LayerRef::Vector(_))) if page == Some(Page::LabelText) => {
            ("pad-label-text", label_text::LABEL_TEXT, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Vector(_))) if page == Some(Page::NewField) => {
            ("pad-new-field", fields::NEW_FIELD, Some(name))
        }
        (Panel::Layers, Some(LayerRef::Vector(_))) if matches!(page, Some(Page::Field(_))) => (
            "pad-field",
            field_name.as_deref().unwrap_or_default(),
            Some(name),
        ),
        (Panel::Layers, Some(LayerRef::Vector(_))) if matches!(page, Some(Page::Symbols(_))) => {
            ("pad-symbols", rules::SYMBOLS, rule_name.as_deref())
        }
        (Panel::Layers, Some(LayerRef::Vector(_)))
            if matches!(page, Some(Page::MarkerShape(_))) =>
        {
            (
                "pad-marker-shape",
                rules::MARKER_SHAPE,
                rule_name.as_deref(),
            )
        }
        (Panel::Layers, Some(LayerRef::Vector(_))) if matches!(page, Some(Page::MarkerFill(_))) => {
            ("pad-marker-fill", rules::FILL, rule_name.as_deref())
        }
        (Panel::Layers, Some(LayerRef::Vector(_))) if page == Some(Page::Rules) => (
            "pad-rules",
            rule_name.as_deref().unwrap_or_default(),
            Some(name),
        ),
        (Panel::Layers, Some(LayerRef::Vector(_))) if matches!(page, Some(Page::Rule(_))) => (
            "pad-rule",
            rule_name.as_deref().unwrap_or_default(),
            Some(name),
        ),
        (Panel::Layers, Some(LayerRef::Vector(_))) => (
            "pad-vector",
            name,
            Some(layer_back.as_deref().unwrap_or("Layers")),
        ),
        (Panel::Layers, None) => match &manage_head {
            Some((key, title, back)) => (*key, title.as_str(), Some(back.as_str())),
            None => (panel.key(), "Layers", None),
        },
        (Panel::Toolbox, _) => toolbox::head(state.pad.toolbox.page),
        (Panel::Attributes, _) => (panel.key(), select::ATTRIBUTES, None),
        (_, _) => (panel.key(), panel_name(state, panel), None),
    };
    let list = panel == Panel::Layers && layer.is_none() && manage_head.is_none();
    if list && !state.pad.cards.lifted() {
        state.pad.name = None;
    }
    // The head of each pane comes here, so another pane must not end a
    // gesture in the layer list.
    let shown = match state.layout {
        crate::ui::Layout::Desktop => {
            crate::ui::desk::docks::visible(state, crate::ui::desk::docks::PanelId::Layers)
        }
        _ => state.pad.shows(Panel::Layers),
    };
    let list_shown = shown && state.pad.layer.is_none() && state.pad.manage.page.is_none();
    if !list_shown {
        state.pad.cards.shut();
        state.pad.cards.lift = None;
        state.pad.collections_menu = false;
    }
    let scroll = egui::scroll_area::ScrollSource::default();
    let mode = state.globe.brush.mode;
    let action = match panel {
        Panel::Attributes => Some((select::FOCUS_NEW, Icon::TextCursor, state.tools.focus_new)),
        // The button shows while the pins of the mode are not its default
        // pins.
        Panel::Brush if page.is_none() => {
            (brush_settings(state) && state.globe.brushing() && state.tools.pins.is_changed(mode))
                .then_some((RESET_PINS, Icon::ResetPins, false))
        }
        Panel::Brush => None,
        _ => list.then_some((ADD_LAYER, Icon::Plus, state.pad.add)),
    };
    let summary = match panel {
        Panel::Attributes => select::layer_name(state),
        _ => None,
    };
    let buttons = match (layer, page) {
        (Some(LayerRef::Vector(id)), None) => {
            let rule_buttons = rules::selection_buttons(state, id, rule_count);
            let rule_buttons = rule_buttons.map(|buttons| PageButtons {
                buttons,
                act: Box::new(move |state, name| rules::selection_action(state, id, name)),
            });
            rule_buttons.or_else(|| {
                let buttons = fields::selection_buttons(state, id)?;
                Some(PageButtons {
                    buttons,
                    act: Box::new(move |state, name| fields::selection_action(state, id, name)),
                })
            })
        }
        (Some(LayerRef::Raster(id)), Some(Page::Ramps)) => {
            let user = raster::RampUser::Raster(id);
            raster::ramp_buttons(state).map(|buttons| PageButtons {
                buttons,
                act: Box::new(move |state, name| raster::ramp_group(state, user, name)),
            })
        }
        (Some(LayerRef::Vector(id)), Some(Page::Ramps)) => {
            let user = raster::RampUser::Classify(id);
            raster::ramp_buttons(state).map(|buttons| PageButtons {
                buttons,
                act: Box::new(move |state, name| raster::ramp_group(state, user, name)),
            })
        }
        (None, None) if list => {
            let picked = state.pad.cards.picked().len();
            let live = collection::live_rows(&state.doc.project);
            let mut count: Vec<LayerId> = live.into_iter().flat_map(|(_, rows)| rows).collect();
            count.sort();
            count.dedup();
            let count = count.len();
            let buttons = list::group_buttons(picked, count, &[], Some(DELETE_LAYERS));
            buttons.map(|buttons| PageButtons {
                buttons,
                act: Box::new(layer_group),
            })
        }
        _ => None,
    };
    Head {
        key,
        panel,
        title: title.to_owned(),
        back: back.map(str::to_owned),
        summary,
        action,
        scroll,
        buttons,
        page: HeadParts {
            layer,
            page,
            view: None,
            inner: None,
        },
    }
}

/// Does what the user did with the back button and the action button of
/// a panel.
pub(super) fn panel_title(
    state: &mut AppState,
    head: &Head,
    back: bool,
    action: Option<&egui::Response>,
) {
    let (panel, layer, page) = (head.panel, head.page.layer, head.page.page);
    if panel == Panel::Toolbox {
        if back {
            toolbox::back(state);
        }
        return;
    }
    match action {
        Some(reset) if panel == Panel::Brush => {
            if reset.clicked() {
                state.tools.pins.reset(state.globe.brush.mode);
            }
        }
        Some(focus) if panel == Panel::Attributes => {
            if focus.clicked() {
                state.tools.focus_new = !state.tools.focus_new;
            }
        }
        Some(add) => {
            state.pad.add_button = Some(add.rect);
            if add.clicked() {
                state.pad.add = !state.pad.add;
                // The menu opens on the default collection.
                state.pad.add_collection = None;
                state.pad.add_picking = false;
            }
        }
        None => {}
    }
    if back && panel == Panel::Brush {
        state.pad.brush_page = None;
    } else if back && page == Some(Page::Ramps) {
        let vector = matches!(layer, Some(LayerRef::Vector(_)));
        state.pad.page = Some(if vector { Page::Classify } else { Page::Stops });
    } else if back && matches!(page, Some(Page::RampLabels(_))) {
        state.pad.page = Some(Page::Ramps);
    } else if back && page == Some(Page::RampEditor) {
        ramp_editor::cancel(state);
    } else if let (true, Some(Page::Symbols(i) | Page::MarkerShape(i) | Page::MarkerFill(i))) =
        (back, page)
    {
        state.pad.page = Some(Page::Rule(i));
    } else if let (true, Some(Page::FlowHeight(rule) | Page::DashPattern(rule))) = (back, page) {
        state.pad.page = Some(rule.map_or(Page::Rules, Page::Rule));
    } else if back && page.is_some() {
        state.pad.page = None;
        state.globe.preview.selected = None;
    } else if back && panel == Panel::Layers && layer.is_none() {
        manage::back(state);
    } else if back {
        state.pad.layer = None;
    }
}

/// The button of the collection popover in the header of the list of the
/// layers, at the place that `slot` gives.
pub(super) fn collections_button(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    head: &Head,
    slot: &mut dyn FnMut() -> Rect,
) {
    let list = head.panel == Panel::Layers && head.page.layer.is_none() && head.page.page.is_none();
    let map_list = head.panel == Panel::Layers
        && state.workspace == Workspace::Atlas
        && atlas::layers_map(state).is_some();
    if (list && state.workspace == Workspace::Globe) || map_list {
        let at = slot();
        let open = state.pad.collections_menu;
        let name = collection::COLLECTION_MENU;
        let icon = Icon::Collections;
        if widgets::icon_button_at(ui, controls, at, name, icon, open, true).clicked() {
            state.pad.collections_menu = !open;
            state.pad.collection_list = list::ListState::default();
        }
        state.pad.collections_button = Some(at);
    }
}

/// The collection popover of the map of the Layers tab in the Atlas
/// workspace, while it is open.
pub(super) fn map_collections(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    head: &Head,
) {
    if head.panel != Panel::Layers || state.workspace != Workspace::Atlas {
        return;
    }
    let map = atlas::layers_map(state);
    match (
        state.pad.collections_menu,
        state.pad.collections_button,
        map,
    ) {
        (true, Some(button), Some(map)) => {
            let view = collection::View::Map(map);
            collection::popover(ui, state, controls, button, view);
        }
        _ => state.pad.collections_menu = false,
    }
}

/// The rows of a panel between its title and its body, which do not
/// scroll. The table fills the page, and its rows have their own scroll.
pub(super) fn panel_top(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    head: &Head,
) {
    if head.panel == Panel::Layers && head.page.page == Some(Page::Table) {
        let size = ui.available_size();
        ui.allocate_ui(size, |ui| table::page(ui, state, controls));
    }
    if head.panel == Panel::Layers
        && head.page.layer.is_none()
        && state.pad.manage.page.is_none()
        && state.workspace == Workspace::Globe
    {
        match (state.pad.collections_menu, state.pad.collections_button) {
            (true, Some(button)) => {
                collection::popover(ui, state, controls, button, collection::View::Globe);
            }
            _ => state.pad.collections_menu = false,
        }
    }
}

/// The body of a panel.
pub(super) fn panel_body(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    head: &Head,
) {
    let (panel, layer, page) = (head.panel, head.page.layer, head.page.page);
    if panel == Panel::Layers
        && page == Some(Page::Collections)
        && let Some(id) = layer.and_then(|l| layer_id(state, l))
    {
        collection::page_body(ui, state, controls, id);
        return;
    }
    if panel == Panel::Layers
        && page == Some(Page::CopyStyle)
        && let Some(id) = layer.and_then(|l| layer_id(state, l))
    {
        copy_style::page_body(ui, state, controls, id);
        return;
    }
    match (panel, layer) {
        (Panel::Brush, _) if page == Some(Page::Taper) => {
            ui.spacing_mut().item_spacing.y = 0.0;
            taper_rows(ui, controls, &mut state.globe.brush);
        }
        (Panel::Brush, _) if page == Some(Page::Profile) => {
            ui.spacing_mut().item_spacing.y = 0.0;
            let units = state.doc.project.world.units;
            profile_rows(ui, controls, &mut state.globe.brush, units);
        }
        (Panel::Brush, _) => brush_body(ui, state, controls),
        (Panel::Snap, _) => snap_body(ui, state, controls),
        (Panel::Layers, Some(LayerRef::Raster(id))) => match page {
            Some(Page::Ramps) => {
                raster::ramps_body(ui, state, controls, raster::RampUser::Raster(id))
            }
            Some(Page::RampLabels(i)) => raster::labels_body(ui, state, controls, i),
            Some(Page::RampEditor) => ramp_editor::body(ui, state, controls),
            Some(Page::Stops) => raster::stops_body(ui, state, controls, id, None),
            Some(Page::Hillshade) => {
                raster::hillshade_body(ui, state, controls, id);
            }
            Some(Page::Smoothing) => raster::smoothing_body(ui, state, controls, id),
            Some(Page::Rivers) => raster::rivers_body(ui, state, controls, id),
            Some(Page::Blend) => raster::blend_body(ui, state, controls, id),
            Some(Page::Range) => height_range::body(ui, state, controls, id),
            Some(Page::Rock) => rock::body(ui, state, controls, id),
            _ => raster_body(ui, state, controls, id),
        },
        (Panel::Layers, Some(LayerRef::Image(id))) => match page {
            Some(Page::Blend) => raster::image_blend_body(ui, state, controls, id),
            _ => image_body(ui, state, controls, id),
        },
        (Panel::Layers, Some(LayerRef::Vector(id))) => match page {
            Some(Page::NewField) => {
                fields::new_field_body(ui, state, controls, id);
            }
            Some(Page::Field(i)) => {
                fields::field_body(ui, state, controls, id, i);
            }
            Some(Page::Rule(i)) => rules::rule_body(ui, state, controls, id, i),
            Some(Page::Rules) => rules::selection_body(ui, state, controls, id),
            Some(Page::Symbols(i)) => rules::symbols_body(ui, state, controls, id, i),
            Some(Page::MarkerShape(i)) => rules::shape_body(ui, state, controls, id, i),
            Some(Page::MarkerFill(i)) => rules::marker_fill_body(ui, state, controls, id, i),
            Some(Page::Classify) => classify::body(ui, state, controls, id),
            Some(Page::Ramps) => {
                raster::ramps_body(ui, state, controls, raster::RampUser::Classify(id))
            }
            Some(Page::RampLabels(i)) => raster::labels_body(ui, state, controls, i),
            Some(Page::RampEditor) => ramp_editor::body(ui, state, controls),
            Some(Page::Mask) => rules::mask_body(ui, state, controls, id),
            Some(Page::FlowHeight(_)) => rules::flow_height_body(ui, state, controls, id),
            Some(Page::DashPattern(rule)) => {
                rules::dash_pattern_body(ui, state, controls, id, rule);
            }
            Some(Page::LabelText) => fonts::text_body(ui, state, controls, id),
            Some(Page::Table) => {}
            _ => vector_body(ui, state, controls, id),
        },
        (Panel::Layers, None) if state.pad.manage.page.is_some() => {
            manage::body(ui, state, controls)
        }
        (Panel::Layers, None) => layers_body(ui, state, controls),
        (Panel::Toolbox, _) => toolbox::body(ui, state, controls),
        (Panel::Attributes, _) => select::body(ui, state, controls),
        _ => {}
    }
}

/// Raises the sheet to its full height in the next frame, for a field that
/// is under the keyboard. Returns true if the sheet was below its full
/// height.
pub fn raise_sheet(ctx: &egui::Context) -> bool {
    compact::sheet::raise(ctx)
}

/// The hint of the Brush panel for a tool with no settings.
pub const NO_SETTINGS: &str = "This tool has no settings.";
/// The hint of the Brush panel for a tool whose only settings are in the
/// Snap panel.
pub const SNAP_HINT: &str = "Touch and hold Snap to change snap settings.";
/// The hint of the Tool panel of the desktop layout for the same tools.
pub const SNAP_HINT_DESK: &str = "Right-click Snap to change snap settings.";
/// The hint of the Snap panel with no active layer, or with an image layer.
pub const NO_SNAP_LAYER: &str = "Select a layer to choose snap targets.";
/// The hint of the Snap panel in the Atlas workspace.
pub const MAP_SNAP: &str = "In a map frame, Measure snaps to the layers of the map.";
/// The labels of the toggles of the snap targets of a layer.
pub const SNAP_VERTICES: &str = "Vertices";
pub const SNAP_EDGES: &str = "Edges";
/// The label of the toggle of the points of a point layer. It sets the
/// vertices of the targets.
pub const SNAP_POINTS: &str = "Points";
pub const SNAP_STOPS: &str = "Color stops";

/// The name of the toggle of a type of snap target, `label`, in the layer
/// `layer`.
pub fn snap_target_name(label: &str, layer: &str) -> String {
    format!("{label} of {layer}")
}

fn muted(ui: &mut egui::Ui, text: &str) {
    ui.add_space(4.0);
    ui.label(egui::RichText::new(text).color(theme::mute()));
}

/// A visible layer that can be a snap target.
pub(crate) struct SnapLayer {
    pub id: LayerId,
    pub name: String,
    pub icon: Icon,
    pub kind: SnapKind,
}

/// The kind of a layer that can be a snap target.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum SnapKind {
    /// A line or a polygon layer: its vertices and its edges.
    Shapes,
    /// A point layer: its points, which are the vertices of a target.
    Points,
    /// A raster layer. Its color stops can be targets if it shows bands.
    Raster { bands: bool },
}

impl SnapKind {
    /// The labels of the toggles of the kind, each with the type that it sets.
    pub fn toggles(self) -> &'static [(&'static str, SnapType)] {
        match self {
            SnapKind::Shapes => &[
                (SNAP_VERTICES, SnapType::Vertices),
                (SNAP_EDGES, SnapType::Edges),
            ],
            SnapKind::Points => &[(SNAP_POINTS, SnapType::Vertices)],
            SnapKind::Raster { .. } => &[(SNAP_STOPS, SnapType::Stops)],
        }
    }

    /// The toggles can change: false for a raster that does not show bands.
    pub fn enabled(self) -> bool {
        self != SnapKind::Raster { bands: false }
    }
}

/// A type of snap target.
#[derive(Clone, Copy)]
pub(crate) enum SnapType {
    Vertices,
    Edges,
    Stops,
}

impl SnapType {
    pub fn of(self, types: &mut vale_store::SnapTypes) -> &mut bool {
        match self {
            SnapType::Vertices => &mut types.vertices,
            SnapType::Edges => &mut types.edges,
            SnapType::Stops => &mut types.stops,
        }
    }
}

/// The visible vector and raster layers that the globe draws: the active
/// layer first, then the others in the drawn order, from the bottom.
pub(crate) fn snap_layers(state: &AppState) -> Vec<SnapLayer> {
    let project = &state.doc.project;
    let mut layers: Vec<SnapLayer> = (project.drawn_layers().into_iter())
        .filter(|l| l.visible)
        .filter_map(|l| {
            let kind = match l.raster() {
                Some(id) => SnapKind::Raster {
                    bands: project.raster(id)?.display == vale_store::RasterDisplay::Bands,
                },
                None if l.geometry()? == GeometryKind::Point => SnapKind::Points,
                None => SnapKind::Shapes,
            };
            Some(SnapLayer {
                id: l.id,
                name: l.name.clone(),
                icon: layer_icon(l),
                kind,
            })
        })
        .collect();
    let active = state.active_layer_id();
    if let Some(at) = layers.iter().position(|l| Some(l.id) == active) {
        let first = layers.remove(at);
        layers.insert(0, first);
    }
    layers
}

/// The types of target `target` in a list of snap targets.
pub(crate) fn snap_types(
    targets: &[(LayerId, vale_store::SnapTypes)],
    target: LayerId,
) -> vale_store::SnapTypes {
    let none = vale_store::SnapTypes {
        vertices: false,
        edges: false,
        stops: false,
    };
    (targets.iter().find(|(id, _)| *id == target)).map_or(none, |(_, t)| *t)
}

/// The Snap panel: the Snapping switch, the snap distance, and a row for
/// each visible layer with the toggles of its types of snap target of the
/// active layer.
fn snap_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    ui.spacing_mut().item_spacing.y = 0.0;
    let snap = &mut state.globe.snap;
    widgets::switch_row(ui, controls, SNAPPING, SNAPPING, &mut snap.on);
    let number = Number::new(SNAP_DISTANCE, snap.distance, snap::DISTANCE_RANGE)
        .label("Distance")
        .step(1.0)
        .unit("pt")
        .default(snap::DEFAULT_DISTANCE);
    apply(number.slider(ui, controls), &mut snap.distance);
    if state.workspace == Workspace::Atlas {
        muted(ui, MAP_SNAP);
        return;
    }
    let Some(active) = state.active_layer_id() else {
        muted(ui, NO_SNAP_LAYER);
        return;
    };
    let layers = snap_layers(state);
    if !layers.is_empty() {
        rule(ui);
    }
    let targets = state.doc.project.snap_targets(active);
    // The toggles take the touches at the right of a row.
    let toggles = |l: &SnapLayer| {
        let pills = l.kind.toggles().iter();
        let width = |(label, _): &(&str, _)| widgets::pill_width(ui, label) + widgets::PILL_GAP;
        pills.map(width).sum::<f32>() + 8.0
    };
    let rows: Vec<list::Row<LayerId>> = (layers.iter())
        .map(|l| list::Row {
            trailing: toggles(l),
            ..list::Row::new(l.id, l.name.clone())
        })
        .collect();
    let mut changed = Vec::new();
    let mut list = list::ListState::default();
    list::show(
        ui,
        controls,
        &mut list,
        list::Spec::default(),
        &rows,
        |ui, controls, cell, i| {
            let layer = &layers[i];
            let mut types = snap_types(&targets, layer.id);
            let before = types;
            snap_row(ui, controls, cell, layer, &mut types);
            if types != before {
                changed.push((layer.id, types));
            }
            None
        },
    );
    for (id, types) in changed {
        state.set_snap_target(active, id, types);
    }
}

/// The switch of the Brush panel for one finger that paints and draws.
pub const FINGER_PAINT: &str = "Paint with finger";

/// A row of the Snap panel: the icon of the kind of the layer, its name,
/// and at the right the toggles of its types of target.
fn snap_row(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    cell: &list::Cell,
    layer: &SnapLayer,
    types: &mut vale_store::SnapTypes,
) {
    let rect = cell.rect;
    let enabled = layer.kind.enabled();
    let mut right = rect.right_center();
    for (label, kind) in layer.kind.toggles().iter().rev() {
        let name = snap_target_name(label, &layer.name);
        let on = kind.of(types);
        let (left, _) = widgets::pill_toggle(ui, controls, right, &name, label, on, enabled);
        right.x = left - widgets::PILL_GAP;
    }
    let color = theme::text_color();
    let painter = &cell.painter;
    let kind = Rect::from_center_size(pos2(rect.left() + 10.0, rect.center().y), vec2(18.0, 18.0));
    let icon = theme::mute();
    icons::paint(
        painter,
        kind,
        layer.icon,
        18.0,
        widgets::fade(icon, enabled),
    );
    let left = rect.left() + 28.0;
    let width = (right.x - 8.0 - left).max(0.0);
    let mut job = egui::text::LayoutJob::simple_singleline(
        layer.name.clone(),
        theme::body(),
        widgets::fade(color, enabled),
    );
    job.wrap = egui::text::TextWrapping::truncate_at_width(width);
    let galley = painter.layout_job(job);
    let at = pos2(left, rect.center().y - galley.size().y / 2.0);
    painter.galley(at, galley, color);
}

/// The tool has settings in the Brush panel.
pub(super) fn brush_settings(state: &AppState) -> bool {
    match state.workspace {
        Workspace::Atlas => state.measuring(),
        Workspace::Globe => {
            (has_strip(&state.globe) || card_cells(&state.globe) > 0) && !state.globe.selecting()
        }
    }
}

/// The tool has rows in the Brush panel: settings, or the switch of finger
/// paint.
pub fn tool_settings(state: &AppState) -> bool {
    let globe = &state.globe;
    let draws = globe.brushing() || globe.stroking() || globe.placing();
    brush_settings(state) || (state.workspace == Workspace::Globe && draws)
}

fn brush_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    tool_rows(ui, state, controls);
    let globe = &state.globe;
    let draws = globe.brushing() || globe.stroking() || globe.placing();
    if state.workspace == Workspace::Globe && draws {
        widgets::group_break(ui);
        let mut on = state.finger_paints();
        if widgets::switch_row(ui, controls, FINGER_PAINT, FINGER_PAINT, &mut on) {
            state.tools.finger_paints = Some(on);
        }
    }
}

/// The rows of the Brush panel for the settings of the tool.
fn tool_rows(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    if !brush_settings(state) {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(NO_SETTINGS).color(theme::mute()));
        return;
    }
    ui.spacing_mut().item_spacing.y = 0.0;
    let measuring = state.measuring();
    let line = state.globe.drawing();
    let stroke = state.globe.stroking();
    let vertexing = state.globe.vertexing();
    if stroke || measuring || state.globe.placing() || vertexing {
        // Smooth vertices smooths as the line tool does.
        if stroke || vertexing {
            let smoothing = &mut state.globe.line.smoothing;
            let number = percent("Line smoothing", *smoothing)
                .label(SMOOTHING)
                .default(DEFAULT_SMOOTHING);
            apply(number.slider(ui, controls), smoothing);
        }
        if state.globe.sweeping() {
            let number = polygon_brush_size(state, POLYGON_BRUSH_PANEL_SIZE).label("Size");
            if let Some(value) = number.slider(ui, controls) {
                state.globe.line.brush_size = value as f32;
            }
            return;
        }
        if !(stroke || vertexing) {
            let hint = match state.layout {
                crate::ui::Layout::Desktop => SNAP_HINT_DESK,
                _ => SNAP_HINT,
            };
            muted(ui, hint);
        }
        if line {
            let on = &mut state.globe.line.reshape;
            widgets::switch_row(ui, controls, RESHAPE_SWITCH, RESHAPE, on);
        }
        if state.globe.filling() {
            let line = &mut state.globe.line;
            let (on, enabled) = (&mut line.reshape_shared, line.reshape);
            let (name, label) = (SHARED_BORDERS_SWITCH, "Shared borders");
            widgets::switch_row_enabled(ui, controls, name, label, on, enabled);
        }
        if state.globe.lining() {
            let terrain = state.globe.fit_layer.is_some();
            let line = &mut state.globe.line;
            let (name, label) = (TERRAIN_FIT_SWITCH, TERRAIN_FIT);
            widgets::switch_row_enabled(ui, controls, name, label, &mut line.fit, terrain);
            let number = percent(TERRAIN_BALANCE, line.terrain)
                .label("Balance")
                .default(LineSettings::default().terrain)
                .enabled(terrain && line.fit);
            apply(number.slider(ui, controls), &mut line.terrain);
        }
        return;
    }
    let unit = state.shown_unit().to_string();
    let mode = state.globe.brush.mode;
    if mode == Mode::OceanRidge {
        ridge_hint_rows(ui, &state.globe);
    }
    if mode == Mode::Margin {
        hint_rows(ui, panels::MARGIN_HINT);
    }
    if mode == Mode::Hotspot {
        hint_rows(ui, panels::HOTSPOT_HINT);
    }
    if mode == Mode::IslandChain {
        hint_rows(ui, panels::ISLAND_CHAIN_HINT);
    }
    if mode == Mode::Trench {
        hint_rows(ui, panels::TRENCH_HINT);
    }
    if mode == Mode::Scarp {
        hint_rows(ui, panels::SCARP_HINT);
    }
    let world_km = state.doc.project.world.radius_km;
    let radius_km = state.globe.brush.radius_km(state.globe.radius(), world_km);
    let row = |ui: &mut egui::Ui, controls: &mut Controls, state: &mut AppState, slider| {
        brush_slider(ui, controls, state, slider, &mut Place::Panel);
    };
    for slider in [Slider::Size, Slider::Hardness, Slider::Flow] {
        if strip::sliders(mode, true).contains(&slider) {
            row(ui, controls, state, slider);
        }
    }
    widgets::group_break(ui);
    match mode {
        Mode::OceanRidge => {
            let brush = &mut state.globe.brush;
            let limits = brush.crest_limits();
            let number = Number::new("Brush crest", brush.ridge_crest_m, limits)
                .label("Crest")
                .step(50.0)
                .unit("m");
            apply(number.stepper(ui, controls), &mut brush.ridge_crest_m);
            let number = Number::new("Brush spreading", brush.ridge_spread_mm, RIDGE_SPREAD_MM)
                .label("Spreading")
                .step(1.0)
                .unit("mm/yr");
            apply(number.stepper(ui, controls), &mut brush.ridge_spread_mm);
            row(ui, controls, state, Slider::Magma);
            row(ui, controls, state, Slider::Hills);
            row(ui, controls, state, Slider::Scale);
            row(ui, controls, state, Slider::Length);
            row(ui, controls, state, Slider::Bend);
            let brush = &mut state.globe.brush;
            widgets::switch_row(ui, controls, FIT_TO_MAP, "Fit to map", &mut brush.ridge_fit);
            let number = Number::new("Brush segment", brush.ridge_segment_km, RIDGE_SEGMENT_KM)
                .label("Segment")
                .step(10.0)
                .unit("km");
            apply(number.stepper(ui, controls), &mut brush.ridge_segment_km);
            let number = Number::new("Brush offset", brush.ridge_offset_km, RIDGE_OFFSET_KM)
                .label("Offset")
                .step(1.0)
                .unit("km");
            apply(number.stepper(ui, controls), &mut brush.ridge_offset_km);
            raster::note(ui, &panels::edge_age_text(brush, radius_km));
        }
        Mode::Warp => {
            row(ui, controls, state, Slider::Strength);
            row(ui, controls, state, Slider::Scale);
            seed_stepper(ui, controls, &mut state.doc.project.world.seed);
        }
        // The motion of the pen and the flow set the distance of a push.
        Mode::Push => {}
        Mode::Flatten => row(ui, controls, state, Slider::Rate),
        Mode::AbyssalHills => {
            row(ui, controls, state, Slider::Rate);
            row(ui, controls, state, Slider::Hills);
            row(ui, controls, state, Slider::Scale);
            row(ui, controls, state, Slider::Length);
            row(ui, controls, state, Slider::Bend);
            let fit = &mut state.globe.brush.abyssal_fit;
            widgets::switch_row(ui, controls, FIT_TO_MAP, "Fit to map", fit);
            seed_stepper(ui, controls, &mut state.doc.project.world.seed);
        }
        Mode::Hotspot => {
            row(ui, controls, state, Slider::Strength);
            row(ui, controls, state, Slider::Spacing);
            let brush = &mut state.globe.brush;
            let progression = &mut brush.hotspot_age_progression;
            let (name, label) = (HOTSPOT_AGE_PROGRESSION, "Age progression");
            widgets::switch_row(ui, controls, name, label, progression);
            if brush.hotspot_age_progression {
                let number = Number::new(HOTSPOT_SPEED_NAME, brush.hotspot_speed_mm, HOTSPOT_SPEED)
                    .label("Plate speed")
                    .step(1.0)
                    .default(BrushSettings::default().hotspot_speed_mm)
                    .unit("mm/yr");
                apply(number.stepper(ui, controls), &mut brush.hotspot_speed_mm);
                raster::note(ui, &panels::hotspot_age_text(brush));
            } else {
                let age = brush.hotspot_chain_age_myr;
                let number = Number::new(HOTSPOT_CHAIN_AGE_NAME, age, HOTSPOT_CHAIN_AGE)
                    .label("Age")
                    .step(1.0)
                    .default(BrushSettings::default().hotspot_chain_age_myr)
                    .unit("Myr")
                    .text(|age| format!("{age:.0} Myr"));
                apply(
                    number.stepper(ui, controls),
                    &mut brush.hotspot_chain_age_myr,
                );
            }
            let reefs = &mut brush.hotspot_reefs;
            widgets::switch_row(ui, controls, HOTSPOT_REEFS, "Reefs", reefs);
            seed_stepper(ui, controls, &mut state.doc.project.world.seed);
        }
        Mode::IslandChain => {
            row(ui, controls, state, Slider::Strength);
            let brush = &mut state.globe.brush;
            let number = percent(ISLANDS_LAND, brush.islands_land)
                .label("Land")
                .default(BrushSettings::default().islands_land);
            apply(number.slider(ui, controls), &mut brush.islands_land);
            seed_stepper(ui, controls, &mut state.doc.project.world.seed);
        }
        Mode::Margin => {
            let brush = &mut state.globe.brush;
            let limits = brush.margin_shelf_limits();
            let number = Number::new(MARGIN_SHELF, brush.margin_shelf_m, limits)
                .label("Shelf depth")
                .step(10.0)
                .unit("m");
            apply(number.stepper(ui, controls), &mut brush.margin_shelf_m);
            seed_stepper(ui, controls, &mut state.doc.project.world.seed);
        }
        Mode::Trench => {
            row(ui, controls, state, Slider::Strength);
            row(ui, controls, state, Slider::Age);
            let brush = &mut state.globe.brush;
            raster::note(ui, &panels::outer_rise_text(brush.trench_age_myr));
            let flip = [(panels::FLIP_SIDE, panels::FLIP_SIDE)];
            if widgets::plain_cells(ui, controls, &flip).is_some() {
                brush.flip_trench_side();
            }
            let (labels, names) = (TRENCH_MARGIN_LABELS, TRENCH_MARGIN_NAMES);
            let margins = panels::TRENCH_MARGINS.iter();
            let active = margins.clone().position(|m| m.0 == brush.trench_margin);
            let choices = (panels::TRENCH_MARGIN, &labels[..], &names[..]);
            if let Some(i) = widgets::segment_row(ui, controls, choices, active.unwrap_or(0)) {
                brush.trench_margin = panels::TRENCH_MARGINS[i].0;
            }
            widgets::switch_row(ui, controls, TRENCH_ARC, "Arc", &mut brush.trench_arc);
            if brush.trench_arc {
                let number = Number::new(TRENCH_DIP, brush.trench_dip_deg, TRENCH_DIP_DEG)
                    .label("Dip")
                    .step(5.0)
                    .default(BrushSettings::default().trench_dip_deg)
                    .unit("°");
                apply(number.stepper(ui, controls), &mut brush.trench_dip_deg);
                let back_arc = &mut brush.trench_back_arc;
                widgets::switch_row(ui, controls, TRENCH_BACK_ARC, "Back-arc", back_arc);
                if brush.trench_back_arc {
                    let (labels, names) = (TRENCH_FAR_SIDE_LABELS, TRENCH_FAR_SIDE_NAMES);
                    let far_sides = panels::TRENCH_FAR_SIDES.iter();
                    let active = far_sides.clone().position(|f| f.0 == brush.trench_far_side);
                    let choices = (panels::TRENCH_FAR_SIDE, &labels[..], &names[..]);
                    if let Some(i) =
                        widgets::segment_row(ui, controls, choices, active.unwrap_or(0))
                    {
                        brush.trench_far_side = panels::TRENCH_FAR_SIDES[i].0;
                    }
                    let number = Number::new(TRENCH_GAP, brush.trench_gap_km, TRENCH_GAP_KM)
                        .label("Gap")
                        .step(10.0)
                        .default(BrushSettings::default().trench_gap_km)
                        .unit("km");
                    apply(number.stepper(ui, controls), &mut brush.trench_gap_km);
                }
            }
            row(ui, controls, state, Slider::Bend);
            seed_stepper(ui, controls, &mut state.doc.project.world.seed);
        }
        Mode::Paint => {
            row(ui, controls, state, Slider::Opacity);
            row(ui, controls, state, Slider::Value);
        }
        Mode::Coastline => {
            let sliders = [
                Slider::Raise,
                Slider::Lower,
                Slider::Scale,
                Slider::Grain,
                Slider::Detail,
            ];
            for slider in sliders {
                row(ui, controls, state, slider);
                if slider == Slider::Scale {
                    let brush = &mut state.globe.brush;
                    let mut lock = brush.coast_scale_lock;
                    let name = panels::LOCK_SCALE;
                    if widgets::switch_row(ui, controls, name, name, &mut lock) {
                        brush.set_coast_scale_lock(lock, radius_km);
                    }
                }
            }
            let value = match state.globe.brush.coast_profile {
                true => "On",
                false => "Off",
            };
            if widgets::open_row(ui, controls, panels::PROFILE, value).clicked() {
                state.pad.brush_page = Some(Page::Profile);
            }
            inlet_rows(ui, controls, &mut state.globe.brush);
            seed_stepper(ui, controls, &mut state.doc.project.world.seed);
        }
        Mode::Noise => {
            for slider in [Slider::Raise, Slider::Lower, Slider::Scale, Slider::Grain] {
                row(ui, controls, state, slider);
            }
            let brush = &mut state.globe.brush;
            let ridged = &mut brush.noise_ridged;
            widgets::switch_row(ui, controls, "Brush ridged", "Ridged", ridged);
            if brush.noise_ridged {
                let inverted = &mut brush.noise_inverted;
                widgets::switch_row(ui, controls, "Brush invert", "Invert", inverted);
            }
            // The relief follows the height above sea level.
            if state.globe.is_height() {
                row(ui, controls, state, Slider::Relief);
            }
            seed_stepper(ui, controls, &mut state.doc.project.world.seed);
        }
        Mode::Terrace => row(ui, controls, state, Slider::Step),
        Mode::Shape => row(ui, controls, state, Slider::Shape),
        Mode::Levels => {
            let ground = state.globe.levels_ground();
            let brush = &mut state.globe.brush;
            let active = panels::LEVELS_PRESETS
                .iter()
                .position(|p| brush.has_levels_preset(p.0));
            let labels = panels::LEVELS_PRESETS.map(|p| p.1);
            if let Some(i) = widgets::segmented(ui, controls, &labels, active, true) {
                brush.set_levels_preset(panels::LEVELS_PRESETS[i].0);
            }
            ui.add_space(8.0);
            let metrics = &taper::PAD;
            panels::levels_graph(ui, Some(controls), metrics, brush, ground.as_deref(), &unit);
            row(ui, controls, state, Slider::Strength);
            levels_rows(
                ui,
                controls,
                &mut state.globe.brush,
                ground.as_deref(),
                &unit,
            );
        }
        mode if strip::sliders(mode, true).contains(&Slider::Strength) => {
            row(ui, controls, state, Slider::Strength);
        }
        _ => {}
    }
    if mode == Mode::Range {
        row(ui, controls, state, Slider::Spacing);
        row(ui, controls, state, Slider::Uniformity);
        seed_stepper(ui, controls, &mut state.doc.project.world.seed);
    }
    if state.globe.lays_rock() {
        let lay = &mut state.globe.brush.lay_layers;
        let active = usize::from(*lay);
        if let Some(index) = widgets::choice_row(
            ui,
            controls,
            panels::ROCK,
            &panels::ROCK_CHOICES,
            Some(active),
        ) {
            *lay = index == 1;
        }
    }
    if mode == Mode::Folds {
        let brush = &mut state.globe.brush;
        // A height in meters as a value of the layer.
        let factor = brush.meters_value(1.0);
        let span = brush.value_range.1 - brush.value_range.0;
        let number = Number::new(FOLD_HEIGHT, brush.folds_fold_m, brush.folds_fold_limits())
            .label(panels::FOLD_HEIGHT)
            .shown(factor, &unit)
            .text(|meters| world::value_text(meters * factor, span, &unit))
            .step(50.0)
            .default(BrushSettings::default().folds_fold_m);
        apply(number.slider(ui, controls), &mut brush.folds_fold_m);
        for slider in [
            Slider::Intensity,
            Slider::Length,
            Slider::Skew,
            Slider::Asymmetry,
            Slider::Erosion,
        ] {
            row(ui, controls, state, slider);
        }
        let value = match state.globe.brush.folds_taper {
            true => "On",
            false => "Off",
        };
        if widgets::open_row(ui, controls, TAPER_PAGE, value).clicked() {
            state.pad.brush_page = Some(Page::Taper);
        }
        seed_stepper(ui, controls, &mut state.doc.project.world.seed);
    }
    if mode == Mode::Seamounts {
        row(ui, controls, state, Slider::Density);
        raster::note(ui, SEAMOUNT_DENSITY_NOTE);
        row(ui, controls, state, Slider::Age);
        seed_stepper(ui, controls, &mut state.doc.project.world.seed);
    }
    if mode == Mode::Mountains {
        let brush = &mut state.globe.brush;
        let defaults = BrushSettings::default();
        for (name, label, value, default) in [
            (
                MOUNTAINS_PLATEAU,
                panels::PLATEAU,
                &mut brush.mountains_plateau,
                defaults.mountains_plateau,
            ),
            (
                MOUNTAINS_BASINS,
                "Basins",
                &mut brush.mountains_basins,
                defaults.mountains_basins,
            ),
            (
                MOUNTAINS_DIVIDE,
                "Divide",
                &mut brush.mountains_divide,
                defaults.mountains_divide,
            ),
            (
                MOUNTAINS_VALLEYS,
                "Valleys",
                &mut brush.mountains_valleys,
                defaults.mountains_valleys,
            ),
            (
                MOUNTAINS_VARIANCE,
                "Variance",
                &mut brush.mountains_variance,
                defaults.mountains_variance,
            ),
            (
                MOUNTAINS_ROCK,
                panels::ROCK_INFLUENCE,
                &mut brush.mountains_rock,
                defaults.mountains_rock,
            ),
        ] {
            let number = percent(name, *value).label(label).default(default);
            apply(number.slider(ui, controls), value);
        }
        seed_stepper(ui, controls, &mut state.doc.project.world.seed);
    }
    if mode == Mode::Tilt {
        row(ui, controls, state, Slider::Angle);
        let brush = &mut state.globe.brush;
        let mut degrees = brush.tilt_direction as f32;
        let label = panels::TILT_DIRECTION;
        if widgets::compass_row(ui, controls, TILT_DIRECTION, label, &mut degrees) {
            brush.tilt_direction = f64::from(degrees.round());
        }
        row(ui, controls, state, Slider::Erosion);
        seed_stepper(ui, controls, &mut state.doc.project.world.seed);
    }
    if mode == Mode::Land {
        row(ui, controls, state, Slider::Roughness);
        let brush = &mut state.globe.brush;
        let noise = brush.land_shelf_noise;
        let number = Number::new(LAND_SHELF_NOISE, noise, LAND_SHELF_NOISE_LIMITS)
            .label(panels::SHELF_NOISE)
            .percent()
            .default(BrushSettings::default().land_shelf_noise);
        apply(number.slider(ui, controls), &mut brush.land_shelf_noise);
        seed_stepper(ui, controls, &mut state.doc.project.world.seed);
    }
    if mode == Mode::Island {
        let brush = &mut state.globe.brush;
        let number = percent(ISLAND_FIDELITY, brush.island_follow)
            .label(panels::ISLAND_FIDELITY)
            .default(BrushSettings::default().island_follow);
        apply(number.slider(ui, controls), &mut brush.island_follow);
        seed_stepper(ui, controls, &mut state.doc.project.world.seed);
    }
    if mode == Mode::Plateau {
        row(ui, controls, state, Slider::Age);
        seed_stepper(ui, controls, &mut state.doc.project.world.seed);
    }
    if mode == Mode::Scarp {
        row(ui, controls, state, Slider::Width);
        let brush = &mut state.globe.brush;
        let range = f64::from(*SCARP_STEP_COUNT.start())..=f64::from(*SCARP_STEP_COUNT.end());
        let number = Number::new(SCARP_STEPS, f64::from(brush.scarp_steps), range)
            .label("Steps")
            .step(1.0)
            .default(f64::from(BrushSettings::default().scarp_steps));
        if let Some(value) = number.stepper(ui, controls) {
            brush.scarp_steps = value.round() as u32;
        }
        let scars = &mut brush.scarp_scars;
        widgets::switch_row(ui, controls, SCARP_SCARS, panels::SLIDE_SCARS, scars);
        seed_stepper(ui, controls, &mut state.doc.project.world.seed);
    }
    if mode == Mode::Basin {
        for slider in [
            Slider::Density,
            Slider::Age,
            Slider::Lakes,
            Slider::RiverCut,
        ] {
            row(ui, controls, state, slider);
        }
        if !state.globe.brush.basin_particles {
            row(ui, controls, state, Slider::Deposition);
        }
        let uplift = &mut state.globe.brush.basin_uplift;
        widgets::switch_row(ui, controls, BASIN_UPLIFT, "Uplift", uplift);
        seed_stepper(ui, controls, &mut state.doc.project.world.seed);
    }
    if mode == Mode::Uplift {
        row(ui, controls, state, Slider::Irregularity);
    }
    let brush = &mut state.globe.brush;
    let particles = brush.has_particles();
    if let Some(on) = brush.particles_mut() {
        widgets::switch_row(ui, controls, "Brush particles", "Particles", on);
    }
    if particles {
        let size = Number::new("Brush river size", brush.river_size, RIVER_SIZE)
            .label("River size")
            .percent()
            .step(0.2);
        apply(size.stepper(ui, controls), &mut brush.river_size);
        let bends = Number::new("Brush bends", brush.river_bends * 100.0, 0.0..=100.0)
            .label("Bends")
            .unit("%")
            .step(10.0);
        let mut percent = brush.river_bends * 100.0;
        apply(bends.stepper(ui, controls), &mut percent);
        brush.river_bends = percent / 100.0;
    }
    if matches!(mode, Mode::Carve | Mode::Erode) && !particles {
        let name = "Brush channel width";
        let number = Number::new(name, brush.channel_km, CHANNEL_KM)
            .label("Channel width")
            .unit("km")
            .nice();
        apply(number.stepper(ui, controls), &mut brush.channel_km);
    }
    if mode == Mode::Carve {
        let value = brush.floodplain_km;
        let number = Number::new("Brush floodplain", value, FLOODPLAIN_WIDTH_KM)
            .label("Floodplain")
            .unit("km")
            .step(1.0);
        apply(number.stepper(ui, controls), &mut brush.floodplain_km);
    }
    if matches!(
        mode,
        Mode::Uplift
            | Mode::Range
            | Mode::Basin
            | Mode::Margin
            | Mode::Hotspot
            | Mode::IslandChain
            | Mode::Island
    ) && !(mode == Mode::Basin && particles)
    {
        row(ui, controls, state, Slider::Erosion);
    }
    if matches!(
        mode,
        Mode::Erode
            | Mode::Uplift
            | Mode::Basin
            | Mode::Margin
            | Mode::Hotspot
            | Mode::IslandChain
            | Mode::Island
    ) && !(mode == Mode::Basin && particles)
    {
        row(ui, controls, state, Slider::Branching);
    }
    if mode == Mode::Erode && !particles {
        row(ui, controls, state, Slider::Deposition);
    }
    if matches!(
        mode,
        Mode::Erode | Mode::Uplift | Mode::Range | Mode::Folds | Mode::Basin
    ) && !particles
    {
        let world = &mut state.doc.project.world;
        let mut degrees = world.wind_deg as f32;
        if widgets::compass_row(ui, controls, "Brush wind", "Wind", &mut degrees) {
            world.wind_deg = f64::from(degrees.round());
        }
        row(ui, controls, state, Slider::RainShadow);
    }
    let height = state.globe.is_height();
    let brush = &mut state.globe.brush;
    if matches!(mode, Mode::Weather | Mode::Uplift) {
        let number = Number::new("Brush angle", brush.talus_deg, TALUS_DEG)
            .label("Angle")
            .unit("°")
            .nice();
        apply(number.stepper(ui, controls), &mut brush.talus_deg);
    }
    widgets::group_break(ui);
    let range = brush.value_range;
    for (label, name, on, value) in [
        (
            "Floor",
            "Brush floor",
            &mut brush.floor_on,
            &mut brush.floor_m,
        ),
        (
            "Ceiling",
            "Brush ceiling",
            &mut brush.ceiling_on,
            &mut brush.ceiling_m,
        ),
    ] {
        widgets::switch_row(ui, controls, name, label, on);
        if *on {
            let name = format!("{name} level");
            let number = limit(&name, *value, range, &unit, height).label("Level");
            apply(number.slider(ui, controls), value);
        }
    }
    flatten_rows(ui, controls, &mut state.globe, &unit);
}

/// The kind of the inlets of the coastline mode, and their width, depth,
/// and reach.
fn inlet_rows(ui: &mut egui::Ui, controls: &mut Controls, brush: &mut BrushSettings) {
    let kinds = panels::INLET_KINDS.iter();
    let active = kinds.clone().position(|k| k.0 == brush.inlet_kind);
    let choices = (
        panels::INLETS,
        &INLET_KIND_LABELS[..],
        &INLET_KIND_NAMES[..],
    );
    if let Some(i) = widgets::segment_row(ui, controls, choices, active.unwrap_or(0)) {
        brush.set_inlet_kind(panels::INLET_KINDS[i].0);
    }
    if brush.inlet_kind == vale_terrain::InletKind::None {
        return;
    }
    let mut defaults = BrushSettings::default();
    defaults.set_inlet_kind(brush.inlet_kind);
    let number = Number::new(INLET_WIDTH, brush.inlet_width_km, INLET_WIDTH_KM)
        .label("Width")
        .unit("km")
        .log()
        .default(defaults.inlet_width_km);
    apply(number.slider(ui, controls), &mut brush.inlet_width_km);
    let number = Number::new(INLET_DEPTH, brush.inlet_depth_m, brush.inlet_depth_limits())
        .label("Depth")
        .unit("m")
        .log()
        .default(defaults.inlet_depth_m);
    apply(number.slider(ui, controls), &mut brush.inlet_depth_m);
    let number = Number::new(INLET_REACH, brush.inlet_reach_m, brush.inlet_reach_limits())
        .label("Reach")
        .unit("m")
        .step(50.0)
        .default(defaults.inlet_reach_m);
    apply(number.slider(ui, controls), &mut brush.inlet_reach_m);
}

/// Where `brush_slider` adds a slider: as a row of the Brush panel with a
/// pin, or in the strip with the control that the closure adds.
pub(super) enum Place<'f> {
    Panel,
    Strip(&'f mut dyn for<'n> FnMut(Number<'n>, &mut egui::Ui, &mut Controls) -> Option<f64>),
}

/// The name of the switch of the ocean ridge mode and of the abyssal hills
/// mode that makes the hills at least as large as the map needs.
pub const FIT_TO_MAP: &str = "Brush fit to map";
/// The note under the density of the seamounts mode.
pub const SEAMOUNT_DENSITY_NOTE: &str = "Density per 10,000 km²";

/// The name of the button in the header of the Brush panel that gives the
/// mode its default pins.
pub const RESET_PINS: &str = "Reset pins";

/// The name of a slider of the Brush panel.
pub fn slider_name(slider: Slider) -> &'static str {
    match slider {
        Slider::Size => "Brush size",
        Slider::Hardness => "Brush hardness",
        Slider::Flow => "Brush flow",
        Slider::Strength => "Brush strength",
        Slider::Scale => "Brush scale",
        Slider::Rate => "Brush rate",
        Slider::Opacity => "Brush opacity",
        Slider::Value => PAINT_VALUE,
        Slider::Raise => "Brush raise",
        Slider::Lower => "Brush lower",
        Slider::Grain => "Brush grain",
        Slider::Relief => "Brush relief",
        Slider::Step => "Brush step",
        Slider::Shape => "Brush shape",
        Slider::Spacing => "Brush spacing",
        Slider::Uniformity => "Brush uniformity",
        Slider::Density => "Brush density",
        Slider::Age => "Brush age",
        Slider::Lakes => "Brush lakes",
        Slider::RiverCut => "Brush river cut",
        Slider::Deposition => "Brush deposition",
        Slider::Erosion => "Brush erosion",
        Slider::Branching => "Brush branching",
        Slider::RainShadow => "Brush rain shadow",
        Slider::Magma => "Brush magma",
        Slider::Hills => "Brush hills",
        Slider::Width => "Brush width",
        Slider::Length => "Brush length",
        Slider::Bend => "Brush bend",
        Slider::Detail => "Brush detail",
        Slider::Intensity => "Brush intensity",
        Slider::Skew => "Brush skew",
        Slider::Asymmetry => "Brush asymmetry",
        Slider::Angle => "Brush angle",
        Slider::Roughness => "Brush roughness",
        Slider::Irregularity => "Brush irregularity",
    }
}

/// The label of a slider of the brush in `mode`.
pub fn slider_label(mode: Mode, slider: Slider) -> &'static str {
    match slider {
        Slider::Raise if mode == Mode::Coastline => "Land",
        Slider::Lower if mode == Mode::Coastline => "Sea",
        Slider::Size => "Size",
        Slider::Hardness => "Hardness",
        Slider::Flow => "Flow",
        Slider::Strength => panels::strength_name(mode),
        Slider::Scale => "Scale",
        Slider::Rate => "Rate",
        Slider::Opacity => "Opacity",
        Slider::Value => "Value",
        Slider::Raise => "Raise",
        Slider::Lower => "Lower",
        Slider::Grain => "Grain",
        Slider::Relief => "Relief",
        Slider::Step => "Step",
        Slider::Shape => "Shape",
        Slider::Spacing => "Spacing",
        Slider::Uniformity => "Uniformity",
        Slider::Density => "Density",
        Slider::Age => "Age",
        Slider::Lakes => "Lakes",
        Slider::RiverCut => "River cut",
        Slider::Deposition => "Deposition",
        Slider::Erosion => "Erosion",
        Slider::Branching => "Branching",
        Slider::RainShadow => "Rain shadow",
        Slider::Magma => "Magma",
        Slider::Hills => "Hills",
        Slider::Width => "Width",
        Slider::Length => "Length",
        Slider::Bend => "Bend",
        Slider::Detail => "Detail",
        Slider::Intensity => "Intensity",
        Slider::Skew => "Skew",
        Slider::Asymmetry => "Asymmetry",
        Slider::Angle => "Angle",
        Slider::Roughness => panels::ROUGHNESS,
        Slider::Irregularity => "Irregularity",
    }
}

/// The name of a strip slider of the brush in `mode`.
pub fn strip_name(mode: Mode, slider: Slider) -> String {
    format!("Strip {}", slider_label(mode, slider).to_lowercase())
}

/// Adds a slider of the brush at `place`, and sets the setting that it
/// changes. A tap on the label of a slider of the panel pins it to the strip
/// or unpins it.
pub(super) fn brush_slider(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    state: &mut AppState,
    slider: Slider,
    place: &mut Place<'_>,
) {
    let mode = state.globe.brush.mode;
    let label = slider_label(mode, slider);
    let strip_name = strip_name(mode, slider);
    let name = match place {
        Place::Panel => slider_name(slider),
        Place::Strip(_) => strip_name.as_str(),
    };
    let pinned = state.tools.pins.is_pinned(mode, slider);
    let mut toggled = false;
    let mut show = |number: Number<'_>, ui: &mut egui::Ui, controls: &mut Controls| match place {
        Place::Panel => {
            let (value, tap) = number.pin(pinned).slider_pin(ui, controls);
            toggled |= tap;
            value
        }
        Place::Strip(control) => control(number, ui, controls),
    };
    if slider == Slider::Size {
        brush_size(state, name, |number| show(number, ui, controls));
    } else {
        let unit = state.shown_unit().to_string();
        let defaults = BrushSettings::default();
        let spacing_limits =
            range_spacing_limits(state.globe.map.face_size(), state.globe.world_km);
        let globe_radius = state.globe.radius();
        let (world_km, units) = {
            let world = &state.doc.project.world;
            (world.radius_km, world.units)
        };
        let levels_ground = state.globe.levels_ground();
        let brush = &mut state.globe.brush;
        let radius_km = brush.radius_km(globe_radius, world_km);
        let (unit_km, symbol) = world::large_unit(units);
        let project = &mut state.doc.project;
        // A height in meters as a value of the layer.
        let factor = brush.meters_value(1.0);
        let span = brush.value_range.1 - brush.value_range.0;
        let layer_text = |meters: f64| world::value_text(meters * factor, span, &unit);
        let meters = |value, range| {
            Number::new(name, value, range)
                .label(label)
                .shown(factor, &unit)
                .text(layer_text)
        };
        let km = |value, range| Number::new(name, value, range).label(label).unit("km");
        let distance = |value, range| {
            Number::new(name, value, range)
                .label(label)
                .shown(1.0 / unit_km, symbol)
                .text(move |km| world::distance(km, units))
        };
        let fraction = |value, range| Number::new(name, value, range).label(label).percent();
        let mut set =
            |number: Number<'_>, value: &mut f64| apply(show(number, ui, controls), value);
        match slider {
            Slider::Size => {}
            Slider::Hardness => {
                let number = fraction(brush.hardness, 0.0..=1.0).default(defaults.hardness);
                set(number, &mut brush.hardness);
            }
            Slider::Flow => set(fraction(brush.flow, FLOW), &mut brush.flow),
            Slider::Strength if mode == Mode::Warp => {
                let number = km(brush.warp_km, WARP_KM).log().default(defaults.warp_km);
                set(number, &mut brush.warp_km);
            }
            Slider::Strength if mode == Mode::Hotspot => {
                let number = meters(brush.hotspot_height_m, brush.hotspot_height_limits())
                    .default(defaults.hotspot_height_m);
                set(number, &mut brush.hotspot_height_m);
            }
            Slider::Strength if mode == Mode::IslandChain => {
                let number = meters(brush.islands_height_m, brush.islands_height_limits())
                    .log()
                    .default(defaults.islands_height_m);
                set(number, &mut brush.islands_height_m);
            }
            Slider::Strength if mode == Mode::Island => {
                let number = meters(brush.island_height_m, brush.islands_height_limits())
                    .log()
                    .default(defaults.island_height_m);
                set(number, &mut brush.island_height_m);
            }
            Slider::Strength if mode == Mode::Folds => {
                let number = meters(brush.folds_height_m, brush.folds_height_limits())
                    .step(50.0)
                    .default(defaults.folds_height_m);
                set(number, &mut brush.folds_height_m);
            }
            Slider::Intensity => {
                let number =
                    fraction(brush.folds_intensity, 0.0..=1.0).default(defaults.folds_intensity);
                set(number, &mut brush.folds_intensity);
            }
            Slider::Skew => {
                let number = fraction(brush.folds_skew, FOLDS_SKEW)
                    .text(panels::signed_percent)
                    .default(defaults.folds_skew);
                set(number, &mut brush.folds_skew);
            }
            Slider::Asymmetry => {
                let number = fraction(brush.folds_asymmetry, FOLDS_UNEVEN)
                    .text(panels::signed_percent)
                    .default(defaults.folds_asymmetry);
                set(number, &mut brush.folds_asymmetry);
            }
            Slider::Length if mode == Mode::Folds => {
                let number = fraction(brush.folds_length, 0.0..=1.0).default(defaults.folds_length);
                set(number, &mut brush.folds_length);
            }
            Slider::Strength if mode == Mode::Mountains => {
                let number = meters(brush.mountains_height_m, brush.mountains_height_limits())
                    .log()
                    .default(defaults.mountains_height_m);
                set(number, &mut brush.mountains_height_m);
            }
            Slider::Strength if mode == Mode::Tilt => {
                let number = meters(brush.tilt_height_m, brush.tilt_height_limits())
                    .step(10.0)
                    .default(defaults.tilt_height_m);
                set(number, &mut brush.tilt_height_m);
            }
            Slider::Angle => {
                let number = Number::new(name, brush.tilt_angle, TILT_ANGLES)
                    .label(label)
                    .unit("°")
                    .log()
                    .default(defaults.tilt_angle);
                set(number, &mut brush.tilt_angle);
            }
            Slider::Roughness => {
                let number = fraction(brush.land_roughness, LAND_ROUGHNESS_LIMITS)
                    .default(defaults.land_roughness);
                set(number, &mut brush.land_roughness);
            }
            Slider::Strength if mode == Mode::Levels => {
                let ground = levels_ground.as_deref();
                let end = brush.levels_high(ground);
                let mut new = end.unwrap_or(0.0);
                let old = new;
                let mut number = meters(new, brush.levels_limits()).step(50.0);
                if let Some(ground) = ground {
                    number = number.default(ground.range[1]);
                }
                if end.is_none() {
                    number = number.text(|m| levels_text(m, layer_text(m)));
                }
                set(number, &mut new);
                if new != old {
                    brush.set_levels_high(new, ground);
                }
            }
            Slider::Strength if mode == Mode::Plateau => {
                let number = meters(brush.plateau_height_m, brush.plateau_height_limits())
                    .log()
                    .default(defaults.plateau_height_m);
                set(number, &mut brush.plateau_height_m);
            }
            Slider::Strength if mode == Mode::Trench => {
                let number = meters(brush.trench_depth_m, TRENCH_DEPTH_M)
                    .step(50.0)
                    .default(defaults.trench_depth_m);
                set(number, &mut brush.trench_depth_m);
            }
            Slider::Strength if mode == Mode::Scarp => {
                let number = meters(brush.scarp_drop_m, SCARP_DROP)
                    .log()
                    .default(defaults.scarp_drop_m);
                set(number, &mut brush.scarp_drop_m);
            }
            Slider::Strength if mode == Mode::Seamounts => {
                let number = meters(brush.seamount_height_m, brush.seamount_height_limits())
                    .log()
                    .default(defaults.seamount_height_m);
                set(number, &mut brush.seamount_height_m);
            }
            Slider::Strength => {
                let number = meters(brush.strength_m, brush.strength_limits())
                    .log()
                    .default(defaults.strength_m);
                set(number, &mut brush.strength_m);
            }
            Slider::Scale if matches!(mode, Mode::OceanRidge | Mode::AbyssalHills) => {
                let value = match mode {
                    Mode::OceanRidge => &mut brush.ridge_scale,
                    _ => &mut brush.abyssal_scale,
                };
                let number = fraction(*value, HILL_SCALE).log().default(1.0);
                set(number, value);
            }
            Slider::Scale if mode == Mode::Coastline => {
                let number = distance(brush.coast_scale(radius_km), SCALE_KM)
                    .log()
                    .default(brush.follow_coast_scale(radius_km));
                if let Some(km) = show(number, ui, controls) {
                    brush.set_coast_scale(km, radius_km);
                }
            }
            Slider::Scale => {
                let number = km(brush.scale_km, SCALE_KM)
                    .log()
                    .default(defaults.scale_km);
                set(number, &mut brush.scale_km);
            }
            Slider::Rate if mode == Mode::AbyssalHills => {
                let number = Number::new(name, brush.abyssal_rate_mm, ABYSSAL_RATE_MM)
                    .label(label)
                    .unit("mm/yr")
                    .step(1.0)
                    .default(defaults.abyssal_rate_mm);
                set(number, &mut brush.abyssal_rate_mm);
            }
            Slider::Rate => {
                let number =
                    fraction(brush.flatten_rate, FLATTEN_RATE).default(defaults.flatten_rate);
                set(number, &mut brush.flatten_rate);
            }
            Slider::Opacity => {
                let number = fraction(brush.opacity, 0.0..=1.0).default(defaults.opacity);
                set(number, &mut brush.opacity);
            }
            Slider::Value => {
                let value = brush.value(brush.paint_level);
                let number = level(name, value, brush.value_range, &unit).label(label);
                if let Some(value) = show(number, ui, controls) {
                    brush.paint_level = brush.level(value);
                }
            }
            Slider::Raise | Slider::Lower if mode == Mode::Coastline => {
                let (value, default) = match slider {
                    Slider::Raise => (&mut brush.coast_land_km, defaults.coast_land_km),
                    _ => (&mut brush.coast_sea_km, defaults.coast_sea_km),
                };
                let number = distance(*value, COAST_KM)
                    .scale(Scale::Square)
                    .default(default);
                set(number, value);
            }
            Slider::Grain if mode == Mode::Coastline => {
                let number = Number::new(name, brush.coast_grain, NOISE_GRAIN)
                    .label(label)
                    .text(|grain| format!("{:.1}×", 1.0 + grain));
                set(number, &mut brush.coast_grain);
            }
            Slider::Raise => {
                let number = meters(brush.noise_raise_m, brush.noise_limits())
                    .scale(Scale::Square)
                    .default(defaults.noise_raise_m);
                set(number, &mut brush.noise_raise_m);
            }
            Slider::Lower => {
                let number = meters(brush.noise_lower_m, brush.noise_limits())
                    .scale(Scale::Square)
                    .default(defaults.noise_lower_m);
                set(number, &mut brush.noise_lower_m);
            }
            Slider::Grain => {
                let number = Number::new(name, brush.noise_grain, NOISE_GRAIN)
                    .label(label)
                    .text(|grain| format!("{:.1}×", 1.0 + grain));
                set(number, &mut brush.noise_grain);
            }
            Slider::Relief => {
                let number = fraction(brush.noise_relief, 0.0..=1.0).default(defaults.noise_relief);
                set(number, &mut brush.noise_relief);
            }
            Slider::Step => {
                let number = meters(brush.terrace_step_m, TERRACE_STEP_M)
                    .log()
                    .default(defaults.terrace_step_m);
                set(number, &mut brush.terrace_step_m);
            }
            Slider::Shape => {
                let number = Number::new(name, brush.shape, SHAPE)
                    .label(label)
                    .text(shape_text)
                    .default(defaults.shape);
                set(number, &mut brush.shape);
            }
            Slider::Spacing if mode == Mode::Hotspot => {
                let number = Number::new(name, brush.hotspot_spacing, HOTSPOT_SPACING_LIMITS)
                    .label(label)
                    .step(0.1)
                    .text(|spacing| format!("{spacing:.1}×"))
                    .default(defaults.hotspot_spacing);
                set(number, &mut brush.hotspot_spacing);
            }
            Slider::Spacing => {
                let number = km(brush.range_spacing_km, spacing_limits)
                    .log()
                    .default(defaults.range_spacing_km);
                set(number, &mut brush.range_spacing_km);
            }
            Slider::Uniformity => {
                let number =
                    fraction(brush.range_uniformity, 0.0..=1.0).default(defaults.range_uniformity);
                set(number, &mut brush.range_uniformity);
            }
            Slider::Density if mode == Mode::Seamounts => {
                let number = Number::new(name, brush.seamount_density, SEAMOUNT_DENSITY)
                    .label(label)
                    .text(|density| format!("{density:.0}"))
                    .log()
                    .default(defaults.seamount_density);
                set(number, &mut brush.seamount_density);
            }
            Slider::Density => {
                let number = km(brush.basin_density_km, BASIN_DENSITY)
                    .log()
                    .default(defaults.basin_density_km);
                set(number, &mut brush.basin_density_km);
            }
            Slider::Age if matches!(mode, Mode::Seamounts | Mode::Plateau | Mode::Trench) => {
                let (age, default) = match mode {
                    Mode::Plateau => (&mut brush.plateau_age_myr, defaults.plateau_age_myr),
                    Mode::Trench => (&mut brush.trench_age_myr, defaults.trench_age_myr),
                    _ => (&mut brush.seamount_age_myr, defaults.seamount_age_myr),
                };
                let number = Number::new(name, *age, FLOOR_AGE_MYR)
                    .label(label)
                    .unit("Myr")
                    .text(|age| format!("{age:.0} Myr"))
                    .default(default);
                set(number, age);
            }
            Slider::Age => {
                let number = fraction(brush.basin_age, BASIN_AGE).default(defaults.basin_age);
                set(number, &mut brush.basin_age);
            }
            Slider::Lakes => {
                let number = fraction(brush.basin_lakes, BASIN_LAKES).default(defaults.basin_lakes);
                set(number, &mut brush.basin_lakes);
            }
            Slider::RiverCut => {
                let cut = fraction(brush.basin_river_cut, BASIN_RIVER_CUT);
                set(
                    cut.default(defaults.basin_river_cut),
                    &mut brush.basin_river_cut,
                );
            }
            Slider::Deposition if mode == Mode::Basin => {
                let deposition = fraction(brush.basin_deposition, BASIN_DEPOSITION);
                set(
                    deposition.default(defaults.basin_deposition),
                    &mut brush.basin_deposition,
                );
            }
            Slider::Deposition => {
                let deposition = fraction(brush.deposition, DEPOSITION);
                set(
                    deposition.default(defaults.deposition),
                    &mut brush.deposition,
                );
            }
            Slider::Erosion if mode == Mode::Tilt => {
                let number = fraction(brush.tilt_erosion, 0.0..=1.0).default(defaults.tilt_erosion);
                set(number, &mut brush.tilt_erosion);
            }
            Slider::Erosion if mode == Mode::Folds => {
                let number =
                    fraction(brush.folds_erosion, 0.0..=1.0).default(defaults.folds_erosion);
                set(number, &mut brush.folds_erosion);
            }
            Slider::Erosion => {
                let number = fraction(brush.erosion, EROSION).default(defaults.erosion);
                set(number, &mut brush.erosion);
            }
            Slider::Branching if mode == Mode::Basin => {
                let number = fraction(brush.basin_branching, BRANCHING);
                set(
                    number.default(defaults.basin_branching),
                    &mut brush.basin_branching,
                );
            }
            Slider::Branching => {
                let number = fraction(brush.branching, BRANCHING).default(defaults.branching);
                set(number, &mut brush.branching);
            }
            Slider::Irregularity => {
                let number = fraction(brush.uplift_irregularity, IRREGULARITY)
                    .default(defaults.uplift_irregularity);
                set(number, &mut brush.uplift_irregularity);
            }
            Slider::RainShadow => {
                let mut shadow = project.world.rain_shadow;
                set(fraction(shadow.clamp(0.0, 1.0), 0.0..=1.0), &mut shadow);
                // A borrow of the project for writing marks it changed.
                if shadow != project.world.rain_shadow {
                    project.world.rain_shadow = shadow;
                }
            }
            Slider::Magma => {
                let number = fraction(brush.ridge_magma, RIDGE_MAGMA)
                    .text(panels::signed_percent)
                    .default(0.0);
                set(number, &mut brush.ridge_magma);
            }
            Slider::Hills if mode == Mode::AbyssalHills => {
                let number =
                    fraction(brush.abyssal_hills, RIDGE_HILLS).default(defaults.abyssal_hills);
                set(number, &mut brush.abyssal_hills);
            }
            Slider::Hills => {
                let number = fraction(brush.ridge_hills, RIDGE_HILLS).default(defaults.ridge_hills);
                set(number, &mut brush.ridge_hills);
            }
            Slider::Length => {
                let value = match mode {
                    Mode::OceanRidge => &mut brush.ridge_length,
                    _ => &mut brush.abyssal_length,
                };
                let number = fraction(*value, HILL_LENGTH).log().default(1.0);
                set(number, value);
            }
            Slider::Bend if mode == Mode::Trench => {
                let number = fraction(brush.trench_bend, TRENCH_BEND).default(defaults.trench_bend);
                set(number, &mut brush.trench_bend);
            }
            Slider::Bend => {
                let value = match mode {
                    Mode::OceanRidge => &mut brush.ridge_bend,
                    _ => &mut brush.abyssal_bend,
                };
                let number = fraction(*value, HILL_BEND).default(0.0);
                set(number, value);
            }
            Slider::Detail => {
                let detail = crate::globe::brush::COAST_DETAIL;
                let number = fraction(brush.coast_detail, detail).default(defaults.coast_detail);
                set(number, &mut brush.coast_detail);
            }
            Slider::Width => {
                let number = km(brush.scarp_width_km, SCARP_WIDTH)
                    .log()
                    .default(defaults.scarp_width_km);
                set(number, &mut brush.scarp_width_km);
            }
        }
    }
    if toggled {
        state.tools.pins.toggle(mode, slider);
    }
}

/// The mode of the brush has a page of the Brush panel.
fn has_brush_page(state: &AppState, page: Page) -> bool {
    let mode = match page {
        Page::Taper => Mode::Folds,
        Page::Profile => Mode::Coastline,
        _ => return false,
    };
    brush_settings(state) && state.globe.brushing() && state.globe.brush.mode == mode
}

/// The text of a height of an end of the Levels mode that has no height yet.
fn levels_text(m: f64, text: String) -> String {
    if m == 0.0 {
        panels::LEVELS_AUTO.to_string()
    } else {
        text
    }
}

/// The rows of the Levels mode below its graph and its Highest slider.
fn levels_rows(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    brush: &mut BrushSettings,
    ground: Option<&vale_terrain::LevelsGround>,
    unit: &str,
) {
    let factor = brush.meters_value(1.0);
    let span = brush.value_range.1 - brush.value_range.0;
    let end = brush.levels_low(ground);
    let mut new = end.unwrap_or(0.0);
    let old = new;
    let text = |m: f64| {
        let text = world::value_text(m * factor, span, unit);
        match end {
            Some(_) => text,
            None => levels_text(m, text),
        }
    };
    let mut number = Number::new(LEVELS_LOWEST, new, brush.levels_limits())
        .label(panels::LEVELS_LOWEST)
        .shown(factor, unit)
        .text(text)
        .step(50.0);
    if let Some(ground) = ground {
        number = number.default(ground.range[0]);
    }
    apply(number.slider(ui, controls), &mut new);
    if new != old {
        brush.set_levels_low(new, ground);
    }
    let lock = &mut brush.levels.lock_sea;
    widgets::switch_row(ui, controls, LEVELS_LOCK, panels::LEVELS_LOCK, lock);
    let feather = brush.levels.feather_km;
    let number = Number::new(LEVELS_FEATHER, feather, LEVELS_FEATHER_LIMITS)
        .label(panels::LEVELS_FEATHER)
        .unit("km")
        .default(BrushSettings::default().levels.feather_km);
    apply(number.slider(ui, controls), &mut brush.levels.feather_km);
    let mut straight = *brush;
    straight.reset_levels();
    let changed = straight.levels != brush.levels;
    if widgets::button_row(ui, controls, panels::LEVELS_RESET, changed).clicked() {
        brush.reset_levels();
    }
}

/// The Profile page: the switch, the sides, the presets, the graph, and the
/// sizes of each side.
fn profile_rows(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    brush: &mut BrushSettings,
    units: vale_store::Units,
) {
    let on = &mut brush.coast_profile;
    widgets::switch_row(ui, controls, PROFILE, panels::PROFILE, on);
    if !brush.coast_profile {
        return;
    }
    let active = panels::COAST_SIDES
        .iter()
        .position(|s| s.0 == brush.coast_sides);
    let labels = panels::COAST_SIDES.map(|s| s.1);
    let choices = ("Sides", &labels[..], &COAST_SIDE_NAMES[..]);
    if let Some(i) = widgets::segment_row(ui, controls, choices, active.unwrap_or(0)) {
        brush.coast_sides = panels::COAST_SIDES[i].0;
    }
    let active = panels::COAST_PRESETS
        .iter()
        .position(|p| brush.has_coast_preset(p.0));
    let labels = panels::COAST_PRESETS.map(|p| p.1);
    if let Some(i) = widgets::segmented(ui, controls, &labels, active, true) {
        brush.set_coast_preset(panels::COAST_PRESETS[i].0);
    }
    ui.add_space(8.0);
    let sides = brush.coast_sides;
    let curves = [&mut brush.coast_land.curve, &mut brush.coast_sea.curve];
    taper::coast_editor(ui, Some(controls), &taper::PAD, sides, curves);
    let (unit_km, symbol) = world::large_unit(units);
    let limits = [brush.coast_height_limits(), brush.coast_depth_limits()];
    let grounds = [&mut brush.coast_land, &mut brush.coast_sea];
    let shown = [sides.land(), sides.sea()];
    for (i, (ground, limits)) in grounds.into_iter().zip(limits).enumerate() {
        if !shown[i] {
            continue;
        }
        let number = Number::new(COAST_SIZES[2 * i], ground.width_km, COAST_WIDTH_KM)
            .label(panels::COAST_SIZES[2 * i])
            .shown(1.0 / unit_km, symbol)
            .text(move |km| world::distance(km, units))
            .log();
        apply(number.slider(ui, controls), &mut ground.width_km);
        let number = Number::new(COAST_SIZES[2 * i + 1], ground.height_m, limits)
            .label(panels::COAST_SIZES[2 * i + 1])
            .unit("m")
            .log();
        apply(number.slider(ui, controls), &mut ground.height_m);
    }
}

/// The Taper page: the switch, the length, and the graph.
fn taper_rows(ui: &mut egui::Ui, controls: &mut Controls, brush: &mut BrushSettings) {
    widgets::switch_row(ui, controls, TAPER, TAPER_PAGE, &mut brush.folds_taper);
    if !brush.folds_taper {
        return;
    }
    let number = Number::new(TAPER_LENGTH, brush.folds_taper_length, FOLDS_TAPER_LENGTH)
        .label("Taper length")
        .step(0.1)
        .text(|length| format!("{length:.1}×"))
        .default(BrushSettings::default().folds_taper_length);
    apply(number.slider(ui, controls), &mut brush.folds_taper_length);
    let active = Some(taper::active(ui.ctx()));
    let chosen = widgets::segmented(ui, controls, &taper::CURVES, active, true);
    if let Some(index) = chosen {
        taper::set_active(ui.ctx(), index);
    }
    let curves = [&mut brush.folds_taper_width, &mut brush.folds_taper_height];
    taper::editor(ui, Some(controls), &taper::PAD, curves);
    let index = taper::active(ui.ctx());
    let changed = brush.taper_changed(index);
    ui.add_space(8.0);
    if widgets::button_row(ui, controls, taper::RESETS[index], changed).clicked() {
        brush.reset_taper(index);
    }
}

/// Sets `value` to a new value of a control.
fn apply(new: Option<f64>, value: &mut f64) {
    if let Some(new) = new {
        *value = new;
    }
}

/// The number of steps of the flatten level. A height has steps of 50
/// meters.
const LIMIT_STEPS: f64 = 240.0;

/// The stop of the floor and the ceiling of a height layer.
const SEA_LEVEL: &[(f64, &str)] = &[(0.0, "Sea level")];

/// The floor or the ceiling of the brush, in the unit of the layer. The
/// value has the precision of its text. On a height layer, the track has a
/// stop at sea level, and the levels near sea level get more of it.
fn limit<'a>(
    name: &'a str,
    value: f64,
    (min, max): (f64, f64),
    unit: &'a str,
    height: bool,
) -> Number<'a> {
    let span = max - min;
    let step = 10f64.powi(-(world::value_decimals(span) as i32));
    let number = Number::new(name, value.clamp(min, max), min..=max)
        .step(step)
        .unit(unit)
        .text(move |value| world::value_text(value, span, unit));
    match height && (min..=max).contains(&0.0) {
        true => number.ticks(SEA_LEVEL).scale(Scale::Around(0.0)),
        false => number,
    }
}

/// A level of the layer that the brush paints, in the unit of the layer.
/// `range` has the values of the lowest and of the highest level.
fn level<'a>(name: &'a str, value: f64, (min, max): (f64, f64), unit: &'a str) -> Number<'a> {
    let span = max - min;
    Number::new(name, value.clamp(min, max), min..=max)
        .step(span / LIMIT_STEPS)
        .unit(unit)
        .text(move |value| world::value_text(value, span, unit))
}

/// The seed of the warp mode, the noise mode, the range mode, and the basin
/// mode. The seed is a property of the world, so each brush gets the same
/// pattern.
fn seed_stepper(ui: &mut egui::Ui, controls: &mut Controls, seed: &mut u32) {
    let range = f64::from(*SEED.start())..=f64::from(*SEED.end());
    let number = Number::new("Brush seed", f64::from(*seed), range)
        .label("Seed")
        .step(1.0);
    if let Some(value) = number.stepper(ui, controls) {
        *seed = value as u32;
    }
}

/// The name of the switch that keeps the brush size on the ground.
pub const LOCK_SIZE: &str = "Lock size";
/// The name of the stepper of the level of the flatten mode.
pub const FLATTEN_LEVEL: &str = "Flatten level";
/// The name of the button that sets the flatten level at each stroke start.
pub const STROKE_START: &str = "Use stroke start";
/// The name of the switch that takes the flatten level from the globe.
pub const PICK_LEVEL: &str = "Pick from globe";
/// The name of the slider of the value of the paint mode.
pub const PAINT_VALUE: &str = "Brush value";

/// The lock of the size, and the level of the flatten mode.
fn flatten_rows(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    globe: &mut crate::globe::Globe,
    unit: &str,
) {
    let globe_radius = globe.radius();
    let mut lock = globe.brush.lock.is_some();
    if !globe.brush.size_is_fixed()
        && widgets::switch_row(ui, controls, LOCK_SIZE, LOCK_SIZE, &mut lock)
    {
        globe.brush.set_lock(lock, globe_radius);
    }
    if globe.brush.mode != Mode::Flatten {
        globe.pick_level = false;
        return;
    }
    let brush = &mut globe.brush;
    match brush.flatten_level {
        Some(at) => {
            let number = level(FLATTEN_LEVEL, brush.value(at), brush.value_range, unit);
            if let Some(value) = number.stepper(ui, controls) {
                brush.flatten_level = Some(brush.level(value));
            }
            if widgets::button_row(ui, controls, STROKE_START, true).clicked() {
                brush.flatten_level = None;
            }
        }
        None => raster::note(ui, "Level at stroke start"),
    }
    let pick = &mut globe.pick_level;
    widgets::switch_row(ui, controls, PICK_LEVEL, PICK_LEVEL, pick);
}

/// A row with a hint.
fn hint_rows(ui: &mut egui::Ui, hint: &str) {
    ui.add_space(8.0);
    let text = egui::RichText::new(hint).color(theme::mute());
    ui.add(egui::Label::new(text).selectable(false));
    ui.add_space(8.0);
}

/// The choices of the margin of the trench mode, and the names of their
/// controls.
const TRENCH_MARGIN_LABELS: [&str; 2] = [panels::TRENCH_MARGINS[0].1, panels::TRENCH_MARGINS[1].1];
pub const TRENCH_MARGIN_NAMES: [&str; 2] = ["Brush margin accretionary", "Brush margin eroding"];
/// The choices of the far side of the back-arc basin of the trench mode, and
/// the names of their controls.
const TRENCH_FAR_SIDE_LABELS: [&str; 2] =
    [panels::TRENCH_FAR_SIDES[0].1, panels::TRENCH_FAR_SIDES[1].1];
pub const TRENCH_FAR_SIDE_NAMES: [&str; 2] =
    ["Brush far side remnant arc", "Brush far side continent"];

/// The choices of the inlets of the coastline mode, the names of their
/// controls, and the names of the width, depth, and reach sliders.
const INLET_KIND_LABELS: [&str; 3] = [
    panels::INLET_KINDS[0].1,
    panels::INLET_KINDS[1].1,
    panels::INLET_KINDS[2].1,
];
pub const INLET_KIND_NAMES: [&str; 3] = [
    "Brush inlets none",
    "Brush inlets rias",
    "Brush inlets fjords",
];
pub const INLET_WIDTH: &str = "Brush inlet width";
pub const INLET_DEPTH: &str = "Brush inlet depth";
pub const INLET_REACH: &str = "Brush inlet reach";

/// The name of the shelf depth stepper of the margin mode.
pub const MARGIN_SHELF: &str = "Brush shelf depth";
/// The name of the plate speed stepper of the hotspot track mode.
pub const HOTSPOT_SPEED_NAME: &str = "Brush plate speed";
/// The name of the reefs switch of the hotspot track mode.
pub const HOTSPOT_REEFS: &str = "Brush reefs";
/// The name of the age progression switch of the hotspot track mode.
pub const HOTSPOT_AGE_PROGRESSION: &str = "Brush age progression";
/// The name of the age stepper of a hotspot track with no age progression.
pub const HOTSPOT_CHAIN_AGE_NAME: &str = "Brush chain age";
/// The names of the taper switch and of the taper length of the folds mode.
pub const TAPER: &str = "Brush taper";
/// The row that opens the page of the taper, and the title of the page.
pub const TAPER_PAGE: &str = "Taper";
pub const TAPER_LENGTH: &str = "Brush taper length";
/// The names of the controls of the Profile page.
pub const PROFILE: &str = "Brush profile";
pub const COAST_SIDE_NAMES: [&str; 3] = [
    "Brush profile both",
    "Brush profile land",
    "Brush profile sea",
];
pub const COAST_SIZES: [&str; 4] = [
    "Brush land width",
    "Brush land height",
    "Brush sea width",
    "Brush sea depth",
];
/// The name of the fold height slider of the folds mode.
pub const FOLD_HEIGHT: &str = "Brush fold height";
/// The name of the land slider of the island chain mode.
pub const ISLANDS_LAND: &str = "Brush land";
/// The names of the sliders of the Mountains mode.
pub const MOUNTAINS_PLATEAU: &str = "Brush mountains plateau";
pub const MOUNTAINS_BASINS: &str = "Brush mountains basins";
pub const MOUNTAINS_DIVIDE: &str = "Brush mountains divide";
pub const MOUNTAINS_VALLEYS: &str = "Brush mountains valleys";
pub const MOUNTAINS_VARIANCE: &str = "Brush mountains variance";
pub const MOUNTAINS_ROCK: &str = "Brush mountains rock influence";
/// The name of the fidelity slider of the Island mode.
pub const ISLAND_FIDELITY: &str = "Brush island fidelity";
/// The name of the compass dial of the Tilt mode.
pub const TILT_DIRECTION: &str = "Brush direction";
pub const LAND_SHELF_NOISE: &str = "Brush shelf noise";
/// The names of the controls of the Levels mode. Its Highest slider is the
/// strength slider.
pub const LEVELS_LOWEST: &str = "Brush levels lowest";
pub const LEVELS_LOCK: &str = "Brush levels lock sea level";
pub const LEVELS_FEATHER: &str = "Brush levels feather";
/// The names of the arc switch, the dip stepper, and the back-arc switch of
/// the trench mode.
pub const TRENCH_ARC: &str = "Brush arc";
pub const BASIN_UPLIFT: &str = "Brush uplift";
pub const TRENCH_DIP: &str = "Brush dip";
pub const TRENCH_GAP: &str = "Brush gap";
pub const TRENCH_BACK_ARC: &str = "Brush back-arc";
/// The name of the stepper of the faults of the scarp mode.
pub const SCARP_STEPS: &str = "Brush steps";
/// The name of the switch of the slide scars of the scarp mode.
pub const SCARP_SCARS: &str = "Brush slide scars";

/// The hint of a held ocean ridge. The panel of the ridge has no room for a
/// hint before the stroke on the smallest iPad.
fn ridge_hint_rows(ui: &mut egui::Ui, globe: &crate::globe::Globe) {
    if globe.holding().is_none() {
        return;
    }
    ui.add_space(8.0);
    let text = egui::RichText::new(panels::HELD_HINT).color(theme::mute());
    ui.add(egui::Label::new(text).selectable(false));
    ui.add_space(8.0);
}

/// The text of the Layers panel of a world with no layer.
pub const NO_LAYERS: &str = "No layers yet.";

/// The icon of the kind of a layer.
pub(super) fn layer_icon(layer: &Layer) -> Icon {
    match layer.kind {
        LayerKind::Raster(_) | LayerKind::Image(_) => Icon::Raster,
        LayerKind::Vector(GeometryKind::Point) => Icon::Point,
        LayerKind::Vector(GeometryKind::Line) => Icon::Line,
        LayerKind::Vector(GeometryKind::Polygon) => Icon::Polygon,
    }
}

/// The list of the layers of each kind, in draw order. The first row is the
/// bottom of the drawing. A tap on a row selects the layer, and the eye
/// shows or hides it. The list has each gesture of [`list`]. Below the list
/// is the text of the import of an image layer that runs or that failed,
/// or of a GeoJSON import that failed.
fn layers_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    layer_list(ui, state, controls);
    image_note(ui, state, None);
}

/// Shows the text of the import of an image layer. `layer` is the image
/// layer of the panel, or `None` for the list of the layers, which shows the
/// progress and a failed import.
fn image_note(ui: &mut egui::Ui, state: &mut AppState, layer: Option<ImageId>) {
    let progress = layer.is_none().then(|| state.image_progress()).flatten();
    let ours = state
        .image_note
        .as_ref()
        .is_some_and(|(_, of)| *of == layer);
    let mut note = match state.image_note.take() {
        Some((note, _)) if ours => Some(note),
        other => {
            state.image_note = other;
            None
        }
    };
    note_text(ui, progress, &mut note, None);
    if ours {
        state.image_note = note.map(|note| (note, layer));
    }
}

/// The ID of the layer of a panel.
pub(in crate::ui) fn layer_id(state: &AppState, layer: LayerRef) -> Option<LayerId> {
    let project = &state.doc.project;
    match layer {
        LayerRef::Vector(id) => Some(id),
        LayerRef::Raster(id) => project.raster_layer(id).map(|l| l.id),
        LayerRef::Image(id) => project.image_layer(id).map(|l| l.id),
    }
}

/// The button of the Layers panel of a world with no layer. It opens the
/// new raster layer form with the Height preset.
pub const ADD_HEIGHT: &str = "Add height layer…";

fn layer_list(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    ui.spacing_mut().item_spacing.y = 0.0;
    if state.doc.project.layers().is_empty() {
        state.pad.cards = collection::Cards::default();
        ui.add_space(8.0);
        if widgets::button_cells(ui, controls, &[(ADD_HEIGHT, ADD_HEIGHT)]).is_some() {
            let mut form = RasterForm::open(state);
            form.set_preset(raster_form::HEIGHT, state);
            state.raster_form = Some(form);
        }
        return;
    }
    collection::cards(ui, state, controls, collection::View::Globe);
}

/// The name of the header button that deletes the selected layers.
pub const DELETE_LAYERS: &str = "Delete layers";

/// The items of the menu of a layer row on the desktop.
pub const RENAME_LAYER: &str = "Rename layer";
pub use crate::ui::panels::DELETE_LAYER;

/// Does the action of a header button of the selected layers. "Select
/// all" selects each row that takes touch, in each card.
fn layer_group(state: &mut AppState, name: &'static str) {
    let picked = state.pad.cards.picked();
    let live = collection::live_rows(&state.doc.project);
    let cards = &mut state.pad.cards;
    match name {
        list::SELECT_ALL => {
            for (id, rows) in live {
                cards.lists.entry(id).or_default().picked = rows;
            }
        }
        list::DESELECT_ALL => cards.lists.values_mut().for_each(|l| l.picked.clear()),
        DELETE_LAYERS => {
            cards.lists.clear();
            state.remove_layers(&picked);
        }
        _ => {}
    }
}

/// The menu of the new layers. A wide screen shows it at the left of the
/// Layers panel, and a narrow screen shows it below its button.
fn add_menu(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    button: Rect,
) {
    let room = rects.panel_bottom - rects.screen.top() - rects.bands.top;
    let mut size = add_menu_size(state, room);
    let pane = state.pad.panels.iter().find(|(p, _)| *p == Panel::Layers);
    let beside = pos2(
        rects.dock.left() - geometry::PANEL_GAP - size.x,
        pane.map_or(rects.dock.top(), |(_, rect)| rect.top()),
    );
    let min = if rects.sheet.is_none() && beside.x >= rects.screen.left() + geometry::MARGIN {
        beside
    } else if rects.class == WidthClass::Compact {
        // On a compact screen, the menu is a popover of its button.
        let (place, _) = popover::place(button, size, popover::room(ctx, button));
        size = place.size();
        place.min
    } else {
        // A short screen moves the menu up, out of the bottom band. A menu
        // that then covers its button goes to the left of the button.
        let below = button.bottom() + PAD;
        let top = (rects.panel_bottom - size.y).min(below);
        let top = top.max(rects.screen.top() + rects.bands.top);
        let right = if top < below {
            button.left() - PAD
        } else {
            button.right()
        };
        let left = (right - size.x).max(rects.screen.left() + geometry::PANEL_GAP);
        // A screen that is still too short scrolls the rows.
        size.y = size.y.min(rects.panel_bottom - top);
        pos2(left, top)
    };
    let rect = geometry::off_fold(
        Rect::from_min_size(min, size),
        button,
        rects.fold,
        rects.screen,
    );
    add_menu_card(ctx, state, controls, rect, button);
}

/// The size of the menu of the new layers in a room `room` points high.
pub(in crate::ui) fn add_menu_size(state: &AppState, room: f32) -> Vec2 {
    if state.pad.add_picking {
        let picker = collection_choice::picker_height(&state.doc.project);
        let height = 2.0 * widgets::menu_inset().y + ROW + picker;
        return vec2(PICK_WIDTH, height.min(room.max(ROW * 3.0)));
    }
    let rows = 5 + NEW_LAYERS.len();
    let height = 2.0 * widgets::menu_inset().y + 2.0 * MENU_HEADING + rows as f32 * panel_row();
    vec2(ADD_WIDTH, height)
}

/// The menu of the new layers in `rect`, from `button`. A press outside
/// both closes it.
pub(in crate::ui) fn add_menu_card(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rect: Rect,
    button: Rect,
) {
    state.pad.add_rect = Some(rect);
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    if pressed.is_some_and(|pos| !rect.contains(pos) && !button.contains(pos)) {
        state.pad.add = false;
    }
    let radius = theme::CARD_RADIUS.into();
    let backdrop = state.globe.backdrop();
    widgets::card_from(
        ctx,
        backdrop,
        "pad-add-layer",
        rect,
        Order::Foreground,
        radius,
        button.center().clamp(rect.min, rect.max),
        |ui| {
            let inner = rect.shrink2(widgets::menu_inset());
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            let ui = &mut ui;
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            if state.pad.add_picking {
                add_menu_picker(ui, state, controls);
                return;
            }
            egui::ScrollArea::vertical()
                .id_salt("pad-add-layer-rows")
                .show(ui, |ui| add_menu_rows(ui, state, controls));
        },
    );
}

/// The rows of the menu of the new layers: the Collection row, the rows of
/// the new layers, and the rows of the imports.
fn add_menu_rows(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let choice = state.pad.add_collection.clone();
    if collection_choice::row(ui, state, controls, choice.as_ref()) {
        state.pad.add_picking = true;
    }
    let valid = state.collection_choice_is_valid(choice.as_ref());
    menu_heading(ui, NEW_SECTION);
    for (name, kind) in NEW_LAYERS {
        if widgets::text_row(ui, controls, name, 0.0, false, valid).clicked() {
            state.add_vector_layer(kind, choice.as_ref());
            state.pad.add = false;
        }
    }
    // The arrow tells that the row opens a form.
    let raster = widgets::text_row(ui, controls, NEW_RASTER, 0.0, false, true);
    let arrow = Rect::from_center_size(
        pos2(raster.rect.right() - 10.0, raster.rect.center().y),
        vec2(18.0, 18.0),
    );
    icons::paint(ui.painter(), arrow, Icon::Open, 18.0, theme::mute());
    if raster.clicked() {
        let mut form = RasterForm::open(state);
        form.collection = choice.clone();
        state.raster_form = Some(form);
        state.pad.add = false;
    }
    menu_heading(ui, IMPORT_SECTION);
    let free = state.image_import.is_none() && valid;
    if widgets::text_row(ui, controls, NEW_IMAGE, 0.0, false, free).clicked() {
        state.import_collection = choice.clone();
        state.actions.push(Action::ImageLayerDialog);
        state.pad.add = false;
    }
    if widgets::text_row(ui, controls, NEW_GEOJSON, 0.0, false, valid).clicked() {
        state.import_collection = choice.clone();
        state.actions.push(Action::GeoJsonDialog);
        state.pad.add = false;
    }
    let enabled = !state.globe.busy() && valid;
    let row = widgets::text_row(ui, controls, NEW_HEIGHTMAP, 0.0, false, enabled);
    if row.clicked() {
        state.import_collection = choice.clone();
        state.import_new_height = true;
        state.actions.push(Action::ImportHeightmapDialog);
        state.pad.add = false;
    }
}

/// The picker of the Collection row of the menu of the new layers. The
/// list scrolls if the menu is too short for it.
fn add_menu_picker(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls) {
    let title = widgets::title_row(
        ui,
        controls,
        collection_choice::COLLECTION,
        Some(ADD_LAYER),
        false,
    );
    if title.close {
        state.pad.add = false;
    }
    let default = state.default_layer_collection();
    let mut picked = false;
    egui::ScrollArea::vertical()
        .id_salt("pad-add-collection")
        .show(ui, |ui| {
            let pad = &mut state.pad;
            picked = collection_choice::picker(
                ui,
                &state.doc.project,
                default,
                controls,
                &mut pad.collection_picker,
                &mut pad.add_collection,
            );
        });
    if title.back || picked {
        state.pad.add_picking = false;
    }
}

/// The heading of a section of the menu of the new layers.
fn menu_heading(ui: &mut egui::Ui, text: &str) {
    let size = vec2(ui.available_width(), MENU_HEADING);
    let layout = egui::Layout::left_to_right(egui::Align::Max);
    ui.allocate_ui_with_layout(size, layout, |ui| {
        ui.set_min_size(size);
        let text = egui::RichText::new(text)
            .font(theme::small())
            .color(theme::mute());
        ui.label(text);
    });
}

/// The panel of a vector layer: its name, its kind, the number of its
/// features, its style, and its fields.
fn vector_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: LayerId) {
    let Some(layer) = state.doc.layer(id) else {
        return;
    };
    let name = layer.name.clone();
    let kind = match layer.geometry() {
        Some(GeometryKind::Point) => "Points",
        Some(GeometryKind::Line) => "Lines",
        Some(GeometryKind::Polygon) => "Polygons",
        None => return,
    };
    let features = layer.features.len().to_string();
    ui.spacing_mut().item_spacing.y = 0.0;
    widgets::section(ui, None, |ui| {
        let of = LayerRef::Vector(id);
        let mut text = match state.pad.name.take() {
            Some((layer, text)) if layer == of => text,
            _ => name.clone(),
        };
        let valid = !text.trim().is_empty();
        let field = widgets::text_field(ui, controls, LAYER_NAME, "Name", None, &mut text, valid);
        if field.changed() {
            state.doc.rename_layer(id, &text);
        } else if !field.has_focus() {
            // The field shows the name again after an undo and after a blank text.
            text = name;
        }
        state.pad.name = Some((of, text));
        widgets::value_row(ui, "Type", kind);
        collection::open_row(ui, state, controls, id);
        if crate::ui::budget::too_large(ui.ctx(), id) {
            ui.add_space(8.0);
            ui.label(egui::RichText::new(crate::ui::budget::TOO_LARGE_ABOUT).color(theme::warn()));
            ui.add_space(8.0);
        }
        if state.is_stale_output(id) {
            use crate::ui::polygonize::{RUN_AGAIN, STALE_LAYER};
            ui.add_space(8.0);
            ui.label(egui::RichText::new(STALE_LAYER).color(theme::mute()));
            ui.add_space(8.0);
            if widgets::button_row(ui, controls, RUN_AGAIN, state.can_polygonize()).clicked() {
                let old = state.doc.layer(id).map(|l| l.name.clone());
                state.run_polygonize_again();
                // The panel shows the new layer of the same name.
                let outputs = state.polygonize_outputs();
                let named = |o: &&LayerId| state.doc.layer(**o).map(|l| l.name.clone()) == old;
                let same = outputs.iter().find(named);
                if let Some(&new) = same.or(outputs.last()) {
                    state.pad.layer = Some(LayerRef::Vector(new));
                }
            }
            ui.add_space(8.0);
        }
        if widgets::open_row(ui, controls, table::FEATURES, &features).clicked() {
            state.open_table(id);
        }
    });
    let current = vale_style::scale_denominator(
        state.doc.project.world.radius_km * 1000.0 / state.globe.radius(),
    );
    rules::section(ui, state, controls, id, current);
    ui.add_space(12.0);
    copy_style::open_row(ui, state, controls);
    if kind != "Polygons" {
        fonts::section(ui, state, controls, id);
    }
    fields::list(ui, state, controls, id);
}

/// A note with no warning goes away after this time, in seconds.
pub const NOTE_TIME: f64 = 6.0;

/// Shows the text of the import or the export that runs, or of the last one
/// for the raster layer `layer` of the panel. A note with no warning goes
/// away after `NOTE_TIME`. `expire_notes` removes a note after its panel
/// closes.
pub(super) fn note_text(
    ui: &mut egui::Ui,
    progress: Option<String>,
    note: &mut Option<Note>,
    layer: Option<RasterId>,
) {
    let ours = |n: &Note| n.layer.is_none() || n.layer == layer;
    if progress.is_none()
        && let Some(n) = note.as_mut().filter(|n| ours(n))
    {
        let (time, pass) = (ui.input(|i| i.time), ui.ctx().cumulative_pass_nr());
        let (start, _) = *n.shown.get_or_insert((time, pass));
        n.last_pass = pass;
        if !n.warning {
            let left = NOTE_TIME - (time - start);
            if left <= 0.0 {
                *note = None;
                return;
            }
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_secs_f64(left));
        }
    }
    let (text, color) = match (progress, note.as_ref().filter(|n| ours(n))) {
        (Some(progress), _) => (progress, theme::mute()),
        (None, Some(note)) if note.warning => (note.text.clone(), theme::warn()),
        (None, Some(note)) => (note.text.clone(), theme::mute()),
        (None, None) => return,
    };
    ui.add(egui::Label::new(egui::RichText::new(text).color(color)).wrap());
}

/// Removes each note that a panel showed and that no panel showed in the
/// last pass, because the user left its panel.
fn expire_notes(ctx: &egui::Context, state: &mut AppState) {
    let pass = ctx.cumulative_pass_nr();
    let gone = |n: &Note| n.shown.is_some() && n.last_pass < pass;
    for note in [
        &mut state.import_note,
        &mut state.export_note,
        &mut state.ramp_note,
        &mut state.symbol_note,
    ] {
        if note.as_ref().is_some_and(gone) {
            *note = None;
        }
    }
    if state.image_note.as_ref().is_some_and(|(n, _)| gone(n)) {
        state.image_note = None;
    }
}

/// The row that imports a heightmap, and the text of the import below it.
/// `layer` is the raster layer of the panel.
fn import_row(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
    layer: Option<RasterId>,
) {
    let enabled = !state.globe.busy();
    if widgets::text_row(ui, controls, IMPORT_HEIGHTMAP, 0.0, false, enabled).clicked() {
        state.import_new_height = false;
        state.actions.push(Action::ImportHeightmapDialog);
    }
    let progress = state.globe.import_progress();
    note_text(ui, progress, &mut state.import_note, layer);
}

/// The row that opens the export form of the raster layer `layer` of the
/// panel. The form shows the progress, and the status shows the result.
fn export_row(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, layer: RasterId) {
    let enabled = state.can_export();
    if widgets::text_row(ui, controls, EXPORT_LAYER, 0.0, false, enabled).clicked() {
        state.open_raster_export(layer);
    }
}

/// The panel of a raster layer: its name, the unit of a layer that is not a
/// height layer, its value range, the size of its pixels on the ground, its
/// opacity, the import into a height layer, the export, and the Style
/// section.
fn raster_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: RasterId) {
    let Some(raster) = state.doc.project.raster(id) else {
        return;
    };
    let (unit, height, opacity) = (raster.unit.clone(), is_height(raster), raster.opacity);
    let layer = state.doc.project.raster_layer(id);
    let name = layer.map_or(String::new(), |layer| layer.name.clone());
    let layer = layer.map(|layer| layer.id);
    let span = raster.value_max - raster.value_min;
    let range = format!(
        "{} to {}",
        world::value_text(raster.value_min, span, ""),
        world::value_text(raster.value_max, span, &unit)
    );
    let pixel_size = raster_form::pixel_size_text(raster.face_size, &state.doc.project.world);
    ui.spacing_mut().item_spacing.y = 0.0;
    let of = LayerRef::Raster(id);
    widgets::section(ui, None, |ui| {
        let mut text = match state.pad.name.take() {
            Some((layer, text)) if layer == of => text,
            _ => name.clone(),
        };
        let valid = !text.trim().is_empty();
        let field = widgets::text_field(ui, controls, LAYER_NAME, "Name", None, &mut text, valid);
        if field.changed() {
            state.rename_raster(id, &text);
        } else if !field.has_focus() {
            // The field shows the name again after an undo and after a blank text.
            text = name.clone();
        }
        state.pad.name = Some((of, text));
        raster::unit_row(ui, state, controls, id);
        if height {
            height_range::open_row(ui, state, controls, id);
            rock::open_row(ui, state, controls, id);
        } else {
            widgets::value_row(ui, "Values", &range);
        }
        widgets::value_row(ui, "Pixel size", &pixel_size);
        if let Some(layer) = layer {
            collection::open_row(ui, state, controls, layer);
        }
        let number = percent(OPACITY, f64::from(opacity)).label("Opacity");
        if let Some(opacity) = number.slider(ui, controls) {
            state.set_raster_opacity(id, opacity as f32);
        }
    });
    raster::style(ui, state, controls, id, None);
    widgets::section(ui, Some(FILE), |ui| {
        if height {
            import_row(ui, state, controls, Some(id));
        }
        export_row(ui, state, controls, id);
    });
    ui.add_space(12.0);
    copy_style::open_row(ui, state, controls);
}

/// The panel of an image layer: its name, its size, its opacity, its blend
/// mode, and the text of its import.
fn image_body(ui: &mut egui::Ui, state: &mut AppState, controls: &mut Controls, id: ImageId) {
    let Some(image) = state.doc.project.image(id) else {
        return;
    };
    let (opacity, blend) = (image.opacity, image.blend);
    let size = format!("{} × {} px", image.width, image.height);
    let layer = state.doc.project.image_layer(id);
    let Some((layer, name)) = layer.map(|layer| (layer.id, layer.name.clone())) else {
        return;
    };
    ui.spacing_mut().item_spacing.y = 0.0;

    widgets::section(ui, None, |ui| {
        let of = LayerRef::Image(id);
        let mut text = match state.pad.name.take() {
            Some((layer, text)) if layer == of => text,
            _ => name.clone(),
        };
        let valid = !text.trim().is_empty();
        let field = widgets::text_field(ui, controls, LAYER_NAME, "Name", None, &mut text, valid);
        if field.changed() {
            state.doc.rename_layer(layer, &text);
        } else if !field.has_focus() {
            // The field shows the name again after an undo and after a blank text.
            text = name;
        }
        state.pad.name = Some((of, text));
        widgets::value_row(ui, "Size", &size);
        collection::open_row(ui, state, controls, layer);
        let number = percent(OPACITY, f64::from(opacity)).label("Opacity");
        if let Some(opacity) = number.slider(ui, controls) {
            state.set_image_opacity(id, opacity as f32);
        }
        let label = super::elevation::blend_label(blend);
        if widgets::open_row(ui, controls, raster::BLEND, label).clicked() {
            state.pad.page = Some(Page::Blend);
        }
    });
    ui.add_space(12.0);
    copy_style::open_row(ui, state, controls);
    image_note(ui, state, Some(id));
}

/// The width of a button of the card of a held stroke, and the least width
/// of its state.
const HELD_BUTTON: f32 = 120.0;
const HELD_STATE: f32 = 132.0;
/// The height of the pill of the peak of a held mountains area.
const PEAK_PILL: f32 = 40.0;

/// The card of a held ocean ridge or basin, at the bottom of the canvas
/// above the readout: its state, and the Discard and Apply buttons. A held
/// trench also has the Flip side button. An open panel pushes
/// the card to its right. On a narrow screen, the card leaves out the text
/// of the state, and the buttons get narrower.
pub(crate) fn held_card<'a>(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    room: impl Into<flyout::Room<'a>>,
) {
    let room = room.into();
    if compile_card::brush(ctx, state, room) {
        return;
    }
    let globe = &state.globe;
    if globe.holding().is_none() {
        return finish_card(ctx, state, controls, room);
    }
    // The stroke follows the settings.
    let spinner = globe.held_updating();
    let peak = globe.held_peak_m().map(panels::peak_text);
    let mut buttons = vec![(panels::DISCARD, theme::warn())];
    if globe.holding() == Some(Mode::Trench) {
        buttons.push((panels::FLIP_SIDE, theme::raise()));
    }
    buttons.push((panels::APPLY, theme::accent()));
    let text = if spinner {
        panels::UPDATING
    } else {
        panels::READY
    };
    let lead = if spinner { 24.0 } else { 0.0 };
    let text_width = ctx.fonts_mut(|fonts| {
        let galley = fonts.layout_no_wrap(text.to_string(), theme::body(), theme::mute());
        galley.size().x
    });
    let mut slot = HELD_STATE.max(lead + text_width.ceil() + 2.0 * BODY_PAD);
    let count = buttons.len() as f32;
    let room_width = match room {
        flyout::Room::Pad(rects) => rects.screen.width() - 2.0 * geometry::GAP,
        flyout::Room::Desk(room) => room.area.width(),
    };
    let width = |slot: f32, button: f32| slot + count * button + (count + 1.0) * PAD;
    let mut text = Some(text);
    if width(slot, HELD_BUTTON) > room_width {
        text = None;
        slot = if spinner { lead + BODY_PAD } else { 0.0 };
    }
    let button = HELD_BUTTON
        .min((room_width - width(slot, 0.0)) / count)
        .floor();
    let size = vec2(width(slot, button), panel_row() + 2.0 * PAD);
    let rect = canvas_card_rect(state, room, size);
    let mut clicked = None;
    // The card grows from the place where the pen left the canvas.
    let hold = ctx
        .input(|i| i.pointer.latest_pos())
        .unwrap_or(rect.center_top());
    widgets::card_from(
        ctx,
        state.globe.backdrop(),
        "pad-held",
        rect,
        Order::Middle,
        theme::CARD_RADIUS.into(),
        hold.clamp(rect.min, rect.max),
        |ui| {
            let middle = rect.center().y;
            let left = rect.left() + BODY_PAD;
            // A spinner shows while the stroke follows the settings.
            if spinner {
                let spin = Rect::from_center_size(pos2(left + 8.0, middle), vec2(16.0, 16.0));
                ui.put(spin, egui::Spinner::new().size(16.0).color(theme::mute()));
            }
            if let Some(text) = text {
                ui.painter().text(
                    pos2(left + lead, middle),
                    egui::Align2::LEFT_CENTER,
                    text,
                    theme::body(),
                    theme::mute(),
                );
            }
            for (i, &(name, fill)) in buttons.iter().enumerate() {
                let x = rect.left() + slot + PAD + i as f32 * (button + PAD);
                let place =
                    Rect::from_min_size(pos2(x, rect.top() + PAD), vec2(button, panel_row()));
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place));
                if widgets::button_row_in(&mut ui, controls, name, true, fill).clicked() {
                    clicked = Some(name);
                }
            }
        },
    );
    // The pill of the peak of a held mountains area, above the card.
    if let Some(peak) = peak {
        let width = ctx.fonts_mut(|fonts| {
            fonts
                .layout_no_wrap(peak.clone(), theme::body(), theme::text_color())
                .size()
                .x
        });
        let size = vec2(width.ceil() + 2.0 * BODY_PAD, PEAK_PILL);
        let bottom = rect.center_top() - vec2(0.0, geometry::GAP);
        let pill = Rect::from_min_size(bottom - vec2(size.x / 2.0, size.y), size);
        widgets::card(
            ctx,
            state.globe.backdrop(),
            "pad-peak",
            pill,
            Order::Middle,
            (PEAK_PILL / 2.0).into(),
            |ui| {
                let text = egui::RichText::new(&peak)
                    .font(theme::body())
                    .color(theme::text_color());
                ui.put(pill, egui::Label::new(text).selectable(false));
            },
        );
    }
    let globe = &mut state.globe;
    match clicked {
        Some(panels::DISCARD) => globe.discard_held(),
        Some(panels::APPLY) => globe.apply_held(),
        Some(panels::FLIP_SIDE) => globe.flip_trench(),
        _ => {}
    }
}

/// The place of a card of size `size` at the bottom of the canvas, above the
/// readout. An open panel pushes the card to its right.
fn canvas_card_rect(state: &AppState, room: flyout::Room, size: Vec2) -> Rect {
    let rects = match room {
        flyout::Room::Pad(rects) => rects,
        flyout::Room::Desk(room) => return room.card(size),
    };
    let mut bottom = rects.screen.bottom() - rects.bands.bottom - geometry::GAP;
    for top in [rects.readout, rects.sheet, rects.bar]
        .into_iter()
        .flatten()
        .map(|r| r.top())
    {
        bottom = bottom.min(top - geometry::GAP);
    }
    let middle = geometry::canvas_part(rects.screen, rects.fold).center().x;
    let mut rect = Rect::from_min_size(pos2(middle - size.x / 2.0, bottom - size.y), size);
    let panels = &state.pad.panels;
    if let Some((_, panel)) = panels.iter().find(|(_, panel)| panel.intersects(rect)) {
        rect = rect.translate(vec2(panel.right() + geometry::GAP - rect.left(), 0.0));
    }
    rect
}

/// The width of the progress bar of the card of a finishing stroke.
const FINISH_BAR: f32 = 96.0;

/// The card of a stroke that works after the pen goes up, in the place of
/// the card of a held stroke: a spinner and the state, the progress bar of
/// a line that goes to the GPU, and the Cancel button of a stroke that can
/// stop.
fn finish_card(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    room: flyout::Room,
) {
    // A stroke that finishes comes before the load of the layers.
    let (text, share, cancel) = match (state.globe.finishing(), state.open_progress()) {
        (Some(finish), _) => {
            let (text, share) = match finish {
                Finish::Drawing(share) => (panels::DRAWING, Some(share)),
                Finish::Eroding => (panels::ERODING, None),
                Finish::Finishing => (panels::FINISHING, None),
            };
            (text, share, state.globe.can_cancel_finish())
        }
        (None, Some(share)) => (panels::LOADING_LAYERS, Some(share), false),
        (None, None) => return,
    };
    let button = if cancel { HELD_BUTTON + PAD } else { 0.0 };
    let mut canceled = false;
    let lead = 24.0;
    let text_width = ctx.fonts_mut(|fonts| {
        let galley = fonts.layout_no_wrap(text.to_string(), theme::body(), theme::mute());
        galley.size().x.ceil()
    });
    let bar = if share.is_some() {
        FINISH_BAR + BODY_PAD
    } else {
        0.0
    };
    let size = vec2(
        lead + text_width + bar + 2.0 * BODY_PAD + button,
        panel_row() + 2.0 * PAD,
    );
    let rect = canvas_card_rect(state, room, size);
    let hold = ctx
        .input(|i| i.pointer.latest_pos())
        .unwrap_or(rect.center_top());
    widgets::card_from(
        ctx,
        state.globe.backdrop(),
        "pad-finish",
        rect,
        Order::Middle,
        theme::CARD_RADIUS.into(),
        hold.clamp(rect.min, rect.max),
        |ui| {
            let middle = rect.center().y;
            let left = rect.left() + BODY_PAD;
            let spin = Rect::from_center_size(pos2(left + 8.0, middle), vec2(16.0, 16.0));
            ui.put(spin, egui::Spinner::new().size(16.0).color(theme::mute()));
            let place = Rect::from_min_size(
                pos2(left + lead, rect.top()),
                vec2(text_width, rect.height()),
            );
            let label = egui::RichText::new(text)
                .font(theme::body())
                .color(theme::mute());
            let label = egui::Label::new(label).selectable(false);
            ui.put(place, label.wrap_mode(egui::TextWrapMode::Extend));
            if let Some(share) = share {
                let x = rect.right() - button - BODY_PAD - FINISH_BAR;
                let place =
                    Rect::from_min_size(pos2(x, rect.top()), vec2(FINISH_BAR, rect.height()));
                let mut ui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(place)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                toolbox::progress_bar(&mut ui, share);
            }
            if cancel {
                let x = rect.right() - PAD - HELD_BUTTON;
                let place =
                    Rect::from_min_size(pos2(x, rect.top() + PAD), vec2(HELD_BUTTON, panel_row()));
                let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(place));
                let name = panels::CANCEL_FINISH;
                canceled =
                    widgets::button_row_in(&mut ui, controls, name, true, theme::warn()).clicked();
            }
        },
    );
    if canceled {
        state.globe.cancel_finish();
    }
}

/// The workspace menu of the compact layout: the two workspaces, the Worlds
/// row, and the Export row.
fn menu(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let height = 2.0 * widgets::menu_inset().y + 4.0 * panel_row() + 3.0 * 13.0;
    let size = vec2(geometry::MENU_WIDTH, height);
    let rect = Rect::from_min_size(rects.menu, size);
    state.pad.menu_rect = Some(rect);
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    if pressed.is_some_and(|pos| !rect.contains(pos) && !rects.workspace.contains(pos)) {
        state.pad.menu = false;
    }
    let radius = theme::CARD_RADIUS.into();
    let backdrop = state.globe.backdrop();
    widgets::card_from(
        ctx,
        backdrop,
        "pad-menu",
        rect,
        Order::Foreground,
        radius,
        rects.workspace.center().clamp(rect.min, rect.max),
        |ui| {
            let inner = rect.shrink2(widgets::menu_inset());
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            let ui = &mut ui;
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            if widgets::text_row(ui, controls, WORKSPACES[0], 0.0, true, true).clicked() {
                state.pad.menu = false;
            }
            rule(ui);
            if widgets::text_row(ui, controls, WORKSPACES[1], 0.0, false, true).clicked() {
                state.workspace = Workspace::Atlas;
                state.pad.menu = false;
            }
            rule(ui);
            if widgets::text_row(ui, controls, WORLDS_ROW, 0.0, false, true).clicked() {
                state.pad.menu = false;
                toggle_worlds(state);
            }
            rule(ui);
            if export_form_row(ui, state, controls) {
                state.pad.menu = false;
            }
        },
    );
}

/// The row of a menu that opens the export form, with the share icon.
/// Returns true if the user tapped it.
pub(super) fn export_form_row(
    ui: &mut egui::Ui,
    state: &mut AppState,
    controls: &mut Controls,
) -> bool {
    let row = widgets::text_row(ui, controls, export_form::EXPORT, 0.0, false, true);
    let icon = Rect::from_center_size(
        pos2(row.rect.right() - 12.0, row.rect.center().y),
        vec2(20.0, 20.0),
    );
    icons::paint(ui.painter(), icon, Icon::Share, 20.0, theme::mute());
    if row.clicked() {
        state.export_form = Some(export_form::ExportForm::new(state));
    }
    row.clicked()
}

/// A line between two groups of rows of a menu.
fn rule(ui: &mut egui::Ui) {
    let (rule, _) = ui.allocate_exact_size(vec2(ui.available_width(), 13.0), egui::Sense::hover());
    let line = Rect::from_center_size(rule.center(), vec2(rule.width(), 1.0));
    ui.painter().rect_filled(line, 0.0, theme::divider());
}

/// Opens or closes the menu of the worlds. The menu shows the recent worlds
/// of the folders of the projects at this time.
pub fn toggle_worlds(state: &mut AppState) {
    state.pad.worlds = match state.pad.worlds {
        Some(_) => None,
        None => Some(named_worlds(
            state.projects.recent_paths(state.files.as_ref()),
        )),
    };
    state.pad.menu = false;
}

/// The name of a world in a row of a menu, at the length that the row holds.
fn row_name(name: &str) -> String {
    const LENGTH: usize = 26;
    if name.chars().count() <= LENGTH {
        return name.to_string();
    }
    let start: String = name.chars().take(LENGTH - 1).collect();
    format!("{}…", start.trim_end())
}

/// The menu of the worlds: the recent worlds that fit on the screen, and the
/// rows that make a world and that open the properties of the open world.
/// The open world has a tick.
fn worlds_menu(ctx: &egui::Context, state: &mut AppState, controls: &mut Controls, rects: &Rects) {
    let Some(worlds) = state.pad.worlds.take() else {
        return;
    };
    let rule_height = if worlds.is_empty() { 0.0 } else { 13.0 };
    let width = geometry::WORLDS_WIDTH.min(rects.screen.width() - 2.0 * geometry::MARGIN);
    // The row of the start screen needs a folder of projects, and the Save
    // row needs a project file.
    let rows = 3.0 + f32::from(state.projects.any()) + f32::from(state.session.is_some());
    // The Export row is last, after a divider. On a compact screen, it is in
    // the workspace menu.
    let export = rects.class != WidthClass::Compact;
    let (rows, rule_height) = match export {
        true => (rows + 1.0, rule_height + 13.0),
        false => (rows, rule_height),
    };
    // "About Vale" is last, after a divider.
    let (rows, rule_height) = (rows + 1.0, rule_height + 13.0);
    let rest = 2.0 * widgets::menu_inset().y + rule_height + rows * panel_row();
    let height = worlds.len() as f32 * panel_row() + rest;
    let height = height.min(rects.panel_bottom - rects.menu.y);
    let rect = Rect::from_min_size(rects.menu, vec2(width, height));
    let room = Rect::from_x_y_ranges(rects.screen.x_range(), rects.menu.y..=rects.panel_bottom);
    let mut rect = geometry::off_fold(rect, rects.workspace, rects.fold, room);
    // The menu shows the worlds that fit. If the other rows do not fit, the
    // menu scrolls.
    let fit = ((rect.height() - rest + 0.5) / panel_row()).max(0.0) as usize;
    let shown = &worlds[..worlds.len().min(fit.max(MIN_WORLD_ROWS))];
    let height = shown.len() as f32 * panel_row() + rest;
    rect.max.y = rect.max.y.min(rect.min.y + height);
    state.pad.worlds_rect = Some(rect);
    let pressed = ctx.input(|i| {
        i.pointer
            .any_pressed()
            .then(|| i.pointer.interact_pos())
            .flatten()
    });
    let mut open =
        !pressed.is_some_and(|pos| !rect.contains(pos) && !rects.workspace.contains(pos));
    let current = state.session.as_ref().map(|s| s.path().to_path_buf());
    let radius = theme::CARD_RADIUS.into();
    let backdrop = state.globe.backdrop();
    widgets::card_from(
        ctx,
        backdrop,
        "pad-worlds",
        rect,
        Order::Foreground,
        radius,
        rects.workspace.center().clamp(rect.min, rect.max),
        |ui| {
            let inner = rect.shrink2(widgets::menu_inset());
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            let ui = &mut ui;
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            egui::ScrollArea::vertical()
                .id_salt("pad-worlds-rows")
                .show(ui, |ui| {
                    let mut rows = |ui: &mut egui::Ui| {
                        let rows: Vec<list::Row<usize>> = (shown.iter().enumerate())
                            .map(|(i, world)| list::Row::new(i, row_name(&world.name)))
                            .collect();
                        let mut state_list = list::ListState::default();
                        let spec = list::Spec::default();
                        let events = list::show(
                            ui,
                            controls,
                            &mut state_list,
                            spec,
                            &rows,
                            |ui, controls, cell, i| {
                                if current.as_ref() == Some(&worlds[i].path) {
                                    let tick = Rect::from_center_size(
                                        pos2(cell.rect.right() - 14.0, cell.rect.center().y),
                                        vec2(18.0, 18.0),
                                    );
                                    icons::paint(
                                        &cell.painter,
                                        tick,
                                        Icon::Tick,
                                        18.0,
                                        theme::accent(),
                                    );
                                }
                                let look = list::Look {
                                    text: &rows[i].name,
                                    ..list::Look::default()
                                };
                                list::draw(ui, controls, cell, &look)
                            },
                        );
                        for event in events {
                            if let list::Event::Tap(i) = event {
                                state
                                    .actions
                                    .push(Action::OpenWorld(worlds[i].path.clone()));
                                open = false;
                            }
                        }
                    };
                    rows(ui);
                    if !worlds.is_empty() {
                        rule(ui);
                    }
                    if widgets::text_row(ui, controls, world_form::NEW_WORLD, 0.0, false, true)
                        .clicked()
                    {
                        state.world_form = Some(WorldForm::new_world());
                        open = false;
                    }
                    if widgets::text_row(ui, controls, WORLD_PROPERTIES, 0.0, false, true).clicked()
                    {
                        state.world_form = Some(WorldForm::properties(&state.doc.project.world));
                        open = false;
                    }
                    if state.session.is_some()
                        && widgets::text_row(ui, controls, SAVE, 0.0, false, true).clicked()
                    {
                        state.actions.push(Action::Save);
                        open = false;
                    }
                    if state.projects.any()
                        && widgets::text_row(ui, controls, panels::ALL_WORLDS, 0.0, false, true)
                            .clicked()
                    {
                        state.actions.push(Action::ShowProjects);
                        open = false;
                    }
                    if widgets::text_row(ui, controls, settings_page::SETTINGS, 0.0, false, true)
                        .clicked()
                    {
                        state.settings_page = Some(Default::default());
                        open = false;
                    }
                    if export {
                        rule(ui);
                        if export_form_row(ui, state, controls) {
                            open = false;
                        }
                    }
                    rule(ui);
                    if widgets::text_row(ui, controls, about::TITLE, 0.0, false, true).clicked() {
                        state.about = true;
                        open = false;
                    }
                });
        },
    );
    state.pad.worlds = open.then_some(worlds);
}

/// The flyout of the modes of a brush cell. A group with sections shows a
/// column of their icon cells, and a section opens a submenu with its
/// modes beside the column.
fn brush_flyout(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
    group: ModeGroup,
) {
    let blocks = state.blocks();
    let globe = &mut state.globe;
    let modes = group.modes();
    let sections = group.sections();
    let row = |&(name, icon, mode): &(&'static str, Icon, Mode)| {
        Choice::new(name, icon, blocks.brush(mode).is_none())
    };
    let current = modes.iter().position(|m| m.2 == globe.brush.mode);
    let backdrop = globe.backdrop();
    let flyouts = &mut state.pad.flyouts;
    let chosen = if sections.is_empty() {
        let choices: Vec<Choice> = modes.iter().map(row).collect();
        flyout::show(ctx, backdrop, controls, flyouts, rects, &choices, current)
    } else {
        let cells: Vec<flyout::IconChoice> = (sections.iter())
            .map(|&(label, name, icon, _)| (label, name, icon))
            .collect();
        let open = state.pad.section;
        let marked = current.map(|i| group.section_of(i));
        if let Some(i) = flyout::icons(
            ctx, backdrop, controls, flyouts, rects, &cells, open, marked,
        ) {
            state.pad.section = Some(i);
        }
        state.pad.section.and_then(|open| {
            let range = sections[open].3.clone();
            let choices: Vec<Choice> = modes[range.clone()].iter().map(row).collect();
            let tick = current
                .filter(|i| range.contains(i))
                .map(|i| i - range.start);
            flyout::submenu(
                ctx, backdrop, controls, flyouts, rects, open, &choices, tick,
            )
            .map(|i| range.start + i)
        })
    };
    if let Some(i) = chosen {
        globe.tool = Tool::Brush;
        globe.brush.mode = modes[i].2;
    }
}

/// The flyout of the tools of the Vector cell.
fn vector_flyout(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: &Rects,
) {
    let Some(kind) = vector_kind(&state.globe) else {
        return;
    };
    let tools = vector_tools(kind);
    let choices: Vec<Choice> = (tools.iter())
        .map(|t| Choice::new(t.name, t.icon, true))
        .collect();
    let globe = &mut state.globe;
    let current = tools.iter().position(|t| t.tool == globe.tool);
    let backdrop = globe.backdrop();
    let flyouts = &mut state.pad.flyouts;
    if let Some(i) = flyout::show(ctx, backdrop, controls, flyouts, rects, &choices, current) {
        globe.tool = tools[i].tool;
    }
}

/// The flyout of the area paint of the brush.
pub(crate) fn area_flyout<'a>(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: impl Into<flyout::Room<'a>>,
) {
    let Some(paints) = area_paints(&state.globe) else {
        state.pad.flyouts.open = None;
        return;
    };
    let choices: Vec<Choice> = paints
        .iter()
        .map(|&(name, icon, _)| Choice::new(name, icon, true))
        .collect();
    let current = Some(area_index(&state.globe, paints));
    let backdrop = state.globe.backdrop();
    let flyouts = &mut state.pad.flyouts;
    if let Some(i) = flyout::show(ctx, backdrop, controls, flyouts, rects, &choices, current) {
        state.globe.brush.area_paint = paints[i].2;
    }
}

/// The flyout of the modes of the polygon tool.
pub(crate) fn polygon_flyout<'a>(
    ctx: &egui::Context,
    state: &mut AppState,
    controls: &mut Controls,
    rects: impl Into<flyout::Room<'a>>,
) {
    let choices = POLYGON_MODES.map(|(name, icon, _)| Choice::new(name, icon, true));
    let current = POLYGON_MODES
        .iter()
        .position(|m| m.2 == state.globe.line.polygon_mode);
    let backdrop = state.globe.backdrop();
    let mode = &mut state.globe.line.polygon_mode;
    let flyouts = &mut state.pad.flyouts;
    if let Some(i) = flyout::show(ctx, backdrop, controls, flyouts, rects, &choices, current) {
        *mode = POLYGON_MODES[i].2;
    }
}

/// Goes back one step for each press of the back key, which is the back
/// gesture of Android.
pub fn back_key(ctx: &egui::Context, state: &mut AppState) {
    let presses = ctx.input(|i| i.num_presses(egui::Key::BrowserBack));
    for _ in 0..presses {
        back(ctx, state);
    }
}

/// Closes the topmost open part of the layout, as its close, cancel, or
/// back button does: the eyedropper, the edit menu or the keypad of a
/// field, a dialog, a form, a menu, a picker page, a page of a panel, and
/// then the panel. Returns false if nothing is open.
pub fn back(ctx: &egui::Context, state: &mut AppState) -> bool {
    use vale_shell::dock::DockHost;
    if eyedropper::active(ctx) {
        eyedropper::cancel(ctx);
        return true;
    }
    if widgets::edit_menu_rect(ctx).is_some() {
        widgets::close_edit_menu(ctx);
        return true;
    }
    if widgets::keypad_is_open(ctx) {
        widgets::close_keypad(ctx);
        return true;
    }
    if state.font_dialog.take().is_some() || state.browser.dialog.take().is_some() {
        return true;
    }
    if settings_page::back(state) {
        return true;
    }
    if std::mem::take(&mut state.about) {
        return true;
    }
    if state.screen == super::Screen::Browser {
        let form = state.world_form.take().is_some();
        return form || state.browser.menu.take().is_some();
    }
    if state.raster_export_form.take().is_some() {
        if state.globe.exporting() {
            state.actions.push(Action::CancelRasterExport);
        }
        return true;
    }
    if state.export_form.take().is_some() {
        if state.atlas_export.is_some() {
            state.actions.push(Action::CancelExport);
        }
        return true;
    }
    if state.raster_form.take().is_some() {
        return true;
    }
    if let Some(form) = &state.world_form {
        // A world needs a form that the user cannot close.
        if !form.required {
            state.world_form = None;
        }
        return true;
    }
    let pad = &mut state.pad;
    let closed = pad.dock_ui.menu.take().is_some()
        || pad.section.take().is_some()
        || pad.flyouts.open.take().is_some()
        || std::mem::take(&mut pad.selectable)
        || pad.view_list.take().is_some()
        || std::mem::take(&mut pad.view_menu)
        || std::mem::take(&mut pad.add_picking)
        || std::mem::take(&mut pad.add)
        || std::mem::take(&mut pad.collections_menu)
        || std::mem::take(&mut pad.panels_menu)
        || pad.worlds.take().is_some()
        || std::mem::take(&mut pad.menu);
    if closed {
        return true;
    }
    if pad.color_page.open.is_some() {
        color_page::close(state);
        return true;
    }
    if state.region.is_some() && state.workspace == Workspace::Globe {
        super::region::cancel(state);
        return true;
    }
    state.pad.workspace = state.workspace;
    let Some(panel) = state
        .pad
        .sheet_panel()
        .filter(|_| !state.pad.dock().collapsed)
    else {
        return false;
    };
    let mut head = state.head(panel);
    match head.back {
        Some(_) => state.back(&mut head),
        None => state.pad.close(panel),
    }
    true
}
