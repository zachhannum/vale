//! Command-line arguments.

use std::path::PathBuf;

use anyhow::{Context, anyhow, bail};
use clap::Parser;
use vale_sphere::{ProjectionKind, ProjectionSpec};
use vale_store::RasterId;
use vale_terrain::LonLatBounds;

use crate::document::Document;
use crate::globe::Globe;
use crate::globe::WorldView;
use crate::globe::export::{
    Content, DEFAULT_DPI, Exported, RasterExport, RasterFormat, ValueRange, write_heightmap,
};
use crate::globe::flat::{self, FlatView};
use crate::globe::view::{GlobeView, ZOOM_MAX, ZOOM_MIN};
use crate::measure::Measure;
use crate::pipeline::Pipeline;
use crate::projects::{self, Locations};
use crate::session::Session;
use crate::text_size::TextSize;
use crate::ui::export_form::ExportForm;
use crate::ui::pad::Panel;
use crate::ui::world_form::FormMode;
use crate::ui::{Action, AppState, ExportFormat, Layout, Workspace, is_height};

#[derive(Parser, Clone, Debug)]
#[command(
    name = "vale-app",
    version,
    about = "Vale: draw fictional worlds and make maps of them"
)]
pub struct Args {
    /// The workspace that the app opens.
    #[arg(long, value_enum, default_value_t)]
    pub workspace: Workspace,
    /// The view of the world in the globe workspace.
    #[arg(long, value_enum, default_value_t)]
    pub view: WorldView,
    /// The projection of the flat view: equirectangular, or an ID of --projection.
    #[arg(long, value_name = "ID", default_value = "equirectangular")]
    pub flat_projection: String,
    /// Center of the projection of the flat view.
    #[arg(long, value_name = "LON,LAT", allow_hyphen_values = true)]
    pub flat_center: Option<String>,
    /// The arrangement of the controls. The iPad uses `pad`.
    #[arg(long, value_enum, default_value_t = Layout::Desktop)]
    pub layout: Layout,
    /// The theme of the desktop layout. The default is the theme of the
    /// last run.
    #[arg(long, value_enum)]
    pub theme: Option<crate::ui::desk::Theme>,
    /// With the desktop layout on Windows and Linux: open the menus of the
    /// menu button.
    #[arg(long)]
    pub desk_menu: bool,
    /// The platform of the window frame and the menus of the desktop layout.
    #[arg(long, value_enum, default_value_t)]
    pub platform: crate::ui::desk::Platform,
    /// With the desktop layout: drag the tab of this panel, for a screenshot.
    #[arg(long, value_enum, value_name = "PANEL", requires = "drag_to")]
    pub drag_panel: Option<crate::ui::desk::docks::PanelId>,
    /// With --drag-panel: hold the drag over this target.
    #[arg(long, value_enum, value_name = "TARGET")]
    pub drag_to: Option<crate::ui::desk::docking::Aim>,
    /// With --layout pad: open this panel in a pane of the dock.
    /// You can give more than one, and each one gets its own pane.
    #[arg(long, value_enum, value_name = "PANEL")]
    pub panel: Vec<Panel>,
    /// With --layout pad: open these panels as the tabs of one pane.
    /// You can give more than one.
    #[arg(long, value_name = "PANEL,PANEL ...", value_parser = parse_tabs)]
    pub tabs: Vec<Vec<Panel>>,
    /// With --workspace atlas: select the map frame with this number, from
    /// 1, on the open page. A page with fewer frames gets new frames.
    #[arg(long, value_name = "N")]
    pub frame: Option<usize>,
    /// With --workspace atlas: show the page at its resolution.
    #[arg(long)]
    pub pixel_preview: bool,
    /// With --layout pad: the width of the dock, in points.
    #[arg(long, value_name = "POINTS")]
    pub dock_width: Option<f32>,
    /// With --layout pad: collapse the dock off the right edge.
    #[arg(long)]
    pub dock_hidden: bool,
    /// With --layout pad: fold pane N of the dock to its header. The first
    /// pane is 1.
    #[arg(long, value_name = "N")]
    pub fold_pane: Vec<usize>,
    /// Open the list of the brush modes: with --layout pad, the flyout of
    /// the group of the mode.
    #[arg(long)]
    pub brush_modes: bool,
    /// The edge of the canvas that holds the rail of the desktop layout.
    #[arg(long, value_enum, default_value_t)]
    pub rail_edge: crate::ui::desk::rail::Edge,
    /// Choose the brush mode with this name, for example "Hotspot track".
    #[arg(long, value_name = "NAME")]
    pub brush_mode: Option<String>,
    /// Choose this tool. A vector tool selects the first visible layer of
    /// its kind, and the brush selects the first raster layer. The Atlas
    /// workspace has the tools pan, select, and measure.
    #[arg(long, value_enum, value_name = "TOOL")]
    pub tool: Option<ToolName>,
    /// With --layout pad on a compact screen: the place of the sheet of
    /// the open panel.
    #[arg(long, value_enum, value_name = "DETENT")]
    pub sheet_detent: Option<SheetDetent>,
    /// Choose the Measure tool, with a path through these places. A last
    /// place that is the first place closes the path.
    #[arg(long, value_name = "LON,LAT LON,LAT ...", allow_hyphen_values = true)]
    pub measure: Option<String>,
    /// Open the attribute table of the vector layer with this name.
    #[arg(long, value_name = "LAYER")]
    pub table: Option<String>,
    /// With --table: select the first feature of the layer.
    #[arg(long, requires = "table")]
    pub select_feature: bool,
    /// Open the menu of the worlds. In the desktop layout, it is the world
    /// menu of the title bar.
    #[arg(long)]
    pub worlds_menu: bool,
    /// With --layout pad: open the Panels menu.
    #[arg(long)]
    pub panels_menu: bool,
    /// Open the View popover: of the readout with --layout pad, and of the
    /// view control in the desktop layout.
    #[arg(long)]
    pub view_menu: bool,
    /// With --layout pad and --panel layers: open the collection popover.
    #[arg(long)]
    pub collections_menu: bool,
    /// With --layout pad and --panel layers: open the menu of the new
    /// layers.
    #[arg(long)]
    pub add_menu: bool,
    /// Open the form of a new raster layer.
    #[arg(long)]
    pub raster_form: bool,
    /// With --workspace atlas: open the export form.
    #[arg(long)]
    pub export_form: bool,
    /// With --export-form: the format of the form.
    #[arg(long, value_enum, value_name = "FORMAT", requires = "export_form")]
    pub export_format: Option<ExportFormat>,
    /// With --export-form: the pages of the range of the form, for example
    /// 1-4,7. An atlas with fewer pages gets new pages.
    #[arg(long, value_name = "PAGES", requires = "export_form")]
    pub export_range: Option<String>,
    /// With --layout pad and --panel layers: open the page of the color stops
    /// of the selected raster layer. With --frame, open the page in the
    /// Layers tab of the frame.
    #[arg(long)]
    pub stops_page: bool,
    /// Open the About card.
    #[arg(long)]
    pub about: bool,
    /// Open the editor of a new ramp. With --layout pad and --panel layers,
    /// it opens on the page of the color ramps of the selected raster layer,
    /// and the project needs a raster layer.
    #[arg(long)]
    pub ramp_editor: bool,
    /// With --layout pad and --panel layers: open the page of the hillshade
    /// of the selected height layer, and turn the hillshade on.
    #[arg(long)]
    pub hillshade_page: bool,
    /// With --layout pad and --panel layers: open the page of the elevation
    /// range of the selected height layer.
    #[arg(long)]
    pub range_page: bool,
    /// Open the export form of the selected raster layer, or of the first
    /// height layer.
    #[arg(long)]
    pub layer_export_form: bool,
    /// With --layer-export-form: the region of the form.
    #[arg(
        long,
        value_enum,
        value_name = "REGION",
        requires = "layer_export_form"
    )]
    pub layer_export_region: Option<LayerExportRegion>,
    /// With --layer-export-form: the format of the form.
    #[arg(
        long,
        value_enum,
        value_name = "FORMAT",
        requires = "layer_export_form"
    )]
    pub layer_export_format: Option<LayerExportFormat>,
    /// With --layer-export-form: the image of the form.
    #[arg(
        long,
        value_enum,
        value_name = "CONTENT",
        requires = "layer_export_form"
    )]
    pub layer_export_content: Option<ExportContent>,
    /// With --layer-export-form: the projection of the form, for example
    /// `equal-earth`.
    #[arg(
        long,
        value_name = "PROJECTION",
        requires = "layer_export_form",
        value_parser = projection_kind
    )]
    pub layer_export_projection: Option<ProjectionKind>,
    /// With --layer-export-form: the values of the form: `layer`, `data`,
    /// or `MIN,MAX`.
    #[arg(
        long,
        value_name = "VALUES",
        allow_hyphen_values = true,
        requires = "layer_export_form"
    )]
    pub layer_export_values: Option<String>,
    /// With --layer-export-form: the custom region of the form, in degrees:
    /// `W,E,S,N`.
    #[arg(
        long,
        value_name = "W,E,S,N",
        allow_hyphen_values = true,
        requires = "layer_export_form"
    )]
    pub layer_export_bounds: Option<String>,
    /// Open the form of a new world or of the world of the project.
    #[arg(long, value_enum, value_name = "FORM")]
    pub world_form: Option<FormMode>,
    /// Open the Settings page. With --platform win, it has the choice of the
    /// graphics backend.
    #[arg(long)]
    pub settings: bool,
    /// Turn on a feature that is not complete, for this run. You can give the
    /// flag more than once.
    #[arg(long, value_enum, value_name = "FEATURE")]
    pub feature: Vec<crate::settings::Feature>,
    /// GeoJSON files to open in place of the sample world.
    #[arg(value_name = "FILES")]
    pub files: Vec<PathBuf>,
    /// The project file. The world and the layers come from this file, and
    /// the window saves each change to it. If no file is there, the app
    /// makes it from the sample world or from FILES.
    #[arg(long, value_name = "GPKG")]
    pub project: Option<PathBuf>,
    /// The folder of the project files of the start screen and of the File
    /// menu. Without it, the folder is that of --project, or the data
    /// folder of the system.
    #[arg(long, value_name = "DIR")]
    pub projects_dir: Option<PathBuf>,
    /// A second folder of project files, which the app shows as the iCloud
    /// Drive folder.
    #[arg(long, value_name = "DIR")]
    pub cloud_dir: Option<PathBuf>,
    /// Show the start screen. The window shows it without this flag if
    /// there is no --project and no FILES.
    #[arg(long)]
    pub start_screen: bool,
    /// With --layout desktop and the start screen: open the menu of the
    /// world with this name.
    #[arg(long, value_name = "NAME")]
    pub world_menu: Option<String>,
    /// equirectangular, equal-earth, mercator, lambert-azimuthal, orthographic, or stereographic.
    #[arg(long, value_name = "ID", default_value = "equal-earth")]
    pub projection: String,
    /// Center of the projection.
    #[arg(long, value_name = "LON,LAT", allow_hyphen_values = true)]
    pub center: Option<String>,
    /// Radius of the world in kilometers.
    #[arg(long, value_name = "KM", default_value_t = 6371.0)]
    pub radius_km: f64,
    /// Put this place at the middle of the view.
    #[arg(long, value_name = "LON,LAT", allow_hyphen_values = true)]
    pub look_at: Option<String>,
    /// Zoom factor on the fitted view.
    #[arg(long, value_name = "F", default_value_t = 1.0)]
    pub zoom: f64,
    /// Size of the window or of the image, in points.
    #[arg(long, value_name = "WxH", default_value = "1280x800")]
    pub size: String,
    /// The safe area of headless output: the bands at the top, the right,
    /// the bottom, and the left, in points. An iPhone 16 in portrait has
    /// `59,0,34,0`.
    #[arg(long, value_name = "T,R,B,L", value_delimiter = ',')]
    pub safe_area: Option<Vec<f32>>,
    /// The text size setting of the system, as in Larger Text on iOS.
    #[arg(long, value_enum, default_value_t = TextSize::Large)]
    pub text_size: TextSize,
    /// The region that the system reserves around a camera, in headless
    /// output: the left edge, the top edge, the width, and the height, in
    /// points. The outer screen of iPhone Duo in portrait has about
    /// `409,9,30,30`.
    #[arg(long, value_name = "X,Y,W,H", value_delimiter = ',')]
    pub camera_region: Option<Vec<f32>>,
    /// The folding region of a partially folded device, in headless
    /// output: the left edge, the top edge, the width, and the height, in
    /// points. The inner screen of iPhone Duo in landscape has about
    /// `461,0,28,669`.
    #[arg(long, value_name = "X,Y,W,H", value_delimiter = ',')]
    pub fold_region: Option<Vec<f32>>,
    /// Pixels per point of headless output.
    #[arg(long, value_name = "F", default_value_t = 1.0)]
    pub pixel_ratio: f64,
    /// Hide the layer with this name.
    #[arg(long, value_name = "LAYER")]
    pub hide: Vec<String>,
    /// Turn the labels off.
    #[arg(long)]
    pub no_labels: bool,
    /// Turn the graticule off.
    #[arg(long)]
    pub no_graticule: bool,
    /// Headless: write a PNG and exit.
    #[arg(long, value_name = "PNG")]
    pub screenshot: Option<PathBuf>,
    /// With --screenshot: the map without the UI.
    #[arg(long)]
    pub map_only: bool,
    /// Headless: export the map to .png or .pdf and exit.
    #[arg(long, value_name = "FILE")]
    pub export: Option<PathBuf>,
    /// Headless: export all atlas pages to one PDF file and exit.
    #[arg(long, value_name = "FILE", requires = "project")]
    pub export_atlas: Option<PathBuf>,
    /// Headless: export one atlas page. N is its one-based place in the atlas.
    #[arg(
        long,
        num_args = 2,
        value_names = ["N", "FILE"],
        requires = "project",
        conflicts_with = "export_atlas"
    )]
    pub export_page: Vec<String>,
    /// Headless: print the color of the map pixel at this place.
    #[arg(long, value_name = "LON,LAT", allow_hyphen_values = true)]
    pub probe: Vec<String>,
    /// Print the world, the layers, and the label counts.
    #[arg(long)]
    pub report: bool,
    /// Texels on one edge of a cube face of a raster layer that the app
    /// makes with no choice of the user. The window uses 8192 and headless
    /// output uses 1024, or less if the GPU has a lower limit.
    #[arg(long, value_name = "N")]
    pub face_size: Option<u32>,
    /// Import this equirectangular PNG or TIFF heightmap into a height
    /// layer. A world with no height layer gets one.
    #[arg(long, value_name = "FILE")]
    pub import_heightmap: Option<PathBuf>,
    /// Headless: leave the fit of `--import-heightmap` open, with its first
    /// guess.
    #[arg(long, requires = "import_heightmap")]
    pub fit: bool,
    /// Headless: show the form of a new height layer with the image of
    /// `--import-heightmap`, before the fit.
    #[arg(long, requires = "import_heightmap", conflicts_with = "fit")]
    pub fit_form: bool,
    /// Headless: with `--fit`, put the black point, sea level, and the
    /// white point at these greys, in percent.
    #[arg(long, value_name = "BLACK,SEA,WHITE", requires = "fit")]
    pub fit_points: Option<String>,
    /// Add the blocks of color of this legend image to the color ramps,
    /// and give the selected raster layer one band for each block.
    #[arg(long, value_name = "FILE")]
    pub import_ramp: Option<PathBuf>,
    /// Headless: export the first height layer of the project and exit. The
    /// extension picks the format: `.tif` or `.tiff` for a GeoTIFF, `.png`
    /// for a grayscale PNG, and `.r16` or `.raw` for raw 16-bit levels.
    #[arg(long, value_name = "FILE", requires = "project")]
    pub export_heightmap: Option<PathBuf>,
    /// The bits of a sample of `--export-heightmap`: 8 for a PNG, 16, or 32
    /// for a GeoTIFF of values. The default is 16.
    #[arg(
        long,
        value_name = "BITS",
        requires = "export_heightmap",
        value_parser = ["8", "16", "32"]
    )]
    pub export_bits: Option<String>,
    /// The width and the height of the image of `--export-heightmap`, for
    /// example `4000x2000`. The default is the size at which one pixel at
    /// the equator is one texel.
    #[arg(long, value_name = "WxH", requires = "export_heightmap")]
    pub export_size: Option<String>,
    /// The values of the lowest and the highest level of the image of
    /// `--export-heightmap`: `MIN,MAX`, for example `-10,8000`, `layer` for
    /// the range of the layer, or `data` for the range of the texels in the
    /// bounds. The default is `layer`.
    #[arg(
        long,
        value_name = "MIN,MAX|layer|data",
        requires = "export_heightmap",
        allow_hyphen_values = true
    )]
    pub export_values: Option<String>,
    /// The region of the image of `--export-heightmap`, in degrees: west,
    /// east, south, and north, for example `-20,40,-10,30`. An east below
    /// the west is across longitude 180. The default is the whole globe.
    #[arg(
        long,
        value_name = "W,E,S,N",
        requires = "export_heightmap",
        allow_hyphen_values = true
    )]
    pub export_bounds: Option<String>,
    /// The image of `--export-heightmap`: the levels, or the colors as a
    /// map frame draws them. Colors need a GPU and a .tif or .png file.
    #[arg(
        long,
        value_enum,
        value_name = "CONTENT",
        requires = "export_heightmap",
        default_value = "levels"
    )]
    pub export_content: ExportContent,
    /// The projection of the image of `--export-heightmap`, for example
    /// `equal-earth` or `lambert-azimuthal`. The default is
    /// `equirectangular`.
    #[arg(
        long,
        value_name = "PROJECTION",
        requires = "export_heightmap",
        value_parser = projection_kind
    )]
    pub export_projection: Option<ProjectionKind>,
    /// The center of `--export-projection`, in degrees. The default is
    /// `0,0`.
    #[arg(
        long,
        value_name = "LON,LAT",
        requires = "export_heightmap",
        allow_hyphen_values = true
    )]
    pub export_center: Option<String>,
    /// The standard parallels of a conic `--export-projection`, in degrees.
    #[arg(
        long,
        value_name = "LAT,LAT",
        requires = "export_projection",
        allow_hyphen_values = true
    )]
    pub export_parallels: Option<String>,
    /// The azimuth of an oblique `--export-projection`, in degrees.
    #[arg(
        long,
        value_name = "DEGREES",
        requires = "export_projection",
        allow_hyphen_values = true
    )]
    pub export_azimuth: Option<f64>,
    /// The dots per inch of `--export-content colors`, which set the width
    /// of the lines. The default is 144.
    #[arg(long, value_name = "DPI", requires = "export_heightmap")]
    pub export_resolution: Option<u32>,
    /// Headless: paint a fixed stroke on the globe, print the stroke delay,
    /// and exit.
    #[arg(long)]
    pub stroke_test: bool,
    /// Headless: draw a fixed Ocean ridge stroke at the face size of the
    /// window, apply it, print the time from pen up to the end, and exit.
    #[arg(long)]
    pub ridge_test: bool,
    /// Headless: zoom the globe in and out, print the frame times, and
    /// exit.
    #[arg(long)]
    pub zoom_test: bool,
    /// Open the window, draw N frames, and exit with code 0.
    #[arg(long, value_name = "N")]
    pub smoke_frames: Option<u32>,
}

