//! The new world form. Its steps are the source, then the heights of an
//! image or the height layer of a Vale project, and then the name and the
//! folder.

use std::path::{Path, PathBuf};

use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, Sense, pos2, vec2};
use isotherm_import::vale_project::{self, HeightLayer};
use isotherm_import::{Samples, Scale};
use isotherm_world::{Planet, Terrain, World};
use vale_globe::view::GlobeView;
use vale_shell::pad::icons::{self, Icon};
use vale_shell::pad::metrics::{PAD, TOUCH, WidthClass};
use vale_shell::pad::number::stepper_row;
use vale_shell::pad::theme;
use vale_shell::pad::widgets::{self, BODY_PAD, Controls, HIGHLIGHT_INSET, PANEL_ROW};

use super::start::{Field, button_at, label_at, medium, one_line, plain, secondary, text_field};
use super::{
    CANCEL, HIGHEST, IsothermApp, LOWEST, Layout, MARGIN, NAME, Pick, SCALE_RANGE, SCALE_STEP,
    SEA_LEVEL, grouped, meters_text,
};
use crate::document::{self, Document};
use crate::thumbnail;
use crate::worlds::Location;

pub const FROM_IMAGE: &str = "Heightmap image…";
pub const FROM_VALE: &str = "Vale project…";
pub const FROM_SAMPLE: &str = "Sample world";
pub const NEW_WORLD_TITLE: &str = "New world";
pub const HEIGHTS: &str = "Heights";
pub const HEIGHT_LAYER: &str = "Height layer";
pub const CHOOSE_FILE: &str = "Choose file…";
pub const BACK: &str = "Back";
pub const NEXT: &str = "Next";
pub const CREATE_WORLD: &str = "Create world";
pub const EIGHT_BIT: &str = "8-bit";
pub const STEPS_WARNING: &str = "The heights of an 8-bit image can show steps.";
pub const LOCATION: &str = "Location";
/// The name of a world from the sample world.
const SAMPLE_NAME: &str = "Earth";

/// The height of the header: the back button, the title and the step dots,
/// and the main button.
const HEADER: f32 = 57.0;
/// The widths of the card of the heights step and of the other steps.
const WIDE: f32 = 760.0;
const NARROW: f32 = 540.0;
/// The height of the card of the heights step. Each step has the top edge
/// of that card.
const HEIGHTS_CARD: f32 = 470.0;
const LEFT_COLUMN: f32 = 356.0;
const COLUMN_GAP: f32 = 24.0;
const FILE_ROW: f32 = 60.0;
const HEIGHT_ROW: f32 = 56.0;
const WARNING_LINE: f32 = 24.0;
const GLOBE_BOX: f32 = 240.0;
const HISTOGRAM: f32 = 72.0;
const AXIS: f32 = 18.0;
/// The width of the label column of the name step.
const LABEL_WIDTH: f32 = 84.0;
/// The width of a stepper: two buttons and the value.
const STEPPER: f32 = 2.0 * TOUCH + 84.0;
/// The ranges of levels of the share of the area at each height, and the
/// bars of the histogram.
const BINS: usize = 256;
const BARS: usize = 128;
/// The largest width of the picture of the image.
const PREVIEW_WIDTH: usize = 512;
/// The face size of the terrain of the preview globe.
const PREVIEW_FACE: usize = 128;
const GLOBE_PIXELS: u32 = 256;

const SEA_BAR: Color32 = Color32::from_rgba_premultiplied(110, 149, 193, 230);
const LAND_BAR: Color32 = Color32::from_rgba_premultiplied(194, 169, 116, 242);

/// The share of land as the form shows it, for example "28 % land".
pub fn land_text(share: f64) -> String {
    format!("{} % land", (share * 100.0).round())
}

/// A step of the form.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    #[default]
    Source,
    Heights,
    Layer,
    Name,
}

impl Step {
    /// The step dot of the step.
    fn dot(self) -> usize {
        match self {
            Step::Source => 0,
            Step::Heights | Step::Layer => 1,
            Step::Name => 2,
        }
    }

    fn title(self) -> &'static str {
        match self {
            Step::Source => NEW_WORLD_TITLE,
            Step::Heights => HEIGHTS,
            Step::Layer => HEIGHT_LAYER,
            Step::Name => NAME,
        }
    }
}

/// A heightmap image and the heights that the form gives it.
pub struct ImageSource {
    /// The name of the file.
    pub file: String,
    pub samples: Samples,
    pub scale: Scale,
    pub sea_level_m: f64,
    /// The share of the area in each of `BINS` ranges of levels.
    area: Vec<f64>,
    /// A small cube map of the image, for the preview globe.
    coarse: Terrain,
    preview: Option<egui::TextureHandle>,
    /// The preview globe and the heights that it shows.
    globe: Option<([f64; 3], egui::TextureHandle)>,
}

