//! The screen of the app: the start screen, or the open world with the
//! globe, the top row, the section rail, and the cards.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align2, Rect, Sense, pos2, vec2};
use isotherm_fields::{Output, Period};
use isotherm_world::Planet;
use isotherm_world::presets::ClimatePreset;
use vale_shell::pad::metrics::{PAD, TOUCH, WidthClass};
use vale_shell::pad::motion;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls, PANEL_ROW};
use vale_sphere::{ProjectionKind, ProjectionSpec};

mod capsule;
mod compact;
mod desktop;
mod figures;
mod month_bar;
mod new_world;
mod panels;
mod presets_card;
mod rail;
mod sections;
mod start;
mod terrain_card;
mod top_row;
mod view_menu;
mod world_menu;

pub use capsule::{
    CAPSULE_TEXT, FAILURE_CARD, PAUSE, PLAY, RESTART, RING, RUN, RUN_CLIMATE, SHOW_REASON,
    TIME_LEFT,
};
pub use compact::{SECTION_ROW, SHEET};
pub use desktop::{
    DOCK_COLUMN, DOCK_TABS, DOCK_TABS_PANELS, LEGEND_CARD, SECTION_COLUMN, STATUS_BAR, TITLE_BAR,
    dock_tab,
};
pub use month_bar::{COMPACT_MONTH_BAR, MONTH_BAR, MONTH_BAR_HEIGHT, MONTH_KNOB, month_bar_width};
pub use panels::{
    ABSORBED, ALL_CLASSES, CHART, DIM, ENERGY_BALANCE, FEWER_CLASSES, GLOBAL_MEAN, HEIGHT, MARKER,
    NO_VALUE, OUTGOING, PLACE, Panel, RIVERS, STRIPES, duration_text, first_dock, layer_control,
};
pub use presets_card::PRESET_HIGHLIGHT;
pub use rail::RAIL_WIDTH;
pub use sections::{
    CARD_WIDTH, CLOSEST_APPROACH, FREE, GREENHOUSE_WARMING, HUMIDITY, LOCK, LOCKED, MONTH_NAMES,
    RAIL_GAP, TYPE, humidity_name, star_name,
};
pub use top_row::{DOCK, PANELS, VIEW, actions_width};
pub use view_menu::{COASTLINE, CONTOURS, DETAIL, GRATICULE};

pub use figures::{HABITABLE_ZONE, ORBIT_FIGURE, OrbitFigure, TILT_FIGURE};
pub use new_world::{
    BACK, CHOOSE_FILE, CREATE_WORLD, EIGHT_BIT, FROM_IMAGE, FROM_SAMPLE, FROM_VALE, HEIGHT_LAYER,
    HEIGHTS, ImageSource, LOCATION, NEW_WORLD_TITLE, NEXT, NewWorldForm, Purpose, REPLACE,
    STEPS_WARNING, Source, Step, ValeSource, land_text,
};
pub use start::{
    ALL_PLACES, CANCEL, DELETE, DELETE_BUTTON, DELETE_TITLE, DUPLICATE, Dialog, IN_ICLOUD, NAME,
    NEW_WORLD, OUT_OF_DATE, PAUSED, RECENT, RENAME, RENAME_BUTTON, RENAME_TITLE, SEARCH, SORT,
    STABLE, Sort, Start, WORLDS, actions_name, delete_text, open_name,
};
pub use terrain_card::{BLACK, SOURCE, WHITE};
pub use world_menu::{
    DONE, EXPORT, FILE, FILE_INFO, FOLDER, FileInfo, MODIFIED, SIZE, WORLD_MENU, WorldMenu,
    size_text,
};

use crate::classes::{ClassImage, ClassMap, Monthly};
use crate::cli::Args;
use crate::derived::{self, Derive};
use crate::document::{Change, Document};
use crate::explore::{self, Explore, Layer};
use crate::globe::{Globe, Overlay, WorldView};
use crate::memory;
use crate::resume::View;
use crate::run::{CapsuleState, Maps, Phase, Run, Simulation};
use crate::settings::Section;
use crate::thumbnail;
use crate::worlds::{self, Folders};
use isotherm_world::World;
use vale_globe::view::GlobeView;
use vale_shell::files::{Files, PlainFiles};
use vale_shell::workcopy::WorkCopy;
use vale_terrain::Bands;

/// What the window shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Screen {
    /// The start screen with the worlds.
    Start,
    /// The open world.
    World,
}

/// The arrangement of the controls.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Layout {
    /// A top bar and a side panel.
    Desktop,
    /// The cards of the iPad and the iPhone.
    Pad,
}

impl Layout {
    /// The layout of this platform: pad on iOS, desktop elsewhere.
    pub fn of_platform() -> Layout {
        if cfg!(target_os = "ios") {
            Layout::Pad
        } else {
            Layout::Desktop
        }
    }
}

/// The file that the file picker asks for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pick {
    /// A heightmap or a Vale project, for the terrain of the world.
    Import,
    /// A heightmap image, for a new world.
    NewImage,
    /// A Vale project, for a new world.
    NewVale,
}

pub const REPLACE_HEIGHTMAP: &str = "Replace heightmap…";
pub const SEA_LEVEL: &str = "Sea level";
/// The heights of black and of white in an image.
pub const LOWEST: &str = "Lowest";
pub const HIGHEST: &str = "Highest";
pub const UNDO: &str = "Undo";
pub const REDO: &str = "Redo";
pub const PROJECTION: &str = "Projection";
pub const MONTH: &str = "Month";
pub const QUALITY: &str = "Quality";
/// The names of the face sizes of the quality setting.
pub const QUALITY_NAMES: [(usize, &str); 4] = [
    (32, "Coarse"),
    (64, "Medium"),
    (128, "Fine"),
    (256, "Finest"),
];

/// The file types of an import.
pub const IMPORT_TYPES: [&str; 4] = ["png", "tif", "tiff", "gpkg"];
/// The extensions of a heightmap image.
const IMAGE_TYPES: [&str; 3] = ["png", "tif", "tiff"];
/// The type of a GeoPackage file for the Files app.
#[cfg(target_os = "ios")]
const GEOPACKAGE: &str = "org.opengeospatial.geopackage";

/// The space between a card and the edge of the safe area.
const MARGIN: f32 = 16.0;
/// The space between the cards of the start screen and the edge of the
/// safe area on the iPad.
const START_MARGIN: f32 = 24.0;
/// The space between the top of the safe area and the top row, and between
/// the top of a screen with no safe area and the top row.
const TOP_GAP: f32 = 4.0;
const TOP_MARGIN: f32 = 12.0;
/// The width of a menu.
const MENU_WIDTH: f32 = 240.0;
/// The space between the bottom of the safe area and the month bar.
const BAR_BOTTOM: f32 = 24.0;
/// The width of the list of the projections.
const LIST_WIDTH: f32 = 280.0;
/// The space above and below the rows of a card.
const CARD_PAD: f32 = 8.0;
/// The range of the heights of black and white, in meters.
const SCALE_RANGE: f64 = 50_000.0;
const SCALE_STEP: f64 = 100.0;

/// The terrain, the grid, and the planet of the tables of the fine values.
#[derive(Clone, Copy, Debug, PartialEq)]
struct FineKey {
    terrain: u64,
    grid: usize,
    gravity: u64,
    sea_level: u64,
}

pub struct IsothermApp {
    pub screen: Screen,
    pub layout: Layout,
    /// The section whose card is open at the right of the rail.
    pub open_section: Option<Section>,
    /// The cells of the rail in the last frame.
    rail_cells: Vec<(Section, Rect)>,
    /// The view popover is open, below the view button at `view_anchor`.
    pub view_menu: bool,
    view_anchor: Option<Rect>,
    /// The card of the reason of a failed run is open, below the warning
    /// sign of the capsule at `failure_anchor`.
    pub failure_card: bool,
    failure_anchor: Option<Rect>,
    /// The Panels menu is open.
    pub panels_menu: bool,
    /// The dock shows.
    pub dock_open: bool,
    /// The panes of the dock.
    pub dock: vale_shell::dock::Dock<Panel>,
    pub dock_ui: vale_shell::dock::DockUi<Panel>,
    /// The panel of the chosen tab of the dock of the desktop.
    pub dock_tab: Panel,
    /// The list of the months of the closest approach is open.
    pub month_menu: bool,
    /// The list of the projections is open.
    pub projections: bool,
    pub doc: Document,
    pub globe: Globe,
    /// The last error, as one short sentence.
    pub status: Option<String>,
    /// The sea level at the start of a drag of the slider.
    sea_start: Option<f64>,
    /// The planet at the start of a drag of a slider of the Planet panel.
    planet_start: Option<Planet>,
    /// The climate preset of the last tap. Two presets can give the same
    /// planet, and the tile of this one then has the highlight.
    preset_pick: Option<ClimatePreset>,
    /// The picture of the tiles of the presets.
    preset_picture: Option<presets_card::PresetPicture>,
    /// The folders of the world files. `None`: an import can only replace
    /// the terrain of an open world file.
    pub folders: Option<Folders>,
    /// The file services of the folders.
    pub files: Box<dyn Files>,
    /// The list of the worlds must be read again.
    pub worlds_stale: bool,
    /// The screen of the last frame.
    shown_screen: Screen,
    /// The state of the start screen.
    pub start: Start,
    /// The new world form, while it is open.
    pub new_world: Option<NewWorldForm>,
    /// The world menu of the open world.
    pub world_menu: WorldMenu,
    /// The folder of the resume file. `None`: the next start does not
    /// open this world.
    pub state_dir: Option<PathBuf>,
    /// The file picker that the user asked for. The app shows it after the
    /// frame.
    pub pick: Option<Pick>,
    /// The file picker of iOS that waits for the user.
    pub picking: Option<Pick>,
    /// The iCloud folder that the system gave, for the next frame. The
    /// inner `None`: the device has no iCloud Drive.
    pub cloud_dir: Arc<Mutex<Option<Option<PathBuf>>>>,
    /// The open world file and its view, for the save of the iOS life
    /// cycle.
    pub resume: Rc<RefCell<Option<(PathBuf, View)>>>,
    /// The controls of the last frame.
    pub controls: Controls,
    /// The cards of the last frame.
    pub cards: Vec<(&'static str, Rect)>,
    build: String,
    /// The safe area of a screenshot. `None`: the safe area of the system.
    pub safe_area: Option<egui::SafeAreaInsets>,
    /// The app draws with no window. The cards then appear and close at
    /// once.
    pub headless: bool,
    /// The system asks for less motion.
    pub reduce_motion: bool,
    /// The maps of the run or of the diagnostic climate that the globe
    /// shows.
    maps: Option<Maps>,
    /// The maps of the run while the globe shows the diagnostic climate.
    run_maps: Option<Maps>,
    /// The diagnostic climate.
    pub diag: crate::diagnostic::Diagnostic,
    /// The count of the calls of `set_maps`.
    maps_generation: u64,
    pub explore: Explore,
    /// The offset of the sheet of a compact screen.
    pub sheet: vale_shell::compact::SheetState,
    /// The places of the sheet in the last frame, if it showed.
    shown_sheet: Option<vale_shell::compact::Detents>,
    /// The region that the system reserves around a camera.
    pub camera: Option<Rect>,
    /// The layer, the period, the means generation, and the resolution of
    /// the overlay on the globe: true for the resolution of the terrain.
    overlay_shown: Option<(Layer, Period, u64, bool)>,
    /// The tables of the outputs at the resolution of the terrain, with the
    /// key of the terrain, the grid, and the planet that they are for.
    /// One entry for each grid that the maps show.
    fine: Vec<(FineKey, Arc<isotherm_sim::Fine>)>,
    /// The land of each cell of the grid of the maps, with the key of the
    /// terrain and the grid that it is for.
    /// One entry for each grid that the maps show.
    land: Vec<(FineKey, Arc<Vec<bool>>)>,
    /// The overlay that a worker makes for the globe.
    overlay_job: Option<std::sync::mpsc::Receiver<Picture>>,
    /// The classes on the globe, while it shows a layer of classes.
    classes: Option<Arc<ClassMap>>,
    /// The rivers of the Rivers overlay.
    pub rivers: crate::rivers::RiverOverlay,
    /// The run of the model. The save of the iOS life cycle shares it.
    pub run: Rc<RefCell<Run>>,
    /// The face sizes that the quality setting offers.
    pub qualities: Vec<usize>,
    /// The measured speed of a step on this device.
    pub speed: Option<memory::Speed>,
    /// The GPU of the model, once its measure ends.
    pub gpu: Option<isotherm_gpu::Gpu>,
    /// The measure of the GPU on its thread, until it ends.
    gpu_measure: Option<std::sync::mpsc::Receiver<Option<(isotherm_gpu::Gpu, f64)>>>,
    /// The measure of the CPU step, while it runs on its thread.
    cpu_measure: Option<std::sync::mpsc::Receiver<f64>>,
    /// The face size of the grid of the next run.
    pub grid: usize,
    /// The face size of the finishing grid of the quality setting.
    pub quality: usize,
    /// A new run steps on a worker thread.
    pub threaded: bool,
    /// The tables of the finishing step.
    finishings: Finishings,
    /// The save of the run when the app leaves the foreground.
    #[cfg(target_os = "ios")]
    pub lifecycle: Option<vale_shell::lifecycle::Observer>,
    /// The save of the run when the app leaves the foreground. The
    /// observer of the life cycle shares it.
    pub leave: Rc<crate::leave::Leave>,
    /// The reader of the camera region.
    #[cfg(target_os = "ios")]
    pub reserved: Option<vale_shell::reserved::uikit::Reader>,
    #[cfg(target_os = "ios")]
    pub picker: Option<vale_shell::picker::Picker>,
    #[cfg(target_os = "ios")]
    pub picked: vale_shell::picker::PickQueue,
}

/// Sets the style and the fonts of the app.
pub fn setup(ctx: &egui::Context) {
    theme::add_fonts(ctx);
    ctx.all_styles_mut(|style| style.visuals = egui::Visuals::dark());
}

/// A height as the app shows it, for example "−1,200 m".
pub fn meters_text(m: f64) -> String {
    format!("{} m", grouped(m))
}

/// A whole number with groups of three digits and a true minus sign, for
/// example "−1,200".
pub fn grouped(value: f64) -> String {
    let n = value.round() as i64;
    let digits = n.unsigned_abs().to_string();
    let mut text = String::new();
    for (i, c) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            text.push(',');
        }
        text.push(c);
    }
    let sign = if n < 0 { "−" } else { "" };
    format!("{sign}{text}")
}