/// Reads `lon,lat`.
pub fn parse_pair(s: &str) -> anyhow::Result<[f64; 2]> {
    let (a, b) = s
        .split_once(',')
        .ok_or_else(|| anyhow!("expected LON,LAT, got `{s}`"))?;
    let num = |t: &str| -> anyhow::Result<f64> {
        let v: f64 = t
            .trim()
            .parse()
            .with_context(|| format!("`{t}` is not a number in `{s}`"))?;
        if !v.is_finite() {
            bail!("`{t}` is not finite in `{s}`");
        }
        Ok(v)
    };
    Ok([num(a)?, num(b)?])
}

/// Reads the path of `--measure`: places as `lon,lat`, with spaces between
/// them. A last place that is the first place closes the path.
pub fn parse_measure(s: &str) -> anyhow::Result<Measure> {
    let mut places = s
        .split_whitespace()
        .map(parse_pair)
        .collect::<anyhow::Result<Vec<_>>>()
        .context("--measure")?;
    let closed = places.len() >= 2 && places.first() == places.last();
    if closed {
        places.pop();
    }
    if places.len() < 2 {
        bail!("--measure needs two or more places as LON,LAT LON,LAT, got `{s}`");
    }
    if closed && places.len() < 3 {
        bail!("--measure needs three or more places before the first place again, got `{s}`");
    }
    let mut path = Measure::default();
    for place in places {
        path.add(place, false);
    }
    if closed {
        path.close();
    }
    Ok(path)
}

