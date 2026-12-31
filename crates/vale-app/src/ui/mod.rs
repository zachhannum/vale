//! The UI: state, actions, and the draw function.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use eframe::egui;
use vale_labeler::Fonts;
use vale_sphere::LonLat;
use vale_store::{
    BlendMode, Collection, CollectionId, Feature, GeometryKind, ImageId, Layer, LayerId, LayerKind,
    MapId, MapStyleId, Project, Raster, RasterDisplay, RasterId, Rgb, SnapTypes, StepSelection,
    StoreError, World,
};
use vale_style::LabelClass;
use vale_terrain::{Bands, Elevation, FACES, Heightmap, Mode, RangeMode, RockMap, range_levels};

use crate::atlas_export::{CaptureJob, ExportOptions, ExportStep, PdfExport};
use crate::color_export::{ColorExport, ColorStep};
use crate::document::{Document, Target, Tracked};
use crate::files::{Availability, ExportEvent, Files, PlainFiles, SystemEvents};
use crate::globe::combine::{PolygonMode, StrokeArea};
use crate::globe::export::{Content, ExportError, RasterExport, RasterFormat};
use crate::globe::fit;
use crate::globe::import::{ImportResult, ProbeJob, Source, file_name};
use crate::globe::line::{self, LineEdit};
use crate::globe::math::lonlat_to_dir;
use crate::globe::snap::{LayerTargets, TargetSet, Targets};
use crate::globe::split::SplitStroke;
use crate::globe::{Globe, Look, StackItem, Tool, brush};
use crate::globe::{LineStroke, PictureLayer, polygon, reshape, sweep, thumbnail};
use crate::image_layer::{ImageImport, ImageTiles, ImportStep};
use crate::mask::MaskedLayer;
use crate::measure::{self, Measure};
use crate::memory;
use crate::open_times::OpenTimes;
use crate::pipeline::{Composed, Pipeline};
use crate::projects::{self, Location, Locations};
use crate::raster_style;
use crate::resume::{self, Resume};
use crate::session::{self, Session};
use crate::tools::{self, Choice, Tools};
use crate::workcopy;
use browser::Dialog;

pub mod atlas;
pub mod block;
pub mod browser;
pub mod budget;
pub mod collection_choice;
pub mod desk;
pub mod dock;
pub mod elevation;
pub mod export_form;
pub mod export_preview;
pub mod export_thumbs;
pub mod expr_field;
pub mod expr_help;
pub mod font_dialog;
pub mod frame_break_pick;
pub mod frame_masks;
pub mod frame_tiles;
pub mod globe;
pub mod gradient;
pub mod height_fit;
pub mod inspector;
pub mod map_on_globe;
pub mod map_texture;
pub mod new_feature;
pub mod number;
pub mod orient;
pub mod pad;
pub mod panels;
pub mod polygonize;
pub mod ramp_editor;
pub mod raster_export_form;
pub mod raster_form;
pub use raster_export_form::RasterExportSpec;
pub mod about;
pub mod region;
pub mod section;
pub mod select;
pub mod settings_page;
pub mod style_editor;
pub mod table;
pub mod taper;
pub mod token_field;
pub mod vertex;
pub mod world_form;

use collection_choice::CollectionChoice;

/// The colors of a new ramp in the editor.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RampSource {
    /// White and black.
    Blank,
    /// A copy of the ramp at this index of the library.
    Copy(usize),
    /// The band colors and the band names of a raster layer.
    Bands(RasterId),
    /// The custom ramp at this index of the library. The save replaces it.
    Edit(usize),
}

/// A request that needs the host: a dialog or a file.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    OpenDialog,
    OpenFiles(Vec<PathBuf>),
    /// Asks for the file, or the folder of several PNG files, of an export.
    ExportDialog(ExportSpec),
    /// Exports the pages of the spec to this file. Several PNG pages go to
    /// this folder.
    ExportPages(ExportSpec, PathBuf),
    /// Exports the open page to this PNG or PDF file, with the default
    /// options.
    Export(PathBuf),
    /// Exports all pages to this PDF file, with the default options.
    ExportAtlas(PathBuf),
    /// Stops the PDF export before its next page.
    CancelExport,
    ImportHeightmapDialog,
    /// Imports this equirectangular image into a height layer. A world with
    /// no height layer gets one.
    ImportHeightmap(PathBuf),
    /// Asks for the image of the form of a new raster layer.
    RasterImageDialog,
    /// Reads this image for the form of a new raster layer.
    RasterImage(PathBuf),
    /// Asks for the file of a new image layer.
    ImageLayerDialog,
    /// Adds an image layer with the colors and the transparency of this
    /// PNG, TIFF, or PSD file.
    ImportImageLayer(PathBuf),
    /// Asks for a GeoJSON file to add to the vector layers.
    GeoJsonDialog,
    /// Adds the features of this GeoJSON file as vector layers, one for
    /// each kind of geometry. The coordinates are longitude and latitude
    /// in degrees, the grid of an equirectangular image.
    ImportGeoJson(PathBuf),
    /// Asks for a legend image for a new color ramp. The panel of this
    /// raster layer shows the result, or the ramp page of the Classify form
    /// with no layer.
    ImportRampDialog(Option<RasterId>),
    /// Adds the colors of the blocks of this legend image to the color
    /// ramps. The panel of this raster layer, or the ramp page of the
    /// Classify form with no layer, shows the result.
    ImportRamp(Option<RasterId>, PathBuf),
    /// Opens the editor of a new ramp. The panel of this raster layer, or
    /// the ramp page of the Classify form with no layer, shows the result.
    NewRamp(Option<RasterId>, RampSource),
    /// Asks for an SVG file to add to the symbols of the project.
    AddSymbolDialog,
    /// Adds this SVG file to the symbols of the project, and saves.
    /// `symbol_note` shows the result.
    AddSymbol(PathBuf),
    /// Opens the share sheet of the system with the log and the newest
    /// trace. The sheet points at the rect on the iPad.
    ShareLog(egui::Rect),
    /// Opens the projects folder in the file browser of the system.
    ShowFiles,
    /// Shows the log file in the file manager of the system.
    ShowLog,
    /// Asks for the font of these labels: the font picker of the system on
    /// iOS, and the font dialog on other systems.
    PickFont(FontTarget),
    /// Sets the font family of these labels.
    SetFont(FontTarget, String),
    /// Asks for the file of the export of a raster layer.
    ExportRasterDialog(RasterExportSpec),
    /// Exports a raster layer to this file.
    ExportRaster(RasterExportSpec, PathBuf),
    /// Stops the export of a raster layer.
    CancelRasterExport,
    /// Exports the selected raster layer to this GeoTIFF, PNG, or RAW file,
    /// with the settings of the layer. The extension picks the format.
    ExportHeightmap(PathBuf),
    /// Makes a project of this world and opens it. With a folder of
    /// projects, the project is a new file there.
    NewWorld(World),
    /// Opens the world of this project file.
    OpenWorld(PathBuf),
    /// Opens the world of a project file that the system gave. A file
    /// outside the folders of the projects gets a copy in the local folder,
    /// and the copy opens.
    OpenExternal(PathBuf),
    /// Asks for a project file and opens its world.
    OpenProjectDialog,
    /// Gives the world of this project file this name.
    RenameProject(PathBuf, String),
    CopyProject(PathBuf),
    /// Removes this project file. The UI asks before it sends this.
    DeleteProject(PathBuf),
    /// Closes the open project and shows the start screen.
    ShowProjects,
    /// Saves the open project, closes the window, and starts the app again.
    Restart,
    /// Saves each change that waits.
    Save,
    /// Gets this project file from iCloud Drive, and then opens its world.
    Download(PathBuf),
    /// Opens the version on the device of the project that waits for its
    /// download.
    OpenThisCopy,
    /// Stops the wait for the download of a project.
    CancelWait,
    /// Drops the changes of the open project, and opens the version of its
    /// file that another device saved.
    UseOtherVersion,
    /// Writes the changes of the open project to a new file beside its file,
    /// which another device changed.
    KeepBoth,
    /// Keeps one version of a project file that two devices changed. The
    /// number is an index into the other versions. `None` keeps the version
    /// of this device.
    KeepVersion(PathBuf, Option<usize>),
}

/// The labels that a font is for.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum FontTarget {
    /// The label style of a layer.
    Layer(LayerId),
    /// A label class of a layer in a map, by its place in the classes of the
    /// layer.
    Class(MapId, LayerId, usize),
    /// A set of the edge labels of a frame.
    Edge(vale_store::FrameId, atlas::EdgeSet),
    /// A text part of an item of furniture.
    Item(vale_store::FurnitureId, atlas::TextPart),
    /// The labels of the reference grid of a frame.
    Grid(vale_store::FrameId),
}

pub use crate::files::FileNote;

/// The time between two reads of the projects folders while a download runs.
pub const DOWNLOAD_POLL: Duration = Duration::from_secs(1);

/// The time between two looks at the file of the open project in a sync
/// service.
pub const SOURCE_WATCH: Duration = Duration::from_secs(2);

/// The state of the save of the open project.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum SaveMark {
    /// A change waits for its save, or a save ended a moment ago.
    Saving,
    /// The file holds each change.
    Saved,
    /// The last save failed.
    Failed,
}

/// The time that the save mark turns after a save.
pub const SAVE_MARK_TIME: Duration = Duration::from_millis(900);
/// The shortest time between two writes of the state for the next start.
const RESUME_DELAY: Duration = Duration::from_secs(1);

/// What the window shows.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub enum Screen {
    /// The workspaces, with the open world.
    #[default]
    Editor,
    /// The start screen with the list of the projects.
    Browser,
}

/// The way that a ramp colors the bands of a raster layer.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RampApply {
    /// The bands keep their stops.
    Fit,
    /// The bands of the part are this number of new bands with even
    /// spacing.
    Make(usize),
    /// The bands of the part are at most `count` new bands, with stops
    /// placed by the area of each value and rounded as `round` says.
    /// `balance` is the weight of the areas, from 0 to 1.
    Area {
        count: usize,
        round: vale_terrain::Round,
        interval: f64,
        balance: f64,
    },
}

/// The text of the last import or export of a heightmap.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub text: String,
    /// The import or the export failed, or the import changed the shape of
    /// the image.
    pub warning: bool,
    /// The raster layer of the import or the export. Only the panel of this
    /// layer shows the note.
    pub layer: Option<RasterId>,
    /// The time and the pass of egui when a panel first showed the note,
    /// and the last pass that showed it.
    pub shown: Option<(f64, u64)>,
    pub last_pass: u64,
}

impl Note {
    pub fn new(text: String, warning: bool, layer: Option<RasterId>) -> Note {
        Note {
            text,
            warning,
            layer,
            shown: None,
            last_pass: 0,
        }
    }
}

impl Action {
    /// Asks for the file of an export of the open page.
    pub fn export_page(state: &AppState, format: ExportFormat) -> Self {
        let page = atlas::open_page(state).id;
        Action::ExportDialog(ExportSpec::new(state, format, vec![page]))
    }

    /// Asks for the PDF file of an export of all pages.
    pub fn export_atlas(state: &AppState) -> Self {
        let pages = state.doc.project.atlas.pages.iter().map(|p| p.id).collect();
        Action::ExportDialog(ExportSpec::new(state, ExportFormat::Pdf, pages))
    }
}

/// True if the extension of the file is that of a PNG or TIFF image.
pub fn is_heightmap_path(path: &Path) -> bool {
    let ext = path.extension().and_then(|e| e.to_str());
    ext.is_some_and(|e| ["png", "tif", "tiff"].contains(&e.to_ascii_lowercase().as_str()))
}

/// What became of a capture that an export asked for.
enum CaptureResult {
    /// The GPU draws the capture in this UI frame.
    Sent,
    /// The frame draws in smaller strips. The export asks again.
    Split,
    /// The GPU does not have the tiles of the frame yet.
    Waiting,
    /// No GPU draws this UI frame.
    NoGpu,
    Failed(String),
}

#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum ExportFormat {
    #[default]
    Pdf,
    Png,
}

impl ExportFormat {
    /// The file extension of the format.
    pub fn ext(self) -> &'static str {
        match self {
            ExportFormat::Pdf => "pdf",
            ExportFormat::Png => "png",
        }
    }
}

/// The pages and the options of an export.
#[derive(Clone, Debug, PartialEq)]
pub struct ExportSpec {
    pub format: ExportFormat,
    /// The pages in the order of the atlas.
    pub pages: Vec<vale_store::PageId>,
    /// The pages have no paper fill.
    pub transparent: bool,
    /// The file name with no extension.
    pub name: String,
}

impl ExportSpec {
    /// An export of these pages with the default options.
    pub fn new(state: &AppState, format: ExportFormat, pages: Vec<vale_store::PageId>) -> Self {
        ExportSpec {
            format,
            pages,
            transparent: false,
            name: state.export_stem(),
        }
    }

    /// The options of the exporter.
    pub fn options(&self) -> ExportOptions {
        ExportOptions {
            transparent: self.transparent,
        }
    }

    /// The file name of one file of the export.
    pub fn file_name(&self) -> String {
        format!("{}.{}", self.name, self.format.ext())
    }

    /// True if the export writes several files into a folder.
    pub fn is_folder(&self) -> bool {
        self.format == ExportFormat::Png && self.pages.len() > 1
    }
}

/// A full-window view with its own canvas and panels.
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Workspace {
    /// The world on a globe.
    #[default]
    Globe,
    /// The pages of the atlas and their map frames.
    #[value(alias = "map")]
    Atlas,
}

/// The arrangement of the controls on the screen.
#[derive(Copy, Clone, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Layout {
    /// The canvas fills the window, with docks and a tool rail over it.
    Desktop,
    /// Panels of egui at the edges of the window.
    Plain,
    /// A full-screen canvas with floating cards, for a finger and a pen.
    Pad,
}

impl Default for Layout {
    fn default() -> Layout {
        if cfg!(any(target_os = "ios", target_os = "android")) {
            Layout::Pad
        } else {
            Layout::Plain
        }
    }
}

/// A layer of the project.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum LayerRef {
    Raster(RasterId),
    Image(ImageId),
    Vector(LayerId),
}

impl LayerRef {
    /// The reference of a layer record.
    pub fn of(layer: &Layer) -> LayerRef {
        match layer.kind {
            LayerKind::Raster(id) => LayerRef::Raster(id),
            LayerKind::Image(id) => LayerRef::Image(id),
            LayerKind::Vector(_) => LayerRef::Vector(layer.id),
        }
    }
}

/// The name of the raster layer that the app makes for a height.
/// The error of a ramp that would give a layer too many bands.
pub const TOO_MANY_BANDS: &str = "A layer has at most 32 bands.";
pub const HEIGHT_NAME: &str = "Height";
pub use vale_store::HEIGHT_UNIT;
/// The errors of an elevation range.
pub const LOWEST_TOO_LOW: &str = "Lowest must be −30,000 m or more.";
pub const HIGHEST_TOO_HIGH: &str = "Highest must be 30,000 m or less.";
pub const LOWEST_NEAR_ZERO: &str = "Lowest must be 0 m or at least 1 m from it.";
pub const HIGHEST_NEAR_ZERO: &str = "Highest must be 0 m or at least 1 m from it.";
pub const HIGHEST_NOT_ABOVE: &str = "Highest must be at least 1 m above lowest.";
pub const NOT_A_NUMBER: &str = "Enter a number.";

/// The error of an elevation range, or `None` for a valid range.
pub fn range_error(min: f64, max: f64) -> Option<&'static str> {
    use vale_terrain::RangeFault::*;
    Some(match Elevation::fault(min, max)? {
        NotANumber => NOT_A_NUMBER,
        LowestTooLow => LOWEST_TOO_LOW,
        HighestTooHigh => HIGHEST_TOO_HIGH,
        LowestNearZero => LOWEST_NEAR_ZERO,
        HighestNearZero => HIGHEST_NEAR_ZERO,
        HighestNotAbove => HIGHEST_NOT_ABOVE,
    })
}

/// The text for rock layers that do not fit in the memory of the device.
pub const NO_ROCK_MEMORY: &str = "Not enough memory for these rock layers.";

/// The values of a new raster layer.
#[derive(Clone, Debug, PartialEq)]
pub struct RasterSpec {
    pub name: String,
    /// The unit of the values, for example `m` or `mm`.
    pub unit: String,
    /// The value of the lowest level.
    pub min: f64,
    /// The value of the highest level.
    pub max: f64,
    /// Texels on one edge of a cube face.
    pub face_size: usize,
    /// Texels on one edge of a rock cell of a height layer. `None`: the rock
    /// layers are off.
    pub rock_cell: Option<usize>,
}

impl RasterSpec {
    /// A height layer in meters, with the range and the bands of the app.
    pub fn height(name: &str, face_size: usize) -> RasterSpec {
        RasterSpec::height_in(name, face_size, Elevation::default())
    }

    /// A height layer in meters with this elevation range.
    pub fn height_in(name: &str, face_size: usize, range: Elevation) -> RasterSpec {
        RasterSpec {
            name: name.to_string(),
            unit: HEIGHT_UNIT.to_string(),
            min: range.min,
            max: range.max,
            face_size,
            rock_cell: None,
        }
    }

    /// The first bands of the layer. A height layer gets the stops of the
    /// app that are in its range. `None`: the range is empty or not finite,
    /// or a height layer has a range that is not valid.
    fn bands(&self) -> Option<Bands> {
        if self.unit == HEIGHT_UNIT {
            let range = Elevation::new(self.min, self.max)?;
            return match range == Elevation::default() {
                true => Some(Bands::default()),
                false => Bands::default().with_range_kept(range.min, range.max),
            };
        }
        Bands::with_range(self.min, self.max, false)
    }
}

/// True if the values of the raster are heights in meters.
pub fn is_height(raster: &Raster) -> bool {
    raster.is_height()
}

/// Saves each change that waits as one undo step, and then the picture of
/// the globe. The picture stays if the globe does not hold each raster
/// layer of the project. With `background`, the save runs on its thread.
#[tracing::instrument(name = "app.save_session", skip_all)]
fn save_session(
    session: &mut Session,
    doc: &mut Document,
    globe: &mut Globe,
    pipeline: &mut Pipeline,
    background: bool,
) -> Result<(), StoreError> {
    // A new map and a new layer get their styles in the same undo step.
    tracing::info_span!("app.fill_map_styles").in_scope(|| doc.fill_map_styles());
    let project = &mut doc.project;
    globe.sync_maps();
    sync_reduced(project, globe);
    match background {
        true => session.start_save(project, &mut globe.raster_maps())?,
        false => session.flush(project, &mut globe.raster_maps())?,
    }
    // A layer that loads waits for the next save.
    let held = |raster: &Raster| globe.holds(raster.id) && !globe.loading_raster(raster.id);
    if project.rasters().iter().all(held) {
        let view = globe.view;
        let layers = || {
            let size = thumbnail::SIZE;
            let layer = |layer| match layer {
                PictureLayer::Raster(map, opacity) => thumbnail::Layer::Raster(map, opacity),
                PictureLayer::Vector(id) => {
                    let meshes = self::globe::picture_meshes(doc, &view, id, size, pipeline);
                    thumbnail::Layer::Vector(meshes)
                }
            };
            globe.picture().into_iter().map(layer).collect()
        };
        session.save_thumbnail(layers, &view)?;
    }
    Ok(())
}

/// Puts the bands of each raster layer that has only its reduced heightmap
/// into its record, for a save.
/// A record that has the values of its heightmap keeps the revision of the
/// project.
fn sync_reduced(project: &mut Tracked, globe: &Globe) {
    for (id, map) in globe.reduced_maps() {
        if project
            .raster(id)
            .is_none_or(|r| session::record_is_current(r, map))
        {
            continue;
        }
        if let Some(raster) = project.raster_mut(id) {
            session::sync_record(raster, map);
        }
    }
}

/// Gives the globe a raster layer of the project with a heightmap from the
/// file: the whole heightmap, or else the reduced heightmap.
fn add_loaded(globe: &mut Globe, raster: &Raster, map: Heightmap) -> bool {
    let (id, face_size, height) = (raster.id, raster.face_size as usize, is_height(raster));
    if map.face_size() == face_size {
        globe.add_raster(id, map, height)
    } else {
        globe.add_reduced(id, map, face_size, height)
    }
}

/// The read of the whole heightmap of a raster layer from the project file
/// on another thread, for the brush.
struct Loader {
    id: RasterId,
    done: mpsc::Receiver<Result<Option<Heightmap>, StoreError>>,
    /// Tells the thread to stop.
    stop: Arc<AtomicBool>,
}