/// The key of the tables of a finishing step: the settings of the world,
/// the face size of the run, and the face size of the finishing grid.
type FinishKey = (u64, usize, usize);

/// The tables of the finishing step that the app built last, and the
/// tables that a thread builds.
#[derive(Default)]
struct Finishings {
    built: Option<(FinishKey, Arc<crate::finish::Finishing>)>,
    building: Option<(
        FinishKey,
        std::sync::mpsc::Receiver<Arc<crate::finish::Finishing>>,
    )>,
}

/// The quality of `doc`: the quality that its file saved if the device
/// offers it, else the default quality.
fn saved_quality(doc: &Document, offered: &[usize]) -> usize {
    let saved = doc.file.as_ref().and_then(|f| f.quality().ok().flatten());
    match saved {
        Some(q) if offered.contains(&q) => q,
        _ => memory::default_quality(offered),
    }
}

impl IsothermApp {
    /// The app with `doc` open.
    pub fn new(doc: Document, layout: Layout) -> IsothermApp {
        let mut app = IsothermApp::open(doc, layout);
        app.refinish();
        app.take_maps();
        app
    }

    /// The app with `doc` open, with no finishing step yet.
    fn open(doc: Document, layout: Layout) -> IsothermApp {
        let globe = Globe::new(&doc.world.terrain.heights);
        let terrain = doc.world.terrain.heights.face_size();
        let qualities = memory::qualities(memory::budget(memory::available(), terrain));
        let sim = restored_run(&doc, false, |_| None);
        let grid = resumed_grid(sim.as_ref());
        let quality = saved_quality(&doc, &qualities);
        let run = Run {
            sim,
            path: doc.path.clone(),
            work: None,
        };
        let mut app = IsothermApp {
            screen: Screen::World,
            layout,
            open_section: None,
            rail_cells: Vec::new(),
            view_menu: false,
            view_anchor: None,
            failure_card: false,
            failure_anchor: None,
            panels_menu: false,
            dock_open: true,
            dock: first_dock(),
            dock_ui: Default::default(),
            dock_tab: Panel::Layers,
            month_menu: false,
            projections: false,
            doc,
            globe,
            status: None,
            sea_start: None,
            planet_start: None,
            preset_pick: None,
            preset_picture: None,
            folders: None,
            files: Box::new(PlainFiles),
            worlds_stale: true,
            shown_screen: Screen::World,
            start: Start::default(),
            new_world: None,
            world_menu: WorldMenu::default(),
            state_dir: None,
            pick: None,
            picking: None,
            cloud_dir: Arc::default(),
            resume: Rc::default(),
            controls: Controls::new(),
            cards: Vec::new(),
            build: crate::build::label(),
            safe_area: None,
            headless: true,
            reduce_motion: false,
            sheet: Default::default(),
            shown_sheet: None,
            camera: None,
            maps: None,
            run_maps: None,
            diag: Default::default(),
            maps_generation: 0,
            explore: Explore::default(),
            overlay_shown: None,
            fine: Vec::new(),
            land: Vec::new(),
            overlay_job: None,
            classes: None,
            rivers: Default::default(),
            run: Rc::new(RefCell::new(run)),
            qualities,
            speed: None,
            gpu: None,
            gpu_measure: None,
            cpu_measure: None,
            grid,
            quality,
            threaded: false,
            finishings: Finishings::default(),
            #[cfg(target_os = "ios")]
            lifecycle: None,
            leave: Rc::default(),
            #[cfg(target_os = "ios")]
            reserved: None,
            #[cfg(target_os = "ios")]
            picker: None,
            #[cfg(target_os = "ios")]
            picked: Default::default(),
        };
        app.take_maps();
        app
    }

    /// Starts the measure of the CPU step on a thread of its own. Until it
    /// ends, the quality setting offers 32 only. Each frame takes its
    /// result.
    pub fn measure_device(&mut self) {
        let (send, receive) = std::sync::mpsc::channel();
        let planet = self.doc.world.planet.clone();
        let spawned = std::thread::Builder::new()
            .name("isotherm-cpu-measure".to_owned())
            .spawn(move || {
                let world = isotherm_world::World::flat("Measure", planet, 8);
                let _ = send.send(memory::measure_cpu_ms_per_step(&world));
            });
        if spawned.is_ok() {
            self.cpu_measure = Some(receive);
        }
    }

    /// Takes the result of the measure of the CPU, if it ended, and offers
    /// the grids that it runs. True once the measure is over.
    pub fn take_device_measure(&mut self) -> bool {
        let Some(receive) = &self.cpu_measure else {
            return true;
        };
        let ms = match receive.try_recv() {
            Ok(ms) => Some(ms),
            Err(std::sync::mpsc::TryRecvError::Empty) => return false,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        };
        self.cpu_measure = None;
        if let Some(ms) = ms {
            // The GPU measure can end first.
            let gpu_ms = self.speed.and_then(|speed| speed.gpu_ms);
            self.speed = Some(memory::Speed { cpu_ms: ms, gpu_ms });
        }
        true
    }

    /// Starts the measure of the GPU step on a thread of its own. Each frame
    /// takes its result.
    pub fn measure_gpu(&mut self) {
        let (send, receive) = std::sync::mpsc::channel();
        let planet = self.doc.world.planet.clone();
        let spawned = std::thread::Builder::new()
            .name("isotherm-gpu-measure".to_owned())
            .spawn(move || {
                let measured = isotherm_gpu::Gpu::new(false).and_then(|gpu| {
                    let world = isotherm_world::World::flat("Measure", planet, 8);
                    memory::measure_gpu_ms_per_step(&gpu, &world).map(|ms| (gpu, ms))
                });
                let _ = send.send(measured);
            });
        if spawned.is_ok() {
            self.gpu_measure = Some(receive);
        }
    }

    /// Takes the result of the measure of the GPU, if it ended, and offers
    /// the grids that the device runs.
    pub fn take_gpu_measure(&mut self) {
        let Some(receive) = &self.gpu_measure else {
            return;
        };
        let measured = match receive.try_recv() {
            Ok(measured) => measured,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => None,
        };
        self.gpu_measure = None;
        let Some((gpu, gpu_ms)) = measured else {
            return;
        };
        self.gpu = Some(gpu);
        match &mut self.speed {
            Some(speed) => speed.gpu_ms = Some(gpu_ms),
            // The CPU measure is not over: the CPU step counts as infinite.
            None => {
                self.speed = Some(memory::Speed {
                    cpu_ms: f64::INFINITY,
                    gpu_ms: Some(gpu_ms),
                });
            }
        }
    }

    /// The memory that the system gives a run of the open world.
    fn memory_budget(&self) -> Option<u64> {
        let terrain_face_size = self.doc.world.terrain.heights.face_size();
        memory::budget(memory::available(), terrain_face_size)
    }

    /// The memory for a run of the measure of the Time model button: the
    /// budget less the run of the open world, which keeps its memory while
    /// it pauses.
    pub fn bench_budget(&self) -> Option<u64> {
        let budget = self.memory_budget()?;
        if !self.has_run() {
            return Some(budget);
        }
        let open = if self.gpu_for(self.grid).is_some() {
            memory::gpu_run_bytes(self.grid)
        } else {
            memory::run_bytes(self.grid)
        };
        Some(budget.saturating_sub(open))
    }

    /// The GPU of a run at face size `n`, if `n` is the simulation grid and
    /// the GPU step is faster.
    pub fn gpu_for(&self, face_size: usize) -> Option<&isotherm_gpu::Gpu> {
        if face_size != memory::SIM_GRID {
            return None;
        }
        let speed = self.speed.as_ref()?;
        let engine = speed.engine_for(self.memory_budget());
        (engine == memory::Engine::Gpu)
            .then_some(self.gpu.as_ref())
            .flatten()
    }