/// A tool of `--tool`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum ToolName {
    Pan,
    Brush,
    Line,
    Polygon,
    Point,
    Select,
    Measure,
}

/// A place of the sheet of `--sheet-detent`.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum SheetDetent {
    /// The title row and the footer.
    Title,
    /// About half the height of the screen.
    Half,
    /// Below the top row.
    Full,
}

/// Applies `--tool` to the open workspace, and `--sheet-detent` to the
/// sheet. The sheet clamps a large offset to its place.
pub fn apply_tool(args: &Args, state: &mut AppState) -> anyhow::Result<()> {
    use crate::globe::Tool;
    use crate::ui::LayerRef;
    use crate::ui::atlas::AtlasTool;
    use vale_store::GeometryKind;
    if let Some(detent) = args.sheet_detent {
        state.pad.sheet.offset = match detent {
            SheetDetent::Title => 1.0e4,
            SheetDetent::Half => 0.0,
            SheetDetent::Full => -1.0e4,
        };
    }
    let Some(tool) = args.tool else {
        return Ok(());
    };
    if state.workspace == Workspace::Atlas {
        state.atlas.tool = match tool {
            ToolName::Pan => AtlasTool::Pan,
            ToolName::Select => AtlasTool::Select,
            ToolName::Measure => AtlasTool::Measure,
            _ => bail!("--tool {tool:?} is not a tool of the Atlas workspace"),
        };
        return Ok(());
    }
    let layers = state.doc.project.layers();
    let vector = |kind: GeometryKind| {
        let layer = layers
            .iter()
            .find(|l| l.visible && l.geometry() == Some(kind))
            .map(|l| LayerRef::Vector(l.id));
        layer.ok_or_else(|| anyhow!("--tool {tool:?}: the world has no visible {kind:?} layer"))
    };
    let (layer, tool) = match tool {
        ToolName::Pan => (None, Tool::Pan),
        ToolName::Select => (None, Tool::Select),
        ToolName::Measure => (None, Tool::Measure),
        ToolName::Line => (Some(vector(GeometryKind::Line)?), Tool::Line),
        ToolName::Polygon => (Some(vector(GeometryKind::Polygon)?), Tool::Polygon),
        ToolName::Point => (Some(vector(GeometryKind::Point)?), Tool::Point),
        ToolName::Brush => {
            let raster = layers.iter().find_map(|l| l.raster().map(LayerRef::Raster));
            let raster =
                raster.ok_or_else(|| anyhow!("--tool brush: the world has no raster layer"))?;
            (Some(raster), Tool::Brush)
        }
    };
    if layer.is_some() {
        state.select(layer);
    }
    state.globe.tool = tool;
    Ok(())
}

