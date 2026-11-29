//! The screen of the app: the start screen, or the open world with the
//! globe, the top row, the section rail, and the cards.

use std::cell::RefCell;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::{Arc, Mutex};

use eframe::egui::{self, Align2, CornerRadius, Rect, Sense, pos2, vec2};
use isotherm_fields::Period;
use isotherm_import::vale_project::HeightLayer;
use isotherm_import::{Samples, Scale};
use isotherm_world::presets::ClimatePreset;
use isotherm_world::{Planet, Terrain};
use vale_shell::pad::metrics::{PAD, TOUCH, WidthClass};
use vale_shell::pad::motion;
use vale_shell::pad::number::slider_row;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, Controls, PANEL_ROW};
use vale_sphere::{ProjectionKind, ProjectionSpec};

mod capsule;
mod new_world;
mod presets_card;
mod rail;
mod sections;
mod start;
mod terrain_card;
mod top_row;
mod view_menu;
mod world_menu;

pub use capsule::{CAPSULE_TEXT, PAUSE, PLAY, RESTART, RUN, RUN_CLIMATE};
pub use presets_card::PRESET_HIGHLIGHT;
pub use rail::RAIL_WIDTH;
pub use sections::{
    CARD_WIDTH, CLOSE, CLOSEST_APPROACH, FREE, LOCK, LOCKED, MONTH_NAMES, TYPE, star_name,
};
pub use top_row::{DOCK, PANELS, VIEW, actions_width};
pub use view_menu::GRATICULE;

pub use new_world::{
    BACK, CHOOSE_FILE, CREATE_WORLD, EIGHT_BIT, FROM_IMAGE, FROM_SAMPLE, FROM_VALE, HEIGHT_LAYER,
    HEIGHTS, ImageSource, LOCATION, NEW_WORLD_TITLE, NEXT, NewWorldForm, STEPS_WARNING, Source,
    Step, ValeSource, land_text,
};
pub use start::{
    ALL_PLACES, CANCEL, DELETE, DELETE_BUTTON, DELETE_TITLE, DUPLICATE, Dialog, IN_ICLOUD, NAME,
    NEW_WORLD, OUT_OF_DATE, PAUSED, RECENT, RENAME, RENAME_BUTTON, RENAME_TITLE, SEARCH, SORT,
    STABLE, Sort, Start, WORLDS, actions_name, delete_text, open_name,
};
pub use world_menu::{
    DONE, EXPORT, FILE, FILE_INFO, FOLDER, FileInfo, MODIFIED, SIZE, WORLD_MENU, WorldMenu,
    size_text,
};

use crate::cli::Args;
use crate::document::{self, Change, Document, Read};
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

/// The step of an import that waits for the user.
pub enum Pending {
    /// An image with no units, and the heights of black and white.
    Scale {
        name: String,
        samples: Samples,
        black_m: f64,
        white_m: f64,
    },
    /// A Vale project with more than one height layer.
    Layers {
        path: PathBuf,
        name: String,
        layers: Vec<HeightLayer>,
    },
}

pub const PLANET: &str = "Planet";
pub const REPLACE_HEIGHTMAP: &str = "Replace heightmap…";
pub const SEA_LEVEL: &str = "Sea level";
/// The heights of black and of white in an image.
pub const LOWEST: &str = "Lowest";
pub const HIGHEST: &str = "Highest";
pub const UNDO: &str = "Undo";
pub const REDO: &str = "Redo";
pub const PROJECTION: &str = "Projection";
pub const SCALE_HINT: &str = "Set the lowest and the highest height.";
pub const LAYERS_HINT: &str = "Choose a height layer.";
pub const TEMPERATURE: &str = "Temperature";
pub const ICE_COVER: &str = "Ice cover";
pub const MONTH: &str = "Month";
pub const CONTOURS: &str = "Contours";
pub const RUN_HINT: &str = "Run the model to see the results.";
pub const EMPTY_PERIOD: &str = "No values for this period yet.";
pub const QUALITY: &str = "Quality";
pub const COARSE_ONLY: &str = "This device has memory for the coarse grid only.";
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
/// The width of the card of the run and the result, until the dock.
const PANEL_WIDTH: f32 = 320.0;
/// The width of the list of the projections.
const LIST_WIDTH: f32 = 280.0;
/// The space above and below the rows of a card.
const CARD_PAD: f32 = 8.0;
/// The corners of the top of a bottom sheet.
const SHEET_RADIUS: u8 = 40;