    /// Moves the steps of the run to a worker thread, for the window.
    pub fn set_threaded(&mut self) {
        self.threaded = true;
        {
            let mut run = self.run.borrow_mut();
            run.sim = run.sim.take().map(Simulation::threaded);
        }
        self.refinish();
    }

    /// Shows the maps of a year that ended in the run.
    fn take_maps(&mut self) {
        let news = self
            .run
            .borrow_mut()
            .sim
            .as_mut()
            .and_then(Simulation::take_maps);
        let Some(maps) = news else {
            return;
        };
        // While the run is out of date, the diagnostic climate shows.
        if self.diagnostic_applies() && !self.run_current() {
            self.run_maps = Some(maps);
            return;
        }
        self.run_maps = None;
        self.set_maps(Some(maps));
        // The picture of a run that ended shows its classes.
        if !self.running() {
            self.save_thumbnail();
        }
    }

    /// Takes the months that the run did since the last frame, and shows
    /// the years that ended.
    fn step_run(&mut self, ctx: &egui::Context) {
        if self.update_run() {
            ctx.request_repaint();
        }
    }

    /// Takes the months that the run did since the last call, or steps an
    /// inline run by one month, and shows the years that ended. True while
    /// the run goes on.
    pub fn update_run(&mut self) -> bool {
        let running = {
            let mut run = self.run.borrow_mut();
            self.leave.resume(&mut run);
            run.sim.as_mut().is_some_and(|sim| {
                sim.frame();
                sim.phase() == Phase::Running
            })
        };
        let building = self.take_finishing();
        self.take_maps();
        let computing = self.update_diagnostic();
        running || building || computing
    }

    /// The diagnostic climate is on, and it applies to the world.
    pub fn diagnostic_applies(&self) -> bool {
        self.diag.enabled && crate::diagnostic::applies(&self.doc.world)
    }

    /// A run exists, and its settings are those of the world.
    pub fn run_current(&self) -> bool {
        self.has_run() && !self.stale()
    }

    /// The key of the settings of the world on the grid of the run.
    fn key(&self) -> u64 {
        self.doc.settings_key(self.grid)
    }

    /// Takes the result of the worker of the diagnostic climate, shows the
    /// result for the settings while no run is current, and starts a
    /// computation for the settings if there is no result for them. In a
    /// window, a computation starts when no slider moves and the settings
    /// did not change for [`crate::diagnostic::SETTLE`]. With no window, it
    /// runs at once. True while a computation runs or waits.
    pub fn update_diagnostic(&mut self) -> bool {
        use crate::diagnostic::{compute, finished_size, refinish};
        if let Some(computed) = self.diag.take() {
            self.diag.keep(computed);
        }
        if !self.diagnostic_applies() {
            return self.diag.busy();
        }
        let key = self.key();
        if self.run_current() {
            // The maps of the run come back after an undo.
            if self.diag.shown.is_some()
                && let Some(maps) = self.run_maps.take()
            {
                self.set_maps(Some(maps));
            }
            return self.diag.busy();
        }
        if self.diag.busy() || self.diag.failed == Some(key) {
            return self.diag.busy();
        }
        let finishing = self.finishing_or_last();
        let building = self.finishings.building.is_some();
        if let Some(result) = self.diag.result(key).cloned() {
            let size = finishing.as_ref().map(|f| f.size());
            if finished_size(&result) != size && !(size.is_none() && building) {
                // The finishing step of the quality setting.
                if self.threaded {
                    self.diag
                        .spawn(key, move || refinish(&result, finishing.as_deref()));
                    return true;
                }
                self.diag.keep(refinish(&result, finishing.as_deref()));
                self.show_diagnostic(key);
            } else if self.diag.shown != Some(key) {
                self.show_diagnostic(key);
            }
            return false;
        }
        if !self.threaded {
            let computed = compute(&self.doc.world, self.grid, key, finishing.as_deref());
            self.diag.keep(computed);
            self.show_diagnostic(key);
            return false;
        }
        let moving = self.planet_start.is_some() || self.sea_start.is_some();
        if !self.diag.settled(key) || moving {
            return true;
        }
        let (world, grid) = (self.doc.world.copy(), self.grid);
        self.diag.spawn(key, move || {
            compute(&world, grid, key, finishing.as_deref())
        });
        true
    }

    /// Shows the diagnostic climate for `key`. The maps of the run wait.
    fn show_diagnostic(&mut self, key: u64) {
        let Some(result) = self.diag.result(key) else {
            return;
        };
        let maps = result.maps.clone();
        if self.diag.shown.is_none() {
            self.run_maps = self.maps.take();
        }
        self.set_maps(Some(maps));
        self.diag.shown = Some(key);
        self.save_thumbnail();
    }

    /// Computes the diagnostic climate of the world on the grid of face
    /// size `face_size` with no window, shows it, and gives the time of
    /// each stage as text.
    pub fn diagnostic(&mut self, face_size: usize) -> Result<String, String> {
        self.grid = face_size;
        self.diag.enabled = true;
        if !self.diagnostic_applies() {
            return Err("The diagnostic climate does not apply to this world.".to_owned());
        }
        self.update_diagnostic();
        let result = self.diag.result(self.key());
        Ok(crate::diagnostic::times_text(
            result.ok_or("The diagnostic climate has no result.")?,
        ))
    }

    /// The diagnostic climate shows, and the settings changed after it.
    pub fn diagnostic_out_of_date(&self) -> Option<bool> {
        self.diag.shown.map(|key| key != self.key())
    }

    /// Notes a save to the world file, or shows its error.
    fn saved(&mut self, result: Result<(), String>) {
        match result {
            Ok(()) => self.run.borrow_mut().changed(),
            Err(e) => self.status = Some(e),
        }
    }

    /// Writes the run to the world file.
    pub fn save_run(&self) -> Result<(), String> {
        self.run.borrow_mut().save()
    }

    /// Why the run failed, once it failed.
    pub fn run_failure(&self) -> Option<String> {
        self.run
            .borrow()
            .sim
            .as_ref()
            .and_then(|sim| sim.failure().map(str::to_owned))
    }

    /// The state of the run.
    pub fn phase(&self) -> Phase {
        self.run
            .borrow()
            .sim
            .as_ref()
            .map_or(Phase::None, Simulation::phase)
    }

    /// True if a run exists and the settings differ from the settings that
    /// it started with.
    pub fn stale(&self) -> bool {
        self.run
            .borrow()
            .sim
            .as_ref()
            .is_some_and(|sim| sim.settings_key() != self.doc.settings_key(self.grid))
    }

    /// The count of finished years of the run.
    pub fn run_year(&self) -> u64 {
        self.run.borrow().sim.as_ref().map_or(0, Simulation::year)
    }

    /// What the run capsule shows.
    pub fn capsule(&self) -> CapsuleState {
        let step = self
            .run
            .borrow()
            .sim
            .as_ref()
            .map_or(0, Simulation::step_count);
        let current = self.run_current() || self.running();
        if !current && self.diagnostic_applies() {
            let key = self.key();
            if self.diag.result(key).is_some() {
                return CapsuleState::Diagnostic;
            }
            if self.diag.failed != Some(key) {
                return CapsuleState::Computing;
            }
        }
        CapsuleState::of(self.phase(), step, self.stale())
    }

    /// Starts a new run of the world at the quality setting, from year 0.
    /// The result of the old run goes at once. Nothing starts during a
    /// measure of the Time model button.
    pub fn start_run(&mut self) {
        if crate::bench::busy() {
            return;
        }
        let key = self.doc.settings_key(self.grid);
        let gpu = self.gpu_for(self.grid);
        let mut sim = Simulation::new(&self.doc.world, self.grid, key, self.threaded, gpu);
        sim.set_finishing(self.finishing_or_last());
        sim.resume();
        self.run.borrow_mut().sim = Some(sim);
        self.run_maps = None;
        // The diagnostic climate of the settings shows until the first
        // year of the run ends.
        if self.diag.shown != Some(key) {
            self.set_maps(None);
        }
    }

    /// Discards the run and starts again from year 0.
    pub fn restart(&mut self) {
        self.start_run();
    }

    /// Continues a paused run whose settings are current, except during a
    /// measure of the Time model button.
    pub fn play(&mut self) {
        if self.stale() || crate::bench::busy() {
            return;
        }
        if let Some(sim) = self.run.borrow_mut().sim.as_mut() {
            sim.resume();
        }
    }

    /// Pauses a running run and saves it.
    pub fn pause(&mut self) {
        let result = {
            let mut run = self.run.borrow_mut();
            match run.sim.as_mut() {
                Some(sim) if sim.phase() == Phase::Running => {
                    sim.pause();
                    run.save().map(|()| true)
                }
                _ => Ok(false),
            }
        };
        match result {
            Ok(true) => self.save_thumbnail(),
            Ok(false) => {}
            Err(e) => self.status = Some(e),
        }
    }

    /// The main action of the run capsule: pause a running run, continue a
    /// paused run that is current, else start a new run.
    pub fn toggle_run(&mut self) {
        match self.capsule() {
            CapsuleState::Preparing | CapsuleState::Running(_) => self.pause(),
            CapsuleState::Paused(_) => self.play(),
            CapsuleState::Stable(_) => {}
            CapsuleState::NoRun
            | CapsuleState::OutOfDate
            | CapsuleState::Failed
            | CapsuleState::Computing
            | CapsuleState::Diagnostic => self.start_run(),
        }
    }

    /// A run exists, in any phase.
    pub fn has_run(&self) -> bool {
        self.run.borrow().sim.is_some()
    }

    /// Notes a change of a setting: a running run pauses and saves. Its
    /// result stays, and is out of date while the settings differ.
    pub fn edited(&mut self) {
        self.pause();
    }

    pub fn running(&self) -> bool {
        self.phase() == Phase::Running
    }

    /// Runs a new run of at most `years` years at face size `face_size` and
    /// waits for it, saves it to the world file, and gives the yearly means
    /// as a line of text. The run stops early when it is stable.
    pub fn run_years(&mut self, years: u64, face_size: usize) -> Result<String, String> {
        self.run_years_on(years, face_size, None, None)
    }

    /// [`IsothermApp::run_years`] with the steps on `gpu`, if it is given.
    /// With the warm file `warm`, the run starts from its state, or from
    /// the fixed initial state if it has no usable state, and a run that
    /// does not fail writes its last state to it. The text then starts
    /// with a line on the start and ends with a line on the save.
    pub fn run_years_on(
        &mut self,
        years: u64,
        face_size: usize,
        gpu: Option<&isotherm_gpu::Gpu>,
        warm: Option<&Path>,
    ) -> Result<String, String> {
        self.run_years_with(years, face_size, gpu, warm, isotherm_sim::Params::earth())
    }