/// Applies `--brush-mode`.
pub fn apply_brush_mode(args: &Args, state: &mut AppState) -> anyhow::Result<()> {
    use crate::ui::pad::{SCULPT_MODES, TERRAIN_MODES};
    let Some(name) = &args.brush_mode else {
        return Ok(());
    };
    let mut modes = SCULPT_MODES.iter().chain(&TERRAIN_MODES);
    let (.., mode) = modes
        .find(|(n, ..)| n.eq_ignore_ascii_case(name))
        .ok_or_else(|| anyhow!("--brush-mode: no mode has the name {name}"))?;
    state.globe.brush.mode = *mode;
    Ok(())
}

/// Applies `--pixel-preview` and `--frame`, which selects the frame with this number on the open
/// page.
pub fn apply_frame(args: &Args, state: &mut AppState) -> anyhow::Result<()> {
    use crate::ui::atlas::{self, AtlasSelection};
    state.atlas.pixel_preview |= args.pixel_preview;
    let Some(n) = args.frame else {
        return Ok(());
    };
    if n == 0 {
        bail!("the first map frame is --frame 1");
    }
    while atlas::open_page(state).frames.len() < n {
        if atlas::add_frame(state).is_none() {
            bail!("no map frame {n}: {}", state.status);
        }
    }
    let frame = atlas::open_page(state).frames[n - 1].id;
    state.atlas.selection = AtlasSelection::Frame(frame);
    Ok(())
}