impl ImageSource {
    /// Reads a PNG or a TIFF heightmap.
    pub fn read(path: &Path) -> Result<ImageSource, String> {
        let file = document::file_name(path);
        let error = |e: &dyn std::fmt::Display| format!("Could not read {file}: {e}.");
        let bytes = std::fs::read(path).map_err(|e| error(&e))?;
        let samples = isotherm_import::read_image(&file, &bytes).map_err(|e| error(&e))?;
        let scale = Scale::default();
        let coarse =
            isotherm_import::to_terrain(&samples, scale, PREVIEW_FACE).map_err(|e| error(&e))?;
        Ok(ImageSource {
            sea_level_m: coarse.sea_level_m,
            area: area_shares(&samples),
            file,
            samples,
            scale,
            coarse,
            preview: None,
            globe: None,
        })
    }

    /// The bit depth of the grey levels, or `None` for heights in meters.
    pub fn bits(&self) -> Option<u8> {
        self.samples.bits()
    }

    /// The lowest and the highest height.
    pub fn heights(&self) -> (f64, f64) {
        match self.samples {
            Samples::Levels { .. } => (self.scale.black_m, self.scale.white_m),
            Samples::Meters { low_m, high_m, .. } => (low_m, high_m),
        }
    }

    /// The share of the area above the sea level.
    pub fn land_share(&self) -> f64 {
        let (low, high) = self.heights();
        let at = (self.sea_level_m - low) / (high - low) * BINS as f64;
        let above = |(i, _): &(usize, &f64)| *i as f64 + 0.5 > at;
        self.area
            .iter()
            .enumerate()
            .filter(above)
            .map(|(_, a)| a)
            .sum()
    }

    /// The terrain of the new world.
    fn terrain(&self) -> Result<Terrain, String> {
        let mut terrain = document::scale_terrain(&self.samples, self.scale)?;
        terrain.sea_level_m = terrain.clamp_sea(self.sea_level_m);
        Ok(terrain)
    }

    /// Keeps the sea level between the lowest and the highest height.
    fn clamp_sea(&mut self) {
        let (low, high) = self.heights();
        self.sea_level_m = self.sea_level_m.clamp(low, high);
    }

    /// The picture of the image, made at the first use.
    fn preview(&mut self, ctx: &egui::Context) -> egui::TextureHandle {
        if let Some(texture) = &self.preview {
            return texture.clone();
        }
        let (Samples::Levels {
            width,
            height,
            levels,
            ..
        }
        | Samples::Meters {
            width,
            height,
            levels,
            ..
        }) = &self.samples;
        let (width, height) = (*width, *height);
        let w = width.clamp(1, PREVIEW_WIDTH);
        let h = (height * w / width.max(1)).max(1);
        let grey = (0..w * h).map(|i| {
            let (x, y) = (i % w * width / w, i / w * height / h);
            (levels.get(y * width + x).copied().unwrap_or(0) >> 8) as u8
        });
        let image = egui::ColorImage::from_gray_iter([w, h], grey);
        let texture = ctx.load_texture("new world image", image, egui::TextureOptions::LINEAR);
        self.preview = Some(texture.clone());
        texture
    }

    /// The preview globe at the current heights.
    fn globe(&mut self, ctx: &egui::Context) -> egui::TextureHandle {
        let (low, high) = self.heights();
        let key = [low, high, self.sea_level_m];
        if let Some((shown, texture)) = &self.globe
            && *shown == key
        {
            return texture.clone();
        }
        self.coarse.low_m = low;
        self.coarse.high_m = high;
        self.coarse.sea_level_m = self.sea_level_m;
        let view = GlobeView::centered(crate::globe::START.0, crate::globe::START.1);
        let picture = thumbnail::render(&self.coarse, &view, GLOBE_PIXELS);
        let size = [picture.width as usize, picture.height as usize];
        let image = egui::ColorImage::from_rgba_unmultiplied(size, &picture.rgba);
        let options = egui::TextureOptions::LINEAR;
        let texture = match self.globe.take() {
            Some((_, mut texture)) => {
                texture.set(image, options);
                texture
            }
            None => ctx.load_texture("new world globe", image, options),
        };
        self.globe = Some((key, texture.clone()));
        texture
    }
}

/// The share of the area of the globe in each of `BINS` ranges of levels.
/// A row of an equirectangular image covers less area near the poles.
fn area_shares(samples: &Samples) -> Vec<f64> {
    let (Samples::Levels {
        width,
        height,
        levels,
        ..
    }
    | Samples::Meters {
        width,
        height,
        levels,
        ..
    }) = samples;
    let mut area = vec![0.0; BINS];
    for (row, line) in levels.chunks((*width).max(1)).enumerate() {
        let lat = ((row as f64 + 0.5) / *height as f64 - 0.5) * std::f64::consts::PI;
        let weight = lat.cos();
        for &level in line {
            area[usize::from(level >> 8)] += weight;
        }
    }
    let total: f64 = area.iter().sum();
    if total > 0.0 {
        area.iter_mut().for_each(|a| *a /= total);
    }
    area
}

/// A Vale project and the height layer that the form takes from it.
pub struct ValeSource {
    pub path: PathBuf,
    /// The name of the world of the project.
    pub name: String,
    pub radius_m: f64,
    pub layers: Vec<HeightLayer>,
    /// The index of the chosen layer.
    pub layer: usize,
}