    /// [`IsothermApp::run_years_on`] with the constants `params`. A warm
    /// start uses the constants of the Earth.
    pub fn run_years_with(
        &mut self,
        years: u64,
        face_size: usize,
        gpu: Option<&isotherm_gpu::Gpu>,
        warm: Option<&Path>,
        params: isotherm_sim::Params,
    ) -> Result<String, String> {
        self.grid = face_size;
        let key = self.doc.settings_key(face_size);
        let world = &self.doc.world;
        let cold = || Simulation::with_params(world, face_size, key, false, gpu, params.clone());
        let (sim, start) = match warm {
            None => (cold(), None),
            Some(path) => match crate::warm::load(path, face_size, key)
                .and_then(|state| Simulation::restore(world, state, false, gpu))
            {
                Ok(sim) => (sim, Some(format!("warm start from {}", path.display()))),
                Err(why) => (
                    cold(),
                    Some(format!("cold start from the fixed initial state: {why}")),
                ),
            },
        };
        if gpu.is_some() && !sim.on_gpu() {
            return Err("The model could not start on the GPU.".to_owned());
        }
        let mut sim = sim;
        sim.set_finishing(self.finishing());
        sim.run_steps(years * u64::from(isotherm_sim::STEPS_PER_YEAR));
        let (phase, year) = (sim.phase(), sim.year());
        // One copy of the state gives the thick sea ice and the warm state.
        let state = sim.snapshot();
        let ice = state
            .as_ref()
            .ok()
            .map(|s| s.thick_ice(&isotherm_sim::Grid::new(face_size), 10.0));
        let warm_state = match warm {
            Some(path) if phase != Phase::Failed => Some((path, state?)),
            _ => None,
        };
        self.run.borrow_mut().sim = Some(sim);
        self.take_maps();
        self.save_run()?;
        if phase == Phase::Failed {
            return Err(format!("The run failed in year {}.", year + 1));
        }
        let maps = self.maps().ok_or("The run is shorter than one year.")?;
        let (mean, diff) = crate::run::summary(maps).ok_or("The run is shorter than one year.")?;
        let head = match phase {
            Phase::Stable => format!("stable at year {year}"),
            _ => format!("year {year}"),
        };
        let mut text = format!("{head}: global mean {mean:.1} °C, equator minus pole {diff:.1} °C");
        if let Some((share, thickest)) = ice {
            text.push_str(&format!(
                ", {:.1} % of the sea ice in floes thicker than 10 m, thickest {thickest:.1} m",
                100.0 * share
            ));
        }
        if let Some(start) = start {
            text = format!("{start}\n{text}");
        }
        if let Some((path, state)) = warm_state {
            crate::warm::save(path, &state)?;
            let stable = if phase == Phase::Stable {
                ""
            } else {
                ", not stable"
            };
            text.push_str(&format!(
                "\nsaved the warm state to {}{stable}",
                path.display()
            ));
        }
        Ok(text)
    }

    /// The checks of the shown maps against observations, the Köppen
    /// score, or both, as a report, and the checks that fail against the
    /// last values of `source`. The report of the checks ends with the
    /// diagnosis of the errors by region and cell. Writes the files of
    /// [`crate::checks`] to `dir`, with `run_text`, the text of the run or
    /// of the diagnostic climate, at the start of the report.
    pub fn score(
        &self,
        source: isotherm_sim::observations::Source,
        with_checks: bool,
        with_koppen: bool,
        run_text: &str,
        dir: &Path,
    ) -> Result<(String, Vec<String>), String> {
        use isotherm_sim::observations::{
            Reference, RunMeans, Source, checks, checks_tsv, diagnose, diagnose_report, failures,
            koppen, koppen_report, last_values, radiation_checks, report, speeds, speeds_report,
            speeds_tsv, update_last_values, write_cells, write_grid,
        };
        let maps = self.maps().ok_or("The run is shorter than one year.")?;
        let reference = Reference::earth(self.grid)?;
        let state = match source {
            Source::Run => match self.run.borrow_mut().sim.as_mut() {
                Some(sim) => Some(sim.snapshot()?),
                None => None,
            },
            Source::Diagnostic => None,
        };
        let grid = isotherm_sim::Grid::new(self.grid);
        let land = isotherm_sim::land_cells(&self.doc.world, &grid);
        let height = isotherm_sim::cell_heights(&self.doc.world, &grid);
        let world = &self.doc.world;
        let lapse = isotherm_sim::Params::earth().lapse(world.planet.gravity);
        let fine = isotherm_sim::Fine::new(world, &grid, lapse);
        let finished_maps = maps.finished.as_deref();
        let finished_fine = (finished_maps.and_then(Maps::face_size))
            .map(|n| isotherm_sim::Fine::new(world, &isotherm_sim::Grid::new(n), lapse));
        let finished = match (finished_maps, &finished_fine) {
            (Some(f), Some(fine)) => Some(isotherm_sim::observations::Finished {
                fine,
                temperature: f
                    .field(Output::Temperature)
                    .ok_or("no finished temperature")?,
                precipitation: f.field(Output::Precipitation).ok_or("no finished rain")?,
            }),
            _ => None,
        };
        let run = RunMeans {
            grid: &grid,
            land: &land,
            height_m: &height,
            fields: Output::ALL
                .into_iter()
                .filter_map(|o| maps.field(o).map(|f| (o, f)))
                .collect(),
            radius_m: self.doc.world.planet.radius_m,
            fine: Some(&fine),
            finished,
        };
        let mut checks = if with_checks {
            let mut all = checks(&run, &reference)?;
            if let Some(state) = &state {
                all.extend(radiation_checks(state.clear.radiation));
            }
            all
        } else {
            Vec::new()
        };
        let mut text = Vec::new();
        if with_koppen {
            let score = koppen(&run, &reference)?;
            checks.extend(score.checks.iter().cloned());
            text.push(koppen_report(&score));
        }
        let last = last_values(source, self.grid)?;
        if state.is_some() || source == Source::Diagnostic {
            update_last_values(source, self.grid, &checks)?;
        }
        text.insert(0, report(&checks, &last));
        if with_checks {
            text.push(String::new());
            text.push(diagnose_report(&diagnose(&run, &reference)?));
            text.push(String::new());
            text.push(speeds_report(&speeds(&run, &reference)?));
        }
        let text = text.join("\n");
        let _ = std::fs::remove_dir_all(dir);
        std::fs::create_dir_all(dir)
            .map_err(|e| format!("Could not make {}: {e}", dir.display()))?;
        write_cells(dir, &run, &reference)?;
        write_grid(dir, &run, &reference)?;
        crate::checks::write(dir, "checks.tsv", &checks_tsv(&checks, &last))?;
        if with_checks {
            crate::checks::write(dir, "speeds.tsv", &speeds_tsv(&speeds(&run, &reference)?))?;
        }
        crate::checks::write(dir, "report.txt", &format!("{run_text}\n{text}\n"))?;
        if let Some(state) = state {
            crate::checks::write(dir, "years.tsv", &crate::checks::years_tsv(&state.years))?;
            crate::checks::write_world(dir, &self.doc, state)?;
        }
        let mut failed = failures(&checks, &last);
        if last.is_empty() {
            failed.push(format!("There are no last values at grid {}.", self.grid));
        }
        Ok((text, failed))
    }

    /// Sets the face size of the finishing grid, and saves it in the world
    /// file. The result of the run stays, and the finishing step gives its
    /// values again.
    pub fn set_quality(&mut self, face_size: usize) {
        if face_size != self.quality {
            self.use_quality(face_size);
            if let Some(file) = &mut self.doc.file {
                let result = file
                    .set_quality(face_size)
                    .map_err(|e| format!("Could not save the quality: {e}."));
                self.saved(result);
            }
        }
    }

    /// Sets the face size of the finishing grid for this session only.
    pub fn use_quality(&mut self, face_size: usize) {
        if face_size != self.quality {
            self.quality = face_size;
            self.refinish();
        }
    }

    /// The key of the finishing step of the quality setting, or `None` if
    /// the finishing grid is the grid of the run.
    fn finish_key(&self) -> Option<FinishKey> {
        let terrain = self.doc.world.terrain.heights.face_size();
        let size = isotherm_finish::Finisher::size_for(self.quality, terrain, self.grid);
        (size > self.grid).then(|| (self.doc.settings_key(self.grid), self.grid, size))
    }

    /// The finishing step of the open world at the quality setting, or
    /// `None` if the finishing grid is the grid of the run. The tables of
    /// the last quality stay. In a window, a thread builds new tables, and
    /// this gives `None` until they are built.
    pub fn finishing(&mut self) -> Option<Arc<crate::finish::Finishing>> {
        let key = self.finish_key()?;
        if let Some((built, finishing)) = &self.finishings.built
            && *built == key
        {
            return Some(Arc::clone(finishing));
        }
        if !self.threaded {
            let finishing = Arc::new(crate::finish::Finishing::new(
                &self.doc.world,
                self.grid,
                self.quality,
            ));
            self.finishings.built = Some((key, Arc::clone(&finishing)));
            return Some(finishing);
        }
        if !matches!(&self.finishings.building, Some((k, _)) if *k == key) {
            let (send, receive) = std::sync::mpsc::channel();
            let world = self.doc.world.copy();
            let (grid, quality) = (self.grid, self.quality);
            let spawned = std::thread::Builder::new()
                .name("isotherm-finish-tables".to_owned())
                .spawn(move || {
                    let finishing = crate::finish::Finishing::new(&world, grid, quality);
                    let _ = send.send(Arc::new(finishing));
                });
            self.finishings.building = spawned.is_ok().then_some((key, receive));
        }
        None
    }

    /// The finishing step of the quality setting, or, while a thread builds
    /// its tables, the last tables that the app built for the grid of the
    /// run. The maps then keep finished values of the old quality until the
    /// new tables are built.
    fn finishing_or_last(&mut self) -> Option<Arc<crate::finish::Finishing>> {
        let key = self.finish_key()?;
        self.finishing().or_else(|| {
            let (built, finishing) = self.finishings.built.as_ref()?;
            (built.0 == key.0 && built.1 == key.1).then(|| Arc::clone(finishing))
        })
    }