/// The space of the grabber at the top of the bottom sheet.
const GRABBER: f32 = 16.0;

/// The header of the bottom sheet: the grabber and the title. A tap or a drag on it collapses or expands the sheet.
const SHEET_HEADER: f32 = GRABBER + TOUCH;

/// The drag in points that moves the sheet to the other detent.
const SHEET_SNAP: f32 = 40.0;
/// The height of the top bar and the width of the side panel of the
/// desktop layout.
const BAR: f32 = 56.0;
const SIDE: f32 = 320.0;
/// The range of the heights of black and white, in meters.
const SCALE_RANGE: f64 = 50_000.0;
const SCALE_STEP: f64 = 100.0;

pub struct IsothermApp {
    pub screen: Screen,
    pub layout: Layout,
    /// The section whose card is open at the right of the rail.
    pub open_section: Option<Section>,
    /// The page of a section in the bottom sheet of a compact screen.
    pub sheet_page: Option<Section>,
    /// The view popover is open, below the view button at `view_anchor`.
    pub view_menu: bool,
    view_anchor: Option<Rect>,
    /// The Panels menu is open.
    pub panels_menu: bool,
    /// The dock shows.
    pub dock_open: bool,
    /// A tap on the text of the capsule asked for the Run panel.
    pub run_panel: bool,
    /// The list of the months of the closest approach is open.
    pub month_menu: bool,
    /// The list of the projections is open.
    pub projections: bool,
    pub doc: Document,
    pub globe: Globe,
    /// The step of an import that waits for the user.
    pub pending: Option<Pending>,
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
    /// The maps of the run that the globe shows.
    maps: Option<Maps>,
    /// The count of the calls of `set_maps`.
    maps_generation: u64,
    pub explore: Explore,
    /// The bottom sheet of a compact screen shows only its header.
    pub sheet_collapsed: bool,
    /// The distance of the drag of the sheet header, down from its start.
    sheet_drag: Option<f32>,
    /// The layer, the period, and the means generation of the overlay on
    /// the globe.
    overlay_shown: Option<(Layer, Period, u64)>,
    /// The run of the model. The save of the iOS life cycle shares it.
    pub run: Rc<RefCell<Run>>,
    /// The face sizes that the quality setting offers.
    pub qualities: Vec<usize>,
    /// The face size of the next run.
    pub quality: usize,
    /// A new run steps on a worker thread.
    pub threaded: bool,
    /// The save of the run when the app leaves the foreground.
    #[cfg(target_os = "ios")]
    pub lifecycle: Option<vale_shell::lifecycle::Observer>,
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

impl IsothermApp {
    /// The app with `doc` open.
    pub fn new(doc: Document, layout: Layout) -> IsothermApp {
        let globe = Globe::new(&doc.world.terrain.heights);
        let qualities = memory::qualities(memory::available());
        let sim = restored_run(&doc, false);
        let quality = sim.as_ref().map_or_else(
            || memory::default_quality(&qualities),
            Simulation::face_size,
        );
        let run = Run {
            sim,
            path: doc.path.clone(),
            work: None,
        };
        let mut app = IsothermApp {
            screen: Screen::World,
            layout,
            open_section: None,
            sheet_page: None,
            view_menu: false,
            view_anchor: None,
            panels_menu: false,
            dock_open: true,
            run_panel: false,
            month_menu: false,
            projections: false,
            doc,
            globe,
            pending: None,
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
            sheet_collapsed: false,
            sheet_drag: None,
            maps: None,
            maps_generation: 0,
            explore: Explore::default(),
            overlay_shown: None,
            run: Rc::new(RefCell::new(run)),
            qualities,
            quality,
            threaded: false,
            #[cfg(target_os = "ios")]
            lifecycle: None,
            #[cfg(target_os = "ios")]
            picker: None,
            #[cfg(target_os = "ios")]
            picked: Default::default(),
        };
        app.take_maps();
        app
    }

    /// Moves the steps of the run to a worker thread, for the window.
    pub fn set_threaded(&mut self) {
        self.threaded = true;
        let mut run = self.run.borrow_mut();
        run.sim = run.sim.take().map(Simulation::threaded);
    }

    /// Shows the maps of a year that ended in the run.
    fn take_maps(&mut self) {
        let news = self
            .run
            .borrow_mut()
            .sim
            .as_mut()
            .and_then(Simulation::take_maps);
        if let Some(maps) = news {
            self.set_maps(Some(maps));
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
            run.sim.as_mut().is_some_and(|sim| {
                sim.frame();
                sim.phase() == Phase::Running
            })
        };
        self.take_maps();
        running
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
            .is_some_and(|sim| sim.settings_key() != self.doc.settings_key(self.quality))
    }