impl ValeSource {
    /// Reads the world and the height layers of a Vale project.
    pub fn read(path: &Path) -> Result<ValeSource, String> {
        let file = document::file_name(path);
        let read = |e: isotherm_import::ImportError| format!("Could not read {file}: {e}.");
        let layers = vale_project::height_layers(path).map_err(read)?;
        if layers.is_empty() {
            return Err(format!("{file} has no height layers."));
        }
        let world = vale_project::world(path).map_err(read)?;
        let name = match world.name.trim() {
            "" => document::world_name(path),
            name => name.to_owned(),
        };
        Ok(ValeSource {
            path: path.to_path_buf(),
            name,
            radius_m: world.radius_m,
            layers,
            layer: 0,
        })
    }
}

/// Where the terrain of the new world comes from.
pub enum Source {
    Image(Box<ImageSource>),
    Vale(ValeSource),
    Sample,
}

/// The new world form.
#[derive(Default)]
pub struct NewWorldForm {
    pub step: Step,
    pub source: Option<Source>,
    pub name: String,
    /// The folder of the new world.
    pub location: Location,
    /// The last error, as one short sentence.
    pub error: Option<String>,
    /// The name field takes the focus in the next frame.
    focus: bool,
}

impl NewWorldForm {
    pub fn new(location: Location) -> NewWorldForm {
        NewWorldForm {
            location,
            ..NewWorldForm::default()
        }
    }

    /// The heightmap image of the form.
    pub fn image(&self) -> Option<&ImageSource> {
        match &self.source {
            Some(Source::Image(image)) => Some(image),
            _ => None,
        }
    }

    pub fn image_mut(&mut self) -> Option<&mut ImageSource> {
        match &mut self.source {
            Some(Source::Image(image)) => Some(image),
            _ => None,
        }
    }

    /// The Vale project of the form.
    pub fn vale_mut(&mut self) -> Option<&mut ValeSource> {
        match &mut self.source {
            Some(Source::Vale(vale)) => Some(vale),
            _ => None,
        }
    }

    fn go(&mut self, step: Step) {
        self.step = step;
        self.focus = step == Step::Name;
    }

    /// Goes to the step before. Returns false on the first step.
    fn back(&mut self) -> bool {
        let step = match (self.step, &self.source) {
            (Step::Source, _) => return false,
            (Step::Name, Some(Source::Image(image))) if !image.samples.has_units() => Step::Heights,
            (Step::Name, Some(Source::Vale(vale))) if vale.layers.len() > 1 => Step::Layer,
            _ => Step::Source,
        };
        self.go(step);
        true
    }

    /// The world that the form makes.
    fn world(&self) -> Result<World, String> {
        let name = self.name.trim().to_owned();
        match &self.source {
            Some(Source::Image(image)) => Ok(World {
                name,
                planet: Planet::earth(),
                terrain: image.terrain()?,
            }),
            Some(Source::Vale(vale)) => {
                let id = vale.layers.get(vale.layer).map(|l| l.id);
                let world = document::vale_world(&vale.path, id)?;
                Ok(World { name, ..world })
            }
            Some(Source::Sample) => Ok(World {
                name,
                ..Document::sample()?.world
            }),
            None => Err("Choose a source.".to_owned()),
        }
    }

    /// The height of the body of the current step.
    fn body_height(&self, compact: bool, cloud: bool, width: f32) -> f32 {
        let error = if self.error.is_some() { 36.0 } else { 0.0 };
        match self.step {
            Step::Source => 12.0 + 3.0 * PANEL_ROW + error + 16.0,
            Step::Layer => {
                let rows = match &self.source {
                    Some(Source::Vale(vale)) => vale.layers.len(),
                    _ => 0,
                };
                12.0 + rows as f32 * PANEL_ROW + 16.0
            }
            Step::Name => {
                let location = if cloud { HEIGHT_ROW } else { 0.0 };
                12.0 + HEIGHT_ROW + location + error + 16.0
            }
            Step::Heights => {
                let eight_bit = self.image().and_then(ImageSource::bits) == Some(8);
                let area = Rect::from_min_size(egui::Pos2::ZERO, vec2(width, 0.0));
                HeightsLayout::new(area, compact, eight_bit).bottom
            }
        }
    }
}

/// The places of the parts of the heights step.
struct HeightsLayout {
    image: Rect,
    file: Rect,
    divider: f32,
    lowest: Rect,
    highest: Rect,
    warning: Option<Rect>,
    globe: Option<Rect>,
    histogram: Rect,
    axis: Rect,
    sea: Rect,
    bottom: f32,
}