/// Opens the export form of `--export-form`, with the format of
/// `--export-format` and the range of `--export-range`.
pub fn apply_export_form(args: &Args, state: &mut AppState) -> anyhow::Result<()> {
    if !args.export_form {
        return Ok(());
    }
    let range = args.export_range()?;
    if let Some(last) = range.iter().flatten().map(|&(_, last)| last).max() {
        let (open, selection) = (state.atlas.page, state.atlas.selection);
        while state.doc.project.atlas.pages.len() < last {
            crate::ui::atlas::add_page(state);
        }
        (state.atlas.page, state.atlas.selection) = (open, selection);
    }
    let mut form = ExportForm::new(state);
    if let Some(format) = args.export_format {
        form.format = format;
    }
    if let Some(text) = &args.export_range {
        form.set_range(text);
        form.normalize_range();
    }
    state.export_form = Some(form);
    Ok(())
}

/// Applies `--measure` to the open workspace.
pub fn apply_measure(args: &Args, state: &mut AppState) -> anyhow::Result<()> {
    if let Some(spec) = &args.measure {
        state.start_measure(parse_measure(spec)?);
    }
    Ok(())
}

impl Args {
    /// The runs of page numbers of `--export-range`, each with its first
    /// and last page number.
    pub fn export_range(&self) -> anyhow::Result<Option<Vec<(usize, usize)>>> {
        let Some(text) = &self.export_range else {
            return Ok(None);
        };
        let runs: Option<Vec<(usize, usize)>> = crate::ui::export_form::range_runs(text).collect();
        match runs {
            Some(runs) if !runs.is_empty() => Ok(Some(runs)),
            _ => bail!("`{text}` is not a range of pages, for example 1-4,7"),
        }
    }

    /// The one-based page number and output path of `--export-page`.
    pub fn page_export(&self) -> anyhow::Result<Option<(usize, PathBuf)>> {
        if self.export_page.is_empty() {
            return Ok(None);
        }
        if self.export_page.len() != 2 {
            bail!("--export-page needs a page number and a file");
        }
        let number = self.export_page[0]
            .parse::<usize>()
            .with_context(|| format!("`{}` is not a page number", self.export_page[0]))?;
        if number == 0 {
            bail!("the page number must be above zero");
        }
        Ok(Some((number, PathBuf::from(&self.export_page[1]))))
    }

    /// The projects folder: `--projects-dir`, or the folder of `--project`.
    /// With a start screen, it is else the folder of the system.
    pub fn projects_folder(&self, window: bool) -> Option<PathBuf> {
        let beside = self.project.as_ref().map(|path| match path.parent() {
            Some(dir) if !dir.as_os_str().is_empty() => dir.to_path_buf(),
            _ => ".".into(),
        });
        let dir = self.projects_dir.clone().or(beside);
        match dir {
            None if self.starts_on_projects(window) => projects::default_dir(),
            dir => dir,
        }
    }

    /// The folders of the projects. With no flag, a start screen has the
    /// folders of the system.
    pub fn locations(&self, window: bool) -> Locations {
        let flags = self.projects_dir.is_some() || self.project.is_some();
        let mut locations = match self.projects_folder(window) {
            Some(dir) if flags => Locations::single(dir),
            Some(_) => projects::default_locations(),
            None => Locations::default(),
        };
        if self.cloud_dir.is_some() {
            locations.set_cloud(self.cloud_dir.clone());
        }
        locations
    }

    /// True if the app opens on the start screen. `window`: the run has a
    /// window.
    pub fn starts_on_projects(&self, window: bool) -> bool {
        self.start_screen || (window && self.project.is_none() && self.files.is_empty())
    }

    pub fn document(&self) -> anyhow::Result<Document> {
        let mut doc = if self.files.is_empty() {
            Document::sample()
        } else {
            let mut doc = Document::empty();
            for f in &self.files {
                doc.open_geojson(f)
                    .map_err(|e| anyhow!("{}: {e}", f.display()))?;
            }
            doc
        };
        doc.set_radius_km(self.radius_km);

        let spec = projection_spec(&self.projection, self.center.as_deref())?;
        doc.set_projection(doc.first_map(), spec);

        for name in &self.hide {
            let id = doc
                .project
                .layers()
                .iter()
                .find(|l| &l.name == name)
                .map(|l| l.id);
            match id {
                Some(id) => _ = doc.set_visible(id, false),
                None => {
                    let names: Vec<&str> = doc
                        .project
                        .layers()
                        .iter()
                        .map(|l| l.name.as_str())
                        .collect();
                    bail!(
                        "unknown layer `{name}`; the layers are {}",
                        names.join(", ")
                    );
                }
            }
        }
        if self.no_labels {
            doc.frame.labels = false;
        }
        if self.no_graticule {
            doc.frame.graticule = false;
        }
        Ok(doc)
    }

    /// The insets of `--safe-area`.
    pub fn safe_area(&self) -> anyhow::Result<Option<eframe::egui::SafeAreaInsets>> {
        let Some(bands) = &self.safe_area else {
            return Ok(None);
        };
        if bands.iter().any(|b| !(b.is_finite() && *b >= 0.0)) {
            bail!("each band of the safe area must be 0 or more, got {bands:?}");
        }
        let &[top, right, bottom, left] = bands.as_slice() else {
            bail!("expected four bands of the safe area, got {bands:?}");
        };
        let insets = eframe::egui::epaint::MarginF32 {
            left,
            right,
            top,
            bottom,
        };
        Ok(Some(eframe::egui::SafeAreaInsets(insets)))
    }

    /// The region of `--camera-region`.
    pub fn camera_region(&self) -> anyhow::Result<Option<eframe::egui::Rect>> {
        region(self.camera_region.as_deref(), "camera region")
    }

    /// The region of `--fold-region`.
    pub fn fold_region(&self) -> anyhow::Result<Option<eframe::egui::Rect>> {
        region(self.fold_region.as_deref(), "folding region")
    }