    /// The count of finished years of the run.
    pub fn run_year(&self) -> u64 {
        self.run.borrow().sim.as_ref().map_or(0, Simulation::year)
    }

    /// What the run capsule shows.
    pub fn capsule(&self) -> CapsuleState {
        CapsuleState::of(self.phase(), self.run_year(), self.stale())
    }

    /// Starts a new run of the world at the quality setting, from year 0.
    /// The result of the old run goes at once.
    pub fn start_run(&mut self) {
        let key = self.doc.settings_key(self.quality);
        let mut sim = Simulation::new(&self.doc.world, self.quality, key, self.threaded);
        sim.resume();
        self.run.borrow_mut().sim = Some(sim);
        self.set_maps(None);
    }

    /// Discards the run and starts again from year 0.
    pub fn restart(&mut self) {
        self.start_run();
    }

    /// Continues a paused run whose settings are current.
    pub fn play(&mut self) {
        if self.stale() {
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
                    run.save()
                }
                _ => Ok(()),
            }
        };
        if let Err(e) = result {
            self.status = Some(e);
        }
    }

    /// The main action of the run capsule: pause a running run, continue a
    /// paused run that is current, else start a new run.
    pub fn toggle_run(&mut self) {
        match self.capsule() {
            CapsuleState::Running(_) => self.pause(),
            CapsuleState::Paused(_) => self.play(),
            CapsuleState::Stable(_) => {}
            CapsuleState::NoRun | CapsuleState::OutOfDate | CapsuleState::Failed => {
                self.start_run()
            }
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
        self.quality = face_size;
        let key = self.doc.settings_key(face_size);
        let mut sim = Simulation::new(&self.doc.world, face_size, key, false);
        sim.run_steps(years * u64::from(isotherm_sim::STEPS_PER_YEAR));
        let (phase, year) = (sim.phase(), sim.year());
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
        Ok(format!(
            "{head}: global mean {mean:.1} °C, equator minus pole {diff:.1} °C"
        ))
    }

    /// Sets the face size of the next run. A running run pauses, and its
    /// result is out of date at another size.
    pub fn set_quality(&mut self, face_size: usize) {
        if face_size != self.quality {
            self.quality = face_size;
            self.edited();
        }
    }

    /// The app with the sample world.
    pub fn sample(layout: Layout) -> Result<IsothermApp, String> {
        Ok(IsothermApp::new(Document::sample()?, layout))
    }

    /// The app that the arguments ask for. With no `--project`, the app
    /// opens the last world in the state folder `state`, at its last view.
    /// With no last world, it opens the start screen over the sample world.
    pub fn from_args(args: &Args, state: Option<&Path>) -> Result<IsothermApp, String> {
        IsothermApp::from_args_in(args, state, None, Box::new(PlainFiles))
    }

    /// `from_args` with the folders of the worlds. The last world opens
    /// as a working copy if it is in iCloud Drive.
    pub fn from_args_in(
        args: &Args,
        state: Option<&Path>,
        folders: Option<Folders>,
        files: Box<dyn Files>,
    ) -> Result<IsothermApp, String> {
        let last = state.and_then(worlds::last_world);
        let ((doc, work), view) = match (&args.project, last) {
            (Some(path), _) => ((Document::open(path)?, None), None),
            (None, Some((path, view))) => match Document::open_in(&path, folders.as_ref(), &*files)
            {
                Ok(open) => (open, view),
                Err(_) => ((Document::sample()?, None), None),
            },
            (None, None) => ((Document::sample()?, None), None),
        };
        let start_screen = state.is_some() && args.project.is_none() && doc.file.is_none();
        let mut app = IsothermApp::new(doc, args.layout());
        app.set_work(work);
        app.folders = folders;
        app.files = files;
        app.state_dir = state.map(Path::to_path_buf);
        app.open_section = args.section;
        app.sheet_page = app.open_section.filter(|_| args.size.0 < 600.0);
        app.sheet_collapsed = args.sheet_detent == crate::cli::SheetDetent::Title;
        app.globe.world_view = args.view;
        app.globe.flat.set_spec(args.flat_spec());
        app.safe_area = args.safe_area;
        if let Some(view) = view {
            app.apply_view(&view);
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

    /// Reads an import file. A heightmap in meters and a Vale project with
    /// one height layer go into the world at once. Else the panel asks
    /// for the rest.
    pub fn import_path(&mut self, path: &Path) {
        self.status = None;
        self.pending = None;
        match document::read_import(path) {
            Ok(Read::Terrain { name, terrain }) => self.finish_import(&name, *terrain),
            Ok(Read::Scale { name, samples }) => {
                let scale = Scale::default();
                self.pending = Some(Pending::Scale {
                    name,
                    samples,
                    black_m: scale.black_m,
                    white_m: scale.white_m,
                });
            }
            Ok(Read::Layers { path, name, layers }) => {
                self.pending = Some(Pending::Layers { path, name, layers });
            }
            Err(e) => self.status = Some(e),
        }
    }

    /// Puts an imported terrain in the world, and shows it. With no open
    /// world file, the import makes a new world file.
    fn finish_import(&mut self, name: &str, terrain: Terrain) {
        self.pending = None;
        if self.doc.file.is_none() {
            let world = World {
                name: name.to_owned(),
                planet: self.doc.world.planet.clone(),
                terrain,
            };
            self.create_world(world);
            self.save_thumbnail();
            return;
        }
        self.edited();
        let result = self.doc.import(name, terrain, None);
        self.globe.set_terrain(&self.doc.world.terrain.heights);
        self.saved(result);
        self.save_thumbnail();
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

    /// Writes the picture of the open world to its file.
    pub fn save_thumbnail(&mut self) {
        let Some(file) = &mut self.doc.file else {
            return;
        };
        let picture = thumbnail::render(&self.doc.world.terrain, &self.globe.view, thumbnail::SIZE);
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
        let sim = restored_run(&doc, self.threaded);
        if let Some(sim) = &sim {
            self.quality = sim.face_size();
        }
        // The old database closes before its working copy goes.
        let old = std::mem::replace(&mut self.doc, doc);
        drop(old);
        self.run.borrow_mut().sim = sim;
        self.set_work(work);
        self.set_maps(None);
        self.take_maps();
        self.overlay_shown = None;
        self.pending = None;
        self.explore.pin = None;
    }

    /// Shows the open world at the start view, and keeps it as the world
    /// of the next start.
    fn enter(&mut self) {
        self.globe.view = GlobeView::centered(crate::globe::START.0, crate::globe::START.1);
        self.screen = Screen::World;
        self.open_section = None;
        self.sheet_page = None;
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
        self.maps_generation += 1;
    }

    /// Shows the newest mean of each month of `means`.
    pub fn set_means(&mut self, means: Option<isotherm_fields::Means>) {
        self.set_maps(means.as_ref().map(Maps::latest));
    }

    pub fn maps(&self) -> Option<&Maps> {
        self.maps.as_ref()
    }

    /// The field of the shown layer, if the run makes it.
    fn field(&self) -> Option<&isotherm_fields::Field> {
        self.maps.as_ref()?.field(self.explore.layer.output())
    }

    /// Puts the shown layer and period on the globe.
    fn sync_overlay(&mut self) {
        let period = self.explore.period;
        let layer = self.explore.layer;
        let filled = self
            .field()
            .is_some_and(|field| field.get(period).is_some());
        let wanted = filled.then_some((layer, period, self.maps_generation));
        if wanted == self.overlay_shown {
            return;
        }
        self.overlay_shown = wanted;
        let overlay = wanted.and_then(|_| {
            let field = self.field()?;
            let bands = layer.bands();
            Some(Overlay {
                face_size: field.face_size,
                levels: layer.levels(&bands, field.get(period)?),
                bands,
            })
        });
        self.globe.set_overlay(overlay);
    }

    /// The text of the readout, or `None` with no place or no value.
    pub fn readout(&self) -> Option<String> {
        let place = self.explore.place()?;
        let value = explore::value_at(self.field()?, self.explore.period, place)?;
        Some(format!(
            "{} · {}",
            self.explore.layer.value_text(value),
            explore::place_text(place)
        ))
    }

    /// Draws one frame.
    pub fn draw(&mut self, ui: &mut egui::Ui) {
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
        self.globe.contours = self.explore.contours;
        let ctx = ui.ctx().clone();
        let screen = ctx.viewport_rect();
        let safe = match self.safe_area {
            Some(insets) => screen - insets.0,
            None => ctx.content_rect(),
        };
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
        } else {
            self.start.sort_menu = None;
            self.start.menu = None;
            self.new_world = None;
            self.world_menu_list(&ctx, &mut controls, safe);
            self.file_info_card(&ctx, &mut controls, screen, safe);
        }
        // Rename… of the world menu uses the dialog of the start screen.
        self.start_dialog(&ctx, &mut controls, safe);
        self.new_world_card(&ctx, &mut controls, screen, safe);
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

    /// The desktop layout: a top bar with the world name, the run capsule,
    /// and the actions, the rail and the open section at the left, the
    /// result at the right, and the globe between them.
    fn draw_desktop(
        &mut self,
        ui: &mut egui::Ui,
        screen: Rect,
        safe: Rect,
        controls: &mut Controls,
    ) {
        if self.on_start() {
            self.desktop_start(ui, controls, screen, safe);
            return;
        }
        let ctx = ui.ctx().clone();
        let bar = Rect::from_min_max(screen.min, pos2(screen.right(), safe.top() + BAR));
        let section = self.open_section.filter(|s| s.visible());
        let left_width = RAIL_WIDTH + 16.0 + section.map_or(0.0, |_| SIDE);
        let left = Rect::from_min_max(
            pos2(screen.left(), bar.bottom()),
            pos2(safe.left() + left_width, screen.bottom()),
        );
        let right_width = if self.dock_open { PANEL_WIDTH } else { 0.0 };
        let right = Rect::from_min_max(pos2(safe.right() - right_width, bar.bottom()), screen.max);
        let globe = Rect::from_min_max(
            pos2(left.right(), bar.bottom()),
            pos2(right.left(), screen.bottom()),
        );
        self.canvas(ui, globe);
        let painter = ui.painter().clone();
        // The bar and the columns are opaque, with the color of a card.
        let [r, g, b, _] = theme::card().to_srgba_unmultiplied();
        let fill = egui::Color32::from_rgb(r, g, b);
        let line = egui::Stroke::new(1.0, theme::divider());
        painter.rect_filled(bar, 0.0, fill);
        painter.hline(bar.x_range(), bar.bottom(), line);
        painter.rect_filled(left, 0.0, fill);
        painter.vline(left.right(), left.y_range(), line);
        if self.dock_open {
            painter.rect_filled(right, 0.0, fill);
            painter.vline(right.left(), right.y_range(), line);
        }

        let y = safe.top() + BAR / 2.0;
        self.desktop_world_buttons(ui, controls, safe.left() + 8.0, y);
        let row = TOUCH + 2.0 * PAD;
        self.capsule_card(ui, controls, safe.center().x, y - row / 2.0);
        let width = actions_width(false);
        let actions = Rect::from_min_size(
            pos2(safe.right() - 8.0 - width, y - row / 2.0),
            vec2(width, row),
        );
        self.actions_card(&ctx, controls, actions, false);

        self.rail(&ctx, controls, pos2(safe.left() + 8.0, bar.bottom() + 8.0));
        if let Some(section) = section {
            let body = Rect::from_min_max(
                pos2(safe.left() + RAIL_WIDTH + 16.0, bar.bottom() + CARD_PAD),
                pos2(left.right() - 8.0, safe.bottom() - CARD_PAD),
            );
            self.column(
                ui,
                controls,
                section.card_id(),
                body,
                |app, ui, controls| {
                    app.section_body(ui, controls, section);
                },
            );
        }
        if self.dock_open {
            let body = Rect::from_min_max(
                pos2(right.left() + 8.0, bar.bottom() + CARD_PAD),
                pos2(safe.right() - 8.0, safe.bottom() - CARD_PAD),
            );
            self.column(ui, controls, "dock", body, |app, ui, controls| {
                app.result_rows(ui, controls);
            });
        }
        self.readout_card(&ctx, globe.shrink(MARGIN));
    }

    /// A column of rows of the desktop in `body`.
    fn column(
        &mut self,
        ui: &mut egui::Ui,
        controls: &mut Controls,
        id: &'static str,
        body: Rect,
        rows: impl FnOnce(&mut IsothermApp, &mut egui::Ui, &mut Controls),
    ) {
        self.cards.push((id, body));
        let layout = egui::Layout::top_down(egui::Align::Min);
        let builder = egui::UiBuilder::new()
            .max_rect(body)
            .layout(layout)
            .id_salt(id);
        let mut child = ui.new_child(builder);
        child.set_clip_rect(body);
        self.scroll_body(&mut child, id, controls, rows);
    }

    /// The readout card at the bottom middle of `area`.
    fn readout_card(&mut self, ctx: &egui::Context, area: Rect) {
        if self.on_start() {
            return;
        }
        if let Some(text) = self.readout() {
            let rect = explore::readout_card(ctx, area, &text);
            self.cards.push((explore::READOUT, rect));
        }
    }

    /// The pad layout: the globe fills the screen, and the cards float over
    /// it in the safe area. The globe stays at the middle of the window
    /// when a card opens or closes.
    fn draw_pad(&mut self, ui: &mut egui::Ui, screen: Rect, safe: Rect, controls: &mut Controls) {
        let ctx = ui.ctx().clone();
        let class = WidthClass::of(screen.width());
        let top = safe.top()
            + if safe.top() > screen.top() {
                TOP_GAP
            } else {
                TOP_MARGIN
            };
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
        let compact = class == WidthClass::Compact;
        let width = self.world_card_width(ui, compact);
        let card = Rect::from_min_size(pos2(safe.left() + MARGIN, top), vec2(width, row));
        self.world_menu_card(&ctx, controls, card, compact);
        let width = actions_width(compact);
        let actions =
            Rect::from_min_size(pos2(safe.right() - MARGIN - width, top), vec2(width, row));
        self.actions_card(&ctx, controls, actions, compact);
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
        if compact {
            self.sheet(&ctx, controls, safe);
        } else {
            self.rail(&ctx, controls, room.min);
            if let Some(section) = self.open_section.filter(|s| s.visible()) {
                let min = pos2(room.left() + RAIL_WIDTH + 12.0, below);
                self.section_card(&ctx, controls, min, room.height(), section);
            }
            if self.dock_open {
                let width = PANEL_WIDTH.min(room.width() / 2.0);
                let height = self.measured(&ctx, "dock", 3.0 * PANEL_ROW);
                let rect = Rect::from_min_size(
                    pos2(room.right() - width, room.top()),
                    vec2(width, height.min(room.height())),
                );
                self.floating_card(&ctx, controls, "dock", rect, |app, ui, controls| {
                    app.result_rows(ui, controls);
                });
            }
        }
        // The readout stays above the sheet of a compact screen.
        let sheet = self.cards.iter().find(|(id, _)| *id == "sheet");
        let bottom = sheet.map_or(room.bottom(), |(_, rect)| rect.top() - 12.0);
        let area = Rect::from_min_max(room.min, pos2(room.right(), bottom));
        self.readout_card(&ctx, area);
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

    /// A card with rows, in `rect`.
    fn floating_card(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        id: &'static str,
        rect: Rect,
        rows: impl FnOnce(&mut IsothermApp, &mut egui::Ui, &mut Controls),
    ) {
        self.cards.push((id, rect));
        let radius = CornerRadius::same(theme::CARD_RADIUS as u8);
        let backdrop = self.globe.backdrop();
        widgets::card(ctx, backdrop, id, rect, egui::Order::Middle, radius, |ui| {
            let body = rect.shrink2(vec2(8.0, CARD_PAD));
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(body).layout(layout));
            self.scroll_body(&mut child, id, controls, rows);
        });
    }

    /// The bottom sheet of a compact screen, with the panel and the view
    /// rows below a header. It is at most half as high as the safe area,
    /// and only as high as its header when it is collapsed.
    fn sheet(&mut self, ctx: &egui::Context, controls: &mut Controls, safe: Rect) {
        let id = "sheet";
        let full = (self.measured(ctx, id, 4.0 * PANEL_ROW) + SHEET_HEADER)
            .min(safe.height() / 2.0)
            .max(SHEET_HEADER + CARD_PAD);
        let open = motion::value(
            ctx,
            egui::Id::new("sheet-open"),
            if self.sheet_collapsed { 0.0 } else { 1.0 },
            motion::SNAPPY,
        );
        let low = SHEET_HEADER + CARD_PAD;
        let height = (low + (full - low) * open - self.sheet_drag.unwrap_or(0.0)).clamp(low, full);
        let rect = Rect::from_min_max(
            pos2(safe.left() + 8.0, safe.bottom() - 8.0 - height),
            pos2(safe.right() - 8.0, safe.bottom() - 8.0),
        );
        self.cards.push((id, rect));
        let radius = CornerRadius {
            nw: SHEET_RADIUS,
            ne: SHEET_RADIUS,
            sw: theme::CARD_RADIUS as u8,
            se: theme::CARD_RADIUS as u8,
        };
        let backdrop = self.globe.backdrop();
        widgets::card(ctx, backdrop, id, rect, egui::Order::Middle, radius, |ui| {
            let header = Rect::from_min_size(rect.min, vec2(rect.width(), SHEET_HEADER));
            self.sheet_header(ui, controls, header, (height - low) / (full - low).max(1.0));
            let body = Rect::from_min_max(
                pos2(rect.left() + 8.0, header.bottom()),
                pos2(rect.right() - 8.0, rect.bottom() - CARD_PAD),
            );
            if body.height() < 1.0 {
                return;
            }
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut child = ui.new_child(
                egui::UiBuilder::new()
                    .max_rect(body)
                    .layout(layout)
                    .id_salt("sheet-body"),
            );
            child.set_clip_rect(body);
            self.scroll_body(&mut child, id, controls, |app, ui, controls| {
                app.sheet_rows(ui, controls);
            });
        });
    }

    /// The header of the bottom sheet in `rect`: the grabber and the title
    /// of the workspace. A tap collapses or expands the sheet, and a drag
    /// moves it with the finger. `open` is the part of the way from the
    /// collapsed sheet to the open sheet, from 0 to 1.
    fn sheet_header(&mut self, ui: &mut egui::Ui, controls: &mut Controls, rect: Rect, open: f32) {
        let handle = Rect::from_center_size(
            pos2(rect.center().x, rect.top() + GRABBER / 2.0 + 2.0),
            vec2(36.0, 5.0),
        );
        ui.painter().rect_filled(handle, 2.5, theme::divider());
        ui.painter().text(
            pos2(rect.left() + 20.0, rect.top() + GRABBER + TOUCH / 2.0),
            Align2::LEFT_CENTER,
            self.sheet_title(),
            theme::title(),
            theme::TEXT,
        );
        let label = if self.sheet_collapsed {
            "Expand sheet"
        } else {
            "Collapse sheet"
        };
        let resp = ui
            .interact(rect, ui.id().with("sheet-header"), Sense::click_and_drag())
            .on_hover_cursor(egui::CursorIcon::Grab);
        resp.widget_info(|| egui::WidgetInfo::labeled(egui::WidgetType::Button, true, label));
        controls.push(widgets::Control {
            name: label.to_owned(),
            rect,
        });
        if resp.clicked() {
            self.sheet_collapsed = !self.sheet_collapsed;
        }
        if resp.dragged() {
            *self.sheet_drag.get_or_insert(0.0) += resp.drag_delta().y;
        }
        if resp.drag_stopped() {
            let drag = self.sheet_drag.take().unwrap_or(0.0);
            if drag > SHEET_SNAP {
                self.sheet_collapsed = true;
            } else if drag < -SHEET_SNAP {
                self.sheet_collapsed = false;
            }
            // The sheet moves on from where the finger left it.
            motion::set(ui.ctx(), egui::Id::new("sheet-open"), open);
        }
    }

    /// The title of the bottom sheet: the name of the page of a section,
    /// or "Planet".
    fn sheet_title(&self) -> &'static str {
        self.sheet_page.map_or(PLANET, Section::name)
    }

    /// The rows of the bottom sheet: the page of a section, or a row for
    /// each section and the result below them.
    fn sheet_rows(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        if let Some(section) = self.sheet_page {
            let back = format!("‹ {PLANET}");
            if widgets::text_row_as(ui, controls, BACK, &back, 0.0, false, true).clicked() {
                self.sheet_page = None;
                return;
            }
            self.section_body(ui, controls, section);
            return;
        }
        for section in Section::ALL.into_iter().filter(|s| s.visible()) {
            if widgets::text_row(ui, controls, section.name(), 0.0, false, true).clicked() {
                self.sheet_page = Some(section);
            }
        }
        ui.add_space(12.0);
        self.result_rows(ui, controls);
    }

    /// The rows of the result and the run, until the dock: the layer, the
    /// month, the contours, the legend, and the quality.
    fn result_rows(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        self.explore_rows(ui, controls);
        ui.add_space(12.0);
        self.run_rows(ui, controls);
    }

    /// The rows of the Explore panel: the layer, the month, the contours,
    /// and the legend.
    fn explore_rows(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        if self.maps.is_none() {
            ui.add_space(4.0);
            wrapped(ui, RUN_HINT, theme::body(), theme::TEXT);
            ui.add_space(4.0);
            return;
        }
        for layer in Layer::ALL {
            let on = layer == self.explore.layer;
            if widgets::text_row(ui, controls, layer.name(), 0.0, on, true).clicked() {
                self.explore.layer = layer;
            }
        }
        let mut value = explore::period_index(self.explore.period) as f64;
        let text = explore::period_name(self.explore.period);
        let resp = slider_row(ui, controls, MONTH, &mut value, 0.0..=12.0, text);
        if resp.changed {
            self.explore.period = explore::period_at(value.round().clamp(0.0, 12.0) as usize);
        }
        widgets::switch_row(ui, controls, CONTOURS, CONTOURS, &mut self.explore.contours);
        ui.add_space(4.0);
        let layer = self.explore.layer;
        explore::legend(ui, &layer.bands(), layer.unit());
        let filled = self
            .field()
            .is_some_and(|field| field.get(self.explore.period).is_some());
        if !filled {
            wrapped(ui, EMPTY_PERIOD, theme::hint(), theme::MUTE);
        }
    }

    /// The rows of the run: the quality and the cost of the run.
    fn run_rows(&mut self, ui: &mut egui::Ui, controls: &mut Controls) {
        let ms = self
            .run
            .borrow()
            .sim
            .as_ref()
            .map_or(0.0, Simulation::ms_per_step);
        let size = self.quality;
        let label = |ui: &mut egui::Ui, text: &str| -> Rect {
            let (row, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), PANEL_ROW), Sense::hover());
            let inner = Rect::from_min_max(pos2(row.left() + PAD, row.top()), row.max);
            let layout = egui::Layout::left_to_right(egui::Align::Center);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(inner).layout(layout));
            let text = egui::RichText::new(text)
                .font(theme::body())
                .color(theme::TEXT);
            child.add(egui::Label::new(text).selectable(false));
            row
        };

        let row = label(ui, QUALITY);
        let mut sizes = self.qualities.clone();
        if !sizes.contains(&size) {
            sizes.push(size);
        }
        let names: Vec<&str> = sizes.iter().map(|&n| quality_name(n)).collect();
        let active = sizes.iter().position(|&n| n == size).unwrap_or(0);
        if let Some(i) = small_segments_in(ui, controls, row, &names, active) {
            self.set_quality(sizes[i]);
        }
        ui.add_space(4.0);
        let mb = memory::run_bytes(size) as f64 / f64::from(1 << 20);
        wrapped(ui, &cost_text(ms, mb), theme::hint(), theme::MUTE);
        if self.qualities.len() == 1 {
            ui.add_space(4.0);
            wrapped(ui, COARSE_ONLY, theme::hint(), theme::MUTE);
        }
        // An open section shows the error in its card.
        let in_card = self.open_section.is_some() || self.sheet_page.is_some();
        if !in_card && let Some(status) = &self.status {
            ui.add_space(4.0);
            wrapped(ui, status, theme::hint(), theme::WARN);
        }
        ui.add_space(4.0);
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
            Pick::Import => self.import_path(path),
            Pick::NewImage => self.new_world_image(path),
            Pick::NewVale => self.new_world_vale(path),
        }
    }
}