impl HeightsLayout {
    /// Two columns in the card of the iPad and the desktop, and one column
    /// in the sheet of the iPhone, from the top of `area`.
    fn new(area: Rect, compact: bool, eight_bit: bool) -> HeightsLayout {
        let (left, top, width) = match compact {
            true => (
                area.left() + BODY_PAD,
                area.top() + 8.0,
                area.width() - 2.0 * BODY_PAD,
            ),
            false => (area.left() + 24.0, area.top() + 24.0, LEFT_COLUMN),
        };
        let image = Rect::from_min_size(pos2(left, top), vec2(width, width / 2.0));
        let file = Rect::from_min_size(image.left_bottom(), vec2(width, FILE_ROW));
        let divider = file.bottom() + 4.0;
        let lowest = Rect::from_min_size(pos2(left, divider + 5.0), vec2(width, HEIGHT_ROW));
        let highest = lowest.translate(vec2(0.0, HEIGHT_ROW));
        let warning = eight_bit
            .then(|| Rect::from_min_size(highest.left_bottom(), vec2(width, WARNING_LINE)));
        let below = warning.map_or(highest.bottom(), |w| w.bottom());
        let (globe, histogram) = match compact {
            true => (
                None,
                Rect::from_min_size(pos2(left, below + 12.0), vec2(width, HISTOGRAM)),
            ),
            false => {
                let right = left + LEFT_COLUMN + COLUMN_GAP;
                let width = area.right() - 24.0 - right;
                let globe = Rect::from_min_size(pos2(right, top), vec2(width, GLOBE_BOX));
                let histogram =
                    Rect::from_min_size(pos2(right, globe.bottom() + 6.0), vec2(width, HISTOGRAM));
                (Some(globe), histogram)
            }
        };
        let axis = Rect::from_min_size(histogram.left_bottom(), vec2(histogram.width(), AXIS));
        let sea = Rect::from_min_size(
            pos2(axis.left(), axis.bottom() + 2.0),
            vec2(axis.width(), PANEL_ROW),
        );
        let end = if compact { 16.0 } else { 20.0 };
        HeightsLayout {
            bottom: below.max(sea.bottom()) + end - area.top(),
            image,
            file,
            divider,
            lowest,
            highest,
            warning,
            globe,
            histogram,
            axis,
            sea,
        }
    }
}

/// What the user did on the form in one frame.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Did {
    Nothing,
    Close,
    Back,
    Next,
    Pick(Pick),
    Sample,
    Create,
}

impl IsothermApp {
    /// Opens the new world form.
    pub fn new_world_form(&mut self) {
        self.status = None;
        self.new_world = Some(NewWorldForm::new(self.new_world_location()));
    }

    /// The folder of the next new world.
    fn new_world_location(&self) -> Location {
        self.folders
            .as_ref()
            .map(|f| f.choice())
            .unwrap_or_default()
    }

    /// The form, opened if it is closed.
    fn form(&mut self) -> &mut NewWorldForm {
        let location = self.new_world_location();
        self.new_world
            .get_or_insert_with(|| NewWorldForm::new(location))
    }

    /// Takes a heightmap image for the new world. An image with no units
    /// goes to the heights step.
    pub fn new_world_image(&mut self, path: &Path) {
        let form = self.form();
        match ImageSource::read(path) {
            Ok(image) => {
                let units = image.samples.has_units();
                form.error = None;
                form.name = document::world_name(path);
                form.source = Some(Source::Image(Box::new(image)));
                form.go(if units { Step::Name } else { Step::Heights });
            }
            Err(e) => {
                form.error = Some(e);
                form.go(Step::Source);
            }
        }
    }

    /// Takes a Vale project for the new world. A project with more than one
    /// height layer goes to the layer step.
    pub fn new_world_vale(&mut self, path: &Path) {
        let form = self.form();
        match ValeSource::read(path) {
            Ok(vale) => {
                let many = vale.layers.len() > 1;
                form.error = None;
                form.name = vale.name.clone();
                form.source = Some(Source::Vale(vale));
                form.go(if many { Step::Layer } else { Step::Name });
            }
            Err(e) => {
                form.error = Some(e);
                form.go(Step::Source);
            }
        }
    }

    /// Takes the sample world for the new world.
    pub fn new_world_sample(&mut self) {
        let form = self.form();
        form.error = None;
        form.name = SAMPLE_NAME.to_owned();
        form.source = Some(Source::Sample);
        form.go(Step::Name);
    }

    /// Makes the world of the form, and opens it. An error keeps the form
    /// open.
    pub fn create_new_world(&mut self) {
        let Some(mut form) = self.new_world.take() else {
            return;
        };
        let world = match form.world() {
            Ok(world) => world,
            Err(e) => {
                form.error = Some(e);
                self.new_world = Some(form);
                return;
            }
        };
        if let Some(folders) = &mut self.folders
            && folders.cloud().is_some()
        {
            folders.set_choice(form.location);
        }
        self.status = None;
        let before = self.doc.path.clone();
        self.create_world(world);
        if self.doc.path == before {
            form.error = self.status.take();
            self.new_world = Some(form);
            return;
        }
        self.enter();
    }