impl Drop for Loader {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// The time between two looks at a thread that reads a layer.
const LOAD_POLL: Duration = Duration::from_millis(30);

/// The time that a loop of the UI thread reads tiles in one frame.
const LOAD_TIME: Duration = Duration::from_millis(6);

/// The open of a project file on another thread.
struct Opening {
    path: PathBuf,
    /// The view of the last run, for the project of the last run.
    view: Option<resume::View>,
    done: mpsc::Receiver<OpenMsg>,
    /// Tells the thread to stop.
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// A message of the thread of an open: the project, and then the blocks
/// of the raster layers.
enum OpenMsg {
    Opened(Box<Result<Opened, StoreError>>),
    Stream(session::Streamed),
}

/// The raster layers of a world that opened, as their blocks come from the
/// thread of the open.
struct Stream {
    done: Option<mpsc::Receiver<OpenMsg>>,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// The rows of tiles that came, and of all the layers that load.
    rows: usize,
    total: usize,
}

impl Drop for Stream {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        // A thread that waits to send wakes up when the receiver goes.
        drop(self.done.take());
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The faces of the cube in the order that a stream reads them: the face
/// in the middle of the view first.
fn face_order(view: Option<&resume::View>) -> [usize; FACES] {
    let mut faces = [0, 1, 2, 3, 4, 5];
    if let Some(view) = view {
        let middle = view.globe.rot.inv_mul_vec([0.0, 0.0, 1.0]);
        let near = |face: usize| {
            let center = vale_terrain::face_dir(face, 0.0, 0.0);
            -(0..3).map(|i| center[i] * middle[i]).sum::<f64>()
        };
        faces.sort_by(|a, b| near(*a).total_cmp(&near(*b)));
    }
    faces
}

/// A project file in a sync service that waits for its current version.
pub struct Waiting {
    pub path: PathBuf,
    /// The view of the last run, for the project of the last run.
    pub view: Option<resume::View>,
}

/// A project file that opened. The heightmaps of its raster layers come
/// after it.
struct Opened {
    session: Session,
    doc: Document,
    times: OpenTimes,
    /// The end of the read of the project.
    read: Instant,
}

/// Opens a project file into `doc`. `work_dir`: the folder of the working
/// copy.
fn open_project(
    path: &Path,
    work_dir: Option<&Path>,
    files: &dyn Files,
    mut doc: Document,
    mut times: OpenTimes,
) -> Result<Opened, StoreError> {
    let started = Instant::now();
    let session = match work_dir {
        Some(dir) => Session::open_copy(path, dir, files, &mut doc)?,
        // Another app can remove the file. An open must not make it again.
        None if !path.exists() => {
            return Err(StoreError::Io(std::io::ErrorKind::NotFound.into()));
        }
        None => Session::open(path, &mut doc)?,
    };
    times.file = started.elapsed();
    Ok(Opened {
        session,
        doc,
        times,
        read: Instant::now(),
    })
}

pub struct AppState {
    pub screen: Screen,
    pub browser: browser::BrowserState,
    pub workspace: Workspace,
    pub layout: Layout,
    pub pad: pad::PadState,
    pub desk: desk::DeskState,
    pub globe: Globe,
    pub doc: Document,
    pub pipeline: Pipeline,
    pub fonts: Fonts,
    /// The families of `fonts`, sorted.
    pub font_families: Vec<String>,
    /// The font dialog of the desktop.
    pub font_dialog: Option<font_dialog::FontDialog>,
    /// The last compose of the selected frame, or of the bottom frame of
    /// the open page.
    pub composed: Option<Composed>,
    /// Size of the canvas of the atlas in points.
    pub canvas_size: (f64, f64),
    /// The Atlas workspace.
    pub atlas: atlas::AtlasState,
    /// The count of the changes of the contents of the maps.
    pub map_generation: u64,
    /// The values and the match counts of the layers for the expression
    /// fields.
    pub help_cache: expr_help::HelpCache,
    /// The layer that the tools work on. The brush paints a selected raster
    /// layer that is visible.
    pub selected_layer: Option<LayerRef>,
    pub cursor_lonlat: Option<LonLat>,
    /// The value of the raster layer on the globe under the cursor, in the
    /// unit of the layer.
    pub cursor_value: Option<f64>,
    /// Last message, for example an import error.
    pub status: String,
    /// The GPU renderer of the maps of the atlas, in a window with a GPU.
    pub map_renderer: Option<map_texture::MapRenderer>,
    /// The most pixels on a side of a strip of an exported frame, in place of
    /// the largest texture of the device.
    pub export_max_side: Option<u32>,
    /// The text of the last import of a heightmap.
    pub import_note: Option<Note>,
    /// The text of the last export of the heightmap.
    pub export_note: Option<Note>,
    /// The PDF export that composes one page in each UI frame.
    pub atlas_export: Option<PdfExport>,
    /// The tiles of the export in colors that runs. The globe has the worker
    /// that writes the file.
    pub color_export: Option<ColorExport>,
    /// The picture of the form of a raster export in colors.
    pub export_preview: export_preview::ExportPreview,
    /// The open export form.
    pub export_form: Option<export_form::ExportForm>,
    /// The options of the last export form of the session.
    pub export_options: export_form::Options,
    /// The pictures of the pages in the strip of the export form.
    pub export_thumbs: export_thumbs::Thumbs,
    /// The color ramps of the app.
    pub ramps: crate::ramps::Ramps,
    /// The colors that the user picked last.
    pub recent_colors: crate::recent_colors::RecentColors,
    /// The area at each level of the layer on the page of the color stops.
    pub areas: crate::areas::Areas,
    /// The text of the last import of a color ramp.
    pub ramp_note: Option<Note>,
    /// The ramp in the editor.
    pub ramp_draft: Option<crate::ramps::Draft>,
    /// The text of the last addition of a symbol.
    pub symbol_note: Option<Note>,
    /// The raster layers of the last import and of the last export.
    pub import_layer: Option<RasterId>,
    /// The fit of an imported heightmap that is open.
    pub height_fit: Option<height_fit::HeightFit>,
    /// The import that runs with a fit.
    fit_import: Option<height_fit::PendingFit>,
    /// The form of the new height layer of the fit, for Back.
    pub fit_form: Option<raster_form::RasterForm>,
    /// The import of a new image layer that runs.
    pub image_import: Option<ImageImport>,
    /// The collection of the layers of the next import.
    pub import_collection: Option<collection_choice::CollectionChoice>,
    /// The next import of a heightmap opens the form of a new height layer.
    pub import_new_height: bool,
    /// The collection of the image layer of `image_import`.
    image_collection: Option<collection_choice::CollectionChoice>,
    /// The map that the globe shows, or `None` for the checked collections
    /// of the globe.
    pub globe_map: Option<MapId>,
    /// The checks of the globe before `globe_map` came on the globe, from
    /// the top of the stack. Closing the map puts them back.
    pub checks_before: Option<Vec<vale_store::CollectionId>>,
    /// The extent of `globe_map`.
    pub extent: crate::extent::ExtentCache,
    /// The text of the last import of an image layer, and its layer.
    /// `None` for the layer: the import failed. A GeoJSON import that
    /// fails also puts its text here.
    pub image_note: Option<(Note, Option<ImageId>)>,
    /// The result of the last run of a toolbox operation.
    pub toolbox_note: Option<String>,
    /// The inputs that the user chose for "Orient lines downhill".
    pub orient: orient::OrientInputs,
    pub polygonize: polygonize::PolygonizeState,
    /// The tiles of the images of a project with no file.
    pub image_tiles: ImageTiles,
    pub export_layer: Option<RasterId>,
    /// The export settings of each raster layer for the session. The
    /// project file does not keep them.
    pub layer_exports: HashMap<RasterId, raster_export_form::LayerExportSettings>,
    /// The open export form of a raster layer.
    pub raster_export_form: Option<raster_export_form::RasterExportForm>,
    /// The levels of the region of each raster export.
    pub export_stats: crate::export_stats::ExportStats,
    /// True: a complete export goes to `share`.
    pub share_exports: bool,
    /// True: the export forms have the button "Share…", because the host can
    /// open a share sheet with the export.
    pub share_button: bool,
    /// True: the user started the last export with "Share…".
    pub to_share_sheet: bool,
    /// True: the host can show the projects folder in its file browser.
    pub show_files: bool,
    /// The files of a complete export that the host gives to the Files app,
    /// to the save dialog of Android, or to the share sheet.
    pub share: Vec<PathBuf>,
    /// The open form of a new world or of the world of the project.
    pub world_form: Option<world_form::WorldForm>,
    /// The settings of the app on this computer.
    pub settings: crate::settings::Settings,
    /// The open Settings page.
    pub settings_page: Option<settings_page::SettingsPage>,
    /// True: the window closes, and the app then starts again.
    pub restart: bool,
    /// The GPU of the window.
    pub gpu: crate::gpu_info::GpuInfo,
    /// True: the About card is open.
    pub about: bool,
    /// The new feature whose values the inspector takes before its undo
    /// step ends.
    pub new_feature: Option<new_feature::NewFeature>,
    /// The features that the Select tool selected, in the order of the
    /// selection.
    pub feature_selection: Vec<crate::globe::select::FeatureRef>,
    /// The key feature of the selection. `key_feature` gives it while it is
    /// one of two or more selected features.
    pub key: Option<crate::globe::select::FeatureRef>,
    /// Add of the Select tool: each tap and each box adds to the selection
    /// or takes out, as with Shift.
    pub select_add: bool,
    /// The layers that the Select tool selects in.
    pub selectable: select::Selectable,
    /// The list of Merge shows, which asks which feature keeps its
    /// attributes.
    pub merging: bool,
    /// The drag of the Select tool.
    pub select_drag: Option<select::SelectDrag>,
    /// The stored positions of the selected vertices of the feature that
    /// the Vertex tool edits.
    pub vertex_selection: Vec<vale_store::LonLat>,
    /// The drag of the Vertex tool.
    pub vertex_drag: Option<vertex::VertexDrag>,
    /// The command that makes a map from a region, while it waits.
    pub region: Option<region::RegionMode>,
    /// The choice of the features of a frame break on the globe.
    pub frame_break_pick: Option<frame_break_pick::FrameBreakPick>,
    /// The fields of the one selected feature.
    pub selection_form: Option<select::SelectionForm>,
    /// The field of the inspector that the user edited last, and the
    /// feature that it had the focus in last.
    pub attribute_focus: Option<(crate::globe::select::FeatureRef, String)>,
    /// The workspace and the tool of the last frame. A change ends the run
    /// of edits.
    attribute_tool: (Workspace, crate::globe::Tool, atlas::AtlasTool),
    /// The field of the inspector that the user edited last, and its layer.
    last_field: Option<(LayerId, String)>,
    /// A new feature takes the focus away from the field that has it.
    pub(crate) drop_focus: bool,
    /// The inspector of the desktop layout shows.
    pub show_attributes: bool,
    /// The inspector showed in the last frame, in either layout.
    pub inspector_shown: bool,
    /// The open attribute table.
    pub table: Option<table::TableState>,
    /// The path of the Measure tool, in both workspaces.
    pub measure: Measure,
    /// The place of the card of the cross section in the last frame.
    pub section_card: Option<egui::Rect>,
    /// The workspace and the open page of the last frame, which clear the
    /// path when they change.
    measure_of: (Workspace, vale_store::PageId),
    /// The open form of a new raster layer.
    pub raster_form: Option<raster_form::RasterForm>,
    /// The read of the image of the form of a new raster layer.
    pub raster_probe: Option<ProbeJob>,
    /// The face size of `--face-size`. The form of a new raster layer
    /// offers it, and it is on at first. `None`: the preset of the form
    /// gives the face size.
    pub form_face_size: Option<usize>,
    /// Requests that need the host (dialogs, files).
    pub actions: Vec<Action>,
    /// True: no timers, and each compose is final.
    pub headless: bool,
    /// True: Reduce Motion is on in the system, and the chrome does not
    /// move on springs.
    pub reduce_motion: bool,
    /// One finger paints at first: on a phone, and on each Android device,
    /// because most of them have no stylus.
    pub finger_first: bool,
    /// The text size setting of the system.
    pub text_size: crate::text_size::TextSize,
    /// The threads that make the regions of the raster masks.
    /// False: the tool bar has no buttons for GeoJSON files and for exports.
    pub file_buttons: bool,
    /// True: an undo and a redo end before the call returns. False: the
    /// thread of the file runs them, and a later frame puts the result into
    /// the world.
    pub wait_steps: bool,
    pub frames: u64,
    /// The open project file. `None`: the app saves nothing.
    pub session: Option<Session>,
    /// The folders of the project files. With no folder, a new world has no
    /// file, and the app has no start screen.
    pub projects: Locations,
    /// The file services of the system for those folders.
    pub files: Box<dyn Files>,
    pub system: SystemEvents,
    /// The whole heightmap that comes from the project file for the brush.
    loader: Option<Loader>,
    /// The raster layer whose whole heightmap did not fit in the memory, and
    /// the text that says so. It clears when the brush gets another layer.
    pub memory_note: Option<(RasterId, String)>,
    /// The state of a file that the system gives or takes, and the time of
    /// the note. The iPad layout shows it as a banner.
    pub file_note: Option<(FileNote, Instant)>,
    /// The Atlas workspace was open after the last load of a whole
    /// heightmap, so its caches can hold memory.
    atlas_caches: bool,
    /// The thread that reads the tiles of the detail maps of the map frames
    /// from the project file.
    detail_reader: Option<session::DetailReader>,
    /// The map frames that the atlas drew in its last UI frame, and that
    /// UI frame.
    screen_frames: (u64, Vec<crate::globe::FrameDraw>),
    /// The map frame or the strip of a map frame that the PDF export draws
    /// next.
    export_frame: Option<crate::globe::FrameDraw>,
    /// The raster layers of the masks of the map frames on the screen, and
    /// of the frame that the PDF export draws.
    mask_rasters: (Vec<vale_store::RasterId>, Vec<vale_store::RasterId>),
    /// The UI frames in which the PDF export waited for the tiles of a map
    /// frame.
    pub export_waits: u64,
    /// The strips of the map frames that the PDF export drew.
    pub export_strips: u64,
    /// The project file that a thread opens.
    opening: Option<Opening>,
    /// The time of each step of the last open of a project file.
    pub open_times: Option<OpenTimes>,
    /// The raster layers of the world that opens, from the thread of the
    /// open.
    stream: Option<Stream>,
    /// Tests hold the blocks of the stream while this is true.
    #[doc(hidden)]
    pub stream_paused: bool,
    /// The project file that waits for its download before it opens.
    pub waiting: Option<Waiting>,
    /// The time of the last look at the file of the open project.
    watched_at: Option<Instant>,
    /// The edit count at the last save.
    saved_edits: u64,
    /// The selection from before the change that waits for its save.
    selection_before: StepSelection,
    /// The number of edits of the line, polygon, and point tools.
    line_edits: u64,
    /// The count of the undo steps, the redo steps, and the worlds that open.
    history: u64,
    /// The key of the snap targets of the globe. The targets change when it
    /// changes.
    targets_key: Option<TargetsKey>,
    /// The snap targets of each vector layer that was visible, with the
    /// stamp and the fingerprint of the layer at the build. A hidden layer
    /// keeps its targets for the next show.
    layer_targets: HashMap<LayerId, (TargetsStamp, u64, Arc<LayerTargets>)>,
    /// The time of the last save, for the save mark.
    saved_at: Option<Instant>,
    /// The last save failed.
    save_failed: bool,
    /// The state for the next start that the projects folder holds.
    resume: Option<Resume>,
    /// The time of the last write of the state for the next start.
    resume_at: Option<Instant>,
    /// The settings of each tool, and the switch to the last tool.
    pub tools: Tools,
    /// The settings of the tools that the state folder holds.
    tools_saved: Option<String>,
    /// The text of the docks of the iPad layout in the projects folder.
    panels_saved: Option<String>,
    /// The text of the desktop docks in the state folder.
    desk_panels_saved: Option<String>,
    /// Cuts the polygons of a Subtract stroke of the Polygon brush while
    /// the pen is down.
    pub eraser: sweep::Eraser,
    erasing: Option<Erasing>,
}

/// A Subtract stroke of the Polygon brush while the pen is down.
struct Erasing {
    layer: LayerId,
    /// The index and the geometry of each polygon feature of the layer at
    /// the start of the stroke.
    features: Arc<Vec<(usize, vale_store::Geometry)>>,
    first: crate::globe::math::V3,
    /// The number of samples of the last request.
    asked: usize,
}

/// What the snap targets of the globe come from.
#[derive(Debug, PartialEq)]
struct TargetsKey {
    /// The visible vector layers, with the count of their features.
    layers: Vec<(LayerId, usize)>,
    edits: u64,
    history: u64,
}

/// The edits, the undo steps, and the count of the features of a layer.
/// Each edit of a layer changes one of them, so a layer with the same stamp
/// has the same targets.
#[derive(Clone, Copy, PartialEq)]
struct TargetsStamp {
    edits: u64,
    history: u64,
    features: usize,
}

impl AppState {
    pub fn new(doc: Document) -> anyhow::Result<Self> {
        let mut state = AppState {
            screen: Screen::default(),
            browser: browser::BrowserState::default(),
            workspace: Workspace::default(),
            layout: Layout::default(),
            pad: pad::PadState::default(),
            desk: desk::DeskState::default(),
            map_renderer: None,
            export_max_side: None,
            color_export: None,
            export_preview: Default::default(),
            globe: Globe::default(),
            doc,
            pipeline: Pipeline::new(),
            fonts: crate::fonts::system()?,
            font_families: Vec::new(),
            font_dialog: None,
            composed: None,
            canvas_size: (0.0, 0.0),
            atlas: atlas::AtlasState::default(),
            map_generation: 0,
            help_cache: Default::default(),
            selected_layer: None,
            cursor_lonlat: None,
            cursor_value: None,
            status: String::new(),
            import_note: None,
            export_note: None,
            atlas_export: None,
            export_form: None,
            export_options: export_form::Options::default(),
            export_thumbs: Default::default(),
            ramps: Default::default(),
            recent_colors: Default::default(),
            areas: Default::default(),
            ramp_note: None,
            ramp_draft: None,
            symbol_note: None,
            import_layer: None,
            height_fit: None,
            fit_form: None,
            fit_import: None,
            image_import: None,
            import_collection: None,
            import_new_height: false,
            image_collection: None,
            globe_map: None,
            checks_before: None,
            extent: Default::default(),
            image_note: None,
            toolbox_note: None,
            orient: orient::OrientInputs::default(),
            polygonize: polygonize::PolygonizeState::default(),
            image_tiles: ImageTiles::new(),
            export_layer: None,
            layer_exports: HashMap::new(),
            raster_export_form: None,
            export_stats: Default::default(),
            share_exports: false,
            share_button: false,
            to_share_sheet: false,
            show_files: false,
            share: Vec::new(),
            world_form: None,
            settings: Default::default(),
            settings_page: None,
            restart: false,
            gpu: Default::default(),
            about: false,
            new_feature: None,
            feature_selection: Vec::new(),
            key: None,
            select_add: false,
            selectable: select::Selectable::Active,
            merging: false,
            select_drag: None,
            vertex_selection: Vec::new(),
            vertex_drag: None,
            region: None,
            frame_break_pick: None,
            selection_form: None,
            attribute_focus: None,
            attribute_tool: Default::default(),
            last_field: None,
            drop_focus: false,
            show_attributes: false,
            inspector_shown: false,
            table: None,
            measure: Measure::default(),
            section_card: None,
            measure_of: (Workspace::default(), vale_store::PageId(0)),
            raster_form: None,
            raster_probe: None,
            form_face_size: None,
            actions: Vec::new(),
            headless: false,
            reduce_motion: false,
            finger_first: cfg!(target_os = "android") || crate::projects::phone(),
            text_size: crate::text_size::TextSize::Large,
            file_buttons: true,
            wait_steps: true,
            frames: 0,
            session: None,
            projects: Locations::default(),
            files: Box::new(PlainFiles),
            system: SystemEvents::default(),
            loader: None,
            memory_note: None,
            file_note: None,
            atlas_caches: false,
            detail_reader: None,
            screen_frames: (0, Vec::new()),
            export_frame: None,
            mask_rasters: (Vec::new(), Vec::new()),
            export_waits: 0,
            export_strips: 0,
            opening: None,
            open_times: None,
            stream: None,
            stream_paused: false,
            waiting: None,
            watched_at: None,
            saved_edits: 0,
            selection_before: StepSelection::default(),
            line_edits: 0,
            history: 0,
            targets_key: None,
            layer_targets: HashMap::new(),
            saved_at: None,
            save_failed: false,
            resume: None,
            resume_at: None,
            tools: Tools::default(),
            tools_saved: None,
            panels_saved: None,
            desk_panels_saved: None,
            eraser: sweep::Eraser::default(),
            erasing: None,
        };
        state.font_families = state.fonts.families();
        state.set_layout(Layout::default());
        state.sync_globe();
        Ok(state)
    }

    /// Sets the layout. In the iPad layout the pen paints, so the brush is
    /// the first tool.
    pub fn set_layout(&mut self, layout: Layout) {
        self.layout = layout;
        if layout == Layout::Pad {
            self.globe.tool = Tool::Brush;
        }
    }

    /// True if the undo log of the project file has the edits. If not, each
    /// heightmap keeps its strokes in memory.
    fn file_log(&self) -> bool {
        self.session.is_some()
    }

    /// The selected vector layer.
    pub fn selected_vector(&self) -> Option<LayerId> {
        match self.selected_layer {
            Some(LayerRef::Vector(id)) => Some(id),
            _ => None,
        }
    }

    /// The selected raster layer.
    pub fn selected_raster(&self) -> Option<RasterId> {
        match self.selected_layer {
            Some(LayerRef::Raster(id)) => Some(id),
            _ => None,
        }
    }

    /// The selected image layer.
    pub fn selected_image(&self) -> Option<ImageId> {
        match self.selected_layer {
            Some(LayerRef::Image(id)) => Some(id),
            _ => None,
        }
    }

    /// Selects a layer, or no layer.
    pub fn select(&mut self, layer: Option<LayerRef>) {
        self.selected_layer = layer;
        self.sync_globe();
    }

    /// Selects a layer if it is a vector layer.
    pub fn select_vector(&mut self, layer: LayerId) {
        let vector = self
            .doc
            .layer(layer)
            .is_some_and(|l| l.geometry().is_some());
        if vector && self.selected_vector() != Some(layer) {
            self.select(Some(LayerRef::Vector(layer)));
        }
    }

    /// Gives the globe the visible layers of the project in the draw order,
    /// with the opacity of each raster layer. The brush paints the selected
    /// raster layer while it is visible. A layer that is not in the project
    /// is not selected. Call this after a change of the selection or of the
    /// layers.
    /// Keeps the settings of the tool that the last frame left, and applies
    /// the switches of the pen. Call this in each frame, before the UI.
    /// Returns true if a setting changed.
    pub fn switch_tools(&mut self, switches: &[crate::pen::PenSwitch]) -> bool {
        let globe = &mut self.globe;
        // The brushes of a stroke test do not change the kept settings.
        if globe.stroke_testing() {
            return false;
        }
        let blocks = self.blocks();
        let globe = &mut self.globe;
        let (tool, brush, line) = (&mut globe.tool, &mut globe.brush, &mut globe.line);
        let mut changed = self.tools.observe(*tool, brush, line);
        if self.workspace != Workspace::Globe {
            return changed;
        }
        let available = |choice: Choice| match choice {
            Choice::Brush(mode) => blocks.brush(mode).is_none(),
            Choice::Tool(t) => blocks.tool(t).is_none(),
        };
        for &switch in switches {
            changed |= self.tools.switch(switch, tool, brush, line, available);
        }
        changed
    }

    pub fn sync_globe(&mut self) {
        let project = &self.doc.project;
        let gone = match self.selected_layer {
            Some(LayerRef::Raster(id)) => project.raster(id).is_none(),
            Some(LayerRef::Image(id)) => project.image(id).is_none(),
            Some(LayerRef::Vector(id)) => project.layer(id).is_none(),
            None => false,
        };
        if gone {
            self.selected_layer = None;
        }
        let paintable = self.raster_target().is_ok();
        let vector = self.vector_target().ok();
        let (project, globe) = (&self.doc.project, &mut self.globe);
        globe.set_images(project.images());
        let item = |layer: &Layer| match layer.kind {
            LayerKind::Image(id) => {
                let image = project.image(id)?;
                let (opacity, blend) = (image.opacity, image.blend);
                Some(StackItem::Image { id, opacity, blend })
            }
            LayerKind::Raster(id) => {
                let raster = project.raster(id)?;
                let (opacity, display) = (raster.opacity, raster.display);
                let held = globe.holds(id);
                let mut hillshade = raster.hillshade;
                hillshade.on &= is_height(raster);
                held.then_some(StackItem::Raster {
                    id,
                    opacity,
                    display,
                    smoothing: raster.smoothing,
                    hillshade,
                    rivers: raster.rivers,
                    lines: raster.lines,
                    blend: raster.blend,
                })
            }
            LayerKind::Vector(_) => Some(StackItem::Vector(layer.id)),
        };
        let drawn = project.drawn_layers();
        let visible = drawn.into_iter().filter(|layer| layer.visible);
        let stack: Vec<StackItem> = visible.filter_map(item).collect();
        let selected = match self.selected_layer {
            Some(LayerRef::Raster(id)) => Some(id).filter(|id| globe.holds(*id)),
            _ => None,
        };
        // The selected raster layer keeps its whole heightmap for the brush
        // while it is hidden. With no selected raster layer, the last one
        // keeps it.
        let active = selected;
        let height = match selected.and_then(|id| project.raster(id)) {
            Some(raster) => is_height(raster),
            None => globe.is_height(),
        };
        globe.set_stack(stack);
        if self
            .memory_note
            .as_ref()
            .is_some_and(|(id, _)| active != Some(*id))
        {
            self.memory_note = None;
        }
        // Outside the globe workspace, the brush gets its layer at `wake`.
        if active.is_some() && !globe.is_resting() {
            globe.activate(active);
        }
        globe.set_paintable(paintable);
        let kind = |k: GeometryKind| vector.filter(|d| d.1 == k);
        let (line, polygon) = (kind(GeometryKind::Line), kind(GeometryKind::Polygon));
        let point = kind(GeometryKind::Point);
        globe.draw_layer = vector.map(|d| d.0);
        globe.lineable = line.is_some();
        let fit = |raster: &&Raster| is_height(raster) && globe.holds(raster.id);
        let fit_layer = project.rasters().iter().find(fit).map(|raster| raster.id);
        globe.fit_layer = fit_layer;
        globe.fillable = polygon.is_some();
        globe.pointable = point.is_some();
        // A tool of the Vector cell stays the tool in a layer of another
        // kind that has it. Else the tool that draws in that layer is the
        // tool.
        let kind = [
            (globe.lineable, GeometryKind::Line),
            (globe.fillable, GeometryKind::Polygon),
            (globe.pointable, GeometryKind::Point),
        ]
        .into_iter()
        .find_map(|(able, kind)| able.then_some(kind));
        if let Some(kind) = kind
            && pad::VECTOR_TOOLS.iter().any(|t| t.tool == globe.tool)
        {
            let tools = pad::vector_tools(kind);
            if !tools.iter().any(|t| t.tool == globe.tool) {
                globe.tool = tools[0].tool;
            }
        }
        if !height && brush::needs_height(globe.brush.mode) {
            globe.brush.mode = Mode::Raise;
        }
        if self.headless {
            // A run with no window reads the heightmap of the brush at once.
            self.pump_layers(true);
        }
    }

    /// The names of the raster layers that this device cannot show.
    pub fn lost_rasters(&self) -> Vec<String> {
        let lost = |layer: &&Layer| {
            let raster = layer.raster();
            raster.is_some_and(|id| !self.globe.holds(id))
        };
        let layers = self.doc.project.layers().iter().filter(lost);
        layers.map(|layer| layer.name.clone()).collect()
    }

    /// The layer record of a layer.
    pub fn layer_of(&self, layer: LayerRef) -> Option<&Layer> {
        match layer {
            LayerRef::Raster(id) => self.doc.project.raster_layer(id),
            LayerRef::Image(id) => self.doc.project.image_layer(id),
            LayerRef::Vector(id) => self.doc.project.layer(id),
        }
    }

    /// Tells the user which raster layers this device cannot show.
    pub fn note_lost_rasters(&mut self) {
        let lost = self.lost_rasters();
        if !lost.is_empty() {
            self.status = format!(
                "Raster layer {} cannot be shown on this device. It stays in the project.",
                lost.join(", ")
            );
        }
    }

    /// Makes the globe that of the raster layers of the project, with these
    /// heightmaps. The globe holds no heightmap that the device cannot
    /// show.
    ///
    /// A heightmap is the whole heightmap of its layer, or the reduced
    /// heightmap of `Session::load_display_maps`.
    /// Puts each raster layer of a world that opens into the globe, with
    /// each texel at the base level, and marks it as one that loads.
    fn open_streaming(&mut self, rasters: &[Raster]) {
        self.globe.clear();
        self.loader = None;
        for raster in rasters {
            let Ok(map) = Session::empty_display_map(raster) else {
                continue;
            };
            if add_loaded(&mut self.globe, raster, map) {
                self.globe.set_loading(raster.id);
            }
        }
        self.sync_globe();
    }

    pub fn open_rasters(&mut self, maps: Vec<(RasterId, Heightmap)>) {
        self.globe.clear();
        self.loader = None;
        for (id, map) in maps {
            if let Some(raster) = self.doc.project.raster(id) {
                add_loaded(&mut self.globe, raster, map);
            }
        }
        self.sync_globe();
    }

    /// Call this in each frame. With a project file, the main memory holds
    /// the whole heightmap of the raster layer that the brush paints only.
    /// This takes the whole heightmap from each other layer after its
    /// save, and it reads the whole heightmap of the layer that waits for
    /// the brush from the file. Without `all`, one call reads tiles for a
    /// short time, so the UI does not stop.
    pub fn pump_layers(&mut self, all: bool) {
        self.rest_brush();
        if self.session.is_none() {
            return;
        }
        self.load_layer(all);
        if self.globe.has_spare() {
            // A save that runs or that failed needs its heightmaps, and
            // `save_tick` ends it or tries it again. The UI does not wait.
            let unsaved =
                |state: &AppState| state.session.as_ref().is_some_and(|s| s.has_unsaved());
            if all || !unsaved(self) {
                self.save_edit();
            }
            if !unsaved(self) {
                self.globe.release_saved();
            }
        }
    }

    /// The brush paints only in the globe workspace. In another
    /// workspace, the brush layer gives back its whole heightmap, and it
    /// gets it back in the globe workspace.
    fn rest_brush(&mut self) {
        let rest = self.workspace != Workspace::Globe;
        if rest && !self.globe.is_resting() {
            self.loader = None;
            self.globe.rest();
        } else if !rest && self.globe.is_resting() {
            self.atlas_caches = true;
            self.globe.wake();
            self.sync_globe();
        }
    }

    /// Reads the whole heightmap of the raster layer that waits for the
    /// brush from the project file. Without `all`, a thread reads it, and
    /// a later call gives it to the globe.
    fn load_layer(&mut self, all: bool) {
        let Some((id, face_size)) = self.globe.load_request() else {
            self.loader = None;
            return;
        };
        // The read needs the tiles of the save that runs. A later frame starts
        // it, so the UI does not wait.
        if !all && self.session.as_ref().is_some_and(Session::is_saving) {
            return;
        }
        let available = memory::available();
        let mut rock = 0;
        if self.loader.is_none()
            && available.is_some()
            && let Some(session) = &self.session
        {
            // An error of the file shows when the read of the layer fails.
            rock = session.rock_tile_bytes(id).unwrap_or(0);
        }
        if self.loader.is_none() && !memory::heightmap_fits(face_size, rock, available) {
            // The brush paints no layer, not the layer of the last brush,
            // and that layer gives back its whole heightmap after its save.
            self.globe.cancel_activation();
            self.globe.activate(None);
            // The caches of the Atlas go first. A later pass checks again,
            // after the GPU frees their memory.
            if std::mem::take(&mut self.atlas_caches) {
                self.free_atlas_caches();
                return;
            }
            if self.memory_note.as_ref().is_some_and(|(of, _)| *of == id) {
                return;
            }
            let project = &self.doc.project;
            let name = project.raster_layer(id).map_or("", |l| l.name.as_str());
            let text = format!("Not enough memory to paint {name}");
            crate::log_file::write(&format!(
                "{text}: needs {} MB, {} MB available; {}",
                (memory::heightmap_bytes(face_size) + rock) >> 20,
                available.unwrap_or(0) >> 20,
                crate::log_file::memory()
            ));
            self.status = text.clone();
            self.memory_note = Some((id, text));
            return;
        }
        let session = self.session.as_ref().expect("checked above");
        let loaded = match self.loader.take().filter(|loader| loader.id == id) {
            Some(loader) => {
                let done = if all {
                    loader
                        .done
                        .recv()
                        .map_err(|_| mpsc::TryRecvError::Disconnected)
                } else {
                    loader.done.try_recv()
                };
                match done {
                    Ok(loaded) => loaded,
                    Err(mpsc::TryRecvError::Empty) => {
                        self.loader = Some(loader);
                        return;
                    }
                    Err(mpsc::TryRecvError::Disconnected) => Err(StoreError::Corrupt(
                        "the read of the layer stopped".to_string(),
                    )),
                }
            }
            None => {
                let project = &self.doc.project;
                let record = project
                    .raster(id)
                    .filter(|r| r.face_size as usize == face_size);
                match record {
                    None => Err(StoreError::Corrupt("the raster has no record".to_string())),
                    Some(record) if all => session.load_map(record).map(Some),
                    Some(record) => {
                        let name = project
                            .raster_layer(id)
                            .map_or("", |layer| layer.name.as_str());
                        self.status = format!("Loading {name}…");
                        let (send, done) = mpsc::sync_channel(1);
                        let stop = Arc::new(AtomicBool::new(false));
                        session.wait_for_save();
                        let (database, record) = (session.database().to_path_buf(), record.clone());
                        let flag = Arc::clone(&stop);
                        std::thread::spawn(move || {
                            let _ = send.send(Session::read_map(&database, &record, &flag));
                        });
                        self.loader = Some(Loader { id, done, stop });
                        return;
                    }
                }
            }
        };
        match loaded {
            Ok(Some(map)) => {
                self.globe.give_full(id, map);
                self.status.clear();
                self.memory_note = None;
                self.atlas_caches = false;
            }
            Ok(None) => {}
            Err(e) => {
                self.status = format!("Could not load layer: {e}");
                self.globe.cancel_activation();
            }
        }
    }