    /// Takes the tables of the finishing step that a thread built, and
    /// gives them to the run if they are still those of the quality
    /// setting. True while a thread builds tables.
    fn take_finishing(&mut self) -> bool {
        let Some((key, receive)) = &self.finishings.building else {
            return false;
        };
        let key = *key;
        match receive.try_recv() {
            Ok(finishing) => {
                self.finishings.building = None;
                self.finishings.built = Some((key, finishing));
                if self.finish_key() == Some(key) {
                    self.refinish();
                }
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => {
                self.finishings.building = None;
                false
            }
        }
    }

    /// Gives the run the finishing step of the quality setting.
    fn refinish(&mut self) {
        let finishing = self.finishing_or_last();
        if let Some(sim) = self.run.borrow_mut().sim.as_mut() {
            sim.set_finishing(finishing);
        }
        self.take_maps();
    }

    /// The app with the sample world.
    pub fn sample(layout: Layout) -> Result<IsothermApp, String> {
        Ok(IsothermApp::new(Document::sample()?, layout))
    }

    /// The app that the arguments ask for. With no `--project`, the app
    /// opens the last world in the state folder `state`, at its last view.
    /// With no last world, it opens the start screen over the sample world.
    pub fn from_args(args: &Args, state: Option<&Path>) -> Result<IsothermApp, String> {
        IsothermApp::from_args_with(args, state, None, Box::new(PlainFiles), false)
    }

    /// `from_args` with the folders of the worlds. The last world opens
    /// as a working copy if it is in iCloud Drive.
    pub fn from_args_in(
        args: &Args,
        state: Option<&Path>,
        folders: Option<Folders>,
        files: Box<dyn Files>,
    ) -> Result<IsothermApp, String> {
        IsothermApp::from_args_with(args, state, folders, files, true)
    }

    /// `from_args_in`, and `measure`: the app measures the speed of the CPU
    /// on a thread of its own, from a few steps with no spin-up.
    pub fn from_args_with(
        args: &Args,
        state: Option<&Path>,
        folders: Option<Folders>,
        files: Box<dyn Files>,
        measure: bool,
    ) -> Result<IsothermApp, String> {
        let last = state.and_then(worlds::last_world);
        let last = last.filter(|_| args.preset.is_none());
        let ((doc, work), view) = match (&args.project, last) {
            (Some(path), _) => ((Document::open(path)?, None), None),
            (None, Some((path, view))) => match Document::open_in(&path, folders.as_ref(), &*files)
            {
                Ok(open) => (open, view),
                Err(_) => ((Document::sample()?, None), None),
            },
            (None, None) => ((Document::sample()?, None), None),
        };
        let start_screen = state.is_some()
            && args.project.is_none()
            && args.preset.is_none()
            && doc.file.is_none();
        // In a window, the tables of the finishing step wait for the worker
        // threads of `set_threaded`.
        let mut app = if measure {
            IsothermApp::open(doc, args.layout())
        } else {
            IsothermApp::new(doc, args.layout())
        };
        if measure {
            app.measure_device();
        }
        app.set_work(work);
        app.folders = folders;
        app.files = files;
        app.state_dir = state.map(Path::to_path_buf);
        app.open_section = args.section;
        // A run with no window does not depend on the memory of the machine.
        let scored = args.run_years.is_some() || args.scores();
        let quality = (args.quality).or(scored.then_some(memory::DEFAULT_QUALITY));
        if let Some(quality) = quality {
            if !app.qualities.contains(&quality) {
                app.qualities.push(quality);
                app.qualities.sort_unstable();
            }
            app.use_quality(quality);
        }
        if let Some(layer) = args.layer {
            app.explore.layer = layer;
        }
        if args.no_terrain_detail {
            app.explore.detail = false;
        }
        for &overlay in &args.overlays {
            overlay.turn_on(&mut app.explore);
        }
        if let Some((lon, lat)) = args.point {
            app.explore.pin = Some(vale_terrain::math::lonlat_to_dir(lon, lat));
        }
        if let Some(panel) = args.panel {
            app.open_panel(panel);
        }
        app.sheet.offset = args.sheet_detent.offset();
        app.camera = args.camera_region;
        app.globe.world_view = args.view;
        app.globe.flat.set_spec(args.flat_spec());
        app.safe_area = args.safe_area;
        if let Some(view) = view {
            app.apply_view(&view);
        }
        if let Some(period) = args.period {
            app.explore.period = period;
        }
        if start_screen {
            app.screen = Screen::Start;
        }
        Ok(app)
    }

    /// The view of the open world.
    pub fn view(&self) -> View {
        View {
            world_view: self.globe.world_view,
            globe: self.globe.view,
            flat_spec: self.globe.flat.spec(),
            flat_center: self.globe.flat.center,
            flat_zoom: self.globe.flat.zoom,
        }
    }

    /// Puts back a view of the world.
    pub fn apply_view(&mut self, view: &View) {
        self.globe.world_view = view.world_view;
        self.globe.view = view.globe;
        self.globe.flat.set_spec(view.flat_spec);
        self.globe.flat.center = view.flat_center;
        self.globe.flat.zoom = view.flat_zoom;
    }

    /// Keeps the open world file as the world of the next start.
    pub fn remember(&self) {
        if let (Some(dir), Some(path)) = (&self.state_dir, &self.doc.path) {
            // The next start opens the start screen if this fails.
            let _ = worlds::remember(dir, path, self.view());
        }
    }

    /// Gives the run the working copy of the open world file.
    fn set_work(&mut self, work: Option<WorkCopy>) {
        let mut run = self.run.borrow_mut();
        run.path = match &work {
            Some(work) => Some(work.path().to_path_buf()),
            None => self.doc.path.clone(),
        };
        run.work = work;
    }

    /// Writes the picture of the open world to its file. The land of a
    /// world with a run shows the colors of its climate classes.
    pub fn save_thumbnail(&mut self) {
        if self.doc.file.is_none() {
            return;
        }
        let classes = self.maps.as_ref().and_then(Monthly::of).is_some();
        if classes {
            self.sync_land();
        }
        let color = |d| self.class_at(d).map(isotherm_classify::Class::color);
        let land = classes.then_some(&color as thumbnail::LandColor);
        let picture = thumbnail::render(
            &self.doc.world.terrain,
            &self.globe.view,
            thumbnail::SIZE,
            land,
        );
        let Some(file) = &mut self.doc.file else {
            return;
        };
        let result = file
            .set_thumbnail(&picture)
            .map_err(|e| format!("Could not save the picture of the world: {e}."));
        self.saved(result);
    }

    /// Copies the changed working copy to iCloud Drive.
    fn write_back(&mut self) {
        if let Err(e) = self.run.borrow_mut().write_back(&*self.files) {
            self.status = Some(e);
        }
        self.follow_source();
    }

    /// Follows the world to a new file. A write back makes a new file if
    /// another device changed the file.
    fn follow_source(&mut self) {
        let moved = {
            let run = self.run.borrow();
            let source = run.work.as_ref().map(WorkCopy::source);
            source
                .filter(|source| Some(*source) != self.doc.path.as_deref())
                .map(Path::to_path_buf)
        };
        if let Some(source) = moved {
            self.doc.path = Some(source);
            self.worlds_stale = true;
            self.remember();
        }
    }

    /// Saves each change of the open world: its picture, its run, and its
    /// working copy.
    pub fn flush(&mut self) {
        if self.doc.file.is_none() {
            return;
        }
        self.save_thumbnail();
        if let Err(e) = self.save_run() {
            self.status = Some(e);
        }
        self.write_back();
        self.worlds_stale = true;
    }

    /// Opens a world file of the folders, at the start view.
    pub fn open_world(&mut self, path: &Path) {
        self.status = None;
        if self.doc.path.as_deref() == Some(path) {
            // The open world comes back as the user left it.
            self.screen = Screen::World;
            self.remember();
            return;
        }
        self.flush();
        match Document::open_in(path, self.folders.as_ref(), &*self.files) {
            Ok((doc, work)) => self.install(doc, work),
            Err(e) => {
                self.status = Some(e);
                return;
            }
        }
        self.enter();
    }

    /// Gives a world a new name. The name of the file stays.
    pub fn rename_world(&mut self, path: &Path, name: &str) {
        self.status = None;
        self.worlds_stale = true;
        if self.doc.path.as_deref() == Some(path) {
            if let Some(file) = &mut self.doc.file {
                let result = file
                    .set_name(name)
                    .map_err(|e| format!("Could not rename the world: {e}."));
                if result.is_ok() {
                    self.doc.world.name = name.to_owned();
                }
                self.saved(result);
            }
            return;
        }
        let Some(folders) = &self.folders else {
            return;
        };
        if let Err(e) = folders.rename(path, name, &*self.files) {
            self.status = Some(e);
        }
    }

    /// Makes a copy of a world, named with " copy". Returns its path.
    pub fn duplicate_world(&mut self, path: &Path) -> Option<PathBuf> {
        self.status = None;
        self.worlds_stale = true;
        if self.doc.path.as_deref() == Some(path) {
            self.flush();
        }
        let folders = self.folders.as_ref()?;
        match folders.duplicate(path, &*self.files) {
            Ok(to) => Some(to),
            Err(e) => {
                self.status = Some(e);
                None
            }
        }
    }

    /// Deletes a world file. If it is the open world, the sample world
    /// opens first, with no file.
    pub fn delete_world(&mut self, path: &Path) {
        self.status = None;
        self.worlds_stale = true;
        if self.doc.path.as_deref() == Some(path) {
            if let Some(work) = &mut self.run.borrow_mut().work {
                // The file goes, so the changes of the working copy go too.
                work.forget();
            }
            match Document::sample() {
                Ok(doc) => self.install(doc, None),
                Err(e) => {
                    self.status = Some(e);
                    return;
                }
            }
        }
        let Some(folders) = &self.folders else {
            return;
        };
        if let Err(e) = folders.delete(path, &*self.files) {
            self.status = Some(e);
        }
    }

    /// Makes a new world file in the folder of new worlds, and puts it in
    /// place of the open world.
    fn create_world(&mut self, world: World) {
        let Some(folders) = &self.folders else {
            self.status = Some("This device has no folder for worlds.".to_owned());
            return;
        };
        let dir = folders.new_world_dir().to_path_buf();
        let created = Document::create(world, &dir, Some(folders), &*self.files);
        match created {
            Ok((doc, work)) => {
                self.flush();
                self.install(doc, work);
                self.remember();
                self.worlds_stale = true;
            }
            Err(e) => self.status = Some(e),
        }
    }

    /// Puts `doc` in place of the open world, with its saved run.
    fn install(&mut self, doc: Document, work: Option<WorkCopy>) {
        self.globe.set_terrain(&doc.world.terrain.heights);
        let sim = restored_run(&doc, self.threaded, |n| self.gpu_for(n));
        self.grid = resumed_grid(sim.as_ref());
        // The old database closes before its working copy goes.
        let old = std::mem::replace(&mut self.doc, doc);
        drop(old);
        self.run.borrow_mut().sim = sim;
        self.set_work(work);
        self.set_maps(None);
        self.run_maps = None;
        self.diag.clear();
        self.finishings = Finishings::default();
        self.quality = saved_quality(&self.doc, &self.qualities);
        self.refinish();
        self.overlay_shown = None;
        self.explore.pin = None;
    }

    /// Shows the open world at the start view, and keeps it as the world
    /// of the next start.
    fn enter(&mut self) {
        self.globe.view = GlobeView::centered(crate::globe::START.0, crate::globe::START.1);
        self.screen = Screen::World;
        self.open_section = None;
        let has_picture = self.run.borrow().path.as_ref().is_some_and(|db| {
            isotherm_store::summary(db).is_ok_and(|summary| summary.thumbnail.is_some())
        });
        if self.doc.file.is_some() && !has_picture {
            self.save_thumbnail();
        }
        self.remember();
    }

    pub fn undo(&mut self) {
        self.edited();
        let change = self.doc.undo();
        self.apply(change);
    }

    pub fn redo(&mut self) {
        self.edited();
        let change = self.doc.redo();
        self.apply(change);
    }

    fn apply(&mut self, change: Result<Option<Change>, String>) {
        match change {
            Ok(Some(change)) => {
                if matches!(change, Change::Terrain) {
                    self.globe.set_terrain(&self.doc.world.terrain.heights);
                }
                self.save_thumbnail();
            }
            Ok(None) => {}
            Err(e) => self.status = Some(e),
        }
    }

    /// Sets the maps that the globe shows.
    pub fn set_maps(&mut self, maps: Option<Maps>) {
        self.maps = maps;
        self.diag.shown = None;
        self.maps_generation += 1;
    }

    /// Shows the newest mean of each month of `means`.
    pub fn set_means(&mut self, means: Option<isotherm_fields::Means>) {
        self.set_maps(means.as_ref().map(Maps::latest));
    }

    pub fn maps(&self) -> Option<&Maps> {
        self.maps.as_ref()
    }

    /// The maps that `layer` reads: the finished maps if they hold all the
    /// outputs of the layer.
    pub fn layer_maps(&self, layer: Layer) -> Option<&Maps> {
        Some(self.maps.as_ref()?.for_outputs(&layer.outputs()))
    }

    /// The field of the shown layer, if the run makes it.
    fn field(&self) -> Option<&isotherm_fields::Field> {
        let layer = self.shown_layer();
        self.layer_maps(layer)?.field(layer.output()?)
    }

    /// The face sizes of the grids that the maps show: the grid of the run,
    /// and the finishing grid.
    fn shown_grids(&self) -> Vec<usize> {
        let Some(maps) = self.maps.as_ref() else {
            return Vec::new();
        };
        let finished = maps.finished.as_deref();
        [Some(maps), finished]
            .into_iter()
            .flatten()
            .filter_map(Maps::face_size)
            .collect()
    }

    /// Makes the tables of the fine values for the terrain and each grid of
    /// the maps, if they changed. A run that steps needs no tables.
    fn sync_fine(&mut self) {
        if self.running() || !self.explore.detail {
            return;
        }
        let world = &self.doc.world;
        let keys: Vec<FineKey> = (self.shown_grids().into_iter())
            .map(|n| FineKey {
                terrain: self.globe.uploads(),
                grid: n,
                gravity: world.planet.gravity.to_bits(),
                sea_level: world.terrain.sea_level_m.to_bits(),
            })
            .collect();
        self.fine.retain(|(k, _)| keys.contains(k));
        for key in keys {
            if self.fine.iter().any(|(k, _)| *k == key) {
                continue;
            }
            let lapse = isotherm_sim::Params::earth().lapse(world.planet.gravity);
            let grid = isotherm_sim::Grid::new(key.grid);
            let fine = isotherm_sim::Fine::new(world, &grid, lapse);
            self.fine.push((key, Arc::new(fine)));
        }
    }

    /// The tables of the fine values for the grid of `field`. While the run
    /// steps, the maps change each year, and the globe and the readouts show
    /// the values of the cells. They also show them with the switch
    /// "Terrain detail" off.
    fn fine_for(&self, field: &isotherm_fields::Field) -> Option<&Arc<isotherm_sim::Fine>> {
        if self.running() || !self.explore.detail {
            return None;
        }
        let (_, fine) = (self.fine.iter()).find(|(k, _)| k.grid == field.face_size)?;
        Some(fine)
    }

    /// The value of the shown layer at a place in the shown period, at the
    /// resolution of the terrain, or `None` before the model fills the
    /// period.
    pub fn value_at(&self, d: vale_terrain::math::V3) -> Option<f32> {
        let period = self.explore.period;
        let layer = self.shown_layer();
        let output = layer.output()?;
        let maps = self.layer_maps(layer)?;
        let field = maps.field(output)?;
        if layer.classes() {
            return self.class_at(d).map(explore::class_value);
        }
        let fine = self.fine_for(field);
        if layer.masked() {
            let land = match fine {
                Some(fine) => {
                    let (face, x, y) = fine.texel_of(d);
                    fine.texel_height(face, x, y).1
                }
                None => self.land_for(field.face_size)?[explore::cell_of(field.face_size, d)],
            };
            if layer.hides(land) {
                return None;
            }
        }
        let cell = explore::cell_of(field.face_size, d);
        let (Some(fine), Layer::Temperature | Layer::IceAndSnow) = (fine, layer) else {
            let derive = Derive::of(&self.doc.world.planet);
            return derived::cell_value(maps, &derive, layer, period, cell);
        };
        let t = maps.field(Output::Temperature)?.get(period)?;
        Some(match layer {
            Layer::IceAndSnow => fine.cover_at(t, field.get(period)?, d),
            _ => fine.temperature_at(t, d),
        })
    }

    /// Makes the land of the cells of each grid of the maps, if the terrain
    /// or the grid changed.
    fn sync_land(&mut self) {
        let world = &self.doc.world;
        let keys: Vec<FineKey> = (self.shown_grids().into_iter())
            .map(|n| FineKey {
                terrain: self.globe.uploads(),
                grid: n,
                gravity: 0,
                sea_level: world.terrain.sea_level_m.to_bits(),
            })
            .collect();
        self.land.retain(|(k, _)| keys.contains(k));
        for key in keys {
            if self.land.iter().any(|(k, _)| *k == key) {
                continue;
            }
            let land = isotherm_sim::land_cells(world, &isotherm_sim::Grid::new(key.grid));
            self.land.push((key, Arc::new(land)));
        }
    }

    /// The land of each cell of a grid of `face_size`, if `sync_land` made
    /// it.
    pub fn land_for(&self, face_size: usize) -> Option<&Arc<Vec<bool>>> {
        let (_, land) = (self.land.iter()).find(|(k, _)| k.grid == face_size)?;
        Some(land)
    }

    /// The work that makes the overlay of the shown layer and period at the
    /// resolution of the terrain, or of the cells with no tables. `None`
    /// before the model fills the period.
    fn overlay_work(&self) -> Option<Box<dyn FnOnce() -> Picture + Send>> {
        let period = self.explore.period;
        let layer = self.shown_layer();
        let output = layer.output()?;
        let maps = self.layer_maps(layer)?;
        let field = maps.field(output)?;
        let face_size = field.face_size;
        if !derived::ready(maps, layer, period) {
            return None;
        }
        if layer.classes() {
            let maps = maps.only(&layer.outputs());
            let fine = self.fine_for(field).cloned();
            let land = match fine {
                Some(_) => None,
                None => Some(self.land_for(face_size)?.clone()),
            };
            let max_width = self.globe.max_image_width();
            return Some(Box::new(move || {
                let monthly = Monthly::of(&maps).expect("the maps have twelve months");
                let map = match (&fine, &land) {
                    (Some(fine), _) => ClassMap::fine(fine, &monthly),
                    (None, land) => ClassMap::cells(face_size, land.as_deref().unwrap(), &monthly),
                };
                let image = map.image(max_width);
                Picture::Classes(Arc::new(map), image)
            }));
        }
        // The worker derives the values from a copy of the maps that the
        // layer needs.
        let inputs = maps.only(&layer.outputs());
        let derive = Derive::of(&self.doc.world.planet);
        let bands = layer.bands();
        let fine = self.fine_for(field).cloned();
        let land = match layer.masked() {
            true => Some(self.land_for(face_size)?.clone()),
            false => None,
        };
        Some(Box::new(move || {
            Picture::Overlay(overlay(&inputs, &derive, layer, period, bands, fine, land))
        }))
    }

    /// Shows a picture of a worker on the globe.
    fn show_picture(&mut self, picture: Option<Picture>) {
        match picture {
            Some(Picture::Overlay(overlay)) => {
                self.globe.set_classes(None);
                self.globe.set_overlay(Some(overlay));
                self.classes = None;
            }
            Some(Picture::Classes(map, image)) => {
                self.globe.set_overlay(None);
                self.globe.set_classes(Some(&image));
                self.classes = Some(map);
            }
            None => {
                self.globe.set_overlay(None);
                self.globe.set_classes(None);
                self.classes = None;
            }
        }
    }

    /// The classes on the globe, while it shows a layer of classes.
    pub fn class_map(&self) -> Option<&ClassMap> {
        self.classes.as_deref()
    }

    /// The class at a place, at the resolution of the terrain, or `None`
    /// over the sea and before the run fills the twelve months of the
    /// temperature and the precipitation.
    pub fn class_at(&self, d: vale_terrain::math::V3) -> Option<isotherm_classify::Class> {
        let maps = (self.maps.as_ref()?).for_outputs(&[Output::Temperature, Output::Precipitation]);
        let monthly = Monthly::of(maps)?;
        let field = maps.field(Output::Temperature)?;
        match self.fine_for(field) {
            Some(fine) => {
                let months = fine.months_at(&monthly.temperature, &monthly.precipitation, d)?;
                Some(crate::classes::class_of(&months))
            }
            None => {
                let cell = explore::cell_of(field.face_size, d);
                let land = self.land_for(field.face_size)?;
                land[cell].then(|| monthly.cell_class(cell))
            }
        }
    }

    /// Puts the shown layer and period on the globe. A worker makes the
    /// overlay, and the globe keeps the last overlay until it is done. With
    /// no window, the overlay is made at once.
    fn sync_overlay(&mut self) {
        self.sync_fine();
        self.sync_land();
        if let Some(job) = &self.overlay_job {
            match job.try_recv() {
                Ok(picture) => {
                    self.show_picture(Some(picture));
                    self.overlay_job = None;
                }
                Err(std::sync::mpsc::TryRecvError::Disconnected) => self.overlay_job = None,
                Err(std::sync::mpsc::TryRecvError::Empty) => {}
            }
        }
        let layer = self.shown_layer();
        // A layer that does not change with the month needs all twelve.
        let period = match layer.monthly() {
            true => self.explore.period,
            false => Period::Year,
        };
        let filled = self
            .field()
            .is_some_and(|field| field.get(period).is_some());
        let fine = self.field().is_some_and(|f| self.fine_for(f).is_some());
        let wanted = filled.then_some((layer, period, self.maps_generation, fine));
        if wanted == self.overlay_shown {
            return;
        }
        self.overlay_shown = wanted;
        self.overlay_job = None;
        let Some(work) = wanted.and_then(|_| self.overlay_work()) else {
            self.show_picture(None);
            return;
        };
        if self.headless {
            self.show_picture(Some(work()));
            return;
        }
        let (send, receive) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // A newer overlay drops the receiver, and this one goes.
            let _ = send.send(work());
        });
        self.overlay_job = Some(receive);
    }

    /// Makes the rivers of the shown period while the Rivers overlay is on.
    /// With no window, the rivers are made at once.
    fn sync_rivers(&mut self) {
        if !self.explore.rivers {
            return;
        }
        let Some(maps) = self.maps.as_ref() else {
            return;
        };
        let Some(field) = maps.field(Output::Runoff) else {
            return;
        };
        let world = &self.doc.world;
        let key = crate::rivers::NetworkKey {
            terrain: self.globe.uploads(),
            grid: field.face_size,
            sea_level: world.terrain.sea_level_m.to_bits(),
            radius: world.planet.radius_m.to_bits(),
        };
        let (period, generation) = (self.explore.period, self.maps_generation);
        (self.rivers).sync(world, maps, period, key, generation, self.headless);
    }

    /// The text of the readout, or `None` with no place or no value.
    pub fn readout(&self) -> Option<String> {
        let place = self.explore.place()?;
        let value = self.value_at(place)?;
        Some(format!(
            "{} · {}",
            self.shown_layer().value_text(value),
            explore::place_text(place)
        ))
    }

    /// Draws one frame.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
        self.take_gpu_measure();
        if !self.take_device_measure() {
            ui.ctx()
                .request_repaint_after(std::time::Duration::from_millis(250));
        }
        let cloud = self.cloud_dir.lock().ok().and_then(|mut dir| dir.take());
        if let (Some(dir), Some(folders)) = (cloud, &mut self.folders) {
            folders.set_cloud(dir);
            self.worlds_stale = true;
        }
        // The card of the open world shows the view of the globe when the
        // start screen opens.
        if self.screen == Screen::Start && self.shown_screen != Screen::Start {
            self.save_thumbnail();
            self.worlds_stale = true;
        }
        self.shown_screen = self.screen;
        if self.run.borrow().write_back_due() {
            self.write_back();
        } else {
            self.follow_source();
        }
        let now = self
            .doc
            .path
            .as_ref()
            .map(|path| (path.clone(), self.view()));
        if *self.resume.borrow() != now {
            *self.resume.borrow_mut() = now;
        }
        self.step_run(ui.ctx());
        self.sync_overlay();
        self.sync_rivers();
        if self.overlay_job.is_some() || self.rivers.busy() {
            ui.ctx().request_repaint();
        }
        self.globe.contours = self.explore.contours;
        let ctx = ui.ctx().clone();
        let screen = ctx.viewport_rect();
        let safe = match self.safe_area {
            Some(insets) => screen - insets.0,
            None => ctx.content_rect(),
        };
        motion::set_instant(&ctx, self.headless || self.reduce_motion);
        let mut controls = Controls::new();
        self.cards.clear();
        if self.on_start() {
            self.refresh_worlds();
        }
        // The cards are glass when the app has a wgpu renderer.
        widgets::set_backdrop(&ctx, self.globe.backdrop());
        match self.layout {
            Layout::Desktop => self.draw_desktop(ui, screen, safe, &mut controls),
            Layout::Pad => self.draw_pad(ui, screen, safe, &mut controls),
        }
        if !self.on_start() {
            self.view_popover(&ctx, &mut controls, safe);
            self.failure_popover(&ctx, safe);
            self.month_list(&ctx, &mut controls, safe);
        }
        if self.projections && self.globe.world_view == WorldView::Flat && self.view_menu {
            self.projection_list(&ctx, &mut controls, safe);
        } else {
            self.projections = false;
        }
        if self.on_start() {
            self.sort_menu(&ctx, &mut controls, safe);
            self.start_menu(&ctx, &mut controls, safe);
            self.world_menu = WorldMenu::default();
            self.new_world
                .take_if(|form| form.purpose == Purpose::Replace);
        } else {
            self.start.sort_menu = None;
            self.start.menu = None;
            self.new_world.take_if(|form| form.purpose == Purpose::New);
            self.world_menu_list(&ctx, &mut controls, safe);
            self.file_info_card(&ctx, &mut controls, screen, safe);
        }
        // Rename… of the world menu uses the dialog of the start screen.
        self.start_dialog(&ctx, &mut controls, safe);
        self.new_world_card(&ctx, &mut controls, screen, safe);
        // The cards that closed shrink and fade out over the rest.
        motion::paint_exits(&ctx);
        self.controls = controls;
    }

    /// The globe in `rect`, with the canvas below it. The start screen
    /// has only the canvas.
    fn canvas(&mut self, ui: &mut egui::Ui, rect: Rect) {
        let bands = self.doc.world.terrain.bands();
        ui.scope_builder(egui::UiBuilder::new().max_rect(rect), |ui| {
            ui.set_clip_rect(rect);
            ui.painter().rect_filled(rect, 0.0, theme::CANVAS);
            if self.on_start() {
                return;
            }
            let resp = self.globe.show(ui, rect, theme::CANVAS, &bands);
            self.paint_over_globe(ui, rect);
            let at = |pos: Option<egui::Pos2>| pos.and_then(|pos| self.globe.direction_at(pos));
            self.explore.hover = match resp.hovered() && !resp.dragged() {
                true => at(resp.hover_pos()),
                false => None,
            };
            if resp.clicked() {
                self.explore.pin = at(resp.interact_pointer_pos());
            }
        });
    }

    /// The pad layout: the globe fills the screen, and the cards float over
    /// it in the safe area. The globe stays at the middle of the window
    /// when a card opens or closes.
    fn draw_pad(&mut self, ui: &mut egui::Ui, screen: Rect, safe: Rect, controls: &mut Controls) {
        let ctx = ui.ctx().clone();
        let class = WidthClass::of(screen.width());
        if class == WidthClass::Compact && !self.on_start() {
            self.draw_compact(ui, screen, safe, controls);
            return;
        }
        let top = row_top(screen, safe);
        // The canvas and the globe fill the screen, also the bands outside
        // the safe area, and the glass of the cards shows them below the
        // cards. The cards stay in the safe area. A layer painter clips to
        // the safe area, so the canvas paints in this ui, which clips to
        // the screen.
        self.canvas(ui, screen);

        if self.on_start() {
            // A world opens from its card.
            let margin = match class {
                WidthClass::Compact => MARGIN,
                _ => START_MARGIN,
            };
            let area = Rect::from_min_max(
                pos2(safe.left() + margin, top),
                pos2(safe.right() - margin, safe.bottom()),
            );
            let header = match class {
                WidthClass::Compact => start::Header::Narrow,
                _ => start::Header::Wide,
            };
            self.start_screen(ui, controls, area, header);
            return;
        }
        let row = TOUCH + 2.0 * PAD;
        let width = self.world_card_width(ui);
        let card = Rect::from_min_size(pos2(safe.left() + MARGIN, top), vec2(width, row));
        self.world_menu_card(&ctx, controls, card);
        let width = actions_width(false);
        let actions =
            Rect::from_min_size(pos2(safe.right() - MARGIN - width, top), vec2(width, row));
        self.actions_card(&ctx, controls, actions, false);
        // The capsule is at the middle of the window, and below the top row
        // where the row has no room for it.
        let middle = screen.center().x;
        let half = self.capsule_width(ui) / 2.0;
        let fits = middle - half >= card.right() + 8.0 && middle + half <= actions.left() - 8.0;
        let capsule_top = if fits { top } else { top + row + 8.0 };
        let capsule = self.capsule_card(ui, controls, middle, capsule_top);
        let below = capsule.bottom().max(card.bottom()) + 12.0;
        let room = Rect::from_min_max(
            pos2(safe.left() + MARGIN, below),
            pos2(safe.right() - MARGIN, safe.bottom() - MARGIN),
        );
        // The rail and the section card start below the world menu card
        // where the capsule is not above them.
        let free = |right: f32| capsule.left() >= right + 8.0 || capsule.top() <= card.top();
        let high = room.with_min_y(card.bottom() + 12.0);
        let rail_room = if free(room.left() + RAIL_WIDTH) {
            high
        } else {
            room
        };
        self.rail(&ctx, controls, rail_room.min);
        let section = self.open_section.filter(|s| s.visible());
        if let Some(section) = section {
            let right = room.left() + RAIL_WIDTH + RAIL_GAP + CARD_WIDTH;
            let card_room = if free(right) { high } else { room };
            self.section_card(&ctx, controls, card_room, section);
        }
        // The month bar is at the middle of the window, and the dock ends
        // above it.
        let bar_room = egui::Rangef::new(room.left() + RAIL_WIDTH + RAIL_GAP, room.right());
        let bar_bottom = safe.bottom() - BAR_BOTTOM;
        let bar = self.month_bar(&ctx, controls, middle, bar_bottom, bar_room);
        let band_right = screen.right() - safe.right();
        // The dock keeps its width, and a section card shows over it where
        // the window is narrow.
        let column_right = room.left() + RAIL_WIDTH + RAIL_GAP;
        let left = (screen.right() - band_right - self.dock.width).max(column_right);
        let area = vale_shell::dock::DockArea {
            screen,
            dock: Rect::from_min_max(pos2(left, below), pos2(screen.right(), bar.top() - 12.0)),
            band_left: safe.left() - screen.left(),
            band_right,
            fold: None,
            column_right,
        };
        self.show_dock(&ctx, controls, &area);
        if self.panels_menu {
            self.panels_menu_card(&ctx, controls, screen, safe, below);
        }
    }

    /// The height of the rows of a card in the last frame, with the space
    /// above and below them.
    fn measured(&self, ctx: &egui::Context, id: &str, default: f32) -> f32 {
        let id = egui::Id::new(id).with("height");
        ctx.data(|d| d.get_temp::<f32>(id)).unwrap_or(default) + 2.0 * CARD_PAD
    }

    /// The rows of a card in a scroll area. Keeps their height for the
    /// next frame.
    fn scroll_body(
        &mut self,
        ui: &mut egui::Ui,
        id: &str,
        controls: &mut Controls,
        rows: impl FnOnce(&mut IsothermApp, &mut egui::Ui, &mut Controls),
    ) {
        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
        let width = ui.available_width();
        let out = egui::ScrollArea::vertical()
            .id_salt(id)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                egui::Frame::NONE
                    .inner_margin(egui::Margin::symmetric(8, 0))
                    .show(ui, |ui| {
                        ui.set_width(width - 16.0);
                        ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                        rows(self, ui, controls);
                    });
            });
        let height = out.content_size.y;
        let key = egui::Id::new(id).with("height");
        let ctx = ui.ctx();
        let old = ctx.data(|d| d.get_temp::<f32>(key));
        if old != Some(height) {
            ctx.data_mut(|d| d.insert_temp(key, height));
            ctx.request_repaint();
        }
    }

    /// The list of the projections, next to the Projection row. A tap on
    /// a row picks the projection and closes the list.
    fn projection_list(&mut self, ctx: &egui::Context, controls: &mut Controls, safe: Rect) {
        let Some(row) = ctx.data(|d| d.get_temp::<Rect>(egui::Id::new("projection-row"))) else {
            return;
        };
        let inset = widgets::menu_inset();
        let kinds = ProjectionKind::ALL;
        let full = 2.0 * inset.y + kinds.len() as f32 * PANEL_ROW;
        let bounds = safe.shrink(8.0);
        let width = LIST_WIDTH.min(bounds.width());
        // Below the row if it fits, else above it, else as high as the
        // screen allows.
        let below = bounds.bottom() - row.bottom() - 8.0;
        let above = row.top() - 8.0 - bounds.top();
        let (top, height) = if full <= below {
            (row.bottom() + 8.0, full)
        } else if full <= above {
            (row.top() - 8.0 - full, full)
        } else if below >= above {
            (row.bottom() + 8.0, below)
        } else {
            (bounds.top(), above)
        };
        let left = row.left().clamp(bounds.left(), bounds.right() - width);
        let rect = Rect::from_min_size(pos2(left, top), vec2(width, height));
        let pressed = ctx.input(|i| {
            i.pointer
                .any_pressed()
                .then(|| i.pointer.interact_pos())
                .flatten()
        });
        if pressed.is_some_and(|p| !rect.contains(p) && !row.contains(p)) {
            self.projections = false;
            return;
        }
        self.cards.push(("projections", rect));
        ctx.data_mut(|d| d.insert_temp(egui::Id::new("projections"), rect));
        let spec = self.globe.flat.spec();
        let mut chosen = None;
        let origin = row.center().clamp(rect.min, rect.max);
        let backdrop = widgets::backdrop(ctx);
        widgets::menu_card(ctx, backdrop, "projections", rect, origin, |ui| {
            egui::ScrollArea::vertical()
                .id_salt("projections")
                .auto_shrink([false, true])
                .show(ui, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    for kind in kinds {
                        let on = kind == spec.kind;
                        if widgets::text_row(ui, controls, kind.name(), 0.0, on, true).clicked() {
                            chosen = Some(kind);
                        }
                    }
                });
        });
        if let Some(kind) = chosen {
            self.globe.flat.set_spec(ProjectionSpec { kind, ..spec });
            self.projections = false;
        }
    }

    /// Takes the paths that the Files app picked, and shows the picker
    /// that the user asked for.
    pub fn run_picker(&mut self) {
        #[cfg(target_os = "ios")]
        {
            let paths = self.picked.take();
            if !paths.is_empty() {
                let pick = self.picking.take().unwrap_or(Pick::Import);
                for path in paths {
                    self.picked_file(pick, &path);
                }
            }
            if let Some(pick) = self.pick.take()
                && let Some(picker) = &self.picker
            {
                let types: &[&str] = match pick {
                    Pick::Import => &["public.png", "public.tiff", GEOPACKAGE],
                    Pick::NewImage => &["public.png", "public.tiff"],
                    Pick::NewVale => &[GEOPACKAGE],
                };
                if picker.pick(types) {
                    self.picking = Some(pick);
                }
            }
        }
        #[cfg(not(target_os = "ios"))]
        if let Some(pick) = self.pick.take() {
            let path = match pick {
                Pick::Import => vale_shell::picker::pick_file("Heightmap", &IMPORT_TYPES),
                Pick::NewImage => vale_shell::picker::pick_file("Heightmap", &IMAGE_TYPES),
                Pick::NewVale => {
                    vale_shell::picker::pick_file("Vale project", &[worlds::EXTENSION])
                }
            };
            if let Some(path) = path {
                self.picked_file(pick, &path);
            }
        }
    }

    /// Uses a file that the file picker gave.
    pub fn picked_file(&mut self, pick: Pick, path: &Path) {
        match pick {
            Pick::Import => self.replace_heightmap(path),
            Pick::NewImage => self.new_world_image(path),
            Pick::NewVale => self.new_world_vale(path),
        }
    }
}