    /// The new world form: a card over a dark fill on the iPad and the
    /// desktop, and a bottom sheet on the iPhone.
    pub(super) fn new_world_card(
        &mut self,
        ctx: &egui::Context,
        controls: &mut Controls,
        screen: Rect,
        safe: Rect,
    ) {
        let Some(mut form) = self.new_world.take() else {
            return;
        };
        let compact =
            self.layout == Layout::Pad && WidthClass::of(screen.width()) == WidthClass::Compact;
        let cloud = self.folders.as_ref().is_some_and(|f| f.cloud().is_some());
        let band = if compact {
            screen.bottom() - safe.bottom()
        } else {
            0.0
        };
        let width = match (compact, form.step) {
            (true, _) => screen.width(),
            (false, Step::Heights) => WIDE.min(safe.width() - 2.0 * MARGIN),
            (false, _) => NARROW.min(safe.width() - 2.0 * MARGIN),
        };
        let body = form.body_height(compact, cloud, width);
        let (rect, radius) = if compact {
            let top = (screen.bottom() - band - HEADER - body).max(safe.top() + 8.0);
            let r = theme::CARD_RADIUS as u8;
            let radius = CornerRadius {
                nw: r,
                ne: r,
                sw: 0,
                se: 0,
            };
            (
                Rect::from_min_max(pos2(screen.left(), top), screen.max),
                radius,
            )
        } else {
            let top = (safe.center().y - HEIGHTS_CARD / 2.0).max(safe.top() + MARGIN);
            let height = (HEADER + body).min(safe.bottom() - MARGIN - top);
            let rect = Rect::from_min_size(
                pos2(safe.center().x - width / 2.0, top),
                vec2(width, height),
            );
            (rect, CornerRadius::same(theme::CARD_RADIUS as u8))
        };
        // The form covers each other control.
        controls.clear();
        self.cards.push(("new-world", rect.intersect(safe)));
        let mut did = Did::Nothing;
        widgets::form_card(ctx, "new-world", screen, rect, radius, compact, |ui| {
            did = header(ui, controls, rect, &form);
            let area = Rect::from_min_max(
                pos2(rect.left(), rect.top() + HEADER),
                pos2(rect.right(), rect.bottom() - band),
            );
            let layout = egui::Layout::top_down(egui::Align::Min);
            let mut child = ui.new_child(egui::UiBuilder::new().max_rect(area).layout(layout));
            child.set_clip_rect(area.intersect(ui.clip_rect()));
            child.spacing_mut().item_spacing = egui::Vec2::ZERO;
            egui::ScrollArea::vertical()
                .id_salt("new-world-body")
                .auto_shrink(false)
                .show(&mut child, |ui| {
                    ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
                    let body = match form.step {
                        Step::Source => source_body(ui, controls, &form),
                        Step::Heights => heights_body(ui, controls, &mut form, compact),
                        Step::Layer => layer_body(ui, controls, &mut form),
                        Step::Name => {
                            let phone = compact;
                            name_body(ui, controls, &mut form, cloud.then_some(phone))
                        }
                    };
                    if body != Did::Nothing {
                        did = body;
                    }
                });
        });
        // The Escape key cancels, as on macOS.
        if ctx.input(|i| i.key_pressed(egui::Key::Escape)) {
            did = Did::Close;
        }
        match did {
            Did::Nothing => {}
            Did::Close => return,
            Did::Back => {
                if !form.back() {
                    return;
                }
            }
            Did::Next => form.go(Step::Name),
            Did::Pick(pick) => self.pick = Some(pick),
            Did::Sample => {
                self.new_world = Some(form);
                self.new_world_sample();
                return;
            }
            Did::Create => {
                self.new_world = Some(form);
                self.create_new_world();
                return;
            }
        }
        self.new_world = Some(form);
    }
}

/// The header: "Back" or "Cancel", the title with the step dots, and
/// "Next" or "Create world".
fn header(ui: &mut egui::Ui, controls: &mut Controls, rect: Rect, form: &NewWorldForm) -> Did {
    let bar = Rect::from_min_size(rect.min, vec2(rect.width(), HEADER));
    let y = bar.top() + 28.0;
    let first = form.step == Step::Source;
    let label = if first { CANCEL } else { BACK };
    let icon = if first { 0.0 } else { 22.0 };
    let width = (widgets::text_width(ui, label, theme::body()) + icon + 24.0).max(TOUCH);
    let button = Rect::from_min_size(pos2(bar.left() + 10.0, y - TOUCH / 2.0), vec2(width, TOUCH));
    let resp = widgets::hit(ui, controls, button, label, Sense::click(), true, None);
    widgets::fill(ui, button, &resp, false);
    let mut at = button.left() + 12.0;
    if !first {
        let chevron = Rect::from_min_size(pos2(at - 4.0, y - 9.0), vec2(18.0, 18.0));
        icons::paint(ui.painter(), chevron, Icon::Back, 18.0, theme::TEXT);
        at += icon;
    }
    let painter = ui.painter();
    painter.text(
        pos2(at, y),
        Align2::LEFT_CENTER,
        label,
        theme::body(),
        theme::TEXT,
    );
    let mut did = if resp.clicked() {
        Did::Back
    } else {
        Did::Nothing
    };

    let title = form.step.title();
    let at = pos2(bar.center().x, bar.top() + 20.0);
    let font = medium(ui.ctx(), 16.0);
    painter.text(at, Align2::CENTER_CENTER, title, font, theme::TEXT);
    for dot in 0..3 {
        let x = bar.center().x + (dot as f32 - 1.0) * 12.0;
        let color = match dot == form.step.dot() {
            true => theme::TEXT,
            false => Color32::from_white_alpha(77),
        };
        painter.circle_filled(pos2(x, bar.top() + 41.0), 3.0, color);
    }

    let right = pos2(bar.right() - 8.0, y);
    match form.step {
        Step::Source => {}
        Step::Heights | Step::Layer => {
            if widgets::accent_button(ui, controls, right, NEXT).clicked() {
                did = Did::Next;
            }
        }
        Step::Name => {
            let ready = !form.name.trim().is_empty();
            if widgets::accent_button_in(ui, controls, right, CREATE_WORLD, ready).clicked() {
                did = Did::Create;
            }
        }
    }
    let line = Rect::from_min_max(pos2(bar.left(), bar.bottom() - 1.0), bar.right_bottom());
    ui.painter().rect_filled(line, 0.0, theme::divider());
    did
}