    pub fn size(&self) -> anyhow::Result<(f64, f64)> {
        let (w, h) = self
            .size
            .split_once(['x', 'X'])
            .ok_or_else(|| anyhow!("expected WxH, got `{}`", self.size))?;
        let w: f64 = w
            .trim()
            .parse()
            .with_context(|| format!("bad width in `{}`", self.size))?;
        let h: f64 = h
            .trim()
            .parse()
            .with_context(|| format!("bad height in `{}`", self.size))?;
        if !(w >= 1.0 && h >= 1.0 && w.is_finite() && h.is_finite()) {
            bail!("the size must be at least 1x1, got `{}`", self.size);
        }
        Ok((w, h))
    }
}

/// The projection with this ID and this center.
fn projection_spec(id: &str, center: Option<&str>) -> anyhow::Result<ProjectionSpec> {
    let kind = ProjectionKind::from_id(id).ok_or_else(|| {
        let ids: Vec<&str> = ProjectionKind::ALL.iter().map(|k| k.id()).collect();
        anyhow!("unknown projection `{id}`; use one of {}", ids.join(", "))
    })?;
    let [lon0, lat0] = match center {
        Some(c) => parse_pair(c)?,
        None => [0.0, 0.0],
    };
    Ok(ProjectionSpec::new(kind, lon0, lat0))
}

impl Args {
    /// The projection of the flat view, from `--flat-projection` and
    /// `--flat-center`.
    pub fn flat_projection_spec(&self) -> anyhow::Result<ProjectionSpec> {
        projection_spec(&self.flat_projection, self.flat_center.as_deref())
    }
}

/// The limits of `--face-size`.
const FACE_SIZES: std::ops::RangeInclusive<u32> = 16..=16384;

/// Applies `--face-size`, `--view`, `--look-at`, and `--zoom` to the globe.
/// `face_size` is the face size without the flag. The globe must hold no
/// raster layer.
pub fn apply_globe(args: &Args, globe: &mut Globe, face_size: usize) -> anyhow::Result<()> {
    let face_size = match args.face_size {
        Some(n) if FACE_SIZES.contains(&n) => n as usize,
        Some(n) => bail!(
            "the face size must be from {} to {}, got {n}",
            FACE_SIZES.start(),
            FACE_SIZES.end()
        ),
        None => face_size,
    };
    if face_size != globe.new_face_size() {
        globe.set_face_size(face_size);
    }
    globe.world_view = args.view;
    globe.flat = FlatView::new(args.flat_projection_spec()?);
    globe.flat.zoom = args.zoom.clamp(flat::ZOOM_MIN, flat::ZOOM_MAX);
    if let Some(spec) = &args.look_at {
        let [lon, lat] = parse_pair(spec)?;
        globe.flat.look_at(lon, lat);
    }
    apply_globe_view(args, &mut globe.view)
}

/// Applies `--import-heightmap`, `--import-ramp`, and the flags that open
/// a page of a raster layer. `wait`: the imports end before the call
/// returns, and a failure is an error. Without `wait`, the host starts the
/// imports at its first frame.
pub fn apply_import(args: &Args, state: &mut AppState, wait: bool) -> anyhow::Result<()> {
    apply_heightmap(args, state, wait)?;
    apply_ramp(args, state, wait)?;
    if args.stops_page
        && let Some(id) = state.selected_raster()
    {
        let layer = state.doc.project.raster_layer(id).map(|l| l.id);
        if let (Some(frame), Some(layer)) = (state.atlas.frame(), layer) {
            state.atlas.layer = Some((frame, layer));
            state.atlas.layer_page = Some(crate::ui::pad::Page::Stops);
        } else {
            state.pad.layer = Some(crate::ui::LayerRef::Raster(id));
            state.pad.page = Some(crate::ui::pad::Page::Stops);
        }
    }
    state.about = args.about;
    if args.ramp_editor {
        let id = state.selected_raster();
        if args.layout == Layout::Pad && id.is_none() {
            bail!("--ramp-editor with --layout pad needs a raster layer");
        }
        state.run_action(Action::NewRamp(id, crate::ui::RampSource::Blank));
        if let Some(id) = id {
            state.pad.layer = Some(crate::ui::LayerRef::Raster(id));
            state.pad.page = Some(crate::ui::pad::Page::RampEditor);
        }
    }
    if args.hillshade_page
        && let Some(id) = state.selected_raster()
    {
        state.set_raster_hillshade(id, true);
        state.pad.layer = Some(crate::ui::LayerRef::Raster(id));
        state.pad.page = Some(crate::ui::pad::Page::Hillshade);
    }
    if args.range_page
        && let Some(id) = state.selected_raster()
    {
        state.pad.layer = Some(crate::ui::LayerRef::Raster(id));
        state.pad.page = Some(crate::ui::pad::Page::Range);
    }
    apply_layer_export_form(args, state)?;
    if let Some(name) = &args.table {
        let layers = state.doc.project.layers();
        let id = layers
            .iter()
            .find(|l| &l.name == name && l.geometry().is_some())
            .map(|l| l.id)
            .ok_or_else(|| anyhow!("--table: no vector layer is named {name}"))?;
        if args.select_feature
            && let Some(f) = state.doc.project.layer(id).and_then(|l| l.features.first())
        {
            let uuid = f.uuid();
            state.feature_selection = vec![crate::globe::select::FeatureRef { layer: id, uuid }];
        }
        state.open_table(id);
    }
    Ok(())
}

fn apply_ramp(args: &Args, state: &mut AppState, wait: bool) -> anyhow::Result<()> {
    let Some(path) = &args.import_ramp else {
        return Ok(());
    };
    let id = state
        .selected_raster()
        .ok_or_else(|| anyhow!("--import-ramp needs a raster layer"))?;
    state.run_action(Action::ImportRamp(Some(id), path.clone()));
    // The panel of the layer shows the result.
    state.pad.layer = Some(crate::ui::LayerRef::Raster(id));
    match &state.ramp_note {
        Some(note) if note.warning => {
            if wait {
                bail!("{}", note.text);
            }
        }
        _ => {
            let last = state.ramps.list().len().saturating_sub(1);
            let colors = state.ramps.list().get(last).map(|r| r.colors.clone());
            let made = colors.as_ref().map_or(0, Vec::len);
            let how = crate::ui::RampApply::Make(made);
            let part = state
                .globe
                .bands_mut(id)
                .zip(colors)
                .map_or(vale_terrain::Part::All, |(b, c)| b.part(&c));
            if let Err(text) = state.apply_ramp(id, last, how, part, None) {
                bail!("{text}");
            }
        }
    }
    Ok(())
}