/// The top of the top row of the pad layout.
fn row_top(screen: Rect, safe: Rect) -> f32 {
    safe.top()
        + if safe.top() > screen.top() {
            TOP_GAP
        } else {
            TOP_MARGIN
        }
}

/// The face size of the grid of the next run: the size of a saved run that
/// continues, else the simulation grid.
fn resumed_grid(sim: Option<&Simulation>) -> usize {
    match sim.map(Simulation::face_size) {
        Some(n) if n <= memory::SIM_GRID => n,
        _ => memory::SIM_GRID,
    }
}

/// The saved run of `doc`, on the GPU that `gpu` gives for its face size.
/// A run at a grid above the simulation grid keeps its result and takes no
/// step.
fn restored_run<'a>(
    doc: &Document,
    threaded: bool,
    gpu: impl Fn(usize) -> Option<&'a isotherm_gpu::Gpu>,
) -> Option<Simulation> {
    let saved = doc.file.as_ref()?.load_run().ok().flatten()?;
    if saved.face_size > memory::SIM_GRID {
        let kept = Simulation::kept(saved);
        return Some(if threaded { kept.threaded() } else { kept });
    }
    let gpu = gpu(saved.face_size);
    Simulation::restore(&doc.world, saved, threaded, gpu).ok()
}