/// The rows of the body inside the padding of the card.
fn padded<R>(ui: &mut egui::Ui, add: impl FnOnce(&mut egui::Ui) -> R) -> R {
    let margin = egui::Margin::symmetric(BODY_PAD as i8, 0);
    egui::Frame::NONE
        .inner_margin(margin)
        .show(ui, |ui| {
            ui.spacing_mut().item_spacing = egui::Vec2::ZERO;
            add(ui)
        })
        .inner
}

/// A line with the last error.
fn error_line(ui: &mut egui::Ui, error: &Option<String>) {
    if let Some(error) = error {
        let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 36.0), Sense::hover());
        let label = egui::RichText::new(error)
            .font(theme::body())
            .color(theme::WARN);
        ui.put(line, egui::Label::new(label).truncate());
    }
}

/// The three sources, each a row with an icon.
fn source_body(ui: &mut egui::Ui, controls: &mut Controls, form: &NewWorldForm) -> Did {
    ui.add_space(12.0);
    padded(ui, |ui| {
        let mut did = Did::Nothing;
        let rows = [
            (FROM_IMAGE, Icon::Raster, Did::Pick(Pick::NewImage)),
            (FROM_VALE, Icon::Layers, Did::Pick(Pick::NewVale)),
            (FROM_SAMPLE, Icon::World, Did::Sample),
        ];
        for (label, icon, then) in rows {
            let resp = widgets::text_row(ui, controls, label, 36.0, false, true);
            let at = Rect::from_min_size(
                pos2(resp.rect.left(), resp.rect.center().y - widgets::ICON / 2.0),
                vec2(widgets::ICON, widgets::ICON),
            );
            icons::paint(ui.painter(), at, icon, widgets::ICON, theme::MUTE);
            if resp.clicked() {
                did = then;
            }
        }
        error_line(ui, &form.error);
        did
    })
}

/// The height layers of the Vale project. A tap chooses one.
fn layer_body(ui: &mut egui::Ui, controls: &mut Controls, form: &mut NewWorldForm) -> Did {
    ui.add_space(12.0);
    let Some(vale) = form.vale_mut() else {
        return Did::Nothing;
    };
    padded(ui, |ui| {
        for (i, layer) in vale.layers.iter().enumerate() {
            let on = i == vale.layer;
            let resp = widgets::text_row(ui, controls, &layer.name, 0.0, on, true);
            if on {
                let tick = Rect::from_center_size(
                    pos2(resp.rect.right() - 11.0, resp.rect.center().y),
                    vec2(22.0, 22.0),
                );
                icons::paint(ui.painter(), tick, Icon::Tick, 18.0, theme::ACCENT);
            }
            if resp.clicked() {
                vale.layer = i;
            }
        }
    });
    Did::Nothing
}

/// The name field, and the location if the device has iCloud Drive.
/// `location`: `Some(phone)` shows the location.
fn name_body(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    form: &mut NewWorldForm,
    location: Option<bool>,
) -> Did {
    ui.add_space(12.0);
    let focus = std::mem::take(&mut form.focus);
    padded(ui, |ui| {
        let mut did = Did::Nothing;
        let (row, _) =
            ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT_ROW), Sense::hover());
        let y = row.center().y;
        let painter = ui.painter();
        painter.text(
            pos2(row.left(), y),
            Align2::LEFT_CENTER,
            NAME,
            theme::body(),
            theme::MUTE,
        );
        let field = Rect::from_min_max(
            pos2(row.left() + LABEL_WIDTH, y - TOUCH / 2.0),
            pos2(row.right(), y + TOUCH / 2.0),
        );
        let resp = text_field(
            ui,
            controls,
            field,
            NAME,
            &mut form.name,
            focus,
            Field::default(),
        );
        let ready = !form.name.trim().is_empty();
        if ready && resp.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
            did = Did::Create;
        }
        if let Some(phone) = location {
            let (row, _) =
                ui.allocate_exact_size(vec2(ui.available_width(), HEIGHT_ROW), Sense::hover());
            ui.painter().text(
                pos2(row.left(), row.center().y),
                Align2::LEFT_CENTER,
                LOCATION,
                theme::body(),
                theme::MUTE,
            );
            let labels = Location::ALL.map(|l| l.label(phone));
            let width = widgets::segments_width(ui, &labels);
            let track = Rect::from_min_size(
                pos2(
                    row.left() + LABEL_WIDTH - PAD,
                    row.center().y - TOUCH / 2.0 - PAD,
                ),
                vec2(width, TOUCH + 2.0 * PAD),
            );
            let back = track.shrink(PAD - HIGHLIGHT_INSET);
            ui.painter()
                .rect_filled(back, theme::capsule(back), Color32::from_black_alpha(60));
            let items = labels.map(|l| (l, true));
            let active = Location::ALL.iter().position(|&l| l == form.location);
            let child = ui.new_child(egui::UiBuilder::new().max_rect(track));
            if let Some(i) = widgets::segments(&child, controls, &items, active.unwrap_or(0)) {
                form.location = Location::ALL[i];
            }
        }
        error_line(ui, &form.error);
        did
    })
}