fn apply_heightmap(args: &Args, state: &mut AppState, wait: bool) -> anyhow::Result<()> {
    let Some(path) = &args.import_heightmap else {
        return Ok(());
    };
    if !wait {
        state.actions.push(Action::ImportHeightmap(path.clone()));
        return Ok(());
    }
    if args.fit_form {
        state.import_new_height = true;
        state.run_action(Action::ImportHeightmap(path.clone()));
        return Ok(());
    }
    if args.fit {
        state.run_action(Action::ImportHeightmap(path.clone()));
        if state.height_fit.is_none() {
            bail!(
                "the import of {} opened no fit: {}",
                path.display(),
                state.status
            );
        }
        if let Some(points) = &args.fit_points {
            let grey = |text: &str| {
                let percent: f64 = text.trim().parse().ok()?;
                Some((percent.clamp(0.0, 100.0) / 100.0 * 65535.0).round() as u16)
            };
            let greys: Vec<Option<u16>> = points.split(',').map(grey).collect();
            let [Some(black), Some(sea), Some(white)] = greys[..] else {
                bail!("--fit-points takes three percents: BLACK,SEA,WHITE");
            };
            state.set_fit_white(u16::MAX);
            state.set_fit_black(0);
            state.set_fit_sea(sea);
            state.set_fit_black(black);
            state.set_fit_white(white);
        }
        return Ok(());
    }
    state.import_note = None;
    state.select_height();
    // The layer of the import has its whole heightmap.
    state.pump_layers(true);
    state.globe.start_import(path.clone());
    state.globe.wait_import();
    match state.globe.take_import_result() {
        Some(Err(text)) => bail!("{text}"),
        Some(result) => state.note_import(result),
        None => bail!("the import of {} did not end", path.display()),
    }
    Ok(())
}

/// The image of `--export-content` and of `--layer-export-content`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum ExportContent {
    Levels,
    Colors,
}

impl From<ExportContent> for Content {
    fn from(content: ExportContent) -> Content {
        match content {
            ExportContent::Levels => Content::Levels,
            ExportContent::Colors => Content::Colors,
        }
    }
}

/// The projection of an id of `ProjectionKind::id`.
fn projection_kind(id: &str) -> Result<ProjectionKind, String> {
    ProjectionKind::from_id(id).ok_or_else(|| {
        let ids: Vec<&str> = ProjectionKind::ALL.iter().map(|k| k.id()).collect();
        format!("use one of {}", ids.join(", "))
    })
}

/// The region of `--layer-export-region`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum LayerExportRegion {
    World,
    View,
    Custom,
}

/// The format of `--layer-export-format`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum LayerExportFormat {
    Geotiff16,
    Geotiff32,
    Png16,
    Png8,
    R16,
}

/// Opens the export form of `--layer-export-form` for the selected raster
/// layer or the first height layer, with the region, the format, and the values of the flags.
fn apply_layer_export_form(args: &Args, state: &mut AppState) -> anyhow::Result<()> {
    use crate::ui::raster_export_form::RegionMode;
    if !args.layer_export_form {
        return Ok(());
    }
    let height = |state: &AppState| {
        let mut rasters = state.doc.project.rasters().iter();
        rasters.find(|raster| is_height(raster)).map(|r| r.id)
    };
    let Some(id) = state.selected_raster().or_else(|| height(state)) else {
        return Ok(());
    };
    // The panel of the layer selects it, and that loads the full layer.
    if state.selected_raster().is_some() {
        state.pad.layer = Some(crate::ui::LayerRef::Raster(id));
    }
    state.open_raster_export(id);
    let Some(form) = &mut state.raster_export_form else {
        return Ok(());
    };
    if let Some(region) = args.layer_export_region {
        form.set_region(match region {
            LayerExportRegion::World => RegionMode::World,
            LayerExportRegion::View => RegionMode::View,
            LayerExportRegion::Custom => RegionMode::Custom,
        });
    }
    if let Some(text) = &args.layer_export_bounds {
        form.set_region(RegionMode::Custom);
        let sides: Vec<&str> = text.split(',').map(str::trim).collect();
        if sides.len() != 4 {
            bail!("the bounds {text} are not W,E,S,N");
        }
        for (index, side) in sides.into_iter().enumerate() {
            form.set_side(index, side);
        }
    }
    if let Some(format) = args.layer_export_format {
        form.set_format(match format {
            LayerExportFormat::Geotiff16 => RasterFormat::GeoTiff16,
            LayerExportFormat::Geotiff32 => RasterFormat::GeoTiff32,
            LayerExportFormat::Png16 => RasterFormat::Png16,
            LayerExportFormat::Png8 => RasterFormat::Png8,
            LayerExportFormat::R16 => RasterFormat::Raw16,
        });
    }
    if let Some(content) = args.layer_export_content {
        form.set_content(content.into());
    }
    if let Some(kind) = args.layer_export_projection {
        form.set_projection_kind(kind);
    }
    match args.layer_export_values.as_deref().map(str::trim) {
        None | Some("layer") => {}
        Some("data") => form.set_range_mode(1),
        Some(text) => {
            let [min, max] = parse_pair(text)?;
            form.set_lowest(&min.to_string());
            form.set_highest(&max.to_string());
            form.set_range_mode(2);
        }
    }
    Ok(())
}

/// The layer and the options of `--export-heightmap` with
/// `--export-content colors`, which needs a GPU.
pub fn color_export(
    args: &Args,
    doc: &Document,
) -> anyhow::Result<Option<(RasterId, RasterExport)>> {
    if args.export_heightmap.is_none() || args.export_content != ExportContent::Colors {
        return Ok(None);
    }
    let raster = doc
        .project
        .rasters()
        .iter()
        .find(|raster| is_height(raster));
    let raster = raster.context("the world has no height layer: no raster layer has the unit m")?;
    Ok(Some((raster.id, export_options(args)?)))
}