    /// Frees the memory that the Atlas workspace keeps for its next visit:
    /// the tiles of the map frames, the masks of their raster layers, and
    /// the buffers of the map renderer.
    pub fn free_atlas_caches(&mut self) {
        self.atlas.free_caches();
        if let Some(renderer) = &mut self.map_renderer {
            renderer.renew();
        }
        crate::log_file::write(&format!(
            "free the caches of the Atlas; {}",
            crate::log_file::memory()
        ));
    }

    /// Frees the memory that the app can make again. Call this before a
    /// frame draws, when the system has little free memory.
    pub fn free_caches(&mut self) {
        self.free_atlas_caches();
        if self.workspace == Workspace::Globe && self.atlas_export.is_none() {
            self.pipeline.clear_page_masks();
        }
    }

    /// True while the whole heightmap of a raster layer comes from the
    /// project file.
    pub fn loading_layer(&self) -> bool {
        self.loader.is_some()
    }

    /// A name for a new raster layer: `name`, or `name` with a number if
    /// a raster layer has that name.
    pub fn raster_name(&self, name: &str) -> String {
        let layers = self.doc.project.layers();
        let taken = |name: &str| {
            let mut rasters = layers.iter().filter(|layer| layer.raster().is_some());
            rasters.any(|layer| layer.name == name)
        };
        let numbered = (2..).map(|number| format!("{name} {number}"));
        let mut names = std::iter::once(name.to_string()).chain(numbered);
        names.find(|name| !taken(name)).expect("a free number")
    }

    /// Saves each change that waits, so that the next change is its own
    /// undo step. A stroke that still waits for its texels saves at its end.
    fn save_edit(&mut self) {
        if self.globe.busy() {
            return;
        }
        self.pass_step_selection();
        // The undo or the redo that runs ends before the save.
        self.finish_step(true);
        let Some(session) = &mut self.session else {
            return;
        };
        match save_session(
            session,
            &mut self.doc,
            &mut self.globe,
            &mut self.pipeline,
            false,
        ) {
            Ok(()) => self.selection_before = self.step_selection(),
            Err(e) => self.status = format!("Could not save project: {e}"),
        }
    }

    /// Gives the session the selection from before and from after the
    /// change that waits, for its undo step.
    fn pass_step_selection(&mut self) {
        let after = self.step_selection();
        if let Some(session) = &mut self.session {
            session.set_step_selection(self.selection_before.clone(), after);
        }
    }

    /// Adds a raster layer with no painted tile and selects it. The device
    /// sets the limit of the face size. Returns `None` if the range of the
    /// values is empty or not finite, or if the face size is zero.
    fn new_raster(&mut self, spec: RasterSpec) -> Option<RasterId> {
        let bands = spec.bands()?;
        let face_size = spec.face_size.min(self.globe.max_face_size());
        if face_size == 0 {
            return None;
        }
        let height = spec.unit == HEIGHT_UNIT;
        // A height starts at `START_ELEVATION`. Each other layer starts at
        // the minimum of its range.
        let range = Elevation {
            min: bands.min(),
            max: bands.max(),
        };
        let start = match height {
            true => crate::globe::start_level(range),
            false => bands.level(bands.min()),
        };
        let mut map = Heightmap::new(face_size, start);
        map.bands = bands;
        let rock_cell = spec.rock_cell.filter(|_| height);
        map.load_rock(rock_cell.map(|cell| RockMap::new(face_size, cell)));
        let project = &mut self.doc.project;
        let id = project.add_raster(spec.name, face_size as u32, spec.unit, spec.min, spec.max);
        let raster = project.raster_mut(id).expect("the raster of the ID");
        session::sync_record(raster, &map);
        raster_style::store_raster_styles(project);
        self.globe.add_raster(id, map, height);
        self.select(Some(LayerRef::Raster(id)));
        Some(id)
    }

    /// Adds a raster layer with no painted tile, as one undo step, and
    /// selects it. Returns `None` if the range of the values is empty or
    /// not finite, or if the face size is zero.
    pub fn add_raster(&mut self, spec: RasterSpec) -> Option<RasterId> {
        self.add_raster_in(spec, None)
    }

    /// `add_raster`, with the layer in the collection of `choice`.
    pub fn add_raster_in(
        &mut self,
        spec: RasterSpec,
        choice: Option<&CollectionChoice>,
    ) -> Option<RasterId> {
        self.save_edit();
        let id = self.new_raster_in(spec, choice)?;
        self.save_edit();
        Some(id)
    }

    /// `new_raster`, with the layer in the collection of `choice`.
    fn new_raster_in(
        &mut self,
        spec: RasterSpec,
        choice: Option<&CollectionChoice>,
    ) -> Option<RasterId> {
        spec.bands()?;
        if spec.face_size.min(self.globe.max_face_size()) == 0 {
            return None;
        }
        self.begin_new_layer(choice);
        let id = self.new_raster(spec);
        self.end_new_layer();
        id
    }

    /// Adds a raster layer with the levels of an image, and selects it. The
    /// new layer and its levels are one undo step. Returns `None` while
    /// another import runs, or for a spec that `add_raster` refuses.
    pub fn add_raster_from(&mut self, spec: RasterSpec, source: Source) -> Option<RasterId> {
        self.add_raster_from_in(spec, source, None)
    }

    /// `add_raster_from`, with the layer in the collection of `choice`.
    pub fn add_raster_from_in(
        &mut self,
        spec: RasterSpec,
        source: Source,
        choice: Option<&CollectionChoice>,
    ) -> Option<RasterId> {
        if self.globe.importing() {
            return None;
        }
        self.import_note = None;
        self.save_edit();
        let id = self.new_raster_in(spec, choice)?;
        self.import_layer = Some(id);
        self.pad.layer = Some(LayerRef::Raster(id));
        if self.headless {
            // The new layer has its whole heightmap.
            self.pump_layers(true);
        }
        self.globe.start_import_into(Some(id), source);
        if self.headless {
            self.globe.wait_import();
        }
        self.poll_import();
        Some(id)
    }

    /// Moves the result of the read of the image to the form of a new
    /// raster layer. `block`: waits for it.
    pub fn poll_probe(&mut self, block: bool) {
        let Some(job) = &self.raster_probe else {
            return;
        };
        let Some(form) = &mut self.raster_form else {
            // The form closed, and the read ends with no result.
            self.raster_probe = None;
            return;
        };
        if let Some(result) = job.poll(block) {
            form.set_read(result);
            self.raster_probe = None;
        }
    }

    /// Adds a height layer in meters with the face size of the globe, and
    /// selects it.
    pub fn add_height(&mut self) -> RasterId {
        let name = self.raster_name(HEIGHT_NAME);
        let spec = RasterSpec::height(&name, self.globe.new_face_size());
        self.add_raster(spec).expect("the range of a height")
    }

    /// Removes a raster layer and its heightmap, as one undo step. Returns
    /// `false` if the project has no such layer.
    pub fn remove_raster(&mut self, id: RasterId) -> bool {
        self.save_edit();
        if !self.drop_raster(id) {
            return false;
        }
        self.sync_globe();
        self.save_edit();
        true
    }

    /// Removes a raster layer and its heightmap, with no save.
    fn drop_raster(&mut self, id: RasterId) -> bool {
        if self.doc.project.remove_raster(id).is_none() {
            return false;
        }
        self.globe.remove_raster(id);
        if self.pad.layer == Some(LayerRef::Raster(id)) {
            self.pad.layer = None;
        }
        true
    }

    /// Gives a raster layer a new name. A name with no letter changes
    /// nothing.
    pub fn rename_raster(&mut self, id: RasterId, name: &str) -> bool {
        let layer = self.doc.project.raster_layer(id).map(|layer| layer.id);
        layer.is_some_and(|layer| self.doc.rename_layer(layer, name))
    }