/// The heights step: the image, its size and depth, the lowest and the
/// highest height, and the preview globe and the histogram with the sea
/// level.
fn heights_body(
    ui: &mut egui::Ui,
    controls: &mut Controls,
    form: &mut NewWorldForm,
    compact: bool,
) -> Did {
    let Some(image) = form.image_mut() else {
        return Did::Nothing;
    };
    let ctx = ui.ctx().clone();
    let eight_bit = image.bits() == Some(8);
    let width = ui.available_width();
    let top = ui.cursor().min;
    let probe = Rect::from_min_size(top, vec2(width, 0.0));
    let at = HeightsLayout::new(probe, compact, eight_bit);
    ui.allocate_exact_size(vec2(width, at.bottom), Sense::hover());
    let mut did = Did::Nothing;

    // The picture of the image.
    let preview = image.preview(&ctx);
    let picture = egui::Image::new((preview.id(), at.image.size())).corner_radius(16);
    ui.put(at.image, picture);
    let stroke = egui::Stroke::new(1.0, Color32::from_white_alpha(25));
    ui.painter()
        .rect_stroke(at.image, 16.0, stroke, egui::StrokeKind::Inside);

    // The name of the file, its size and its depth, and "Choose file…".
    let choose = button_at(
        ui,
        controls,
        pos2(at.file.right(), at.file.center().y),
        CHOOSE_FILE,
        true,
        plain(),
    );
    if choose.clicked() {
        did = Did::Pick(Pick::NewImage);
    }
    let text_left = at.file.left() + 4.0;
    let text_width = choose.rect.left() - 12.0 - text_left;
    let name = one_line(ui, &image.file, theme::body(), theme::TEXT, text_width);
    let painter = ui.painter();
    painter.galley(
        pos2(text_left, at.file.top() + 20.0 - name.size().y / 2.0),
        name,
        theme::TEXT,
    );
    let small = theme::font(13.0);
    let y = at.file.top() + 42.0;
    let size = format!(
        "{} × {} · ",
        grouped(image.samples.width() as f64),
        grouped(image.samples.height() as f64)
    );
    let size_rect = painter.text(
        pos2(text_left, y),
        Align2::LEFT_CENTER,
        size,
        small.clone(),
        secondary(),
    );
    let depth_left = size_rect.right();
    match image.bits() {
        Some(8) => {
            let icon = Rect::from_min_size(pos2(depth_left, y - 7.0), vec2(14.0, 14.0));
            icons::paint(painter, icon, Icon::Warning, 14.0, theme::WARN);
            let text = painter.text(
                pos2(icon.right() + 4.0, y),
                Align2::LEFT_CENTER,
                EIGHT_BIT,
                small,
                theme::WARN,
            );
            label_at(ui, icon.union(text), EIGHT_BIT);
        }
        Some(bits) => {
            painter.text(
                pos2(depth_left, y),
                Align2::LEFT_CENTER,
                format!("{bits}-bit"),
                small,
                secondary(),
            );
        }
        None => {}
    }
    let line = Rect::from_min_max(
        pos2(at.file.left(), at.divider - 0.5),
        pos2(at.file.right(), at.divider + 0.5),
    );
    ui.painter().rect_filled(line, 0.0, theme::divider());

    // The lowest and the highest height, each with the grey of its level.
    let (mut low, mut high) = image.heights();
    let rows = [
        (at.lowest, LOWEST, Color32::BLACK, true),
        (at.highest, HIGHEST, Color32::WHITE, false),
    ];
    for (row, label, swatch, is_low) in rows {
        let chip = Rect::from_min_size(
            pos2(row.left() + 4.0, row.center().y - 9.0),
            vec2(28.0, 18.0),
        );
        ui.painter().rect_filled(chip, 5.0, swatch);
        let edge = match is_low {
            true => Color32::from_white_alpha(89),
            false => Color32::from_black_alpha(77),
        };
        let stroke = egui::Stroke::new(1.0, edge);
        ui.painter()
            .rect_stroke(chip, 5.0, stroke, egui::StrokeKind::Inside);
        let room = Rect::from_min_max(
            pos2(chip.right() + 12.0, row.center().y - PANEL_ROW / 2.0),
            pos2(row.right(), row.center().y + PANEL_ROW / 2.0),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(room));
        let (value, range) = match is_low {
            true => (&mut low, -SCALE_RANGE..=high - SCALE_STEP),
            false => (&mut high, low + SCALE_STEP..=SCALE_RANGE),
        };
        let text = meters_text(*value);
        stepper_row(&mut child, controls, label, value, SCALE_STEP, range, &text);
    }
    if image.samples.bits().is_some() {
        image.scale = Scale {
            black_m: low,
            white_m: high,
        };
        image.clamp_sea();
    }
    if let Some(warning) = at.warning {
        let at = pos2(warning.left() + 4.0, warning.center().y);
        let font = theme::hint();
        let rect = ui
            .painter()
            .text(at, Align2::LEFT_CENTER, STEPS_WARNING, font, theme::WARN);
        label_at(ui, rect, STEPS_WARNING);
    }

    // The preview globe.
    if let Some(globe) = at.globe {
        let texture = image.globe(&ctx);
        let side = globe.width().min(globe.height());
        let disc = Rect::from_center_size(globe.center(), vec2(side, side));
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        ui.painter().image(texture.id(), disc, uv, Color32::WHITE);
    }

    // The histogram, its axis, and the sea level.
    let (low, high) = image.heights();
    let sea = image.sea_level_m;
    let sea_x = paint_histogram(ui.painter(), at.histogram, &image.area, (low, high), sea);
    let axis_font = theme::font(11.0);
    let painter = ui.painter();
    let y = at.axis.center().y + 2.0;
    let left = painter.text(
        pos2(at.axis.left(), y),
        Align2::LEFT_CENTER,
        grouped(low),
        axis_font.clone(),
        secondary(),
    );
    let right = painter.text(
        pos2(at.axis.right(), y),
        Align2::RIGHT_CENTER,
        meters_text(high),
        axis_font.clone(),
        secondary(),
    );
    let mid = widgets::text_width(ui, &grouped(sea), axis_font.clone()) / 2.0;
    if sea_x - mid > left.right() + 6.0 && sea_x + mid < right.left() - 6.0 {
        ui.painter().text(
            pos2(sea_x, y),
            Align2::CENTER_CENTER,
            grouped(sea),
            axis_font,
            secondary(),
        );
    }
    let mut level = sea;
    let mut child = ui.new_child(egui::UiBuilder::new().max_rect(at.sea));
    let text = meters_text(level);
    stepper_row(
        &mut child,
        controls,
        SEA_LEVEL,
        &mut level,
        SCALE_STEP,
        low..=high,
        &text,
    );
    image.sea_level_m = level;
    let share = land_text(image.land_share());
    let at_share = pos2(at.sea.right() - STEPPER - 12.0, at.sea.center().y);
    let label = widgets::text_width(ui, SEA_LEVEL, theme::body());
    let room = at_share.x - at.sea.left() - label - 8.0;
    if widgets::text_width(ui, &share, theme::body()) <= room {
        let rect = ui.painter().text(
            at_share,
            Align2::RIGHT_CENTER,
            &share,
            theme::body(),
            secondary(),
        );
        label_at(ui, rect, &share);
    }
    did
}