/// Runs `--export-heightmap` for levels. The call needs no window and no
/// GPU. `None`: the run has no such flag, or it exports colors.
pub fn export_heightmap(args: &Args) -> anyhow::Result<Option<Exported>> {
    let (Some(out), Some(path)) = (&args.export_heightmap, &args.project) else {
        return Ok(None);
    };
    if args.export_content == ExportContent::Colors {
        return Ok(None);
    }
    // `Session::open` makes a file that is not there.
    if !path.is_file() {
        bail!("the project file {} does not exist", path.display());
    }
    let mut doc = Document::empty();
    let session = Session::open(path, &mut doc).with_context(|| format!("{}", path.display()))?;
    let project = &doc.project;
    let raster = project.rasters().iter().find(|raster| is_height(raster));
    let raster = raster.ok_or_else(|| {
        let path = path.display();
        anyhow!("the world of {path} has no height layer: no raster layer has the unit m")
    })?;
    let map = session
        .load_heights(raster)
        .with_context(|| format!("{}", path.display()))?;
    let options = export_options(args)?;
    let world = &project.world;
    let done = write_heightmap(&map, world, Some(raster), &options, out, &|_| true);
    done.map(Some).map_err(|e| anyhow!("{e}"))
}

/// The projection of `--export-projection` and its parameters.
fn export_projection(args: &Args) -> anyhow::Result<ProjectionSpec> {
    let [lon, lat] = match &args.export_center {
        Some(text) => parse_pair(text)?,
        None => [0.0, 0.0],
    };
    let kind = args.export_projection;
    let kind = kind.unwrap_or(ProjectionKind::Equirectangular);
    let mut spec = ProjectionSpec::new(kind, lon, lat);
    if let Some(text) = &args.export_parallels {
        [spec.lat1, spec.lat2] = parse_pair(text)?;
    }
    spec.azimuth = args.export_azimuth;
    Ok(spec.normalized())
}

/// The options of `--export-heightmap` from the other `--export` flags.
fn export_options(args: &Args) -> anyhow::Result<RasterExport> {
    let bits = match &args.export_bits {
        Some(text) => Some(text.parse::<u8>()?),
        None => None,
    };
    let format = match &args.export_heightmap {
        Some(path) => RasterFormat::from_path(path, bits).map_err(|why| anyhow!("{why}"))?,
        None => RasterFormat::default(),
    };
    let size = match &args.export_size {
        Some(text) => {
            let (w, h) = text
                .split_once(['x', 'X'])
                .ok_or_else(|| anyhow!("the export size {text} is not WxH"))?;
            let side = |s: &str| s.trim().parse::<usize>();
            let size = side(w).and_then(|w| Ok((w, side(h)?)));
            Some(size.with_context(|| format!("the export size {text} is not WxH"))?)
        }
        None => None,
    };
    let range = match args.export_values.as_deref().map(str::trim) {
        None | Some("layer") => ValueRange::Layer,
        Some("data") => ValueRange::Data,
        Some(text) => {
            let [min, max] = parse_pair(text)?;
            ValueRange::Custom(min, max)
        }
    };
    let bounds = match &args.export_bounds {
        Some(text) => {
            let sides: Vec<f64> = text
                .split(',')
                .map(|side| side.trim().parse::<f64>())
                .collect::<Result<_, _>>()
                .ok()
                .filter(|sides: &Vec<f64>| sides.len() == 4)
                .ok_or_else(|| anyhow!("the export bounds {text} are not W,E,S,N"))?;
            LonLatBounds::from_degrees(sides[0], sides[1], sides[2], sides[3])
        }
        None => LonLatBounds::WORLD,
    };
    let options = RasterExport {
        format,
        size,
        range,
        bounds,
        content: args.export_content.into(),
        projection: export_projection(args)?,
        dpi: args.export_resolution.unwrap_or(DEFAULT_DPI),
    };
    options.check().map_err(|why| anyhow!("{why}"))?;
    Ok(options)
}

/// Applies `--zoom` and `--look-at` to the view of the document.
pub fn apply_view(
    args: &Args,
    doc: &mut Document,
    pipeline: &mut Pipeline,
    size: (f64, f64),
) -> anyhow::Result<()> {
    if args.zoom == 1.0 && args.look_at.is_none() {
        return Ok(());
    }
    if !(args.zoom.is_finite() && args.zoom > 0.0) {
        bail!("the zoom must be above zero");
    }
    let mut view = pipeline.resolve_view(doc, size)?;
    if let Some(spec) = &args.look_at {
        let at = parse_pair(spec)?;
        view.center = pipeline
            .project_lonlat(doc, at)?
            .ok_or_else(|| anyhow!("the place {spec} is not visible in this projection"))?;
    }
    view.scale *= args.zoom;
    doc.frame.view = Some(view);
    Ok(())
}

/// Applies `--look-at` and `--zoom` to the view of the globe.
pub fn apply_globe_view(args: &Args, view: &mut GlobeView) -> anyhow::Result<()> {
    if let Some(spec) = &args.look_at {
        let [lon, lat] = parse_pair(spec)?;
        *view = GlobeView::centered(lon, lat);
    }
    view.zoom = args.zoom.clamp(ZOOM_MIN, ZOOM_MAX);
    Ok(())
}

/// The panels of `--tabs`, such as `layers,toolbox`.
fn parse_tabs(text: &str) -> Result<Vec<Panel>, String> {
    use clap::ValueEnum;
    text.split(',')
        .map(|name| Panel::from_str(name.trim(), true))
        .collect()
}

/// A region from its left edge, its top edge, its width, and its height.
fn region(values: Option<&[f32]>, name: &str) -> anyhow::Result<Option<eframe::egui::Rect>> {
    let Some(values) = values else {
        return Ok(None);
    };
    let &[x, y, w, h] = values else {
        bail!("expected four values of the {name}, got {values:?}");
    };
    if values.iter().any(|v| !v.is_finite()) || w <= 0.0 || h <= 0.0 {
        bail!("the {name} must have a size above 0, got {values:?}");
    }
    let min = eframe::egui::pos2(x, y);
    Ok(Some(eframe::egui::Rect::from_min_size(
        min,
        eframe::egui::vec2(w, h),
    )))
}