/// The run that a world file keeps. A saved run opens at its own size,
/// also a size that this device does not offer for a new run.
fn restored_run(doc: &Document, threaded: bool) -> Option<Simulation> {
    let saved = doc.file.as_ref()?.load_run().ok().flatten()?;
    Simulation::restore(&doc.world, saved, threaded).ok()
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

/// A small segmented control at the right of `row`.
fn small_segments_in(
    ui: &egui::Ui,
    controls: &mut Controls,
    row: Rect,
    labels: &[&str],
    active: usize,
) -> Option<usize> {
    let width = widgets::small_segments_width(ui, labels).min(row.width() * 0.7);
    let height = (TOUCH - 8.0).min(row.height());
    let rect = Rect::from_min_size(
        pos2(row.right() - width, row.center().y - height / 2.0),
        vec2(width, height),
    );
    widgets::small_segments(ui, controls, rect, labels, active)
}

/// A button with a text and no fill. Its right edge and its middle are at
/// `right`.
fn plain_button(
    ui: &egui::Ui,
    controls: &mut Controls,
    right: egui::Pos2,
    name: &str,
) -> egui::Response {
    let width = widgets::text_width(ui, name, theme::body()) + 36.0;
    let rect = Rect::from_min_size(
        pos2(right.x - width, right.y - TOUCH / 2.0),
        vec2(width, TOUCH),
    );
    let resp = widgets::hit(ui, controls, rect, name, Sense::click(), true, None);
    widgets::fill(ui, rect, &resp, false);
    ui.painter().text(
        rect.center(),
        Align2::CENTER_CENTER,
        name,
        theme::body(),
        theme::TEXT,
    );
    resp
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