/// Paints the histogram of the share of the area at each height, in sea
/// blue below the sea level and in land sand above it, and the line of the
/// sea level with its handle. Returns the x of the line.
fn paint_histogram(
    painter: &egui::Painter,
    rect: Rect,
    area: &[f64],
    (low, high): (f64, f64),
    sea: f64,
) -> f32 {
    painter.rect_filled(rect, 14.0, Color32::from_black_alpha(87));
    let bars: Vec<f64> = area
        .chunks(BINS / BARS)
        .map(|c| c.iter().sum::<f64>().sqrt())
        .collect();
    let most = bars.iter().copied().fold(0.0, f64::max).max(1e-12);
    let at = ((sea - low) / (high - low)).clamp(0.0, 1.0) as f32;
    let width = rect.width() / BARS as f32;
    let base = rect.bottom() - 6.0;
    for (i, bar) in bars.iter().enumerate() {
        let height = ((bar / most) as f32 * (rect.height() - 16.0)).max(1.0);
        let x = rect.left() + i as f32 * width;
        let below = (i as f32 + 0.5) / (BARS as f32) < at;
        let color = if below { SEA_BAR } else { LAND_BAR };
        let bar = Rect::from_min_max(pos2(x, base - height), pos2(x + width + 0.3, base));
        painter.rect_filled(bar, 0.0, color);
    }
    let x = rect.left() + at * rect.width();
    let stroke = egui::Stroke::new(2.0, Color32::WHITE);
    painter.line_segment(
        [pos2(x, rect.top() - 4.0), pos2(x, rect.bottom() + 4.0)],
        stroke,
    );
    let handle = Rect::from_center_size(pos2(x, rect.center().y), vec2(12.0, 28.0));
    painter.rect_filled(handle, 6.0, Color32::WHITE);
    let edge = egui::Stroke::new(1.0, Color32::from_black_alpha(89));
    painter.rect_stroke(handle, 6.0, edge, egui::StrokeKind::Outside);
    x
}