/// The time of a step and the memory of a run, for example
/// "12 ms per step · 7 MB".
pub fn cost_text(ms_per_step: f64, mb: f64) -> String {
    format!("{ms_per_step:.0} ms per step · {mb:.0} MB")
}

pub fn quality_name(face_size: usize) -> &'static str {
    QUALITY_NAMES
        .iter()
        .find(|(n, _)| *n == face_size)
        .map_or("Custom", |(_, name)| name)
}

fn wrapped(ui: &mut egui::Ui, text: &str, font: egui::FontId, color: egui::Color32) {
    let label = egui::RichText::new(text).font(font).color(color);
    ui.add(egui::Label::new(label).wrap());
}

/// A segmented list whose items share the width of the max rect of `ui`.
fn segments_fill(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    items: &[(&str, bool)],
    active: usize,
) -> Option<usize> {
    let card = ui.max_rect();
    let width = (card.width() - 2.0 * PAD) / items.len() as f32;
    let mut chosen = None;
    for (index, &(label, enabled)) in items.iter().enumerate() {
        let min = pos2(card.left() + PAD + index as f32 * width, card.top() + PAD);
        let rect = Rect::from_min_size(min, vec2(width, TOUCH));
        let on = index == active;
        let resp = widgets::hit(ui, controls, rect, label, Sense::click(), enabled, Some(on));
        if on {
            let thumb = rect.shrink(widgets::HIGHLIGHT_INSET);
            ui.painter()
                .rect_filled(thumb, theme::capsule(thumb), theme::raise());
        }
        widgets::fill(ui, rect, &resp, false);
        let color = widgets::fade(if on { theme::TEXT } else { theme::MUTE }, enabled);
        ui.painter().text(
            rect.center(),
            Align2::CENTER_CENTER,
            label,
            theme::body(),
            color,
        );
        if resp.clicked() && !on {
            chosen = Some(index);
        }
    }
    chosen
}