    /// Sets how much a raster layer hides the layers below it, from 0 to 1.
    pub fn set_raster_opacity(&mut self, id: RasterId, opacity: f32) -> bool {
        let set = self.doc.project.set_raster_opacity(id, opacity);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Sets how a raster layer mixes with the layers below it.
    pub fn set_raster_blend(&mut self, id: RasterId, blend: BlendMode) -> bool {
        let set = self.doc.project.set_raster_blend(id, blend);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// True if a change of the elevation range of a raster layer makes an
    /// undo step larger than the undo limit. Such a change has no undo step.
    /// The step has all the rock. It also has all the levels, but not if
    /// `RangeMode::Stretch` keeps each level: then the sea and the land have the
    /// same parts of the new range as of the old one.
    pub fn range_change_too_large(&self, id: RasterId, range: Elevation, mode: RangeMode) -> bool {
        let session = self.session.as_ref().filter(|_| self.file_log());
        let Some((session, raster)) = session.zip(self.doc.project.raster(id)) else {
            return false;
        };
        let rock = self.rock_step_bytes(session, id);
        let old = Elevation {
            min: raster.value_min,
            max: raster.value_max,
        };
        let levels = range_levels(old, range, mode);
        if levels.into_iter().eq(0..=u16::MAX) {
            return rock > session.undo_limit();
        }
        // The tiles in the main memory that the file does not hold yet.
        let memory = self.globe.raster_map(id).map_or(0, |map| {
            let texels = map.changed().count() * map.tile_size() * map.tile_size();
            2 * texels as u64
        });
        session.raster_tile_bytes(id).unwrap_or(0) + memory + rock > session.undo_limit()
    }

    /// True if a change of all the rock of a raster layer makes an undo step
    /// larger than the undo limit. Such a change has no undo step.
    pub fn rock_change_too_large(&self, id: RasterId) -> bool {
        let session = self.session.as_ref().filter(|_| self.file_log());
        session.is_some_and(|s| self.rock_step_bytes(s, id) > s.undo_limit())
    }

    /// The size of the undo step of a change of all the rock of a raster
    /// layer, in bytes.
    fn rock_step_bytes(&self, session: &Session, id: RasterId) -> u64 {
        // The tiles in the main memory that the file does not hold yet.
        let map = self.globe.raster_map(id);
        let memory: usize = map.map_or(0, |map| {
            let bytes = |key| map.rock().map_or(0, |rock| rock.tile_bytes(key));
            map.changed_rock().into_iter().map(bytes).sum()
        });
        session.rock_tile_bytes(id).unwrap_or(0) + memory as u64
    }

    /// The side of a rock cell of a raster layer, in texels. `None`: the rock
    /// layers are off.
    pub fn rock_detail(&self, id: RasterId) -> Option<usize> {
        match self.globe.raster_map(id) {
            Some(map) => map.rock().map(RockMap::cell_size),
            None => (self.doc.project.raster(id)?.rock.as_ref()).map(|rock| rock.cell as usize),
        }
    }

    /// Turns the rock layers of a height layer off with `None`, or on with
    /// cells of a size in `ROCK_CELLS`, as one undo step. A new size keeps the
    /// layers. A step that is larger than the undo limit goes, so such a
    /// change has no undo step. Returns whether the setting changed, or a text
    /// for the user.
    pub fn set_rock_detail(&mut self, id: RasterId, cell: Option<usize>) -> Result<bool, String> {
        let raster = self.height_layer(id)?;
        let old = self.rock_detail(id);
        if cell == old {
            return Ok(false);
        }
        self.check_idle(id)?;
        self.save_edit();
        // Only new rock and smaller cells need more memory.
        let more = cell.filter(|cell| old.is_none_or(|old| *cell < old));
        if let Some(map) = self.globe.raster_map_mut(id) {
            let fits = |cell| memory::fits(memory::rock_bytes(map, cell), memory::available());
            if !more.is_none_or(fits) {
                return Err(NO_ROCK_MEMORY.into());
            }
            map.set_rock_detail(cell);
            let record = self.doc.project.raster_mut(id).expect("checked above");
            session::sync_record(record, map);
        } else if let Some(cell) = cell.filter(|_| old.is_some()) {
            self.set_saved_rock(&raster, cell, more.is_some())?;
        } else {
            // New rock is plain and has no tiles. With the rock layers off,
            // the save removes the rock tiles from the file.
            let record = self.doc.project.raster_mut(id).expect("checked above");
            let n = record.face_size as usize;
            record.rock = cell.map(|cell| session::rock_record(&RockMap::new(n, cell)));
        }
        self.save_edit();
        self.touch();
        Ok(true)
    }

    /// Gives the rock of a layer cells of a new size. The layer has only its
    /// reduced heightmap in the main memory, so the whole heightmap comes from
    /// the file. `more`: the rock needs more memory than before.
    fn set_saved_rock(&mut self, raster: &Raster, cell: usize, more: bool) -> Result<(), String> {
        let failed = |e: StoreError| format!("Could not change the rock layers: {e}");
        let Some(session) = &mut self.session else {
            return Err("The layer has no file.".into());
        };
        let rock = session.rock_tile_bytes(raster.id).map_err(failed)?;
        if !memory::heightmap_fits(raster.face_size as usize, rock, memory::available()) {
            return Err(NO_ROCK_MEMORY.into());
        }
        let mut map = session.load_map(raster).map_err(failed)?;
        if more && !memory::fits(memory::rock_bytes(&map, cell), memory::available()) {
            return Err(NO_ROCK_MEMORY.into());
        }
        map.set_undo_steps(false);
        map.set_rock_detail(Some(cell));
        let project = &mut self.doc.project;
        let record = project.raster_mut(raster.id).expect("the layer has a file");
        session::sync_record(record, &map);
        let mut maps = self.globe.raster_maps();
        maps.push((raster.id, &mut map));
        let saved = session.flush(project, &mut maps);
        if saved.is_err()
            && let Some(record) = project.raster_mut(raster.id)
        {
            // The file still has the old rock.
            record.rock.clone_from(&raster.rock);
        }
        saved.map_err(failed)
    }

    /// The record of a height layer, or a text for the user.
    fn height_layer(&self, id: RasterId) -> Result<Raster, String> {
        let raster = self.doc.project.raster(id).filter(|r| is_height(r));
        let raster = raster.cloned();
        raster.ok_or_else(|| "The layer is not a height layer.".into())
    }

    /// An error with a text for the user while the brush, an import, or a load
    /// uses the raster layer.
    fn check_idle(&self, id: RasterId) -> Result<(), String> {
        if self.globe.busy() || self.globe.importing() {
            return Err("Wait for the brush to finish.".into());
        }
        if self.globe.loading_raster(id) {
            return Err(format!("{}.", block::Block::Loading.text()));
        }
        Ok(())
    }

    /// Changes the elevation range of a height layer as one undo step, with
    /// the levels, the base level, and the color stops. A step that is
    /// larger than the undo limit goes, so such a change has no undo step.
    /// Returns whether the range changed, or a text for the user.
    pub fn set_raster_range(
        &mut self,
        id: RasterId,
        range: Elevation,
        mode: RangeMode,
    ) -> Result<bool, String> {
        let raster = self.height_layer(id)?;
        if !range.is_valid() {
            return Err(range_error(range.min, range.max)
                .unwrap_or(NOT_A_NUMBER)
                .into());
        }
        if (raster.value_min, raster.value_max) == (range.min, range.max) {
            return Ok(false);
        }
        self.check_idle(id)?;
        self.save_edit();
        if let Some(map) = self.globe.raster_map_mut(id) {
            map.set_range(range, mode);
            map.mark_reset();
            let record = self.doc.project.raster_mut(id).expect("checked above");
            session::sync_record(record, map);
            raster_style::store_raster_styles(&mut self.doc.project);
            self.save_edit();
        } else {
            self.set_saved_range(&raster, range, mode)
                .map_err(|e| format!("Could not change the range: {e}"))?;
        }
        self.sync_globe();
        self.touch();
        Ok(true)
    }

    /// `set_raster_range` for a layer with only its reduced heightmap in the
    /// main memory: the whole heightmap comes from the file, and the globe
    /// gets a new reduced heightmap.
    fn set_saved_range(
        &mut self,
        raster: &Raster,
        range: Elevation,
        mode: RangeMode,
    ) -> Result<(), StoreError> {
        let Some(session) = &mut self.session else {
            return Err(StoreError::Corrupt("the layer has no file".into()));
        };
        let mut map = session.load_map(raster)?;
        map.set_range(range, mode);
        let project = &mut self.doc.project;
        let record = project.raster_mut(raster.id).expect("checked above");
        session::sync_record(record, &map);
        raster_style::store_raster_styles(project);
        let mut maps = self.globe.raster_maps();
        maps.push((raster.id, &mut map));
        session.flush(project, &mut maps)?;
        drop(map);
        let record = project.raster(raster.id).expect("checked above");
        let reduced = session.load_display_map(record)?;
        self.globe.set_reduced(raster.id, reduced);
        Ok(())
    }

    /// Sets how much an image layer hides the layers below it, from 0 to 1,
    /// on top of the alpha of each pixel.
    pub fn set_image_opacity(&mut self, id: ImageId, opacity: f32) -> bool {
        let set = self.doc.project.set_image_opacity(id, opacity);
        raster_style::store_image_styles(&mut self.doc.project);
        self.sync_globe();
        self.touch();
        set
    }

    /// Sets how an image layer mixes with the layers below it.
    pub fn set_image_blend(&mut self, id: ImageId, blend: BlendMode) -> bool {
        let set = self.doc.project.set_image_blend(id, blend);
        raster_style::store_image_styles(&mut self.doc.project);
        self.sync_globe();
        self.touch();
        set
    }

    /// Sets how a raster layer colors its values on the globe.
    pub fn set_raster_display(&mut self, id: RasterId, display: RasterDisplay) -> bool {
        let set = self.doc.project.set_raster_display(id, display);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Turns the smoothing of a raster layer on or off.
    pub fn set_raster_smoothing(&mut self, id: RasterId, on: bool) -> bool {
        let set = self.doc.project.set_raster_smoothing(id, on);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Turns the hillshade of a raster layer on or off.
    pub fn set_raster_hillshade(&mut self, id: RasterId, on: bool) -> bool {
        let set = self.doc.project.set_raster_hillshade(id, on);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Sets how much the hillshade of a raster layer hides its colors, from
    /// 0 to 1.
    pub fn set_raster_hillshade_opacity(&mut self, id: RasterId, opacity: f32) -> bool {
        let set = self.doc.project.set_raster_hillshade_opacity(id, opacity);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Turns the highlights of the hillshade of a raster layer on or off.
    pub fn set_raster_hillshade_highlights(&mut self, id: RasterId, on: bool) -> bool {
        let set = self.doc.project.set_raster_hillshade_highlights(id, on);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Sets the direction of the light of the hillshade of a raster layer,
    /// in degrees clockwise from north.
    pub fn set_raster_hillshade_azimuth(&mut self, id: RasterId, azimuth: f32) -> bool {
        let set = self.doc.project.set_raster_hillshade_azimuth(id, azimuth);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Sets the height of the light of the hillshade of a raster layer, in
    /// degrees above the ground.
    pub fn set_raster_hillshade_altitude(&mut self, id: RasterId, altitude: f32) -> bool {
        let set = self.doc.project.set_raster_hillshade_altitude(id, altitude);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Sets how much the hillshade of a raster layer makes the slopes
    /// steeper.
    pub fn set_raster_hillshade_exaggeration(&mut self, id: RasterId, exaggeration: f32) -> bool {
        let set = self
            .doc
            .project
            .set_raster_hillshade_exaggeration(id, exaggeration);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Sets the shade color of the hillshade of a raster layer.
    pub fn set_raster_hillshade_color(&mut self, id: RasterId, color: Rgb) -> bool {
        let set = self.doc.project.set_raster_hillshade_color(id, color);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Turns the lines of the stops of a raster layer on or off.
    pub fn set_raster_lines(&mut self, id: RasterId, on: bool) -> bool {
        let set = self.doc.project.set_raster_lines(id, on);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Turns the rivers of a raster layer on or off.
    pub fn set_raster_rivers(&mut self, id: RasterId, on: bool) -> bool {
        let set = self.doc.project.set_raster_rivers(id, on);
        self.sync_globe();
        set
    }

    /// Sets the minimum feature size of a raster layer, in points.
    pub fn set_raster_feature_size(&mut self, id: RasterId, points: f32) -> bool {
        let set = self.doc.project.set_raster_feature_size(id, points);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Sets the minimum feature size of a raster layer below sea level, in
    /// points.
    pub fn set_raster_sea_feature_size(&mut self, id: RasterId, points: f32) -> bool {
        let set = self.doc.project.set_raster_sea_feature_size(id, points);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Sets the depth below sea level over which the smoothing of a raster
    /// layer blends from the land size to the sea floor size, in the unit
    /// of the layer.
    pub fn set_raster_blend_depth(&mut self, id: RasterId, depth: f32) -> bool {
        let set = self.doc.project.set_raster_blend_depth(id, depth);
        raster_style::store_raster_styles(&mut self.doc.project);
        self.sync_globe();
        set
    }

    /// Sets the unit of the values of a raster layer. The unit of a height
    /// layer stays, and no other layer gets that unit.
    pub fn set_raster_unit(&mut self, id: RasterId, unit: &str) -> bool {
        let unit = unit.trim();
        let project = &mut self.doc.project;
        let height = project.raster(id).is_none_or(is_height);
        if height || unit == HEIGHT_UNIT {
            return false;
        }
        project.set_raster_unit(id, unit)
    }

    /// Moves a layer to this index of the order of the layer records. Index
    /// 0 is the bottom. The map frames draw in that order.
    pub fn move_layer(&mut self, id: LayerId, to: usize) -> bool {
        let moved = self.doc.move_layer(id, to);
        self.sync_globe();
        self.touch();
        moved
    }

    /// Moves a layer to index `to` of the list `shown`, a part of the order
    /// of the layer records. Each other layer keeps its place.
    pub fn move_layer_in(&mut self, id: LayerId, shown: &[LayerId], to: usize) -> bool {
        let moved = self.doc.move_in(id, shown, to);
        self.sync_globe();
        self.touch();
        moved
    }

    /// Moves a layer one place in the order of the layer records. `up` moves
    /// toward the top. Returns `false` at the end of the order.
    pub fn move_layer_by_one(&mut self, id: LayerId, up: bool) -> bool {
        let moved = self.doc.move_by_one(id, up);
        self.sync_globe();
        self.touch();
        moved
    }

    /// Removes a layer of each kind. A raster layer takes its heightmap, as
    /// one undo step.
    pub fn remove_layer(&mut self, id: LayerId) -> bool {
        match self.doc.layer(id).map(|layer| layer.kind) {
            Some(LayerKind::Raster(raster)) => self.remove_raster(raster),
            Some(LayerKind::Image(_)) => {
                self.save_edit();
                let removed = self.drop_layer(id);
                self.sync_globe();
                self.touch();
                self.save_edit();
                removed
            }
            Some(LayerKind::Vector(_)) => {
                let removed = self.drop_layer(id);
                self.sync_globe();
                self.touch();
                removed
            }
            None => false,
        }
    }

    /// Removes layers of each kind as one undo step. Returns the number of
    /// the removed layers.
    pub fn remove_layers(&mut self, ids: &[LayerId]) -> usize {
        self.save_edit();
        let removed = ids.iter().filter(|id| self.drop_layer(**id)).count();
        if removed > 0 {
            self.sync_globe();
            self.touch();
            self.save_edit();
        }
        removed
    }

    /// Gives rule `i` of the style of layer `layer` a new name. A blank name
    /// and a name that another rule of the style has do not apply. The
    /// legend entries of the rule move to the new name in the same undo
    /// step. Returns `true` if the name changed.
    pub fn rename_rule(&mut self, layer: LayerId, i: usize, name: &str) -> bool {
        let name = name.trim();
        let Some(entry) = self.doc.entry_mut(layer) else {
            return false;
        };
        let rules = &mut entry.style.style.rules;
        let names: Vec<String> = rules.iter().map(|r| r.name.clone()).collect();
        if i >= rules.len()
            || names[i] == name
            || !pad::rules::rule_name_free(&names, Some(i), name)
        {
            return false;
        }
        rules[i].name = name.to_owned();
        let old = (layer, names[i].clone());
        let pages = self.doc.project.atlas.pages.iter_mut();
        for item in pages.flat_map(|p| &mut p.furniture) {
            if let vale_store::Furniture::Legend(legend) = &mut item.item
                && let Some(entry) = legend.entries.remove(&old)
            {
                legend.entries.insert((layer, name.to_owned()), entry);
            }
        }
        self.touch();
        true
    }

    /// Removes a layer of each kind, with no save.
    fn drop_layer(&mut self, id: LayerId) -> bool {
        match self.doc.layer(id).map(|layer| layer.kind) {
            Some(LayerKind::Raster(raster)) => self.drop_raster(raster),
            Some(LayerKind::Image(image)) => {
                let removed = self.doc.project.remove_image(image).is_some();
                if self.pad.layer == Some(LayerRef::Image(image)) {
                    self.pad.layer = None;
                }
                removed
            }
            Some(LayerKind::Vector(_)) => {
                let removed = self.doc.remove_layer(id);
                if self.pad.layer == Some(LayerRef::Vector(id)) {
                    self.pad.layer = None;
                }
                removed
            }
            None => false,
        }
    }

    /// The record of the raster layer of the readout and of the bands
    /// panel: the selected raster layer if it is visible, or else the top
    /// visible raster layer.
    pub fn shown_raster(&self) -> Option<&Raster> {
        let project = &self.doc.project;
        let shows = |id: &RasterId| {
            let visible = project.raster_layer(*id).is_some_and(|layer| layer.visible);
            visible && self.globe.holds(*id)
        };
        let selected = self.selected_raster().filter(shows);
        let layers = project.drawn_layers().into_iter().rev();
        let top = || layers.filter_map(Layer::raster).find(shows);
        project.raster(selected.or_else(top)?)
    }

    /// The raster layer of the desktop style panel: the selected
    /// raster layer, or else the raster layer of the readout.
    pub fn panel_raster(&self) -> Option<&Raster> {
        let selected = self.selected_raster().filter(|id| self.globe.holds(*id));
        match selected {
            Some(id) => self.doc.project.raster(id),
            None => self.shown_raster(),
        }
    }

    /// The unit of the values of the raster layer of the readout. With no
    /// such layer, it is the meter.
    pub fn shown_unit(&self) -> &str {
        self.shown_raster().map_or(HEIGHT_UNIT, |r| r.unit.as_str())
    }

    /// A value of the raster layer of the readout as a text with its unit.
    pub fn value_text(&self, value: f64) -> String {
        let shown = self.shown_raster().map(|raster| raster.id);
        let map = shown.and_then(|id| self.globe.display_map(id));
        let bands = &map.unwrap_or(&self.globe.map).bands;
        crate::world::value_text(value, bands.max() - bands.min(), self.shown_unit())
    }

    /// The value under the cursor for the readout, with its unit. The value
    /// is that of the selected raster layer if it is visible, or else that
    /// of the top visible raster layer, with the name of that layer.
    pub fn readout_value(&self) -> Option<String> {
        let value = self.value_text(self.cursor_value?);
        let shown = self.shown_raster()?.id;
        if self.selected_raster() == Some(shown) {
            return Some(value);
        }
        let layer = self.doc.project.raster_layer(shown)?;
        Some(format!("{} {value}", layer.name))
    }

    /// Shows or hides a layer.
    pub fn set_layer_visible(&mut self, id: LayerId, visible: bool) {
        self.doc.set_visible(id, visible);
        self.sync_globe();
        self.touch();
    }

    /// Moves the settings of a map into a new map style, as one undo step.
    pub fn save_as_map_style(&mut self, map: MapId) -> Option<MapStyleId> {
        self.save_edit();
        let id = self.doc.save_as_map_style(map)?;
        self.touch();
        self.save_edit();
        Some(id)
    }

    /// Links a map to a map style, or unlinks it with `None`, as one undo
    /// step.
    pub fn set_map_style_link(&mut self, map: MapId, style: Option<MapStyleId>) {
        self.save_edit();
        if self.doc.link_map_style(map, style) {
            self.touch();
            self.save_edit();
        }
    }

    /// Deletes a map style, as one undo step. Each of its maps keeps its
    /// look.
    pub fn delete_map_style(&mut self, id: MapStyleId) {
        self.save_edit();
        if self.doc.delete_map_style(id) {
            self.touch();
            self.save_edit();
        }
    }

    /// Deletes map styles, as one undo step. Each of their maps keeps its
    /// look.
    pub fn delete_map_styles(&mut self, ids: &[MapStyleId]) {
        self.save_edit();
        let mut deleted = false;
        for id in ids {
            deleted |= self.doc.delete_map_style(*id);
        }
        if deleted {
            self.touch();
            self.save_edit();
        }
    }

    /// Turns a layer on or off in a map, as one undo step.
    /// The eye of the World workspace keeps its state.
    pub fn set_map_shown(&mut self, map: MapId, layer: LayerId, on: bool) {
        self.save_edit();
        if self.doc.set_shown(Target::Map(map), layer, on) {
            self.touch();
            self.save_edit();
        }
    }

    /// Runs `edit`, which edits the style of `layer` in the panel of the
    /// Layers tab of a frame of `map`. During `edit`, the layer has the style
    /// of the map, and `pad.page` is the page of that panel. A change goes to
    /// the map, and the globe style stays.
    pub fn edit_map_style(&mut self, map: MapId, layer: LayerId, edit: impl FnOnce(&mut AppState)) {
        let world_page = std::mem::replace(&mut self.pad.page, self.atlas.layer_page);
        let target = Target::Map(map);
        let base = self.doc.entry(layer).map(|e| e.style.clone());
        let shown = base
            .as_ref()
            .and_then(|_| self.doc.map_style(target, layer));
        if let (Some(shown), Some(entry)) = (&shown, self.doc.entry_mut(layer)) {
            entry.style = shown.clone();
        }
        edit(self);
        if let (Some(base), Some(shown), Some(entry)) = (base, shown, self.doc.entry_mut(layer)) {
            let edited = std::mem::replace(&mut entry.style, base);
            if edited != shown && self.doc.set_map_style(target, layer, &edited) {
                self.touch();
            }
        }
        self.atlas.layer_page = std::mem::replace(&mut self.pad.page, world_page);
    }

    /// Runs `edit`, which shows the raster editors of raster layer `layer`
    /// in the panel of the Layers tab of a frame of `map`. During `edit`,
    /// `pad.page` is the page of that panel, and the raster record and the
    /// bands of the globe hold the style of the map. The base comes back
    /// after `edit`, and a change goes to the map.
    pub fn edit_map_raster(
        &mut self,
        map: MapId,
        layer: LayerId,
        id: RasterId,
        edit: impl FnOnce(&mut AppState),
    ) {
        let world_page = std::mem::replace(&mut self.pad.page, self.atlas.layer_page);
        self.with_map_raster(map, layer, id, edit);
        self.atlas.layer_page = std::mem::replace(&mut self.pad.page, world_page);
    }

    fn with_map_raster(
        &mut self,
        map: MapId,
        layer: LayerId,
        id: RasterId,
        edit: impl FnOnce(&mut AppState),
    ) {
        use raster_style::{apply_symbolizer, symbolizer_of};
        // The record and the style of the layer take the live bands first.
        let Some(base_bands) = self.globe.bands_mut(id).map(|b| b.clone()) else {
            return;
        };
        let Some(record) = self.doc.project.raster_mut(id) else {
            return;
        };
        session::put_bands(record, &base_bands);
        raster_style::store_raster_styles(&mut self.doc.project);
        let base_text = self.doc.project.layer(layer).and_then(|l| l.style.clone());
        let Some(base) = self.doc.project.raster(id).map(symbolizer_of) else {
            return;
        };
        let target = Target::Map(map);
        let style = self.doc.map_style(target, layer);
        let Some(mut shown) = style.as_ref().and_then(|s| s.raster_symbolizer()).cloned() else {
            return;
        };
        if let Some(record) = self.doc.project.raster_mut(id) {
            apply_symbolizer(record, &shown, true);
            let bands = session::bands_of(record);
            // The stops of the bands are the stops that an edit compares.
            shown.stops = session::record_stops(bands.stops());
            shown.colors = bands.colors().to_vec();
            shown.names = bands.names().to_vec();
            if let Some(b) = self.globe.bands_mut(id) {
                *b = bands;
            }
        }

        edit(self);

        let Some(record) = self.doc.project.raster_mut(id) else {
            return;
        };
        let mut edited = symbolizer_of(record);
        if let Some(bands) = self.globe.bands_mut(id) {
            edited.stops = session::record_stops(bands.stops());
            edited.colors = bands.colors().to_vec();
            edited.names = bands.names().to_vec();
            *bands = base_bands;
        }
        apply_symbolizer(record, &base, true);
        self.doc.project.set_layer_style(layer, base_text);
        if edited != shown {
            if let Some(mut style) = style {
                style.set_raster_symbolizer(edited);
                if self.doc.set_map_style(target, layer, &style) {
                    self.touch();
                }
            }
            self.sync_globe();
        }
    }

    /// The look of a raster layer or an image layer: in the style of the
    /// layer, or in the style of `map`.
    pub fn look(&self, map: Option<MapId>, layer: LayerId) -> Option<Look> {
        let style = match map {
            Some(map) => self.doc.map_style(Target::Map(map), layer)?,
            None => self.doc.layer_style(layer)?,
        };
        if let Some(r) = style.raster_symbolizer() {
            return Some(Look {
                opacity: r.opacity,
                blend: r.blend,
                display: r.display,
            });
        }
        let i = style.image_symbolizer()?;
        Some(Look {
            opacity: i.opacity,
            blend: i.blend,
            display: RasterDisplay::default(),
        })
    }

    /// Sets the look of a raster layer or an image layer: in the globe
    /// style, or in the style of `map`.
    pub fn set_look(&mut self, map: Option<MapId>, layer: LayerId, look: Look) {
        let Some(l) = self.doc.project.layer(layer) else {
            return;
        };
        let (raster, image) = (l.raster(), l.image());
        let Some(map) = map else {
            let Some(old) = self.look(None, layer) else {
                return;
            };
            if let Some(id) = raster {
                if old.opacity != look.opacity {
                    self.set_raster_opacity(id, look.opacity);
                }
                if old.blend != look.blend {
                    self.set_raster_blend(id, look.blend);
                }
                if old.display != look.display {
                    self.set_raster_display(id, look.display);
                }
            } else if let Some(id) = image {
                if old.opacity != look.opacity {
                    self.set_image_opacity(id, look.opacity);
                }
                if old.blend != look.blend {
                    self.set_image_blend(id, look.blend);
                }
            }
            return;
        };
        let target = Target::Map(map);
        let Some(mut style) = self.doc.map_style(target, layer) else {
            return;
        };
        let symbolizers = style
            .style
            .rules
            .iter_mut()
            .flat_map(|r| &mut r.symbolizers);
        for symbolizer in symbolizers {
            match symbolizer {
                vale_style::Symbolizer::Raster(r) => {
                    r.opacity = look.opacity;
                    r.blend = look.blend;
                    r.display = look.display;
                    break;
                }
                vale_style::Symbolizer::Image(i) => {
                    i.opacity = look.opacity;
                    i.blend = look.blend;
                    break;
                }
                _ => {}
            }
        }
        if self.doc.set_map_style(target, layer, &style) {
            self.touch();
        }
    }

    /// The font family of the labels of `target`. `None` inside is the
    /// default font, and `None` outside is a target that is gone.
    pub fn font_of(&self, target: FontTarget) -> Option<Option<String>> {
        match target {
            FontTarget::Layer(id) => Some(self.doc.entry(id)?.style.label.font.clone()),
            FontTarget::Class(map, layer, i) => {
                let classes = self.doc.label_classes_in(Target::Map(map), layer);
                Some(classes.get(i)?.font.clone())
            }
            FontTarget::Edge(id, set) => {
                let frame = self.doc.project.atlas.frame(id)?;
                Some(set.of(&frame.graticule).font.clone())
            }
            FontTarget::Item(id, part) => {
                let rec = self.doc.project.atlas.furniture(id)?;
                Some(part.of(&rec.item)?.font.clone())
            }
            FontTarget::Grid(id) => Some(
                self.doc
                    .project
                    .atlas
                    .frame(id)?
                    .border
                    .grid_text
                    .font
                    .clone(),
            ),
        }
    }

    /// Runs `edit` on class `i` of `layer` in `map`. The map stores the
    /// classes of the layer from then on, with the default class if it had
    /// no classes of its own. Returns true if the class changed.
    pub fn edit_label_class(
        &mut self,
        map: MapId,
        layer: LayerId,
        i: usize,
        edit: impl FnOnce(&mut LabelClass),
    ) -> bool {
        let target = Target::Map(map);
        let mut classes = self.doc.label_classes_in(target, layer);
        let Some(class) = classes.get_mut(i) else {
            return false;
        };
        let before = class.clone();
        edit(class);
        if *class == before || !self.doc.set_label_classes(target, layer, &classes) {
            return false;
        }
        self.touch();
        true
    }

    /// Runs `edit` on the label weights of `layer` in `map`. Returns true if
    /// they changed.
    pub fn edit_weights(
        &mut self,
        map: MapId,
        layer: LayerId,
        edit: impl FnOnce(&mut vale_style::Weights),
    ) -> bool {
        let mut weights = self.doc.weights(map, layer);
        edit(&mut weights);
        if !self.doc.set_weights(map, layer, weights) {
            return false;
        }
        self.touch();
        true
    }

    /// `edit_label_class` as one undo step.
    pub fn label_class_step(
        &mut self,
        map: MapId,
        layer: LayerId,
        i: usize,
        edit: impl FnOnce(&mut LabelClass),
    ) {
        self.save_edit();
        if self.edit_label_class(map, layer, i, edit) {
            self.save_edit();
        }
    }

    /// Adds a label class to `map` for its first point layer, or else for
    /// its first line layer, as one undo step. Returns its layer and its
    /// place in the classes of the layer.
    pub fn add_label_class(&mut self, map: MapId) -> Option<(LayerId, usize)> {
        let layers = self.label_layers();
        let (layer, kind) = (layers.iter().find(|(_, k)| *k == GeometryKind::Point))
            .or_else(|| layers.first())
            .copied()?;
        let target = Target::Map(map);
        let taken: Vec<String> = (layers.iter())
            .flat_map(|(l, _)| self.doc.label_classes_in(target, *l))
            .map(|c| c.name)
            .collect();
        let name = (1..)
            .map(|n| format!("Class {n}"))
            .find(|n| !taken.contains(n))
            .expect("a free number");
        let priority = (self.doc.frame.entries.iter())
            .position(|e| e.layer == layer)
            .unwrap_or(0) as i32;
        let mut classes = self.doc.label_classes_in(target, layer);
        classes.push(LabelClass::new(&name, kind, priority)?);
        self.save_edit();
        self.doc.set_label_classes(target, layer, &classes);
        self.touch();
        self.save_edit();
        Some((layer, classes.len() - 1))
    }

    /// Deletes class `i` of `layer` in `map`, as one undo step. With no
    /// class left, the layer has no labels in the map.
    pub fn delete_label_class(&mut self, map: MapId, layer: LayerId, i: usize) {
        let target = Target::Map(map);
        let mut classes = self.doc.label_classes_in(target, layer);
        if i >= classes.len() {
            return;
        }
        classes.remove(i);
        self.save_edit();
        if self.doc.set_label_classes(target, layer, &classes) {
            self.touch();
            self.save_edit();
        }
    }

    /// Deletes the classes `(layer, i)` of `map`, as one undo step.
    pub fn delete_label_classes(&mut self, map: MapId, list: &[(LayerId, usize)]) {
        let target = Target::Map(map);
        let mut layers: Vec<LayerId> = list.iter().map(|(l, _)| *l).collect();
        layers.sort_by_key(|l| l.0);
        layers.dedup();
        self.save_edit();
        let mut any = false;
        for layer in layers {
            let mut places: Vec<usize> = (list.iter())
                .filter(|(l, _)| *l == layer)
                .map(|(_, i)| *i)
                .collect();
            places.sort_unstable();
            places.dedup();
            let mut classes = self.doc.label_classes_in(target, layer);
            for &i in places.iter().rev() {
                if i < classes.len() {
                    classes.remove(i);
                }
            }
            any |= self.doc.set_label_classes(target, layer, &classes);
        }
        if any {
            self.touch();
            self.save_edit();
        }
    }

    /// Moves class `i` of `layer` in `map` to the end of the classes of
    /// layer `to`, as one undo step. A placement that the feature type of
    /// `to` does not have becomes its default placement. Returns the new
    /// place of the class.
    pub fn move_label_class(
        &mut self,
        map: MapId,
        layer: LayerId,
        i: usize,
        to: LayerId,
    ) -> Option<usize> {
        if to == layer {
            return Some(i);
        }
        let kind = self.doc.layer(to)?.geometry()?;
        let placement = vale_style::LabelPlacement::default_for(kind)?;
        let target = Target::Map(map);
        let mut from = self.doc.label_classes_in(target, layer);
        if i >= from.len() {
            return None;
        }
        let mut class = from.remove(i);
        if !class.placement.fits(kind) {
            class.placement = placement;
            class.curve_limit = vale_style::curve_limit_for(placement);
        }
        let mut classes = self.doc.label_classes_in(target, to);
        classes.push(class);
        self.save_edit();
        self.doc.set_label_classes(target, layer, &from);
        self.doc.set_label_classes(target, to, &classes);
        self.touch();
        self.save_edit();
        Some(classes.len() - 1)
    }

    /// The vector layers, in the order of the Layers panel, with their
    /// feature types.
    pub fn label_layers(&self) -> Vec<(LayerId, GeometryKind)> {
        (self.doc.project.layers().iter())
            .filter_map(|l| Some((l.id, l.geometry()?)))
            .collect()
    }

    /// The label classes of `map` in priority order, highest first, with
    /// their layers and their places in the classes of their layers. Equal
    /// priorities keep the order of `label_layers`, then the order of the
    /// classes of the layer.
    pub fn label_class_list(&self, map: MapId) -> Vec<(LayerId, usize, LabelClass)> {
        let target = Target::Map(map);
        let mut list: Vec<(LayerId, usize, LabelClass)> = (self.label_layers().into_iter())
            .flat_map(|(layer, _)| {
                let classes = self.doc.label_classes_in(target, layer);
                classes
                    .into_iter()
                    .enumerate()
                    .map(move |(i, c)| (layer, i, c))
            })
            .collect();
        list.sort_by_key(|(_, _, c)| std::cmp::Reverse(c.priority));
        list
    }

    /// Moves the class at place `from` of `label_class_list` to place `to`,
    /// as one undo step. The priorities of the classes of the map follow the
    /// new order. A layer whose priorities change stores its classes in the
    /// map.
    pub fn reorder_label_classes(&mut self, map: MapId, from: usize, to: usize) {
        let target = Target::Map(map);
        let mut list = self.label_class_list(map);
        if from >= list.len() || to >= list.len() || from == to {
            return;
        }
        let moved = list.remove(from);
        list.insert(to, moved);
        let count = list.len();
        let mut layers: Vec<(LayerId, Vec<LabelClass>, bool)> = Vec::new();
        for (k, (layer, i, class)) in list.into_iter().enumerate() {
            let priority = (count - 1 - k) as i32;
            let at = match layers.iter().position(|(l, _, _)| *l == layer) {
                Some(at) => at,
                None => {
                    let classes = self.doc.label_classes_in(target, layer);
                    layers.push((layer, classes, false));
                    layers.len() - 1
                }
            };
            let (_, classes, changed) = &mut layers[at];
            if let Some(c) = classes.get_mut(i)
                && c.priority != priority
            {
                debug_assert_eq!(c.name, class.name);
                c.priority = priority;
                *changed = true;
            }
        }
        self.save_edit();
        let mut any = false;
        for (layer, classes, changed) in layers {
            any |= changed && self.doc.set_label_classes(target, layer, &classes);
        }
        if any {
            self.touch();
            self.save_edit();
        }
    }

    /// Removes the local changes of a layer in a map that links to a map
    /// style, as one undo step.
    pub fn reset_layer_to_map_style(&mut self, map: MapId, layer: LayerId) {
        self.save_edit();
        if self.doc.reset_layer_to_map_style(map, layer) {
            self.touch();
            self.save_edit();
        }
    }

    /// Moves the local changes of a map into its map style, as one undo
    /// step.
    pub fn update_map_style(&mut self, map: MapId) {
        self.save_edit();
        if self.doc.update_map_style(map) {
            self.touch();
            self.save_edit();
        }
    }

    /// Removes the local changes of a map, as one undo step.
    pub fn reset_to_map_style(&mut self, map: MapId) {
        self.save_edit();
        if self.doc.reset_to_map_style(map) {
            self.touch();
            self.save_edit();
        }
    }

    /// Makes a copy of the globe style the style of a layer in the target
    /// of a map, as one undo step.
    pub fn copy_globe_style(&mut self, map: MapId, layer: LayerId) {
        self.sync_raster_style(layer);
        self.save_edit();
        if self.doc.copy_globe_style(Target::Map(map), layer) {
            self.touch();
            self.save_edit();
        }
    }

    /// Makes a copy of the style of a layer in a map or a map style the
    /// globe style of the layer, as one undo step.
    pub fn copy_to_globe_style(&mut self, target: Target, layer: LayerId) {
        self.sync_raster_style(layer);
        self.save_edit();
        if !self.doc.copy_to_globe_style(target, layer) {
            return;
        }
        let raster = self.doc.project.layer(layer).and_then(|l| l.raster());
        if let Some(record) = raster.and_then(|id| self.doc.project.raster(id)) {
            let bands = session::bands_of(record);
            if let Some(live) = self.globe.bands_mut(record.id) {
                *live = bands;
            }
        }
        self.sync_globe();
        self.touch();
        self.save_edit();
    }

    /// True if the style of a layer in a target differs from the
    /// globe style.
    pub fn differs_from_globe(&self, target: impl Into<Target>, layer: LayerId) -> bool {
        self.doc.map_style(target, layer) != self.doc.layer_style(layer)
    }

    /// Puts the live bands of a raster layer into its record and its style.
    fn sync_raster_style(&mut self, layer: LayerId) {
        let Some(id) = self.doc.project.layer(layer).and_then(|l| l.raster()) else {
            return;
        };
        let Some(bands) = self.globe.bands_mut(id).map(|b| b.clone()) else {
            return;
        };
        if let Some(record) = self.doc.project.raster_mut(id) {
            session::put_bands(record, &bands);
            raster_style::store_raster_styles(&mut self.doc.project);
        }
    }

    /// Shows or hides a raster layer.
    pub fn set_raster_visible(&mut self, id: RasterId, visible: bool) {
        if let Some(layer) = self.doc.project.raster_layer(id).map(|layer| layer.id) {
            self.set_layer_visible(layer, visible);
        }
    }

    /// Selects a height layer that the globe shows, for an import or for
    /// the stroke test. This is the selected raster layer if it is a visible
    /// height layer, or else the first height layer, which becomes visible.
    /// A world with no height layer gets one. The new layer and the next
    /// edit of it are one undo step.
    pub fn select_height(&mut self) -> RasterId {
        self.select_height_in(None)
    }

    /// `select_height`, with a new layer in the collection of `choice`.
    pub fn select_height_in(&mut self, choice: Option<&CollectionChoice>) -> RasterId {
        let project = &self.doc.project;
        let height = |raster: &&Raster| is_height(raster) && self.globe.holds(raster.id);
        let visible = |raster: &&Raster| {
            let layer = project.raster_layer(raster.id);
            layer.is_some_and(|layer| layer.visible)
        };
        let selected = self.selected_raster().and_then(|id| project.raster(id));
        let selected = selected.filter(height).filter(visible);
        let first = project.rasters().iter().find(height);
        match selected.or(first).map(|raster| raster.id) {
            Some(id) => {
                self.set_raster_visible(id, true);
                self.select(Some(LayerRef::Raster(id)));
                id
            }
            None => {
                self.save_edit();
                let name = self.raster_name(HEIGHT_NAME);
                let spec = RasterSpec::height(&name, self.globe.new_face_size());
                (self.new_raster_in(spec, choice)).expect("the range of a height")
            }
        }
    }

    /// Gives the globe the heightmap of each raster layer that an undo or a
    /// redo put back, and takes away each heightmap with no raster layer.
    #[tracing::instrument(name = "app.restore_rasters", skip_all)]
    fn restore_rasters(&mut self) -> Result<(), StoreError> {
        let project = &self.doc.project;
        for id in self.globe.rasters() {
            if project.raster(id).is_none() {
                self.globe.remove_raster(id);
            }
        }
        let Some(session) = &self.session else {
            return Ok(());
        };
        let limit = self.globe.max_face_size();
        for raster in project.rasters() {
            let held = self.globe.holds(raster.id);
            if !held && raster.face_size as usize <= limit {
                let map = session.load_display_map(raster)?;
                add_loaded(&mut self.globe, raster, map);
            }
        }
        // A raster layer with only its reduced heightmap gets the record
        // and the tiles that the step put back in the file.
        let reduced: Vec<(RasterId, u16)> = self
            .globe
            .reduced_maps()
            .map(|(id, map)| (id, map.base()))
            .collect();
        for (id, base) in reduced {
            let Some(raster) = project.raster(id) else {
                continue;
            };
            if raster.base != base {
                self.globe
                    .set_reduced(id, session.load_display_map(raster)?);
            } else if let Some(bands) = self.globe.bands_mut(id) {
                let new = session::bands_of(raster);
                if *bands != new {
                    *bands = new;
                }
            }
        }
        for &(id, key) in &session.last_restored {
            let alone = self.globe.holds(id) && self.globe.raster_map(id).is_none();
            let Some(raster) = project.raster(id).filter(|_| alone) else {
                continue;
            };
            let (face, column, row) = (key.face as usize, key.column as usize, key.row as usize);
            let pixels = session.load_tile(raster.id, face, column, row)?;
            self.globe
                .restore_tile(id, face, column, row, pixels.as_deref());
        }
        Ok(())
    }

    /// While the Measure tool is the tool, undo and redo act on its path
    /// only.
    pub fn can_undo(&self) -> bool {
        if self.measuring() {
            return self.measure.can_undo();
        }
        match &self.session {
            Some(_) if self.globe.holding().is_some() => self.globe.can_undo(),
            Some(session) if self.file_log() => {
                !self.globe.busy() && !self.globe.streaming() && session.can_undo()
            }
            _ => self.globe.can_undo(),
        }
    }

    pub fn can_redo(&self) -> bool {
        if self.measuring() {
            return self.measure.can_redo();
        }
        match &self.session {
            Some(_) if self.globe.holding().is_some() => self.globe.can_redo(),
            Some(session) if self.file_log() => {
                !self.globe.busy() && !self.globe.streaming() && session.can_redo()
            }
            _ => self.globe.can_redo(),
        }
    }

    /// Puts back the world from before the last edit.
    pub fn undo(&mut self) {
        self.step(false);
    }

    /// Puts back the last edit that `undo` took away.
    pub fn redo(&mut self) {
        self.step(true);
    }

    #[tracing::instrument(name = "app.undo_step", skip_all)]
    fn step(&mut self, redo: bool) {
        if self.measuring() {
            if redo {
                self.measure.redo();
            } else {
                self.measure.undo();
            }
            return;
        }
        if self.stepping() {
            return;
        }
        self.commit_new_feature();
        self.commit_selection_form();
        let able = if redo {
            self.can_redo()
        } else {
            self.can_undo()
        };
        if !able {
            return;
        }
        // An undo discards the held stroke of the brush, or it takes back a
        // stroke of a held Mountains area. A redo paints that stroke again.
        if self.globe.holding().is_some() {
            if redo {
                self.globe.redo();
            } else {
                self.globe.undo();
            }
            return;
        }
        self.pass_step_selection();
        let file_log = self.file_log();
        let Some(session) = self.session.as_mut().filter(|_| file_log) else {
            if redo {
                self.globe.redo();
            } else {
                self.globe.undo();
            }
            return;
        };
        sync_reduced(&mut self.doc.project, &self.globe);
        let maps = &mut self.globe.raster_maps();
        match session.start_step(&mut self.doc.project, maps, redo) {
            Ok(()) => {
                self.finish_step(self.wait_steps);
            }
            Err(e) => self.step_failed(redo, &e),
        }
    }

    /// True while an undo or a redo runs on the thread of the file.
    pub fn stepping(&self) -> bool {
        self.session
            .as_ref()
            .is_some_and(|s| s.stepping().is_some())
    }

    /// Puts the result of the undo or the redo that ended into the world.
    /// With `wait`, it waits for the step. Returns `true` while the step
    /// runs.
    fn finish_step(&mut self, wait: bool) -> bool {
        let Some(session) = self.session.as_mut() else {
            return false;
        };
        let Some(redo) = session.stepping() else {
            return false;
        };
        let maps = &mut self.globe.raster_maps();
        let Some(result) = session.finish_step(&mut self.doc, maps, wait) else {
            return true;
        };
        let restored = session.restored_selection.take();
        match result.and_then(|_| self.restore_rasters()) {
            Ok(()) => {
                self.history += 1;
                // The thread can hold tiles from before the step.
                self.loader = None;
                if let Some(selection) = &restored {
                    self.restore_selection(selection);
                }
                self.selection_before = self.step_selection();
                self.sync_globe();
                // A layer can come back with other features under its ID.
                self.pipeline.reset();
                self.touch();
            }
            Err(e) => self.step_failed(redo, &e),
        }
        false
    }

    fn step_failed(&mut self, redo: bool, e: &StoreError) {
        let what = if redo { "Redo" } else { "Undo" };
        self.status = format!("{what} failed: {e}");
    }

    /// Call this in each frame, after the changes of the frame. It saves the
    /// project a short time after a change, and at once after a stroke or an
    /// import. With `hold`, a control is held, and its changes wait. It also
    /// writes the state for the next start. Returns the time to the next
    /// save.
    pub fn save_tick(&mut self, hold: bool, now: Instant) -> Option<Duration> {
        self.globe.set_memory_undo(!self.file_log());
        // A change waits for the undo or the redo that runs.
        if self.finish_step(self.wait_steps) {
            return Some(session::STEP_POLL);
        }
        // A new feature waits for its values.
        let hold = hold || self.new_feature.is_some();
        let resume_wait = self.resume_tick(hold, now);
        self.doc.store_styles();
        self.doc.fill_map_styles();
        let edits = self.edits();
        self.pass_step_selection();
        let session = self.session.as_mut()?;
        let saves = session.saves();
        let globe = &mut self.globe;
        let result = if edits != self.saved_edits {
            // The edit is one undo step, with no part of the next stroke.
            self.saved_edits = edits;
            save_session(session, &mut self.doc, globe, &mut self.pipeline, true).map(|()| None)
        } else {
            let project = &mut self.doc.project;
            let hold = hold || globe.busy();
            sync_reduced(project, globe);
            session.tick(project, &mut globe.raster_maps(), hold, now)
        };
        if session.saves() != saves {
            self.saved_at = Some(now);
        }
        let asking = matches!(self.browser.dialog, Some(Dialog::SourceChanged { .. }));
        // While the dialog asks which version stays, the changes wait.
        let due = !hold && !asking && session.write_back_due(now);
        let write_wait = session.write_back_in(now);
        let result = match result {
            // The project file gets a change that is some minutes old.
            Ok(wait) if due => self.write_back().map(|()| wait),
            result => result,
        };
        self.save_failed = result.is_err();
        // The next change starts from the selection of this frame.
        if self.session.as_ref().is_some_and(|s| !s.waits()) {
            self.selection_before = self.step_selection();
        }
        let wait = match result {
            Ok(wait) => wait,
            Err(e) => {
                self.status = format!("Could not save project: {e}");
                None
            }
        };
        let watch_wait = self.watch_source(hold, now);
        // The save mark turns for a short time after a save.
        let mark_wait = self
            .saved_at
            .and_then(|at| SAVE_MARK_TIME.checked_sub(now.saturating_duration_since(at)));
        let waits = [wait, resume_wait, mark_wait, write_wait, watch_wait];
        waits.into_iter().flatten().min()
    }

    /// Looks at the file of the open project in a sync service, one time in
    /// `SOURCE_WATCH`. If another device changed the file, the world opens
    /// again from the file, or a dialog asks which version stays. Returns
    /// the time to the next look.
    fn watch_source(&mut self, hold: bool, now: Instant) -> Option<Duration> {
        let source = self.session.as_ref()?.watched_source()?.to_path_buf();
        let since = self.watched_at.map(|at| now.saturating_duration_since(at));
        if let Some(wait) = since.and_then(|since| SOURCE_WATCH.checked_sub(since)) {
            return Some(wait).filter(|wait| !wait.is_zero());
        }
        if hold || self.opening.is_some() || self.stream.is_some() || self.globe.busy() {
            return Some(SOURCE_WATCH);
        }
        self.watched_at = Some(now);
        let session = self.session.as_ref()?;
        let asking = matches!(self.browser.dialog, Some(Dialog::SourceChanged { .. }));
        if self.files.availability(&source) == Availability::Stale {
            let _ = self.files.start_download(&source);
        } else if !session.source_changed() {
            // A write-back of the changes ends the question.
            if asking {
                self.browser.dialog = None;
            }
        } else if !asking {
            let name = self.doc.project.world.name.clone();
            let clean = !session.has_changes() && self.edits() == self.saved_edits;
            if clean && self.new_feature.is_none() {
                self.reload_from_source(false);
                self.status = format!("Updated {name} from another device");
            } else {
                self.browser.dialog = Some(Dialog::SourceChanged { name });
            }
        }
        Some(SOURCE_WATCH)
    }

    /// Opens the world of the open project again from its file, at the same
    /// view. `discard`: the changes that the file does not hold go away.
    fn reload_from_source(&mut self, discard: bool) {
        let view = self.resume_now().view;
        self.stream = None;
        let Some(session) = self.session.take() else {
            return;
        };
        let path = session
            .watched_source()
            .unwrap_or(session.path())
            .to_path_buf();
        // The working copy goes away before the new open makes it again.
        if discard {
            session.discard();
        } else {
            drop(session);
        }
        self.open_world_now(&path, view);
    }

    /// Marks the last save as failed, as a failed write does.
    #[doc(hidden)]
    pub fn fail_save(&mut self) {
        self.save_failed = true;
    }

    /// The state of the save, for the save mark. `None`: no project file is
    /// open.
    pub fn save_mark(&self, now: Instant) -> Option<SaveMark> {
        let session = self.session.as_ref()?;
        let turns = |at: Instant| now.saturating_duration_since(at) < SAVE_MARK_TIME;
        Some(if self.save_failed {
            SaveMark::Failed
        } else if session.waits() || self.saved_at.is_some_and(turns) || self.loader.is_some() {
            SaveMark::Saving
        } else {
            SaveMark::Saved
        })
    }

    /// Saves each change that waits and the state for the next start. A
    /// stroke that still waits for its texels stays open, and it saves at
    /// its end. The app calls this when it goes to the background.
    pub fn save_waiting(&mut self) -> Result<(), StoreError> {
        self.save_resume();
        let edits = self.edits();
        self.pass_step_selection();
        // The undo or the redo that runs ends before the save.
        self.finish_step(true);
        let Some(session) = &mut self.session else {
            return Ok(());
        };
        let globe = &mut self.globe;
        if globe.busy() {
            return Ok(());
        }
        self.saved_edits = edits;
        let saved = save_session(session, &mut self.doc, globe, &mut self.pipeline, false);
        // The system can stop the app in the background, so the project
        // file gets the working copy now.
        if saved.is_ok() {
            self.selection_before = self.step_selection();
        }
        let saved = saved.and_then(|()| self.write_back());
        self.save_failed = saved.is_err();
        saved
    }

    /// The save command. The app saves with no command, so the command
    /// saves only a change that still waits.
    pub fn save(&mut self, now: Instant) {
        if self.session.is_none() {
            return;
        }
        match self.save_waiting() {
            Ok(()) => {
                self.saved_at = Some(now);
                self.status = format!("Saved {}", self.doc.project.world.name);
            }
            Err(e) => self.status = format!("Could not save project: {e}"),
        }
    }

    /// The state that the next start puts back.
    fn resume_now(&self) -> Resume {
        let session = self
            .session
            .as_ref()
            .filter(|_| self.screen == Screen::Editor);
        let globe = &self.globe;
        // The start screen keeps the view for its theme. With no project,
        // the next start does not show the view.
        let project = session.map(|session| {
            let path = session.path();
            std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf())
        });
        Resume {
            project,
            view: Some(resume::View {
                workspace: self.workspace,
                world_view: globe.world_view,
                globe: globe.view,
                flat_spec: globe.flat.spec(),
                flat_center: globe.flat.center,
                flat_zoom: globe.flat.zoom,
                page: Some(self.atlas.page),
                map: self.globe_map,
                theme: self.desk.theme,
                recent_modes: std::array::from_fn(|i| self.desk.modes.recent.get(i).copied()),
                checks_before: self.globe_map.and(self.checks_before.clone()),
            }),
        }
    }

    /// Writes the state for the next start to the projects folder, if the
    /// folder does not hold it.
    pub fn save_resume(&mut self) {
        let Some(dir) = self.projects.state_dir() else {
            return;
        };
        let resume = self.resume_now();
        if self.resume.as_ref() != Some(&resume) {
            // The state is a convenience, so its error has no message.
            let _ = resume.write(dir);
            self.resume = Some(resume);
        }
        let tools = self.tools_now();
        if self.tools_saved.as_ref() != Some(&tools) {
            let _ = tools::write(dir, &tools);
            self.tools_saved = Some(tools);
        }
        let panels = self.pad.docks.text();
        if self.panels_saved.as_ref() != Some(&panels) {
            let _ = pad::panes::write(dir, &panels);
            self.panels_saved = Some(panels);
        }
        let desk = self.desk.docks.text();
        if self.desk_panels_saved.as_ref() != Some(&desk) {
            let _ = desk::docks::write(dir, &desk);
            self.desk_panels_saved = Some(desk);
        }
    }

    /// The text of the settings of the tools.
    fn tools_now(&self) -> String {
        let globe = &self.globe;
        self.tools.text(&globe.brush, &globe.line, &globe.snap)
    }

    /// Writes a change of the state for the next start, one time in
    /// `RESUME_DELAY` at most. With `hold`, a gesture moves the view, and the
    /// write waits. Returns the time to the write.
    fn resume_tick(&mut self, hold: bool, now: Instant) -> Option<Duration> {
        if hold
            || self.projects.state_dir().is_none()
            || (self.resume.as_ref() == Some(&self.resume_now())
                && self.tools_saved.as_ref() == Some(&self.tools_now())
                && self.panels_saved.as_ref() == Some(&self.pad.docks.text())
                && self.desk_panels_saved.as_ref() == Some(&self.desk.docks.text()))
        {
            return None;
        }
        let age = self.resume_at.map(|at| now.saturating_duration_since(at));
        if let Some(wait) = age.and_then(|age| RESUME_DELAY.checked_sub(age))
            && !wait.is_zero()
        {
            return Some(wait);
        }
        self.resume_at = Some(now);
        self.save_resume();
        None
    }

    /// Opens the project of the last run in the projects folder, at its last
    /// view. Call this one time, at the start.
    pub fn restore(&mut self) {
        let text = self.projects.state_dir().and_then(tools::read);
        if let Some(text) = text {
            let globe = &mut self.globe;
            let (tool, brush) = (&mut globe.tool, &mut globe.brush);
            let (line, snap) = (&mut globe.line, &mut globe.snap);
            self.tools.load(&text, tool, brush, line, snap);
            self.tools_saved = Some(text);
        }
        if let Some(text) = self.projects.state_dir().and_then(pad::panes::read) {
            self.pad.docks.load(&text);
            self.panels_saved = Some(self.pad.docks.text());
        }
        if let Some(text) = self.projects.state_dir().and_then(desk::docks::read) {
            self.desk.docks.load(&text);
            self.desk_panels_saved = Some(self.desk.docks.text());
        }
        let Some(resume) = self.projects.state_dir().and_then(Resume::read) else {
            return;
        };
        self.resume = Some(resume.clone());
        // A theme from the command line comes first.
        if let Some(view) = &resume.view
            && self.desk.theme == desk::Theme::default()
        {
            self.desk.theme = view.theme;
        }
        if let Some(view) = &resume.view
            && self.desk.modes.recent.is_empty()
        {
            self.desk.modes.recent = view.recent_modes.iter().flatten().copied().collect();
        }
        let Some(path) = resume.project.filter(|path| path.is_file()) else {
            return;
        };
        self.open_world_at(&path, resume.view);
    }

    /// True if `restore` will show the flat view or the pages of the atlas,
    /// which use the shaders of the flat view.
    pub fn restores_flat(&self) -> bool {
        let resume = self.projects.state_dir().and_then(Resume::read);
        let world = resume.filter(|r| r.project.as_ref().is_some_and(|path| path.is_file()));
        world.and_then(|r| r.view).is_some_and(|view| {
            view.workspace == Workspace::Atlas || view.world_view == crate::globe::WorldView::Flat
        })
    }

    /// Shows the open project at a view of an earlier run.
    fn show_view(&mut self, view: resume::View) {
        self.workspace = view.workspace;
        let globe = &mut self.globe;
        globe.world_view = view.world_view;
        globe.view = view.globe;
        globe.flat.set_spec(view.flat_spec);
        globe.flat.center = view.flat_center;
        globe.flat.zoom = view.flat_zoom;
        if let Some(page) = view
            .page
            .filter(|&p| self.doc.project.atlas.page(p).is_some())
        {
            self.atlas.page = page;
        }
        self.globe_map = view
            .map
            .filter(|&m| self.doc.project.atlas.map(m).is_some());
        self.checks_before = self.globe_map.and(view.checks_before);
    }

    /// True if the world has a raster layer.
    pub fn has_raster(&self) -> bool {
        !self.doc.project.rasters().is_empty()
    }

    /// Saves each change that waits and the picture of the globe to the
    /// project file. Returns `false` if the save failed. The world then
    /// stays open.
    pub fn save_now(&mut self) -> bool {
        // The file never gets the raw levels of a fit, or a new layer with
        // no heightmap.
        self.cancel_height_fit();
        self.commit_new_feature();
        self.pass_step_selection();
        // The undo or the redo that runs ends before the save.
        self.finish_step(true);
        let Some(session) = &mut self.session else {
            return true;
        };
        let globe = &mut self.globe;
        // The file gets each stroke that ended, and no part of a stroke that
        // still waits for its texels.
        if globe.busy() {
            globe.map.cancel_stroke();
        }
        let saved = save_session(session, &mut self.doc, globe, &mut self.pipeline, false);
        match saved.and_then(|()| self.write_back()) {
            Ok(()) => true,
            Err(e) => {
                self.status = format!("Could not save project: {e}. The world stays open.");
                false
            }
        }
    }

    /// Opens the session of a project file, with a working copy if the file
    /// is in a folder of iCloud Drive. `None`: the project goes into the
    /// document of the app.
    fn open_session(
        &mut self,
        path: &Path,
        doc: Option<&mut Document>,
    ) -> Result<Session, StoreError> {
        let doc = doc.unwrap_or(&mut self.doc);
        match self.projects.work_dir(path) {
            Some(dir) => Session::open_copy(path, &dir, self.files.as_ref(), doc),
            None => Session::open(path, doc),
        }
    }

    /// Gives each working copy of an earlier run to its project file. Call
    /// this one time, after the app has its folders.
    pub fn recover_projects(&mut self) {
        let Some(dir) = self.projects.all_work_dir() else {
            return;
        };
        let (saved, errors) = workcopy::recover(&dir, self.files.as_ref(), &workcopy::ValeProject);
        let name = |path: &PathBuf| {
            let stem = path.file_stem().unwrap_or_default();
            stem.to_string_lossy().into_owned()
        };
        if let Some(error) = errors.first() {
            self.status =
                format!("Could not restore unsaved changes from the last session: {error}");
        } else if let Some(path) = saved.first() {
            self.status = format!("Saved changes from the last session to \"{}\"", name(path));
        }
    }

    /// Writes the working copy of the open project to its project file.
    fn write_back(&mut self) -> Result<(), StoreError> {
        let Some(session) = &mut self.session else {
            return Ok(());
        };
        match session.write_back(self.files.as_ref()) {
            Ok(false) => Ok(()),
            Ok(true) => {
                let stem = session.path().file_stem().unwrap_or_default();
                self.status = format!(
                    "This world was changed on another device. Your version is saved as \"{}\".",
                    stem.to_string_lossy()
                );
                Ok(())
            }
            Err(e) => Err(e),
        }
    }

    /// Takes away the state of the UI that belongs to the last world.
    fn start_world(&mut self) {
        self.measure.reset();
        self.globe.section.clear();
        self.doc.frame.view = None;
        self.saved_edits = self.edits();
        self.history += 1;
        self.feature_selection.clear();
        self.selectable = select::Selectable::Active;
        self.selection_form = None;
        self.region = None;
        self.globe.region = false;
        self.atlas.suggestion = None;
        self.select(None);
        self.raster_form = None;
        self.import_note = None;
        self.export_note = None;
        self.image_import = None;
        self.image_note = None;
        self.image_tiles.clear();
        self.pad.layer = None;
        self.pad.add = false;
        self.pad.cards = Default::default();
        // A layer of the next world can have the ID of an old layer.
        self.pipeline = Pipeline::new();
        self.touch();
    }

    /// Opens a new project of this world. The file of the old world gets
    /// each change that waits, and then it stays as it is.
    fn new_world(&mut self, world: World) {
        if !self.save_now() {
            return;
        }
        self.stream = None;
        self.session = None;
        self.status = format!("Created {}", world.name);
        let dir = self.projects.new_world_dir();
        let path = dir.map(|dir| session::new_project_path(dir, &world.name));
        self.doc.set_project(Project::new(world));
        self.globe.clear();
        self.start_world();
        // The first step of a new world is a height layer.
        self.workspace = Workspace::Globe;
        self.pad.workspace = Workspace::Globe;
        self.pad.docks.world.open(pad::Panel::Layers);
        desk::docks::open(self, desk::docks::PanelId::Layers);
        if let Some(path) = path {
            match self.open_session(&path, None) {
                Ok(session) => self.session = Some(session),
                Err(e) => self.status = format!("Could not create file for new world: {e}"),
            }
        }
        self.show_world();
    }

    /// Shows the open world in the editor, and puts its file at the start of
    /// the recent list.
    fn show_world(&mut self) {
        self.screen = Screen::Editor;
        if let (Some(dir), Some(session)) = (self.projects.state_dir(), &self.session) {
            // The recent list is a convenience, so its error has no message.
            let _ = projects::push_recent(dir, session.path());
        }
    }

    /// Saves the open project, closes its file, and shows the start screen.
    /// If the save fails, the world stays open.
    pub fn show_projects(&mut self) {
        // The save can leave a message for the start screen.
        self.status.clear();
        if !self.save_now() {
            return;
        }
        self.stream = None;
        self.session = None;
        self.world_form = None;
        self.raster_form = None;
        self.image_import = None;
        self.screen = Screen::Browser;
        self.reload_projects();
    }

    /// Reads the projects folders again while a download runs, one time
    /// each second. It opens the world that waits for its download. Returns
    /// `true` while a download runs.
    pub fn poll_downloads(&mut self, now: Instant) -> bool {
        let downloading = |entry: &projects::Entry| entry.availability == Availability::Downloading;
        let browsing = self.screen == Screen::Browser;
        if self.waiting.is_none() && !(browsing && self.browser.entries.iter().any(downloading)) {
            self.browser.polled = None;
            return false;
        }
        let polled = self.browser.polled;
        if polled.is_some_and(|at| now.duration_since(at) < DOWNLOAD_POLL) {
            return true;
        }
        self.browser.polled = Some(now);
        if browsing {
            self.reload_projects();
        }
        if let Some(path) = self.waiting.as_ref().map(|w| w.path.clone()) {
            match self.files.availability(&path) {
                Availability::Here if path.is_file() => {
                    let view = self.waiting.take().and_then(|w| w.view);
                    self.open_world_at(&path, view);
                }
                Availability::Here => self.end_wait(),
                Availability::InCloud => {
                    let _ = self.files.start_download(&path);
                }
                Availability::Downloading | Availability::Stale => {}
            }
        }
        true
    }

    /// Stops the wait for a download. With no open world, the start screen
    /// shows.
    fn end_wait(&mut self) {
        self.waiting = None;
        if self.session.is_none() {
            self.show_projects();
        }
    }

    /// The name of the project file that waits for its download, and `true`
    /// if the device has an older version of it.
    pub fn waiting(&self) -> Option<(String, bool)> {
        let path = &self.waiting.as_ref()?.path;
        let stem = path.file_stem()?.to_string_lossy().into_owned();
        Some((stem, self.files.availability(path) == Availability::Stale))
    }

    /// Sets what the UI shows on Android: the system has a share sheet for the
    /// exports and the log, and a browser for the projects folder.
    pub fn set_android_host(&mut self) {
        self.file_buttons = false;
        self.share_exports = true;
        self.share_button = true;
        self.show_files = true;
    }

    /// Reads the projects folders again.
    pub fn reload_projects(&mut self) {
        self.browser.reload(&self.projects, self.files.as_ref());
    }

    /// The path and the name of the open project.
    pub fn open_project_entry(&self) -> Option<(PathBuf, String)> {
        let session = self.session.as_ref()?;
        let name = self.doc.project.world.name.clone();
        Some((session.path().to_path_buf(), name))
    }

    /// Runs the rename, the copy, or the delete of a project file. `Err`:
    /// the text for the user.
    fn project_action(&mut self, action: Action) -> Result<(), String> {
        let text = |e: StoreError| e.to_string();
        let open = self.session.as_ref().map(|s| s.path().to_path_buf());
        let is_open = |path: &Path| open.as_deref() == Some(path);
        match action {
            Action::RenameProject(path, name) => {
                let name = name.trim();
                if name.is_empty() {
                    return Err("Enter a name.".to_string());
                }
                if is_open(&path) {
                    // The next save writes the name, as one undo step.
                    self.doc.project.world.name = name.to_string();
                } else {
                    match self.projects.work_dir(&path) {
                        Some(dir) => {
                            projects::rename_synced(&path, name, &dir, self.files.as_ref())
                        }
                        None => projects::rename(&path, name),
                    }
                    .map_err(text)?;
                }
            }
            Action::CopyProject(path) => {
                if is_open(&path) && !self.save_now() {
                    return Err(self.status.clone());
                }
                let copy = match self.projects.work_dir(&path) {
                    Some(dir) => projects::copy_synced(&path, &dir, self.files.as_ref()),
                    None => projects::copy(&path),
                };
                let name = vale_store::summary(&copy.map_err(text)?);
                self.status = format!("Duplicated {}", name.map_err(text)?.name);
            }
            Action::DeleteProject(path) => {
                if is_open(&path) {
                    // The file goes away, so the last changes need no save.
                    if let Some(session) = self.session.take() {
                        session.discard();
                    }
                    self.screen = Screen::Browser;
                }
                projects::delete_synced(&path, self.files.as_ref()).map_err(text)?;
            }
            _ => {}
        }
        Ok(())
    }

    /// Acts on what the system told the app after the last frame. Call
    /// this in each frame.
    pub fn poll_system(&mut self) {
        // The system gives the folder each time the app comes to the front.
        // The sync service can have new files then.
        if let Some(dir) = self.system.take_cloud() {
            self.projects.set_cloud(dir);
            if self.screen == Screen::Browser {
                self.reload_projects();
            }
        }
        if self.system.take_low_memory() {
            self.free_caches();
        }
        if let Some(note) = self.system.take_file_note() {
            self.file_note = note.map(|note| (note, Instant::now()));
        }
        if self.system.take_projects_changed() && self.screen == Screen::Browser {
            self.reload_projects();
        }
        for path in self.system.take_opened() {
            self.open_external(&path);
        }
    }

    /// Opens the world of a project file that the system gave.
    fn open_external(&mut self, path: &Path) {
        let local = self.projects.dir(Location::Local).map(Path::to_path_buf);
        let (Some(local), None) = (local, self.projects.location_of(path)) else {
            self.open_world(path);
            return;
        };
        let stem = path.file_stem().unwrap_or_default().to_string_lossy();
        let to = session::new_project_path(&local, &stem);
        let files = self.files.as_ref();
        let copied = std::fs::create_dir_all(&local).and_then(|()| {
            files.with_access(path, &mut || {
                files.read(path, &mut |from| std::fs::copy(from, &to).map(drop))
            })
        });
        match copied {
            Ok(()) => self.open_world(&to),
            Err(e) => self.status = format!("Could not copy file: {e}"),
        }
    }

    /// Opens the world of a project file. The file of the old world gets
    /// each change that waits. If the file does not open, the old world
    /// stays open.
    fn open_world(&mut self, path: &Path) {
        self.open_world_at(path, None);
    }

    /// Opens the world of a project file, at a view of an earlier run. In a
    /// window, a thread reads the file, and `poll_open` shows the world.
    /// A project file in a sync service opens at its current version, so
    /// it waits for its download first.
    fn open_world_at(&mut self, path: &Path, view: Option<resume::View>) {
        let open = self.session.as_ref().is_some_and(|s| s.path() == path);
        if open {
            self.screen = Screen::Editor;
        }
        if open || self.opening.is_some() {
            return;
        }
        if self.files.availability(path) != Availability::Here {
            self.wait_for(path, view);
            return;
        }
        self.open_world_now(path, view);
    }

    /// Asks the sync service for the current version of a project file, and
    /// opens the world when it is on the device.
    fn wait_for(&mut self, path: &Path, view: Option<resume::View>) {
        match self.files.start_download(path) {
            Ok(()) => {
                self.waiting = Some(Waiting {
                    path: path.to_path_buf(),
                    view,
                });
                self.browser.polled = None;
            }
            Err(e) => {
                self.status = format!("Could not start download: {e}");
                // A device with no connection opens the version that it has.
                if self.files.availability(path) == Availability::Stale {
                    self.open_world_now(path, view);
                }
            }
        }
    }

    /// Opens the world of a project file with no look at the sync service.
    fn open_world_now(&mut self, path: &Path, view: Option<resume::View>) {
        if self.opening.is_some() || !self.save_now() {
            return;
        }
        self.stream = None;
        let times = OpenTimes::new();
        let work_dir = self.projects.work_dir(path);
        let doc = self.doc.clone();
        let faces = face_order(view.as_ref());
        let files = self.files.for_thread().filter(|_| !self.headless);
        let Some(files) = files else {
            let files = self.files.as_ref();
            let opened = open_project(path, work_dir.as_deref(), files, doc, times);
            let ok = opened.is_ok();
            self.end_open(opened, view);
            if ok {
                self.stream_now(faces);
            }
            return;
        };
        let (send, done) = mpsc::sync_channel(16);
        let stop = Arc::new(AtomicBool::new(false));
        let at = path.to_path_buf();
        let max_face = self.globe.max_face_size() as u32;
        let thread_stop = stop.clone();
        let thread = std::thread::spawn(move || {
            let opened = open_project(&at, work_dir.as_deref(), files.as_ref(), doc, times);
            let stream = opened.as_ref().ok().map(|opened| {
                let session = &opened.session;
                (session.database().to_path_buf(), session.rasters())
            });
            if send.send(OpenMsg::Opened(Box::new(opened))).is_err() {
                return;
            }
            let Some((database, mut rasters)) = stream else {
                return;
            };
            rasters.retain(|raster| raster.face_size <= max_face);
            let mut sink = |msg| send.send(OpenMsg::Stream(msg)).is_ok();
            Session::stream_display_maps(&database, &rasters, faces, &thread_stop, &mut sink);
        });
        self.opening = Some(Opening {
            path: path.to_path_buf(),
            view,
            done,
            stop,
            thread: Some(thread),
        });
    }

    /// Call this in each frame. It shows the world of a project file that a
    /// thread opened. Returns `true` while the thread reads the file.
    pub fn poll_open(&mut self) -> bool {
        let Some(opening) = &self.opening else {
            self.track_open();
            return false;
        };
        let opened = match opening.done.try_recv() {
            Ok(OpenMsg::Opened(opened)) => *opened,
            Ok(OpenMsg::Stream(_)) | Err(mpsc::TryRecvError::Disconnected) => Err(
                StoreError::Corrupt("the open of the file stopped".to_string()),
            ),
            Err(mpsc::TryRecvError::Empty) => return true,
        };
        let Some(opening) = self.opening.take() else {
            return false;
        };
        let ok = opened.is_ok();
        self.end_open(opened, opening.view);
        if ok {
            self.stream = Some(Stream {
                done: Some(opening.done),
                stop: opening.stop,
                thread: opening.thread,
                rows: 0,
                total: self.stream_rows(),
            });
        }
        false
    }

    /// The rows of tiles of the raster layers that load.
    fn stream_rows(&self) -> usize {
        let rasters = self.doc.project.rasters().iter();
        let loading = rasters.filter(|raster| self.globe.loading_raster(raster.id));
        let rows =
            |raster: &Raster| FACES * (raster.face_size as usize).div_ceil(vale_store::TILE_SIZE);
        loading.map(rows).sum()
    }

    /// Reads the raster layers that load on this thread, for a run with no
    /// window.
    fn stream_now(&mut self, faces: [usize; FACES]) {
        let Some(database) = self.session.as_ref().map(|s| s.database().to_path_buf()) else {
            return;
        };
        let rasters = self.doc.project.rasters().iter();
        let rasters: Vec<Raster> = rasters
            .filter(|raster| self.globe.loading_raster(raster.id))
            .cloned()
            .collect();
        let stop = AtomicBool::new(false);
        Session::stream_display_maps(&database, &rasters, faces, &stop, &mut |msg| {
            self.apply_streamed(msg);
            true
        });
    }

    /// Call this in each frame. It puts the blocks that came from the
    /// thread of the open into the raster layers, for a short time, or
    /// with `all` until the end of the stream. Returns `true` while the
    /// stream runs.
    pub fn pump_stream(&mut self, all: bool) -> bool {
        let started = Instant::now();
        loop {
            if self.stream_paused {
                return self.stream.is_some();
            }
            let Some(done) = self.stream.as_ref().and_then(|s| s.done.as_ref()) else {
                return false;
            };
            let msg = match all {
                true => done.recv().ok(),
                false => match done.try_recv() {
                    Ok(msg) => Some(msg),
                    Err(mpsc::TryRecvError::Empty) => return true,
                    Err(mpsc::TryRecvError::Disconnected) => None,
                },
            };
            let Some(OpenMsg::Stream(msg)) = msg else {
                self.stream = None;
                return false;
            };
            if let session::Streamed::Blocks { rows, .. } = &msg
                && let Some(stream) = &mut self.stream
            {
                stream.rows += rows;
            }
            if self.apply_streamed(msg) {
                self.stream = None;
                return false;
            }
            if !all && started.elapsed() > LOAD_TIME {
                return true;
            }
        }
    }

    /// Puts a message of the stream into the globe. Returns `true` at the
    /// end of the stream.
    fn apply_streamed(&mut self, msg: session::Streamed) -> bool {
        use session::Streamed;
        match msg {
            Streamed::Blocks { id, blocks, .. } => {
                let started = Instant::now();
                for block in &blocks {
                    self.globe.load_block(id, block);
                }
                if let Some(times) = &mut self.open_times {
                    times.apply += started.elapsed();
                }
                false
            }
            Streamed::Loaded(id, Ok(())) => {
                self.globe.end_loading(id);
                self.sync_globe();
                false
            }
            Streamed::Loaded(id, Err(e)) => {
                let name = self.doc.project.raster_layer(id).map(|l| l.name.clone());
                let name = name.unwrap_or_default();
                self.status = format!("Could not load {name}: {e}");
                false
            }
            Streamed::Done(read) => {
                if let Some(times) = &mut self.open_times {
                    times.read = read.read;
                    times.decode = read.decode;
                    times.reduce = read.work;
                    times.tiles = read.total;
                    times.loaded = Some(times.started.elapsed());
                }
                true
            }
        }
    }

    /// The part of the raster layers of a world that opens that came from
    /// the file. `None`: no layer loads.
    pub fn open_progress(&self) -> Option<f32> {
        let stream = self.stream.as_ref()?;
        Some((stream.rows as f32 / stream.total.max(1) as f32).min(1.0))
    }

    /// The name of the project file that a thread opens.
    pub fn opening(&self) -> Option<String> {
        let stem = self.opening.as_ref()?.path.file_stem()?;
        Some(stem.to_string_lossy().into_owned())
    }

    /// Shows the world of a project file that opened, or the error.
    /// Takes the time of the last steps of the last open, and writes the
    /// times to the log when each step is done.
    fn track_open(&mut self) {
        let Some(times) = self.open_times.as_mut().filter(|times| !times.done()) else {
            return;
        };
        let since = Some(times.started.elapsed());
        if times.shown.is_none() && self.globe.shown() {
            times.shown = since;
        }
        let loaded = times.loaded.is_some();
        if loaded && times.uploaded.is_none() && !self.globe.loading() {
            times.uploaded = since;
        }
        if loaded && times.rivers.is_none() && !self.globe.rivers_pending() {
            times.rivers = since;
        }
        if times.done() {
            crate::log_file::write(&times.to_string());
        }
    }

    fn end_open(&mut self, opened: Result<Opened, StoreError>, view: Option<resume::View>) {
        let Opened {
            session,
            doc,
            mut times,
            read,
        } = match opened {
            Ok(opened) => opened,
            Err(e) => {
                self.status = format!("Could not open world: {e}");
                return;
            }
        };
        self.doc = doc;
        self.atlas.clip = None;
        self.status = format!("Opened {}", self.doc.project.world.name);
        if let Some((_, warning)) = self
            .doc
            .missing_fonts(&self.font_families)
            .into_iter()
            .next()
        {
            self.status = format!("{}. {warning}", self.status);
        }
        let started = Instant::now();
        times.wait = started - read;
        self.open_streaming(&session.rasters());
        self.note_lost_rasters();
        self.session = Some(session);
        self.start_world();
        self.show_world();
        self.globe_map = None;
        self.checks_before = None;
        if let Some(view) = view {
            self.show_view(view);
        }
        times.globe = started.elapsed();
        self.open_times = Some(times);
    }

    /// The number of strokes of the brush and of edits of the vector tools.
    fn edits(&self) -> u64 {
        self.globe.edits() + self.line_edits
    }

    /// Builds the snap targets of the visible vector layers and of the color
    /// stops again if a layer changed. Only the layers that changed build
    /// again.
    pub fn refresh_targets(&mut self) {
        self.globe.snap.targets = self.target_set();
        self.globe.refresh_stops();
        let layers = self.doc.project.layers().iter();
        let vectors: Vec<&Layer> = layers
            .filter(|l| l.visible && l.geometry().is_some())
            .collect();
        let key = TargetsKey {
            layers: vectors.iter().map(|l| (l.id, l.features.len())).collect(),
            edits: self.edits(),
            history: self.history,
        };
        if self.targets_key.as_ref() == Some(&key) {
            return;
        }
        let ids: Vec<LayerId> = vectors.iter().map(|l| l.id).collect();
        let project = &self.doc.project;
        (self.layer_targets).retain(|id, _| project.layer(*id).is_some());
        let targets: Vec<_> = ids
            .into_iter()
            .filter_map(|id| self.layer_targets(id))
            .collect();
        let targets = (!targets.is_empty()).then(|| Arc::new(Targets::new(targets, Vec::new())));
        self.globe.set_targets(targets);
        self.targets_key = Some(key);
    }

    /// The layer that a stroke, a point, or a vertex move goes to: the
    /// selected vector or raster layer. An image layer has no snap targets,
    /// so it gives `None`.
    pub fn active_layer_id(&self) -> Option<LayerId> {
        match self.selected_layer? {
            LayerRef::Vector(id) => Some(id),
            LayerRef::Raster(id) => self.doc.project.raster_layer(id).map(|l| l.id),
            LayerRef::Image(_) => None,
        }
    }

    /// The snap targets of the active layer, with the visible layers only.
    pub fn target_set(&self) -> TargetSet {
        let mut set = TargetSet::default();
        let Some(active) = self.active_layer_id() else {
            return set;
        };
        let project = &self.doc.project;
        for (id, types) in project.snap_targets(active) {
            let Some(layer) = project.layer(id).filter(|l| l.visible) else {
                continue;
            };
            if let Some(raster) = layer.raster() {
                if types.stops {
                    set.stops.insert(raster);
                }
            } else if layer.geometry().is_some() {
                if types.vertices {
                    set.vertices.insert(id);
                }
                if types.edges {
                    set.edges.insert(id);
                }
            }
        }
        set
    }

    /// Sets the types that the layer `layer` snaps to in the layer
    /// `target`. The project file gets the change with no undo step.
    pub fn set_snap_target(&mut self, layer: LayerId, target: LayerId, types: SnapTypes) {
        if !self.doc.project.set_snap_target(layer, target, types) {
            return;
        }
        self.globe.snap.targets = self.target_set();
        if let Some(session) = &mut self.session
            && let Err(e) = session.save_snap_targets(&self.doc.project)
        {
            self.status = format!("Could not save project: {e}");
        }
    }

    /// Checks a collection on top of the globe's stack, or clears its
    /// check, as one undo step.
    pub fn check_collection(&mut self, id: CollectionId, on: bool) -> bool {
        self.save_edit();
        let changed = self.doc.project.check_collection(id, on);
        self.redraw_collections(changed);
        self.save_edit();
        changed
    }

    /// Moves a checked collection to index `to` of the globe's stack, as
    /// one undo step. Index 0 is the bottom.
    pub fn move_globe_collection(&mut self, id: CollectionId, to: usize) -> bool {
        self.save_edit();
        let moved = self.doc.project.move_globe_collection(id, to);
        self.redraw_collections(moved);
        self.save_edit();
        moved
    }

    /// Moves a layer to index `to` of a collection, as one undo step. Index
    /// 0 is the bottom. The layer also moves in the order of the layer
    /// records, directly above or below its new neighbor in the collection.
    pub fn move_in_collection(&mut self, id: CollectionId, layer: LayerId, to: usize) -> bool {
        let Some(before) = self.doc.project.collection(id).map(|c| c.layers.clone()) else {
            return false;
        };
        self.save_edit();
        let moved = self.doc.project.move_in_collection(id, layer, to);
        if moved {
            self.doc.move_in(layer, &before, to);
            self.sync_globe();
            self.touch();
        }
        self.save_edit();
        moved
    }

    /// Collapses a collection in the Layers panel, or expands it. The
    /// project file gets the change with no undo step.
    pub fn set_collapsed(&mut self, id: CollectionId, collapsed: bool) {
        if !self.doc.project.set_collapsed(id, collapsed) {
            return;
        }
        if let Some(session) = &mut self.session
            && let Err(e) = session.save_collapsed_collections(&self.doc.project)
        {
            self.status = format!("Could not save project: {e}");
        }
    }

    /// Adds an empty collection and checks it on top of the globe's stack,
    /// as one undo step. `None` if the name is blank or another collection
    /// has it.
    pub fn add_collection(&mut self, name: &str) -> Option<CollectionId> {
        self.save_edit();
        let id = self.doc.project.add_collection(name);
        if let Some(id) = id {
            self.doc.project.check_collection(id, true);
        }
        self.redraw_collections(id.is_some());
        self.save_edit();
        id
    }

    /// Adds a collection that holds `layer` and checks it on top of the
    /// globe's stack, as one undo step. `None` if the name is blank or
    /// another collection has it.
    pub fn add_collection_with(&mut self, name: &str, layer: LayerId) -> Option<CollectionId> {
        self.save_edit();
        let project = &mut self.doc.project;
        let id = project.add_collection(name);
        if let Some(id) = id {
            project.check_collection(id, true);
            project.set_in_collection(id, layer, true);
        }
        self.redraw_collections(id.is_some());
        self.save_edit();
        id
    }

    /// Renames a collection as one undo step. False if the name is blank,
    /// another collection has it, or nothing changes.
    pub fn rename_collection(&mut self, id: CollectionId, name: &str) -> bool {
        let same = |c: &Collection| c.name == name.trim();
        if self.doc.project.collection(id).is_none_or(same) {
            return false;
        }
        self.save_edit();
        let renamed = self.doc.project.rename_collection(id, name);
        self.save_edit();
        renamed
    }

    /// Removes a collection as one undo step. Each of its layers that is in
    /// no other collection goes into World. If the globe then checks no
    /// collection, it checks World, so that the Layers panel lists layers.
    pub fn delete_collection(&mut self, id: CollectionId) -> bool {
        self.save_edit();
        let shown = self.doc.project.globe_collections().contains(&id);
        let removed = self.doc.project.remove_collection(id);
        if removed && shown {
            let project = &mut self.doc.project;
            if project.globe_collections().is_empty() {
                let world = project.world_collection();
                project.check_collection(world, true);
            }
        }
        self.redraw_collections(removed);
        self.save_edit();
        removed
    }

    /// Sets the stack of collections of a map, as one undo step.
    pub fn set_map_stack(&mut self, map: MapId, ids: Vec<CollectionId>) -> bool {
        if self.doc.project.map_stack(map) == ids {
            return false;
        }
        self.save_edit();
        let changed = self.doc.project.set_map_stack(map, ids);
        self.redraw_collections(changed);
        self.save_edit();
        changed
    }

    /// Puts a collection on top of the stack of a map, as one undo step.
    pub fn add_map_collection(&mut self, map: MapId, id: CollectionId) -> bool {
        let mut stack = self.doc.project.map_stack(map);
        if stack.contains(&id) {
            return false;
        }
        stack.push(id);
        self.set_map_stack(map, stack)
    }

    /// Moves a collection of a map to index `to` of its stack, as one undo
    /// step. Index 0 is the bottom.
    pub fn move_map_collection(&mut self, map: MapId, id: CollectionId, to: usize) -> bool {
        let mut stack = self.doc.project.map_stack(map);
        let Some(from) = stack.iter().position(|c| *c == id) else {
            return false;
        };
        stack.remove(from);
        stack.insert(to.min(stack.len()), id);
        self.set_map_stack(map, stack)
    }

    /// Takes a collection out of the stack of a map, as one undo step. The
    /// last collection of a map stays.
    pub fn remove_map_collection(&mut self, map: MapId, id: CollectionId) -> bool {
        let mut stack = self.doc.project.map_stack(map);
        stack.retain(|c| *c != id);
        self.set_map_stack(map, stack)
    }

    /// Puts a layer in a collection or takes it out, as one undo step.
    pub fn set_in_collection(&mut self, id: CollectionId, layer: LayerId, on: bool) -> bool {
        self.save_edit();
        let changed = self.doc.project.set_in_collection(id, layer, on);
        self.redraw_collections(changed);
        self.save_edit();
        changed
    }

    /// Draws the globe again after a change to the collections.
    fn redraw_collections(&mut self, changed: bool) {
        if changed {
            self.sync_globe();
            self.touch();
        }
    }

    /// The snap targets of layer `id`, kept or new. A layer with the same
    /// stamp keeps its targets with no hash of its features.
    pub(crate) fn layer_targets(&mut self, id: LayerId) -> Option<Arc<LayerTargets>> {
        let layer = self.doc.project.layer(id)?;
        let stamp = TargetsStamp {
            edits: self.edits(),
            history: self.history,
            features: layer.features.len(),
        };
        let entry = match self.layer_targets.remove(&id) {
            Some((old, print, built)) if old == stamp => (stamp, print, built),
            kept => {
                let print = LayerTargets::fingerprint(layer);
                let built = match kept {
                    Some((_, old, built)) if old == print => built,
                    _ => Arc::new(LayerTargets::build(id, layer)),
                };
                (stamp, print, built)
            }
        };
        let built = entry.2.clone();
        self.layer_targets.insert(id, entry);
        Some(built)
    }

    /// One finger paints and draws: the setting "Paint with finger", or
    /// else the default of the device.
    pub fn finger_paints(&self) -> bool {
        let default = self.finger_first || self.globe.nav.no_pen;
        self.tools.finger_paints.unwrap_or(default)
    }

    /// True if the tool of the open workspace is the Measure tool.
    pub fn measuring(&self) -> bool {
        match self.workspace {
            Workspace::Globe => self.globe.measuring(),
            Workspace::Atlas => self.atlas.tool == atlas::AtlasTool::Measure,
        }
    }

    /// Clears the path of the Measure tool after a tool change away from
    /// it, a workspace switch, and a page change.
    pub fn sync_measure(&mut self) {
        let of = (self.workspace, self.atlas.page);
        if !self.measuring() || self.measure_of != of {
            self.measure.reset();
        }
        self.measure_of = of;
    }

    /// Chooses the Measure tool in the open workspace, with `path` as its
    /// path.
    pub fn start_measure(&mut self, path: Measure) {
        match self.workspace {
            Workspace::Globe => self.globe.tool = crate::globe::Tool::Measure,
            Workspace::Atlas => self.atlas.tool = atlas::AtlasTool::Measure,
        }
        self.measure = path;
        self.measure_of = (self.workspace, self.atlas.page);
    }

    /// Adds the last tap of the Measure tool to the path, or closes the
    /// path.
    pub fn poll_measure(&mut self) {
        let Some((at, dir)) = self.globe.take_measure_tap() else {
            return;
        };
        let globe = &self.globe;
        let project = |p: LonLat| globe.project(lonlat_to_dir(p[0], p[1]));
        let reach = measure::close_reach(globe.snap.distance);
        let point = globe.measure_point(dir);
        self.measure.tap(at, Some(point), project, reach);
    }

    /// The text of the readout of the Measure tool. With no points, or
    /// with another tool, the readout shows the place under the cursor.
    pub fn measure_readout(&self) -> Option<String> {
        let world = &self.doc.project.world;
        self.measuring()
            .then(|| self.measure.readout(world.radius_km, world.units))
            .flatten()
    }

    /// Puts the last stroke of the line tool or the polygon tool in the
    /// selected layer, or reshapes the feature that the stroke starts on.
    /// The next save makes it one undo step. A new feature becomes the
    /// selection.
    pub fn poll_line(&mut self) {
        let Some(stroke) = self.globe.take_line() else {
            return;
        };
        self.stop_erase();
        self.commit_new_feature();
        let Some(id) = self.selected_vector() else {
            return;
        };
        let Some(layer) = self.doc.project.layer(id) else {
            return;
        };
        if stroke.split {
            self.split_features(id, &stroke);
            return;
        }
        let settings = self.globe.line;
        let smoothing = settings.smoothing;
        if stroke.sweep {
            if layer.geometry() != Some(GeometryKind::Polygon) {
                return;
            }
            let (dirs, pressure) = (&stroke.dirs, &stroke.pressure);
            let size = settings.brush_size;
            let Some(sweep) = sweep::sweep(dirs, pressure, size, stroke.scale, smoothing) else {
                return;
            };
            // In Add, a stroke that touches no polygon is a new feature, so
            // the brush paints with no change of mode.
            let touched = match (stroke.mode, StrokeArea::of_sweep(&sweep, stroke.scale)) {
                (PolygonMode::New, _) | (_, None) => false,
                (mode, Some(area)) => self.combine_area(id, &area, mode, stroke.scale),
            };
            if stroke.mode != PolygonMode::Subtract && !touched {
                self.add_line_edit(id, sweep.geometry().map(LineEdit::New));
            }
            return;
        }
        if stroke.mode != PolygonMode::New {
            if layer.geometry() == Some(GeometryKind::Polygon) {
                self.combine_polygons(id, &stroke);
            }
            return;
        }
        if let Some(uuid) = stroke.reshape {
            // A stroke that does not end on the same ring of a polygon
            // changes nothing.
            // With shared borders, the polygons that share the replaced
            // part of the outline change too.
            let Some(feature) = layer.features.iter().find(|f| f.uuid() == uuid) else {
                return;
            };
            let others: Vec<&Feature> = match settings.reshape_shared {
                true => layer.features.iter().filter(|f| f.uuid() != uuid).collect(),
                false => Vec::new(),
            };
            let geometries: Vec<&vale_store::Geometry> =
                others.iter().map(|f| &f.geometry).collect();
            let (runs, scale) = (&stroke.runs, stroke.scale);
            let Some((shape, shared)) =
                reshape::reshape_shared(&feature.geometry, &geometries, runs, scale, smoothing)
            else {
                return;
            };
            let changes: Vec<(vale_store::Uuid, vale_store::Geometry)> =
                std::iter::once((uuid, shape))
                    .chain(
                        others
                            .iter()
                            .zip(shared)
                            .filter_map(|(f, g)| Some((f.uuid(), g?))),
                    )
                    .collect();
            let mut changed = false;
            for (uuid, g) in changes {
                changed |= self.doc.project.set_geometry(id, uuid, g);
            }
            if changed {
                self.line_edits += 1;
                self.pipeline.forget(id);
                self.touch();
            }
            return;
        }
        let edit = match layer.geometry() {
            Some(GeometryKind::Polygon) => {
                polygon::commit(&stroke.runs, stroke.scale, smoothing).map(LineEdit::New)
            }
            _ => {
                let globe = &self.globe;
                let map = globe
                    .fit_layer
                    .and_then(|id| globe.raster_map(id).or_else(|| globe.display_map(id)));
                let radius_m = self.doc.project.world.radius_km * 1000.0;
                let runs = match map {
                    Some(map) => {
                        let (features, scale) = (&layer.features, stroke.scale);
                        fit::fit_runs(map, features, &stroke.runs, scale, &settings, radius_m)
                    }
                    None => stroke.runs.clone(),
                };
                line::commit(&layer.features, &runs, stroke.scale, smoothing)
            }
        };
        self.add_line_edit(id, edit);
    }

    /// Makes the edit of a stroke in a layer. A new feature becomes the
    /// selection.
    fn add_line_edit(&mut self, id: LayerId, edit: Option<LineEdit>) {
        let project = &mut self.doc.project;
        let mut new = None;
        let done = match edit {
            Some(LineEdit::New(geometry)) => {
                let feature = Feature::new(geometry, Default::default());
                new = Some(feature.uuid());
                project.add_feature(id, feature)
            }
            Some(LineEdit::Extend { uuid, geometry }) => project.set_geometry(id, uuid, geometry),
            None => false,
        };
        let mut held = false;
        if done && let Some(uuid) = new {
            let new = crate::globe::select::FeatureRef { layer: id, uuid };
            self.set_feature_selection(vec![new]);
            held = self.start_new_feature(new, None);
        }
        if done {
            // The undo step of a held feature ends with its values.
            if !held {
                self.line_edits += 1;
            }
            self.pipeline.forget(id);
            self.touch();
        }
    }

    /// Splits each feature of a layer that a stroke crosses. Each part is a
    /// new feature with the attributes of its feature, in its place in the
    /// draw order. The selection does not limit the split, and the parts
    /// become the selection.
    fn split_features(&mut self, id: LayerId, stroke: &LineStroke) {
        let Some(split) = SplitStroke::new(&stroke.runs, stroke.scale, self.globe.line.smoothing)
        else {
            return;
        };
        let Some(layer) = self.doc.project.layer(id) else {
            return;
        };
        let parts: Vec<(vale_store::Uuid, Vec<Feature>)> = (layer.features.iter())
            .filter(|f| split.near(&f.geometry))
            .filter_map(|f| {
                let parts = split.split(&f.geometry)?;
                let new = parts
                    .into_iter()
                    .map(|g| Feature::new(g, f.attributes.clone()));
                Some((f.uuid(), new.collect()))
            })
            .collect();
        if parts.is_empty() {
            return;
        }
        let project = &mut self.doc.project;
        let mut selection = Vec::new();
        for (uuid, features) in parts {
            let new = features.iter().map(|f| crate::globe::select::FeatureRef {
                layer: id,
                uuid: f.uuid(),
            });
            let new: Vec<_> = new.collect();
            if project.replace_feature(id, uuid, features) {
                selection.extend(new);
            }
        }
        self.feature_selection = selection;
        self.line_edits += 1;
        self.pipeline.forget(id);
        self.touch();
    }

    /// Joins the area of a stroke of the polygon tool to a polygon, or cuts
    /// it out of polygons. Add changes the first polygon of the layer that
    /// the stroke reaches. Subtract changes each polygon of the layer that
    /// the stroke overlaps.
    fn combine_polygons(&mut self, id: LayerId, stroke: &LineStroke) {
        let Some(area) = StrokeArea::new(&stroke.runs, stroke.scale, self.globe.line.smoothing)
        else {
            return;
        };
        self.combine_area(id, &area, stroke.mode, stroke.scale);
    }

    /// Cuts the polygons of the selected layer by a Subtract stroke of the
    /// Polygon brush while the pen is down, so the stroke erases them. The
    /// cut goes to the pipeline, and the document does not change until
    /// `poll_line`.
    pub fn poll_erase(&mut self) {
        let id = self.selected_vector();
        let (Some(id), Some((dirs, pressure, scale))) = (id, self.globe.erase_stroke()) else {
            self.stop_erase();
            return;
        };
        let Some(layer) = self.doc.project.layer(id) else {
            return;
        };
        let Some(&first) = dirs.first() else {
            return;
        };
        let same = (self.erasing.as_ref())
            .is_some_and(|e| e.layer == id && e.first == first && e.asked <= dirs.len());
        if !same {
            self.eraser.cancel();
            self.pipeline.set_erase(None);
            let features = (layer.features.iter().enumerate())
                .filter(|(_, f)| matches!(f.geometry, vale_store::Geometry::Polygons(_)))
                .map(|(i, f)| (i, f.geometry.clone()))
                .collect();
            self.erasing = Some(Erasing {
                layer: id,
                features: Arc::new(features),
                first,
                asked: 0,
            });
        }
        let Some(erasing) = self.erasing.as_mut() else {
            return;
        };
        if !self.eraser.pending() && dirs.len() > erasing.asked {
            erasing.asked = dirs.len();
            let settings = &self.globe.line;
            self.eraser.request(sweep::Erase {
                samples: dirs.to_vec(),
                pressure: pressure.to_vec(),
                size: settings.brush_size,
                scale,
                smoothing: settings.smoothing,
                features: erasing.features.clone(),
            });
        }
        if let Some(cut) = self.eraser.poll() {
            let erase = MaskedLayer::erased(layer.features.len(), cut);
            self.pipeline.set_erase(Some((id, Arc::new(erase))));
        }
    }

    /// Ends the cut of a Subtract stroke of the Polygon brush.
    fn stop_erase(&mut self) {
        if self.erasing.take().is_some() {
            self.eraser.cancel();
            self.pipeline.set_erase(None);
        }
    }

    /// Joins an area to a polygon of a layer, or cuts it out of polygons,
    /// as `combine_polygons` does. Returns true if the area reaches or
    /// overlaps a polygon of the layer.
    fn combine_area(
        &mut self,
        id: LayerId,
        area: &StrokeArea,
        mode: PolygonMode,
        scale: f64,
    ) -> bool {
        let Some(layer) = self.doc.project.layer(id) else {
            return false;
        };
        let near: Vec<&Feature> = (layer.features.iter())
            .filter(|f| area.near(&f.geometry))
            .collect();
        let mut set = Vec::new();
        let mut removed = Vec::new();
        let mut touched = false;
        if mode == PolygonMode::Add {
            // A stroke that goes around a polygon reaches it at its end.
            let mut order: Vec<(usize, &Feature)> = (near.iter())
                .map(|f| (area.reaches(&f.geometry, scale).unwrap_or(usize::MAX), *f))
                .collect();
            order.sort_by_key(|(at, _)| *at);
            let added = order
                .iter()
                .find_map(|(_, f)| Some((f.uuid(), area.add(&f.geometry)?)));
            touched = added.is_some() || order.iter().any(|(at, _)| *at != usize::MAX);
            set.extend(added);
        } else {
            for f in near {
                match area.subtract(&f.geometry) {
                    Some(Some(g)) => set.push((f.uuid(), g)),
                    Some(None) => removed.push(f.uuid()),
                    None => continue,
                }
                touched = true;
            }
        }
        let project = &mut self.doc.project;
        let mut done = false;
        for (uuid, g) in set {
            done |= project.set_geometry(id, uuid, g);
        }
        if !removed.is_empty() {
            done |= project.remove_features(id, &removed) > 0;
            self.feature_selection
                .retain(|f| !removed.contains(&f.uuid));
        }
        if done {
            self.line_edits += 1;
            self.pipeline.forget(id);
            self.touch();
        }
        touched
    }

    /// The selected polygon that Subtract cuts with, and the other selected
    /// polygons. Subtract needs a key polygon and another selected polygon.
    fn subtract_parts(
        &self,
    ) -> Option<(
        crate::globe::select::FeatureRef,
        Vec<crate::globe::select::FeatureRef>,
    )> {
        let polygon = |f: &crate::globe::select::FeatureRef| {
            let layer = self.doc.layer(f.layer);
            let feature = layer.and_then(|l| l.features.iter().find(|x| x.uuid() == f.uuid));
            feature.is_some_and(|x| matches!(x.geometry, vale_store::Geometry::Polygons(_)))
        };
        let key = self.key_feature().filter(polygon)?;
        let others: Vec<crate::globe::select::FeatureRef> = (self.feature_selection.iter())
            .filter(|f| **f != key && polygon(f))
            .copied()
            .collect();
        (!others.is_empty()).then_some((key, others))
    }

    /// True if Subtract can cut: the key of the selection is a polygon, and
    /// another polygon is selected.
    pub fn can_subtract(&self) -> bool {
        self.subtract_parts().is_some()
    }

    /// Cuts the key polygon out of the other selected polygons, in any
    /// layer. The key does not change. A polygon that the cut covers goes
    /// away. The cut is one undo step.
    pub fn subtract_selection(&mut self) {
        let Some((key, others)) = self.subtract_parts() else {
            return;
        };
        let geometry = (self.doc.layer(key.layer))
            .and_then(|l| l.features.iter().find(|f| f.uuid() == key.uuid))
            .map(|f| &f.geometry);
        let Some(area) = geometry.and_then(|g| StrokeArea::of_polygons(g, self.globe.radius()))
        else {
            return;
        };
        let mut set = Vec::new();
        let mut removed = Vec::new();
        for f in others {
            let feature = (self.doc.layer(f.layer))
                .and_then(|l| l.features.iter().find(|x| x.uuid() == f.uuid));
            let Some(feature) = feature.filter(|x| area.near(&x.geometry)) else {
                continue;
            };
            match area.subtract(&feature.geometry) {
                Some(Some(g)) => set.push((f, g)),
                Some(None) => removed.push(f),
                None => {}
            }
        }
        let project = &mut self.doc.project;
        let mut layers = Vec::new();
        for (f, g) in set {
            if project.set_geometry(f.layer, f.uuid, g) {
                layers.push(f.layer);
            }
        }
        let mut gone = removed.clone();
        gone.sort_by_key(|f| f.layer);
        for chunk in gone.chunk_by(|a, b| a.layer == b.layer) {
            let uuids: Vec<_> = chunk.iter().map(|f| f.uuid).collect();
            if project.remove_features(chunk[0].layer, &uuids) > 0 {
                layers.push(chunk[0].layer);
            }
        }
        if layers.is_empty() {
            return;
        }
        self.feature_selection.retain(|f| !removed.contains(f));
        self.line_edits += 1;
        layers.sort();
        layers.dedup();
        for id in layers {
            self.pipeline.forget(id);
        }
        self.touch();
    }

    /// Changes the attribute schema of a vector layer. The undo step of a
    /// new feature ends first, and each change that waits saves first. A
    /// change that `change` makes is one undo step, and the project saves
    /// at once. Returns the result of `change`.
    pub fn edit_schema(&mut self, id: LayerId, change: impl FnOnce(&mut Document) -> bool) -> bool {
        self.commit_new_feature();
        self.save_edit();
        let changed = change(&mut self.doc);
        if changed {
            self.end_vector_edit(id);
        }
        changed
    }

    /// Ends the undo step of an edit of a vector layer and saves the
    /// project.
    fn end_vector_edit(&mut self, layer: LayerId) {
        self.pipeline.forget(layer);
        self.touch();
        self.line_edits += 1;
        // The next edit must not join this undo step.
        let edits = self.edits();
        self.pass_step_selection();
        // The undo or the redo that runs ends before the save.
        self.finish_step(true);
        let Some(session) = self.session.as_mut() else {
            return;
        };
        self.saved_edits = edits;
        match save_session(
            session,
            &mut self.doc,
            &mut self.globe,
            &mut self.pipeline,
            false,
        ) {
            Ok(()) => {
                self.saved_at = Some(std::time::Instant::now());
                self.selection_before = self.step_selection();
            }
            Err(e) => {
                self.save_failed = true;
                self.status = format!("Could not save project: {e}");
            }
        }
    }

    /// Marks the maps as needing a new compose.
    pub fn touch(&mut self) {
        self.map_generation += 1;
    }

    /// Starts the import of a new image layer from a PNG, TIFF, or PSD
    /// file. One such import runs at a time.
    pub fn start_image_import(&mut self, path: PathBuf) {
        if let Some(job) = &self.image_import {
            let name = file_name(&path);
            let text = format!("Cannot import {name}: {} is still importing", job.name);
            self.note_image(Note::new(text, true, None), None);
            return;
        }
        self.image_note = None;
        let id = self.doc.project.next_image_id();
        self.image_import = Some(ImageImport::start(path, id));
        self.image_collection = self.import_collection.take();
    }

    /// The text that tells how far the import of an image layer is.
    pub fn image_progress(&self) -> Option<String> {
        self.image_import.as_ref().map(ImageImport::progress)
    }

    fn note_image(&mut self, note: Note, layer: Option<ImageId>) {
        self.status = note.text.clone();
        self.image_note = Some((note, layer));
    }

    /// Moves the tiles of the import of an image layer into the project
    /// file, or into the main memory with no file. At the end, it adds the
    /// layer and its image as one undo step, and selects it. `block`: waits
    /// for the end. Without `block`, one call takes a short time.
    pub fn poll_image_import(&mut self, block: bool) {
        let start = Instant::now();
        while block || start.elapsed() < LOAD_TIME {
            let Some(job) = &mut self.image_import else {
                return;
            };
            let id = job.id;
            match job.next(block) {
                ImportStep::Wait => return,
                ImportStep::Tiles(tiles) => {
                    let written = match &mut self.session {
                        Some(session) => session.put_image_tiles(id, &tiles),
                        None => {
                            let tiles = tiles.into_iter();
                            let keyed = tiles.map(|(l, c, r, png)| ((id, l, c, r), png));
                            self.image_tiles.extend(keyed);
                            Ok(())
                        }
                    };
                    if let Err(e) = written {
                        let name = self.image_import.take().map(|job| job.name);
                        let text = format!("Cannot import {}: {e}", name.unwrap_or_default());
                        self.note_image(Note::new(text, true, None), None);
                    }
                }
                ImportStep::Done(info) => {
                    self.image_import = None;
                    self.add_image_layer(id, &info);
                }
                ImportStep::Failed(text) => {
                    self.image_import = None;
                    self.note_image(Note::new(text, true, None), None);
                }
            }
        }
    }

    /// Adds the image layer of an import with its tiles under `id`, as one
    /// undo step, and selects it.
    fn add_image_layer(&mut self, id: ImageId, info: &crate::image_layer::ImageInfo) {
        self.save_edit();
        if self.doc.project.next_image_id() != id {
            let text = format!("Cannot import {}: the project changed", info.name);
            self.note_image(Note::new(text, true, None), None);
            return;
        }
        let choice = self.image_collection.take();
        self.begin_new_layer(choice.as_ref());
        let project = &mut self.doc.project;
        let id = project.add_image(info.stem.clone(), info.width, info.height);
        self.end_new_layer();
        let project = &mut self.doc.project;
        if let Some(layer) = project.image_layer(id).map(|layer| layer.id) {
            let style = vale_style::LayerStyle::image().to_json();
            project.set_layer_style(layer, Some(style));
        }
        raster_style::store_image_styles(project);
        self.select(Some(LayerRef::Image(id)));
        self.pad.layer = Some(LayerRef::Image(id));
        self.touch();
        self.save_edit();
        let (text, warning) = info.message();
        self.note_image(Note::new(text, warning, None), Some(id));
    }

    /// Gives the copies of the visible images on the GPU their tiles, from
    /// the project file or from the main memory. Without `all`, one call
    /// reads tiles for a short time.
    pub fn pump_images(&mut self, all: bool) {
        let start = Instant::now();
        while all || start.elapsed() < LOAD_TIME {
            let Some((id, level, column, row)) = self.globe.image_request() else {
                return;
            };
            let blob = match &self.session {
                Some(session) => session.load_image_tile(id, level, column, row),
                None => Ok(self.image_tiles.get(&(id, level, column, row)).cloned()),
            };
            let tile =
                blob.and_then(|blob| blob.as_deref().map(vale_store::decode_tile).transpose());
            match tile {
                Ok(tile) => self.globe.give_image_tile(id, tile),
                Err(e) => {
                    self.status = format!("Could not load image: {e}");
                    self.globe.give_image_tile(id, None);
                }
            }
        }
    }

    /// Gives the detail maps of the map frames the tiles that the project
    /// file holds. A thread reads them. With `all`, the call waits for each
    /// tile that the frames need.
    pub fn pump_details(&mut self, all: bool) {
        let database = self.session.as_ref().map(|s| s.database().to_path_buf());
        let same = self.detail_reader.as_ref().map(|r| r.database()) == database.as_deref();
        if !same {
            let old = self.detail_reader.take();
            self.detail_reader = database.as_deref().map(session::DetailReader::new);
            let pending = old.map(|old| old.pending()).unwrap_or_default();
            for req in pending {
                if self.globe.wants_detail(&req) {
                    self.send_detail(req);
                }
            }
        }
        loop {
            if let Some(reader) = &self.detail_reader {
                reader.retain(|req| self.globe.wants_detail(req));
            }
            let reqs = self.globe.detail_requests();
            let asked = !reqs.is_empty();
            for req in reqs {
                self.send_detail(req);
            }
            let Some(reader) = &self.detail_reader else {
                if all && asked {
                    continue;
                }
                return;
            };
            let mut got = false;
            while let Some((req, result)) = reader.next(all) {
                got = true;
                let data = match result {
                    Ok(data) => Some(data),
                    Err(e) => {
                        self.status = format!("Could not load tiles: {e}");
                        None
                    }
                };
                self.globe.give_detail_tile(req, data);
            }
            if !all || !(asked || got) {
                return;
            }
        }
    }

    /// Sends a request of a detail tile to the thread. With no project
    /// file, or no record of the raster layer, the tile gets the base
    /// level.
    fn send_detail(&mut self, req: crate::globe::detail::DetailRequest) {
        let record = self.doc.project.raster(req.raster).cloned();
        match (&self.detail_reader, record) {
            (Some(reader), Some(record)) => reader.send(record, req),
            _ => self.globe.give_detail_tile(req, None),
        }
    }

    /// Tells the globe the map frames that draw in this UI frame, and the
    /// frame of the PDF export. The atlas calls it before it paints the
    /// frames.
    pub fn want_frames(&mut self, screen: Vec<crate::globe::FrameDraw>) {
        self.want_with_export(&screen);
        self.screen_frames = (self.frames, screen);
    }

    /// Tells the globe the raster layers of the masks of the map frames on
    /// the screen, so that the GPU has their texels.
    pub fn set_screen_mask_rasters(&mut self, rasters: Vec<vale_store::RasterId>) {
        self.mask_rasters.0 = rasters;
        self.send_mask_rasters();
    }

    /// Ends the frame of the PDF export.
    fn end_export_frame(&mut self) {
        self.export_frame = None;
        if !self.mask_rasters.1.is_empty() {
            self.mask_rasters.1.clear();
            self.send_mask_rasters();
        }
    }

    fn send_mask_rasters(&mut self) {
        let (screen, export) = &self.mask_rasters;
        let all = screen.iter().chain(export).copied().collect();
        self.globe.set_frame_mask_rasters(all);
    }

    /// The GPU keeps a copy of each raster layer and each image layer
    /// that the frames draw.
    fn want_with_export(&mut self, screen: &[crate::globe::FrameDraw]) {
        let mut frames = screen.to_vec();
        frames.extend(self.export_frame.clone());
        let rasters = frames.iter().flat_map(|f| f.rasters().map(|(id, _)| id));
        let images = frames.iter().flat_map(|f| f.images());
        self.globe
            .set_map_rasters(rasters.collect(), images.collect());
        self.globe.want_frames(&frames);
    }

    /// Moves the result of an import of a heightmap to the status text.
    pub fn poll_import(&mut self) {
        if let Some(result) = self.globe.take_import_result() {
            match &result {
                Ok(info) if self.globe.fitting().is_some() => {
                    if !self.open_height_fit(info.histogram.clone()) {
                        return;
                    }
                }
                // A refusal leaves the import that runs.
                _ if !self.globe.importing() && !self.end_pending_fit() => return,
                _ => {}
            }
            self.note_import(result);
        }
    }

    /// Reads the ramps and the recent colors of the folder of the state,
    /// if the folder changed.
    pub fn open_ramps(&mut self) {
        self.ramps.open(self.projects.state_dir());
        self.recent_colors.open(self.projects.state_dir());
    }

    /// Adds the colors of the blocks of a legend image to the ramps, and
    /// returns the name of the ramp and the number of colors.
    /// Adds an SVG file to the symbols of the project, and saves. The name
    /// of the symbol comes from the name of the file.
    fn add_symbol(&mut self, path: &Path) -> Result<String, String> {
        let name = file_name(path);
        let size = std::fs::metadata(path)
            .map_err(|e| format!("{name}: {e}"))?
            .len();
        if size > crate::document::MAX_SYMBOL_BYTES {
            return Err(format!("{name}: The file is larger than 1 MB"));
        }
        let svg = std::fs::read_to_string(path).map_err(|e| format!("{name}: {e}"))?;
        let stem = path.file_stem().and_then(|s| s.to_str()).unwrap_or("");
        let added = self
            .doc
            .add_symbol(stem, svg)
            .map_err(|e| format!("{name}: {e}"))?;
        self.save(Instant::now());
        Ok(added)
    }

    /// Uses these fonts for the labels.
    pub fn set_fonts(&mut self, mut fonts: Fonts) {
        self.font_families = fonts.families();
        self.fonts = fonts;
        self.map_generation += 1;
    }

    fn import_ramp(&mut self, path: &Path) -> Result<(String, usize), String> {
        let name = file_name(path);
        let image = image::open(path).map_err(|e| format!("{name}: {e}"))?;
        let image = image.to_rgb8();
        let (width, height) = (image.width() as usize, image.height() as usize);
        let pixels: Vec<[u8; 3]> = image.pixels().map(|p| p.0).collect();
        let colors = vale_terrain::swatches(width, height, &pixels);
        let max = vale_terrain::MAX_BANDS;
        match colors.len() {
            0 => return Err(format!("{name}: No color blocks found.")),
            n if n > max => {
                return Err(format!("{name}: {n} colors. The maximum is {max}."));
            }
            _ => {}
        }
        let count = colors.len();
        let stem = path.file_stem().map(|s| s.to_string_lossy().into_owned());
        self.open_ramps();
        let ramp = self
            .ramps
            .add(stem.as_deref().unwrap_or("Ramp"), colors)
            .map_err(|e| format!("{name}: {e}"))?;
        Ok((ramp, count))
    }

    /// Opens the editor of a new ramp, or of a custom ramp.
    fn new_ramp(&mut self, layer: Option<RasterId>, source: RampSource) {
        use crate::ramps::Draft;
        self.open_ramps();
        let draft = match source {
            RampSource::Blank => Some(Draft::new()),
            RampSource::Copy(index) => {
                let ramps = &self.ramps;
                ramps.list().get(index).map(|r| Draft::copy(r, ramps))
            }
            RampSource::Edit(index) => Draft::edit(index, &self.ramps),
            RampSource::Bands(id) => {
                let name = self.doc.project.raster_layer(id).map(|l| l.name.clone());
                let bands = self.globe.bands_mut(id);
                let bands = bands.map(|b| (b.colors().to_vec(), b.names().to_vec()));
                bands.map(|(colors, names)| {
                    let name = name.as_deref().unwrap_or("Ramp");
                    Draft::from_bands(name, &colors, &names, &self.ramps)
                })
            }
        };
        self.ramp_draft = draft.map(|d| crate::ramps::Draft { layer, ..d });
    }

    /// Adds the ramp in the editor to the ramps, or puts it in the place of
    /// the ramp that it edits, and closes the editor. A blank or taken name
    /// keeps the editor open.
    pub fn save_ramp_draft(&mut self) -> Result<(), String> {
        let Some(draft) = &self.ramp_draft else {
            return Err("No ramp to save.".to_owned());
        };
        if !draft.can_save(&self.ramps) {
            return Err("Enter a new name.".to_owned());
        }
        let (ramp, layer, editing) = (draft.to_ramp(), draft.layer, draft.editing);
        let count = ramp.colors.len();
        let saved = match editing {
            Some(index) => self.ramps.replace(index, ramp),
            None => self.ramps.add_ramp(ramp),
        };
        let note = match saved {
            Ok(name) => {
                self.ramp_draft = None;
                let verb = if editing.is_some() { "Saved" } else { "Added" };
                Note::new(format!("{verb} {name} ({count} colors)"), false, layer)
            }
            Err(e) => Note::new(e.to_string(), true, layer),
        };
        self.status = note.text.clone();
        let result = if note.warning {
            Err(note.text.clone())
        } else {
            Ok(())
        };
        self.ramp_note = Some(note);
        result
    }

    /// Gives the bands of a part of a raster layer the colors of a ramp.
    /// With `RampApply::Fit`, the layer keeps its stops. Otherwise, the part
    /// gets the number of bands of `RampApply::Make`, or the bands of
    /// `RampApply::Area`. With `window`, only the bands of the window in the
    /// part change, new bands spread from its lowest value to its highest
    /// value, and `RampApply::Area` uses the areas inside the frame.
    pub fn apply_ramp(
        &mut self,
        id: RasterId,
        index: usize,
        how: RampApply,
        part: vale_terrain::Part,
        window: Option<&pad::stops::FrameWindow>,
    ) -> Result<(), String> {
        let Some(ramp) = self.ramps.list().get(index).cloned() else {
            return Err("Ramp not found.".to_owned());
        };
        let colors = ramp.colors();
        let bins = match how {
            RampApply::Area { .. } => self.area_bins(id, window),
            _ => None,
        };
        let Some(bands) = self.globe.bands_mut(id) else {
            return Err("The layer has no color stops.".to_owned());
        };
        let count = bands.colors().len();
        let all = 0..count;
        let (range, lo, hi) = match window {
            Some(w) => (w.bands.clone(), w.lo, w.hi),
            None => (all, bands.min(), bands.max()),
        };
        let p = bands.part_bands(part);
        let replaced = range
            .end
            .min(p.end)
            .saturating_sub(range.start.max(p.start));
        let applied = match how {
            RampApply::Fit => bands
                .stretched_ramp(&colors, part, range)
                .ok_or_else(|| "No bands to color.".to_owned())?,
            RampApply::Make(made) => {
                if count - replaced + made > vale_terrain::MAX_BANDS {
                    return Err(TOO_MANY_BANDS.to_owned());
                }
                bands
                    .painted_count(&colors, part, range, (lo, hi), made)
                    .ok_or_else(|| format!("Range is too small for {made} bands."))?
            }
            RampApply::Area {
                count: made,
                round,
                interval,
                balance,
            } => {
                if count - replaced + made > vale_terrain::MAX_BANDS {
                    return Err(TOO_MANY_BANDS.to_owned());
                }
                let bins = bins.ok_or_else(|| "The layer has no areas.".to_owned())?;
                let area = vale_terrain::Area {
                    bins: &bins,
                    round,
                    interval,
                    balance,
                };
                bands
                    .painted_by_area(&colors, part, range, (lo, hi), made, &area)
                    .ok_or_else(|| format!("Range is too small for {made} bands."))?
            }
        };
        *bands = applied;
        self.globe.preview.selected = None;
        self.pad
            .color_page
            .close_in(pad::color_page::Host::Card(pad::raster::STOP_CARD));
        Ok(())
    }

    /// The area of each level bin of layer `id`, inside the shape of the
    /// frame of `window` if it shows the layer. Waits for the areas. The
    /// bins of a frame and of the world both divide the levels from 0 to
    /// `u16::MAX`, so they divide the same values.
    fn area_bins(
        &mut self,
        id: RasterId,
        window: Option<&pad::stops::FrameWindow>,
    ) -> Option<Vec<f64>> {
        let radius = self.doc.project.world.radius_km * 1000.0;
        let key = window.and_then(|w| {
            let record = self.doc.project.atlas.frame(w.frame)?;
            let spec = self.doc.projection(record.map);
            Some((w.frame, crate::areas::FrameKey::new(record, spec, radius)))
        });
        let map = self.globe.value_map(id)?;
        if let Some((frame, key)) = key
            && let Some(b) = self.areas.frame_bins_now(frame, id, key, map)
            && !b.is_empty()
        {
            return Some(b.bins.clone());
        }
        self.areas.bins_now(id, map).map(|b| b.to_vec())
    }

    /// Shows the result of an import of a heightmap.
    pub fn note_import(&mut self, result: ImportResult) {
        let layer = self.import_layer;
        let note = match result {
            Ok(info) => Note::new(info.message(), !info.two_to_one, layer),
            Err(text) => Note::new(text, true, layer),
        };
        self.status = note.text.clone();
        self.import_note = Some(note);
    }

    /// Moves the result of an export of the heightmap to the status text.
    pub fn poll_export(&mut self) {
        let Some(result) = self.globe.take_export_result() else {
            return;
        };
        let note = match result {
            Ok(info) => {
                let text = info.message();
                if self.share_exports {
                    self.share = vec![info.path];
                }
                self.raster_export_form = None;
                Note::new(text, false, self.export_layer)
            }
            Err(ExportError::Canceled(name)) => Note::new(
                format!("Canceled export of {name}"),
                false,
                self.export_layer,
            ),
            Err(ExportError::Failed(text)) => {
                if let Some(form) = &mut self.raster_export_form {
                    form.error = Some(text.clone());
                }
                Note::new(text, true, self.export_layer)
            }
        };
        self.status = note.text.clone();
        self.export_note = Some(note);
    }

    /// Starts a PDF export of `pages`. The document and the pages are a
    /// snapshot of the time that the export starts.
    fn start_pdf_export(
        &mut self,
        path: PathBuf,
        pages: Vec<vale_store::PageRecord>,
        options: ExportOptions,
    ) {
        if self.atlas_export.is_some() || self.color_export.is_some() {
            self.status = "An export is still in progress".to_string();
            return;
        }
        // The color keys show the bands of their frames as on the screen.
        atlas::update_key_levels(self, &pages, false, true);
        match PdfExport::new(self.doc.clone(), path, pages, options) {
            Ok(mut job) => {
                job.set_frame_levels(self.pipeline.frame_levels().clone());
                let side = self.globe.max_face_size().min(u32::MAX as usize) as u32;
                job.set_max_side(self.export_max_side.unwrap_or(side));
                let rasters = self.pipeline.rasters_mut();
                rasters.poll(true);
                job.set_rasters(rasters.frozen());
                self.atlas_export = Some(job);
                self.status = self.atlas_export_progress().unwrap_or_default();
                if self.headless {
                    while self.atlas_export.is_some() {
                        self.poll_atlas_export(None);
                    }
                }
            }
            Err(error) => self.status = format!("{error:#}"),
        }
    }

    /// The progress text of the PDF export that runs.
    pub fn atlas_export_progress(&self) -> Option<String> {
        let job = self.atlas_export.as_ref()?;
        let (page, count) = job.progress();
        Some(format!("Exporting page {page} of {count}"))
    }

    /// Composes the next page of a PDF export.
    pub fn poll_atlas_export(&mut self, ui: Option<&egui::Ui>) {
        let Some(mut job) = self.atlas_export.take() else {
            return;
        };
        match job.step() {
            ExportStep::More => {
                self.atlas_export = Some(job);
                self.status = self.atlas_export_progress().unwrap_or_default();
            }
            ExportStep::Capture(draw) => match self.serve_capture(&mut job, draw, ui) {
                CaptureResult::NoGpu => {
                    self.fail_export("A raster layer needs a GPU for export".to_string())
                }
                CaptureResult::Failed(error) => self.fail_export(error),
                CaptureResult::Split => self.atlas_export = Some(job),
                CaptureResult::Waiting => {
                    self.export_waits += 1;
                    self.atlas_export = Some(job);
                }
                CaptureResult::Sent => {
                    self.export_strips += 1;
                    self.atlas_export = Some(job);
                    self.status = self.atlas_export_progress().unwrap_or_default();
                }
            },
            ExportStep::Done(result) => self.end_atlas_export(&job, result),
        }
    }

    /// Runs one step of the exports while the app is in the background, where
    /// the GPU does not draw. Returns `false` if no export can go on there.
    /// An export that waits for the GPU goes on in the foreground.
    pub fn export_in_background(&mut self) -> bool {
        let mut more = false;
        if let Some(mut job) = self.atlas_export.take() {
            match job.step() {
                ExportStep::More | ExportStep::Capture(_) => {
                    more = !job.needs_gpu();
                    self.atlas_export = Some(job);
                }
                ExportStep::Done(result) => self.end_atlas_export(&job, result),
            }
        }
        // A worker thread writes the file of a raster layer. In colors, it
        // waits for the tiles of the GPU.
        self.globe.pump_export(false);
        more || (self.globe.exporting() && self.color_export.is_none())
    }

    fn end_atlas_export(&mut self, job: &PdfExport, result: anyhow::Result<PathBuf>) {
        let path = match result {
            Ok(path) => path,
            Err(error) => return self.fail_export(format!("{error:#}")),
        };
        self.end_export_frame();
        self.export_form = None;
        let files = job.files();
        self.status = if files.len() > 1 {
            let folder = path.parent().unwrap_or(&path);
            format!("Exported {} pages to {}", files.len(), folder.display())
        } else {
            format!("Exported {}", path.display())
        };
        if self.share_exports {
            self.share = files;
        }
    }

    /// Gives the GPU the capture of a frame or a strip that an export asks
    /// for. The globe draws one export frame at a time.
    fn serve_capture(
        &mut self,
        job: &mut dyn CaptureJob,
        draw: crate::globe::FrameDraw,
        ui: Option<&egui::Ui>,
    ) -> CaptureResult {
        let Some(ui) = ui else {
            return CaptureResult::NoGpu;
        };
        // The globe gets the frame of the export with the frames of the
        // screen. Without the atlas on the screen, it gets the frame of the
        // export in each UI frame.
        let new = self.export_frame.as_ref().map(|d| d.id) != Some(draw.id);
        self.export_frame = Some(draw.clone());
        let (at, screen) = &self.screen_frames;
        let atlas = at + 1 >= self.frames;
        if new || !atlas {
            let screen = if atlas { screen.clone() } else { Vec::new() };
            self.want_with_export(&screen);
        }
        // A frame that needs more tiles than the budget of the detail maps
        // draws in strips.
        if !self.globe.frame_fits(draw.id) && job.split_capture() {
            return CaptureResult::Split;
        }
        // The GPU keeps a copy of the raster layer of each mask. A mask of a
        // raster layer that the globe does not hold has no cover.
        let masks = job.capture_masks();
        let rasters: Vec<_> = masks.iter().map(|m| m.raster).collect();
        if rasters != self.mask_rasters.1 {
            self.mask_rasters.1 = rasters;
            self.send_mask_rasters();
        }
        let held = |m: &crate::globe::RasterMask| self.globe.holds(m.raster);
        let masks_ready = (masks.iter())
            .filter(|m| held(m))
            .all(|m| self.globe.mask_ready(&draw, m));
        if !self.globe.captures_ready() || !self.globe.frame_ready(&draw) || !masks_ready {
            return CaptureResult::Waiting;
        }
        let canvas = crate::globe::Canvas {
            background: egui::Color32::TRANSPARENT,
            pixels_per_point: job.pixel_ratio() as f32,
        };
        let mut callbacks = Vec::new();
        let mut covers = Vec::new();
        for (index, mask) in masks.iter().enumerate() {
            let capture = match self.globe.holds(mask.raster) {
                true => self
                    .globe
                    .capture_frame_mask(canvas, &draw, mask, index as u16),
                false => None,
            };
            covers.push(capture.map(|(callback, receiver)| {
                callbacks.push(callback);
                receiver
            }));
        }
        let Some(runs) = self.globe.capture_frame(canvas, draw) else {
            return CaptureResult::Failed("The GPU is not ready for raster export".to_string());
        };
        let runs = (runs.into_iter())
            .map(|run| {
                run.map(|(callback, receiver)| {
                    callbacks.push(callback);
                    receiver
                })
            })
            .collect();
        job.set_capture_receiver(runs, covers);
        for callback in callbacks {
            ui.painter()
                .add(eframe::egui_wgpu::Callback::new_paint_callback(
                    ui.max_rect(),
                    callback,
                ));
        }
        CaptureResult::Sent
    }

    /// Starts the export of a raster layer in its colors. The worker of the
    /// globe writes the tiles that `poll_color_export` draws.
    fn start_color_export(&mut self, id: RasterId, options: RasterExport, path: PathBuf) {
        let name = file_name(&path);
        let fail = |state: &mut Self, why: &str| {
            let text = format!("Cannot export {name}: {why}");
            state.globe.fail_export(text);
        };
        if self.globe.format.is_none() {
            return fail(self, "the colors need a GPU");
        }
        if self.atlas_export.is_some() || self.color_export.is_some() {
            return fail(self, "an export is still in progress");
        }
        let Some(raster) = self.doc.project.raster(id) else {
            return;
        };
        let size = options.size_for(raster.face_size as usize);
        let side = self.globe.max_face_size().min(u32::MAX as usize) as u32;
        let side = self.export_max_side.unwrap_or(side);
        let side = side.min(crate::atlas_export::MAX_SIDE);
        match ColorExport::to_file(&self.doc, id, &options, size, side) {
            Ok((mut job, bands)) => {
                job.edits = self.globe.raster_edits(id);
                let world = self.doc.project.world.clone();
                let started = self
                    .globe
                    .start_color_export(path, world, options, size, bands);
                self.color_export = started.then_some(job);
            }
            Err(why) => fail(self, &why),
        }
    }

    /// Draws the next tile of an export in colors. The worker ends the
    /// export, also after a cancel.
    pub fn poll_color_export(&mut self, ui: &egui::Ui) {
        let Some(mut job) = self.color_export.take() else {
            return;
        };
        ui.ctx().request_repaint();
        if !self.globe.exporting() {
            return self.end_export_frame();
        }
        let result = match self.globe.raster_edits(job.id()) == job.edits {
            true => match job.step() {
                ColorStep::More => Ok(true),
                ColorStep::Capture(draw) => match self.serve_capture(&mut job, draw, Some(ui)) {
                    CaptureResult::NoGpu => Err("the colors need a GPU".to_string()),
                    CaptureResult::Failed(error) => Err(error),
                    CaptureResult::Sent => {
                        self.export_strips += 1;
                        Ok(true)
                    }
                    CaptureResult::Split | CaptureResult::Waiting => Ok(true),
                },
                ColorStep::Done(_) => Ok(false),
                ColorStep::Failed(error) => Err(error),
            },
            false => Err("the layer changed".to_string()),
        };
        match result {
            Ok(true) => self.color_export = Some(job),
            Ok(false) => self.end_export_frame(),
            Err(why) => {
                job.fail(why);
                self.end_export_frame();
            }
        }
    }

    /// Ends an export that failed. The export form shows the error.
    fn fail_export(&mut self, error: String) {
        self.end_export_frame();
        if let Some(form) = &mut self.export_form {
            form.error = Some(error.clone());
        }
        self.status = error;
    }

    /// Stops the PDF export before it composes another page.
    pub fn cancel_atlas_export(&mut self) {
        let Some(job) = self.atlas_export.take() else {
            return;
        };
        self.end_export_frame();
        self.status = format!("Canceled export of {}", file_name(job.path()));
    }

    /// Ends the hand-off of the export files `paths` to the Files app or to
    /// the save dialog of Android. A cancelled hand-off removes the files and the text of the export.
    pub fn end_share(&mut self, event: ExportEvent, paths: &[PathBuf]) {
        match event {
            ExportEvent::Saved => {
                let place = if cfg!(target_os = "android") {
                    ""
                } else {
                    " to Files"
                };
                let text = match paths {
                    [path] => format!("Saved {}{place}", file_name(path)),
                    _ => format!("Saved {} files{place}", paths.len()),
                };
                self.status = text.clone();
                self.export_note = Some(Note::new(text, false, self.export_layer));
            }
            ExportEvent::Cancelled => {
                for path in paths {
                    let _ = std::fs::remove_file(path);
                }
                self.export_note = None;
                self.status.clear();
            }
        }
    }

    /// The file name of an export of a raster layer, from the name of the
    /// world.
    pub fn export_name(&self, ext: &str) -> String {
        let stem = session::export_stem(&self.doc.project.world.name);
        let stem = if stem.is_empty() { "raster" } else { &stem };
        format!("{stem}.{ext}")
    }

    /// The file name with no extension of an export of atlas pages, from
    /// the name of the world.
    pub fn export_stem(&self) -> String {
        let stem = session::export_stem(&self.doc.project.world.name);
        if stem.is_empty() {
            "atlas".to_string()
        } else {
            stem
        }
    }

    /// Starts the export of a raster layer to a GeoTIFF or PNG file. A layer that
    /// has only its reduced heightmap in the main memory gets its whole
    /// heightmap from the project file, so the file has the full detail.
    pub fn export_raster(&mut self, id: RasterId, path: PathBuf) {
        self.export_raster_with(id, None, path);
    }

    /// Starts the export of a raster layer with `options`. With no options,
    /// the export has the settings of the layer, and the extension of the
    /// path picks the format.
    pub fn export_raster_with(
        &mut self,
        id: RasterId,
        options: Option<RasterExport>,
        path: PathBuf,
    ) {
        self.export_layer = Some(id);
        if let Some(options) = options.filter(|o| o.content == Content::Colors) {
            self.start_color_export(id, options, path);
            return self.poll_export();
        }
        let project = &self.doc.project;
        let Some(raster) = project.raster(id) else {
            return;
        };
        let loaded = match &self.session {
            Some(session) if self.globe.raster_map(id).is_none() => {
                session.load_heights(raster).map(Some)
            }
            _ => Ok(None),
        };
        match loaded {
            Ok(loaded) => {
                let world = &project.world;
                let options = options.unwrap_or_else(|| {
                    let mut options = self.raster_export(id);
                    // A remembered format in the family of the extension
                    // stays. A path with no known extension keeps the
                    // remembered format.
                    let format = RasterFormat::from_path(&path, Some(options.format.bits()))
                        .or_else(|_| RasterFormat::from_path(&path, None));
                    options.format = format.unwrap_or(options.format);
                    options
                });
                self.globe
                    .start_export_of(path, world, Some(raster), options, loaded);
            }
            Err(e) => {
                let text = format!("Cannot export {}: {e}", file_name(&path));
                self.globe.fail_export(text);
            }
        }
        if self.headless {
            self.globe.wait_export();
        }
        self.poll_export();
    }

    /// The settings of the next export of the raster layer.
    pub fn raster_export(&self, id: RasterId) -> RasterExport {
        let face_size = self
            .doc
            .project
            .raster(id)
            .map_or(1, |r| r.face_size as usize);
        let settings = self.layer_exports.get(&id).cloned().unwrap_or_default();
        settings.resolve(face_size)
    }

    /// Opens the export form of the raster layer `id`.
    pub fn open_raster_export(&mut self, id: RasterId) {
        self.raster_export_form = raster_export_form::RasterExportForm::open(self, id);
    }

    /// True if the selected raster layer can go to a file now.
    pub fn can_export(&self) -> bool {
        let selected = self.selected_raster();
        let held = selected.is_some_and(|id| self.globe.holds(id));
        held && !self.globe.busy() && !self.globe.exporting()
    }

    /// Runs `OpenFiles`, `Export`, `ImportHeightmap`, `ExportHeightmap`, and
    /// `NewWorld`. The
    /// dialog actions belong to the host.
    pub fn run_action(&mut self, action: Action) {
        match action {
            Action::OpenFiles(paths) => {
                for path in paths {
                    let had_layers = !self.doc.frame.entries.is_empty();
                    let name = path
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                        .unwrap_or_else(|| path.display().to_string());
                    match self.doc.open_geojson(&path) {
                        Ok(ids) => {
                            if !had_layers {
                                self.doc.frame.view = None;
                            }
                            self.status = format!("Opened {name}: {} layers", ids.len());
                        }
                        Err(e) => self.status = format!("{name}: {e}"),
                    }
                }
                self.touch();
            }
            Action::Export(path) => {
                let page = atlas::open_page(self).clone();
                self.start_pdf_export(path, vec![page], ExportOptions::default());
            }
            Action::ExportAtlas(path) => {
                let pages = self.doc.project.atlas.pages.clone();
                self.start_pdf_export(path, pages, ExportOptions::default());
            }
            Action::ExportPages(spec, path) => {
                let pages: Vec<_> = (self.doc.project.atlas.pages.iter())
                    .filter(|page| spec.pages.contains(&page.id))
                    .cloned()
                    .collect();
                let path = match spec.is_folder() {
                    true => path.join(spec.file_name()),
                    false => path,
                };
                self.start_pdf_export(path, pages, spec.options());
            }
            Action::CancelExport => self.cancel_atlas_export(),
            Action::ImportHeightmap(path) => {
                self.import_note = None;
                // A second import gets its refusal from the globe, and the
                // first import keeps its layer.
                let choice = self.import_collection.take();
                let new = std::mem::take(&mut self.import_new_height);
                self.start_height_fit(path, new, choice.as_ref());
            }
            Action::ImportImageLayer(path) => {
                self.start_image_import(path);
                self.poll_image_import(self.headless);
                if self.headless {
                    self.pump_images(true);
                }
            }
            Action::ImportGeoJson(path) => {
                let name = file_name(&path);
                self.image_note = None;
                let choice = self.import_collection.take();
                let read = vale_import::geojson::read_file(&path).map(|imported| {
                    if imported.layers.is_empty() {
                        return Vec::new();
                    }
                    self.save_edit();
                    self.begin_new_layer(choice.as_ref());
                    let ids = self.doc.add_imported(imported);
                    self.end_new_layer();
                    ids
                });
                match read {
                    Ok(ids) if !ids.is_empty() => {
                        // The panel of the top new layer shows the result.
                        let id = ids[ids.len() - 1];
                        self.select(Some(LayerRef::Vector(id)));
                        self.pad.layer = Some(LayerRef::Vector(id));
                        self.status = format!("Imported {name}: {} layers", ids.len());
                    }
                    Ok(_) => {
                        let text = format!("Cannot import {name}: no features");
                        self.note_image(Note::new(text, true, None), None);
                    }
                    Err(e) => {
                        let text = format!("Cannot import {name}: {e}");
                        self.note_image(Note::new(text, true, None), None);
                    }
                }
                self.touch();
            }
            Action::RasterImage(path) => {
                if let Some(form) = &mut self.raster_form {
                    form.set_image(path.clone());
                    self.raster_probe = Some(ProbeJob::start(path));
                    self.poll_probe(self.headless);
                }
            }
            Action::ImportRamp(id, path) => {
                let note = match self.import_ramp(&path) {
                    Ok((name, count)) => {
                        let text = format!("Added {name} ({count} colors)");
                        Note::new(text, false, id)
                    }
                    Err(text) => Note::new(text, true, id),
                };
                self.status = note.text.clone();
                self.ramp_note = Some(note);
            }
            Action::NewRamp(layer, source) => self.new_ramp(layer, source),
            Action::SetFont(FontTarget::Layer(id), family) => {
                if let Some(entry) = self.doc.entry_mut(id) {
                    crate::fonts::set_font(&mut entry.style.label.font, &family);
                    self.touch();
                }
            }
            Action::SetFont(FontTarget::Class(map, layer, i), family) => {
                self.label_class_step(map, layer, i, |c| {
                    crate::fonts::set_font(&mut c.font, &family);
                });
            }
            Action::SetFont(FontTarget::Edge(id, set), family) => {
                atlas::edit_edge_labels(self, id, set, |e| {
                    crate::fonts::set_font(&mut e.font, &family);
                });
            }
            Action::SetFont(FontTarget::Item(id, part), family) => {
                atlas::edit_text(self, id, part, true, |s| {
                    crate::fonts::set_font(&mut s.font, &family);
                });
            }
            Action::SetFont(FontTarget::Grid(id), family) => {
                atlas::edit_grid_text(self, id, true, |t| {
                    crate::fonts::set_font(&mut t.font, &family);
                });
            }
            Action::AddSymbol(path) => {
                let note = match self.add_symbol(&path) {
                    Ok(name) => Note::new(format!("Added symbol {name}"), false, None),
                    Err(text) => Note::new(text, true, None),
                };
                self.status = note.text.clone();
                self.symbol_note = Some(note);
            }
            Action::ExportRaster(spec, path) => {
                self.export_note = None;
                if let Some(form) = &mut self.raster_export_form {
                    form.error = None;
                }
                self.export_raster_with(spec.id, Some(spec.export), path);
            }
            Action::CancelRasterExport => self.globe.cancel_export(),
            Action::ExportHeightmap(path) => {
                self.export_note = None;
                let project = &self.doc.project;
                match self.selected_raster().and_then(|id| project.raster(id)) {
                    Some(raster) => {
                        let id = raster.id;
                        self.export_raster(id, path);
                    }
                    None => {
                        let name = file_name(&path);
                        let text = format!("Cannot export {name}: no raster layer selected");
                        self.status = text.clone();
                        self.export_note = Some(Note::new(text, true, None));
                    }
                }
            }
            Action::NewWorld(world) => self.new_world(world),
            Action::OpenWorld(path) => self.open_world(&path),
            Action::OpenExternal(path) => self.open_external(&path),
            Action::RenameProject(..) | Action::CopyProject(_) | Action::DeleteProject(_) => {
                if let Err(text) = self.project_action(action) {
                    self.status = text;
                }
                self.reload_projects();
            }
            Action::ShowProjects => self.show_projects(),
            Action::Restart => settings_page::restart(self),
            Action::Save => self.save(Instant::now()),
            Action::Download(path) => {
                self.wait_for(&path, None);
                self.reload_projects();
            }
            Action::OpenThisCopy => {
                if let Some(waiting) = self.waiting.take() {
                    self.open_world_now(&waiting.path, waiting.view);
                }
            }
            Action::CancelWait => self.end_wait(),
            Action::UseOtherVersion => {
                self.browser.dialog = None;
                self.reload_from_source(true);
            }
            Action::KeepBoth => {
                self.browser.dialog = None;
                self.save_now();
            }
            Action::KeepVersion(path, keep) => {
                if let Err(e) = self.files.resolve(&path, keep) {
                    self.status = format!("Could not keep version: {e}");
                }
                self.reload_projects();
            }
            Action::ShowLog =>
            {
                #[cfg(not(any(target_os = "ios", target_os = "android")))]
                if let Err(e) = crate::log_file::show() {
                    self.status = format!("Could not show log: {e}");
                }
            }
            Action::OpenDialog
            | Action::ExportDialog(_)
            | Action::ImportHeightmapDialog
            | Action::RasterImageDialog
            | Action::ImageLayerDialog
            | Action::GeoJsonDialog
            | Action::ImportRampDialog(_)
            | Action::AddSymbolDialog
            | Action::PickFont(_)
            | Action::ShareLog(_)
            | Action::ShowFiles
            | Action::ExportRasterDialog(_)
            | Action::OpenProjectDialog => {}
        }
    }
}

/// Draws the screen that shows while a thread opens a project file.
fn draw_opening(ui: &mut egui::Ui, state: &mut AppState) {
    let name = state.opening().unwrap_or_default();
    draw_wait(ui, state, &format!("Opening {name}…"), None, &[]);
}

/// Draws the screen that shows while a project waits for its download.
fn draw_waiting(ui: &mut egui::Ui, state: &mut AppState) {
    let (name, on_device) = state.waiting().unwrap_or_default();
    let text = format!("Downloading {name}…");
    let mut buttons = Vec::new();
    if on_device {
        buttons.push((browser::OPEN_THIS_COPY, Action::OpenThisCopy));
    }
    buttons.push(("Cancel", Action::CancelWait));
    let hint = on_device.then_some(browser::WAIT_HINT);
    draw_wait(ui, state, &text, hint, &buttons);
}

/// Draws a screen with a spinner, a line of text, a hint, and buttons.
fn draw_wait(
    ui: &mut egui::Ui,
    state: &mut AppState,
    text: &str,
    hint: Option<&str>,
    buttons: &[(&str, Action)],
) {
    let mut controls = std::mem::take(&mut state.pad.controls);
    controls.clear();
    // The test harness puts a margin around the UI. See `browser::draw`.
    let screen = ui.ctx().viewport_rect();
    ui.scope_builder(egui::UiBuilder::new().max_rect(screen), |ui| {
        ui.set_clip_rect(screen);
        let pad = state.layout == Layout::Pad;
        let (fill, color, font) = if pad {
            (pad::theme::canvas(), pad::theme::mute(), pad::theme::body())
        } else {
            let style = ui.style();
            (
                style.visuals.panel_fill,
                style.visuals.weak_text_color(),
                egui::TextStyle::Body.resolve(style),
            )
        };
        ui.painter().rect_filled(screen, 0.0, fill);
        let size = if pad { 32.0 } else { 24.0 };
        let gap = if pad { 16.0 } else { 12.0 };
        let center = screen.center();
        let spinner = egui::Rect::from_center_size(
            center - egui::vec2(0.0, (size + gap) / 2.0),
            egui::vec2(size, size),
        );
        let spinner_color = if pad { pad::theme::accent() } else { color };
        ui.put(
            spinner,
            egui::Spinner::new().size(size).color(spinner_color),
        );
        let label = egui::RichText::new(text).font(font.clone()).color(color);
        let label = egui::Label::new(label).selectable(false);
        let mut below = egui::Rect::from_center_size(
            center + egui::vec2(0.0, size / 2.0 + gap / 2.0),
            egui::vec2(screen.width(), size),
        );
        ui.put(below, label);
        if let Some(hint) = hint {
            below = below.translate(egui::vec2(0.0, size));
            let hint = egui::RichText::new(hint).font(font).color(color);
            ui.put(below, egui::Label::new(hint).selectable(false));
        }
        let width = if pad { 280.0 } else { 200.0 };
        let row = if pad { pad::widgets::panel_row() } else { 24.0 };
        let mut top = below.bottom() + gap;
        for (name, action) in buttons {
            let rect = egui::Rect::from_min_size(
                egui::pos2(center.x - width / 2.0, top),
                egui::vec2(width, row),
            );
            let clicked = ui
                .scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
                    if pad {
                        pad::widgets::button_row(ui, &mut controls, name, true).clicked()
                    } else {
                        let button = egui::Button::new(*name).min_size(rect.size());
                        ui.add(button).clicked()
                    }
                })
                .inner;
            if clicked {
                state.actions.push(action.clone());
            }
            top += row + gap / 2.0;
        }
    });
    state.pad.controls = controls;
}

/// Draws the whole UI.
#[tracing::instrument(name = "app.draw", skip_all)]
pub fn draw(ui: &mut egui::Ui, state: &mut AppState) {
    draw_layout(ui, state);
    crate::keyboard::keep_field(ui.ctx());
}

fn draw_layout(ui: &mut egui::Ui, state: &mut AppState) {
    let regions = vale_shell::reserved::Regions {
        camera: state.pad.camera,
        fold: state.pad.fold,
    };
    pad::geometry::set_regions(ui.ctx(), regions);
    pad::motion::set_instant(ui.ctx(), state.headless || state.reduce_motion);
    pad::theme::set_text_scale(state.text_size.scale());
    pad::theme::add_fonts(ui.ctx());
    pad::widgets::keypad_keys(ui.ctx());
    let queue = state.globe.pen.queue.as_ref();
    let switches = queue.map(|queue| queue.take_switches()).unwrap_or_default();
    // The pen does not paint while the eyedropper is on.
    if let Some(queue) = queue
        && pad::eyedropper::active(ui.ctx())
    {
        queue.take();
    }
    state.globe.stats.tick(std::time::Instant::now());
    // A new map and a new layer get their styles before the panels show them.
    state.doc.fill_map_styles();
    state.poll_import();
    state.poll_probe(false);
    if state.raster_probe.is_some() {
        ui.ctx().request_repaint();
    }
    state.poll_export();
    state.poll_polygonize(false);
    if state.polygonize.job.is_some() {
        ui.ctx().request_repaint();
    }
    state.poll_atlas_export(Some(ui));
    state.poll_color_export(ui);
    export_thumbs::poll(ui, state);
    export_preview::poll(ui, state);
    if state.atlas_export.is_some() {
        ui.ctx().request_repaint();
    }
    if state.pump_stream(state.headless) {
        ui.ctx().request_repaint();
    }
    state.pump_layers(state.headless);
    if state.loading_layer() || state.globe.load_request().is_some() {
        ui.ctx().request_repaint_after(LOAD_POLL);
    }
    // A heightmap that waits for its save goes in a later frame.
    if state.session.is_some() && state.globe.has_spare() {
        ui.ctx().request_repaint_after(session::SAVE_DELAY);
    }
    state.poll_image_import(false);
    if state.image_import.is_some() {
        ui.ctx().request_repaint();
    }
    state.pump_images(state.headless);
    state.pump_details(state.headless);
    if state.pipeline.poll_lod(state.headless) {
        ui.ctx().request_repaint_after(LOAD_POLL);
    }
    let globe = &state.globe;
    let rasters = state.pipeline.rasters_mut();
    let map_of = |id| globe.value_map(id);
    rasters.update(&state.doc, map_of);
    if rasters.poll(state.headless) {
        ui.ctx().request_repaint_after(LOAD_POLL);
    }
    if state.poll_open() {
        draw_opening(ui, state);
        ui.ctx().request_repaint_after(LOAD_POLL);
        state.frames += 1;
        return;
    }
    settings_page::keys(ui.ctx(), state);
    let browsing = state.screen == Screen::Browser;
    if (browsing || state.waiting.is_some()) && state.poll_downloads(Instant::now()) {
        ui.ctx().request_repaint_after(DOWNLOAD_POLL);
    }
    if state.waiting.is_some() {
        draw_waiting(ui, state);
        state.frames += 1;
        return;
    }
    if state.layout == Layout::Pad {
        pad::back_key(ui.ctx(), state);
    }
    if state.screen == Screen::Browser {
        if state.layout == Layout::Desktop {
            desk::start::draw(ui, state);
        } else {
            browser::draw(ui, state);
        }
        state.frames += 1;
        return;
    }
    browser::dialogs(ui, state);
    state.sync_globe();
    if state.switch_tools(&switches) {
        ui.ctx().request_repaint();
    }
    state.sync_measure();
    section::sync(state);
    state.globe.preview.rock_look = state.settings.rock_look;
    // A drag of the opacity saves one time, at its end.
    if !ui.input(|i| i.pointer.any_down()) {
        state.settings.save_rock_look();
    }
    state.check_new_feature();
    state.poll_frame_break_pick();
    state.atlas.every_tab = state.layout == Layout::Pad;
    // A switch to the World workspace exits the entered frame, and frees
    // the copies of the layers that only the frames draw.
    if state.workspace == Workspace::Globe {
        state.atlas.entered = None;
        if state.export_frame.is_none() {
            state.globe.set_map_rasters(Vec::new(), Vec::new());
        }
    }
    if state.layout == Layout::Pad {
        match state.workspace {
            Workspace::Globe => pad::draw(ui, state),
            Workspace::Atlas => pad::atlas::draw(ui, state),
        }
        pad::eyedropper::draw(ui.ctx(), &mut state.pad.controls);
        pad::browser::editor_dialog(ui.ctx(), state);
        pad::font_picker::show(ui.ctx(), state);
        pad::motion::paint_exits(ui.ctx());
        state.frames += 1;
        return;
    }
    if state.layout == Layout::Desktop {
        desk::draw(ui, state);
        state.frames += 1;
        return;
    }
    // Fill the whole viewport. The test harness (egui_kittest) wraps the UI in an
    // 8 point outer margin, which would show as a dark border in screenshots. In the
    // real window this rectangle equals the rectangle of `ui`, so it changes nothing.
    let screen = ui.ctx().content_rect();
    ui.scope_builder(egui::UiBuilder::new().max_rect(screen), |ui| {
        ui.set_clip_rect(screen);
        panels::toolbar(ui, state);
        match state.workspace {
            Workspace::Globe => {
                panels::status(ui, state);
                panels::brush_debug(ui, state);
                panels::brush(ui, state);
                elevation::draw(ui, state);
                select::desktop(ui, state);
                table::desktop(ui, state);
                frame_break_pick::desktop_keys(ui.ctx(), state);
                globe::draw(ui, state);
            }
            Workspace::Atlas => {
                panels::left(ui, state);
                select::desktop(ui, state);
                dock::draw(ui, state);
                panels::status(ui, state);
                table::desktop(ui, state);
                atlas::desktop(ui, state);
            }
        }
    });
    world_form::window(
        ui.ctx(),
        state,
        ui.ctx().content_rect().top() + browser::PLAIN_TOP,
    );
    settings_page::window(
        ui.ctx(),
        state,
        ui.ctx().content_rect().top() + browser::PLAIN_TOP,
    );
    about::window(
        ui.ctx(),
        state,
        ui.ctx().content_rect().top() + browser::PLAIN_TOP,
    );
    raster_form::desktop(ui.ctx(), state);
    export_form::desktop(ui.ctx(), state);
    raster_export_form::desktop(ui.ctx(), state);
    ramp_editor::window(ui.ctx(), state);
    if state.workspace == Workspace::Globe {
        region::desktop(ui.ctx(), state);
    }
    font_dialog::show(ui.ctx(), state);
    state.frames += 1;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_range_error_names_the_end_that_is_wrong() {
        for (min, max) in [
            (-6000.0, 6000.0),
            (0.0, 3000.0),
            (200.0, 3000.0),
            (-6000.0, 0.0),
            (-6000.0, -200.0),
        ] {
            assert_eq!(range_error(min, max), None, "{min}..{max}");
        }
        assert_eq!(range_error(-31000.0, 6000.0), Some(LOWEST_TOO_LOW));
        assert_eq!(range_error(-6000.0, 31000.0), Some(HIGHEST_TOO_HIGH));
        assert_eq!(range_error(-0.5, 6000.0), Some(LOWEST_NEAR_ZERO));
        assert_eq!(range_error(-6000.0, 0.5), Some(HIGHEST_NEAR_ZERO));
        assert_eq!(range_error(200.0, 200.5), Some(HIGHEST_NOT_ABOVE));
        assert_eq!(range_error(3000.0, 200.0), Some(HIGHEST_NOT_ABOVE));
        assert_eq!(range_error(f64::NAN, 6000.0), Some(NOT_A_NUMBER));
    }
}