impl eframe::App for IsothermApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.run_picker();
        #[cfg(target_os = "ios")]
        if let Some(reader) = &self.reserved {
            self.camera = reader.read().camera;
        }
        #[cfg(target_os = "ios")]
        {
            self.reduce_motion = objc2_ui_kit::UIAccessibilityIsReduceMotionEnabled();
        }
        self.draw(ui);
    }

    fn on_exit(&mut self) {
        self.flush();
        self.remember();
        if let Some(e) = &self.status {
            eprintln!("isotherm-app: {e}");
        }
    }
}

/// What a worker makes for the globe: the overlay of a layer of values, or
/// the classes of a layer of classes with their picture.
pub enum Picture {
    Overlay(Overlay),
    Classes(Arc<ClassMap>, ClassImage),
}

/// The overlay of a layer of values in a period, at the resolution of the
/// terrain with `fine`. A layer of the sea or of the land needs the land of
/// each cell.
fn overlay(
    inputs: &Maps,
    derive: &Derive,
    layer: Layer,
    period: Period,
    bands: Bands,
    fine: Option<Arc<isotherm_sim::Fine>>,
    land: Option<Arc<Vec<bool>>>,
) -> Overlay {
    let face_size = inputs.fields.first().map_or(0, |f| f.face_size);
    let mut values = derived::layer_values(inputs, derive, layer, period).unwrap_or_default();
    let scale = layer.scale();
    let level = |v: f32| bands.level(f64::from(v) * scale);
    if let Some(land) = land {
        if let Some(fine) = fine {
            return Overlay {
                face_size: fine.face_size(),
                levels: masked_levels(&fine, layer, &land, &values, level),
                bands,
            };
        }
        for (v, &land) in values.iter_mut().zip(land.iter()) {
            if layer.hides(land) {
                *v = explore::LAND_VALUE;
            }
        }
        return Overlay {
            face_size,
            levels: values.iter().map(|&v| level(v)).collect(),
            bands,
        };
    }
    let t = inputs
        .field(Output::Temperature)
        .and_then(|f| f.get(period));
    match (fine, layer, t) {
        (Some(fine), Layer::Temperature | Layer::IceAndSnow, Some(t)) => {
            let levels = match layer {
                Layer::IceAndSnow => fine.cover(t, &values, level),
                _ => fine.temperature(t, level),
            };
            Overlay {
                face_size: fine.face_size(),
                levels,
                bands,
            }
        }
        _ => Overlay {
            face_size,
            levels: layer.levels(&bands, &values),
            bands,
        },
    }
}

/// The levels of a layer of the sea or of the land at the resolution of
/// the terrain: a texel that the layer hides has the gray level, and
/// another texel has the bilinear blend of the four cells around it in its
/// face. A cell that the layer hides takes the value of the cells next to
/// it.
fn masked_levels(
    fine: &isotherm_sim::Fine,
    layer: Layer,
    land: &[bool],
    values: &[f32],
    level: impl Fn(f32) -> u16,
) -> Vec<u16> {
    let n = fine.grid_size();
    let hidden: Vec<bool> = land.iter().map(|&land| layer.hides(land)).collect();
    let filled = explore::fill_land(n, &hidden, values);
    let m = fine.face_size();
    let land_level = level(explore::LAND_VALUE);
    let mut out = Vec::with_capacity(6 * m * m);
    // The cell below a texel along one axis, and the weight of the next.
    let axis: Vec<(usize, usize, f32)> = (0..m)
        .map(|k| {
            let u = ((k as f32 + 0.5) * n as f32 / m as f32 - 0.5).clamp(0.0, (n - 1) as f32);
            let i = (u.floor() as usize).min(n - 1);
            (i, (i + 1).min(n - 1), u - i as f32)
        })
        .collect();
    for face in 0..6 {
        for &(y0, y1, ty) in &axis {
            for (x, &(x0, x1, tx)) in axis.iter().enumerate() {
                let y = out.len() / m % m;
                if layer.hides(fine.texel_height(face, x, y).1) {
                    out.push(land_level);
                    continue;
                }
                let (mut sum, mut weight) = (0.0, 0.0);
                for (cy, wy) in [(y0, 1.0 - ty), (y1, ty)] {
                    for (cx, wx) in [(x0, 1.0 - tx), (x1, tx)] {
                        if let Some(v) = filled[(face * n + cy) * n + cx] {
                            sum += v * wx * wy;
                            weight += wx * wy;
                        }
                    }
                }
                out.push(match weight > 1e-6 {
                    true => level(sum / weight),
                    false => land_level,
                });
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_cost_has_the_time_of_a_step_and_the_memory() {
        assert_eq!(cost_text(12.4, 7.2), "12 ms per step · 7 MB");
    }

    #[test]
    fn a_height_has_groups_of_three_digits_and_a_unit() {
        assert_eq!(meters_text(120.4), "120 m");
        assert_eq!(meters_text(-1200.0), "−1,200 m");
        assert_eq!(meters_text(32767.0), "32,767 m");
        assert_eq!(meters_text(0.0), "0 m");
    }
}
