//! Command-line arguments.

use std::path::PathBuf;

use clap::Parser;
use eframe::egui;
use isotherm_fields::Period;
use vale_sphere::{ProjectionKind, ProjectionSpec};

use crate::app::{Layout, Panel};
use crate::explore::{Explore, Flow, Layer};
use crate::globe::WorldView;
use crate::settings::Section;

/// An overlay over the layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum OverlayName {
    Wind,
    Currents,
    Rivers,
}

impl OverlayName {
    pub fn turn_on(self, explore: &mut Explore) {
        match self {
            OverlayName::Wind => *explore.flow_mut(Flow::Wind) = true,
            OverlayName::Currents => *explore.flow_mut(Flow::Currents) = true,
            OverlayName::Rivers => explore.rivers = true,
        }
    }
}

#[derive(Parser, Clone, Debug)]
#[command(
    name = "isotherm-app",
    version,
    about = "Isotherm: a climate simulator for invented planets"
)]
pub struct Args {
    /// Open this world file.
    #[arg(long, value_name = "FILE")]
    pub project: Option<PathBuf>,
    /// Open a preset world, with no file.
    #[arg(long, value_enum, value_name = "NAME", conflicts_with = "project")]
    pub preset: Option<Preset>,
    /// The section whose card opens.
    #[arg(long, value_enum, value_name = "NAME")]
    pub section: Option<Section>,
    /// The panel of the dock that opens.
    #[arg(long, value_enum, value_name = "NAME")]
    pub panel: Option<Panel>,
    /// The arrangement of the controls. The default is pad on iOS and
    /// desktop elsewhere.
    #[arg(long, value_enum)]
    pub layout: Option<Layout>,
    /// The layer on the globe.
    #[arg(long, value_enum, value_name = "NAME")]
    pub layer: Option<Layer>,
    /// The period of the layer: a month from 1 to 12, or `annual`.
    #[arg(long, value_name = "PERIOD", value_parser = parse_period)]
    pub period: Option<Period>,
    /// The place of the point marker: the longitude and the latitude, in
    /// degrees.
    #[arg(long, value_name = "LON,LAT", value_parser = parse_point, allow_hyphen_values = true)]
    pub point: Option<(f64, f64)>,
    /// An overlay that is on. Repeat it for more than one.
    #[arg(long = "overlay", value_enum, value_name = "NAME")]
    pub overlays: Vec<OverlayName>,
    /// The view of the world.
    #[arg(long, value_enum, default_value_t)]
    pub view: WorldView,
    /// The projection of the flat view.
    #[arg(long, value_name = "ID", default_value = "equirectangular", value_parser = parse_projection)]
    pub flat_projection: ProjectionKind,
    /// Write the UI to a PNG and stop.
    #[arg(long, value_name = "FILE")]
    pub screenshot: Option<PathBuf>,
    /// The size of the screenshot in points.
    #[arg(long, value_name = "WxH", default_value = "1440x900", value_parser = parse_size)]
    pub size: (f32, f32),
    /// The detent of the sheet of a compact screen.
    #[arg(long, value_enum, default_value_t)]
    pub sheet_detent: SheetDetent,
    /// The safe area of the screenshot, in points. An iPhone 16 in portrait
    /// has 59,0,34,0.
    #[arg(long, value_name = "T,R,B,L", value_parser = parse_safe_area)]
    pub safe_area: Option<egui::SafeAreaInsets>,
    /// The region that the system reserves around a camera, in the
    /// screenshot: the left edge, the top edge, the width, and the height,
    /// in points. The outer screen of iPhone Duo in portrait has about
    /// 409,9,30,30.
    #[arg(long, value_name = "X,Y,W,H", value_parser = parse_region)]
    pub camera_region: Option<egui::Rect>,
    /// Start a run of the world for the screenshot, and run it for this
    /// many model days before the first frame. Each frame of the
    /// screenshot then runs one more model month.
    #[arg(long, value_name = "N", requires = "screenshot")]
    pub run_days: Option<u64>,
    /// Run the model for this many years with no window, save the run to
    /// the world file of `--project`, and print the yearly means.
    #[arg(long, value_name = "N")]
    pub run_years: Option<u64>,
    /// The cells on each face of the grid of `--run-years`. A developer
    /// flag: the app simulates at 32, and it opens a saved run at a larger
    /// grid as a result that takes no step.
    #[arg(long, value_name = "N", default_value_t = 32, value_parser = parse_grid)]
    pub grid: usize,
    /// The cells on each face of the finishing grid: 32, 64, 128, or 256.
    /// With none, the app takes the default quality that fits, and
    /// `--run-years` takes Fine.
    #[arg(long, value_name = "N", value_parser = parse_quality)]
    pub quality: Option<usize>,
    /// The hardware that runs the steps of `--run-years`.
    #[arg(long, value_enum, default_value_t)]
    pub engine: EngineArg,
    /// Print the checks of the climate against observations, and fail if a
    /// check misses its target or gets worse than its last value. The
    /// climate is the run of `--run-years`, or else the diagnostic climate
    /// on the grid of `--grid`. Only the Earth preset has observations.
    #[arg(long, requires = "preset")]
    pub score_observations: bool,
    /// Print the agreement of the Köppen-Geiger classes of the climate with
    /// the observed classes and with the map of Beck et al. (2023), and the
    /// table of the wrong classes. Fail if the agreement gets worse than its
    /// last value. The climate is the one of `--score-observations`.
    #[arg(long, requires = "preset")]
    pub score_koppen: bool,
    /// Start the run of `--run-years` from the last state of a run of the
    /// same world at the same grid, of any version of the model, and save
    /// its last state for the next run. The states are in
    /// target/isotherm/warm, or in ISOTHERM_WARM_DIR.
    #[arg(long, requires = "run_years")]
    pub warm_start: bool,
    /// Set a constant of the run of `--run-years` of `--preset`, as
    /// NAME=VALUE, inside its range. Repeat it for more than one. The
    /// constants apply to a cold start only.
    #[arg(long = "set", value_name = "NAME=VALUE", value_parser = parse_setting,
          requires_all = ["run_years", "preset"], conflicts_with_all = ["warm_start", "project"])]
    pub settings: Vec<(String, f64)>,
    /// Run the experiments of this file on `--preset` in parallel: one line
    /// for each, `NAME [CONSTANT=VALUE]...`. Each is a cold run of
    /// `--run-years` with the checks of `--score-observations` and
    /// `--score-koppen`.
    #[arg(long, value_name = "FILE", requires_all = ["run_years", "preset"], conflicts_with_all = ["settings", "warm_start", "project"])]
    pub experiments: Option<PathBuf>,
    /// One more experiment, as a line of the file of `--experiments`.
    /// Repeat it for more than one.
    #[arg(long, value_name = "LINE", requires_all = ["run_years", "preset"], conflicts_with_all = ["settings", "warm_start", "project"])]
    pub experiment: Vec<String>,
    /// The number of experiments that run at the same time. The default is
    /// the number of cores less four.
    #[arg(long, value_name = "N")]
    pub jobs: Option<usize>,
    /// The folder of the logs, the checks, and the table of the
    /// experiments. The default is target/isotherm/experiments.
    #[arg(long, value_name = "DIR")]
    pub experiments_dir: Option<PathBuf>,
    /// Turn "Terrain detail" off: the layers show the values of the cells.
    #[arg(long)]
    pub no_terrain_detail: bool,
}

impl Args {
    /// True if the arguments ask for a score.
    pub fn scores(&self) -> bool {
        self.score_observations || self.score_koppen
    }

    /// True if the arguments name experiments.
    pub fn has_experiments(&self) -> bool {
        self.experiments.is_some() || !self.experiment.is_empty()
    }

    /// The constants of the run of `--run-years`.
    pub fn params(&self) -> Result<isotherm_sim::Params, String> {
        isotherm_sim::Params::earth().with_settings(&self.settings)
    }
}

fn parse_setting(text: &str) -> Result<(String, f64), String> {
    let setting = isotherm_sim::tunable::parse_setting(text)?;
    isotherm_sim::Params::earth().with_settings(std::slice::from_ref(&setting))?;
    Ok(setting)
}

/// A preset world.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Preset {
    /// The Earth, with the terrain of ETOPO 2022.
    Earth,
}

/// The hardware that runs the steps of a run.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum EngineArg {
    #[default]
    Cpu,
    /// The GPU, or a software adapter if the system has no GPU.
    Gpu,
}

/// The detent of the sheet of a compact screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum SheetDetent {
    /// The title row.
    Title,
    /// About half the height of the screen.
    #[default]
    Half,
    /// The full height, below the top row.
    Full,
}

impl SheetDetent {
    /// The offset of the sheet at this detent. The layout clamps it.
    pub fn offset(self) -> f32 {
        match self {
            SheetDetent::Title => f32::INFINITY,
            SheetDetent::Half => 0.0,
            SheetDetent::Full => f32::NEG_INFINITY,
        }
    }
}

impl Args {
    /// The arguments of a start with none.
    pub fn none() -> Args {
        Args::parse_from(["isotherm-app"])
    }

    pub fn layout(&self) -> Layout {
        self.layout.unwrap_or_else(Layout::of_platform)
    }

    pub fn flat_spec(&self) -> ProjectionSpec {
        ProjectionSpec::new(self.flat_projection, 0.0, 0.0)
    }
}

fn parse_period(text: &str) -> Result<Period, String> {
    if text.eq_ignore_ascii_case("annual") {
        return Ok(Period::Year);
    }
    match text.trim().parse::<usize>() {
        Ok(m @ 1..=12) => Ok(Period::Month(m - 1)),
        _ => Err("use a month from 1 to 12, or annual".to_owned()),
    }
}

fn parse_projection(text: &str) -> Result<ProjectionKind, String> {
    ProjectionKind::from_id(text).ok_or_else(|| {
        let ids: Vec<&str> = ProjectionKind::ALL.iter().map(|k| k.id()).collect();
        format!("unknown projection; use one of {}", ids.join(", "))
    })
}

fn parse_grid(text: &str) -> Result<usize, String> {
    let n: usize = text.trim().parse().map_err(|e| format!("{e}"))?;
    if !(4..=256).contains(&n) {
        return Err(format!(
            "the grid must have 4 to 256 cells on each face, got {n}"
        ));
    }
    Ok(n)
}

fn parse_quality(text: &str) -> Result<usize, String> {
    let n: usize = text.trim().parse().map_err(|e| format!("{e}"))?;
    if !crate::memory::QUALITIES.contains(&n) {
        return Err(format!("the quality must be 32, 64, 128, or 256, got {n}"));
    }
    Ok(n)
}

fn parse_size(text: &str) -> Result<(f32, f32), String> {
    let (w, h) = text
        .split_once('x')
        .ok_or("use WxH, for example 1194x834")?;
    let parse = |v: &str| v.trim().parse::<f32>().map_err(|e| e.to_string());
    let (w, h) = (parse(w)?, parse(h)?);
    if !(w >= 1.0 && h >= 1.0 && w.is_finite() && h.is_finite()) {
        return Err(format!("the size must be at least 1x1, got {text}"));
    }
    Ok((w, h))
}

/// The longitude and the latitude of `--point`.
fn parse_point(text: &str) -> Result<(f64, f64), String> {
    let (lon, lat) = text
        .split_once(',')
        .ok_or("use LON,LAT, for example -0.1,51.5")?;
    let parse = |v: &str| v.trim().parse::<f64>().map_err(|e| e.to_string());
    let (lon, lat) = (parse(lon)?, parse(lat)?);
    if !(-180.0..=180.0).contains(&lon) || !(-90.0..=90.0).contains(&lat) {
        return Err(format!("the point is off the globe: {text}"));
    }
    Ok((lon, lat))
}

/// The rect of `--camera-region`: the left edge, the top edge, the width,
/// and the height.
fn parse_region(text: &str) -> Result<egui::Rect, String> {
    let values: Vec<f32> = text
        .split(',')
        .map(|v| v.trim().parse::<f32>().map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    let &[x, y, w, h] = values.as_slice() else {
        return Err(format!("use four values, got {text}"));
    };
    if values.iter().any(|v| !v.is_finite()) || w <= 0.0 || h <= 0.0 {
        return Err(format!("the region must have a size, got {text}"));
    }
    Ok(egui::Rect::from_min_size(
        egui::pos2(x, y),
        egui::vec2(w, h),
    ))
}

/// The insets of `--safe-area`: the top, the right, the bottom, and the left.
fn parse_safe_area(text: &str) -> Result<egui::SafeAreaInsets, String> {
    let bands: Vec<f32> = text
        .split(',')
        .map(|b| b.trim().parse::<f32>().map_err(|e| e.to_string()))
        .collect::<Result<_, _>>()?;
    let &[top, right, bottom, left] = bands.as_slice() else {
        return Err(format!("use four bands, got {text}"));
    };
    if bands.iter().any(|b| !(b.is_finite() && *b >= 0.0)) {
        return Err(format!("each band must be 0 or more, got {text}"));
    }
    Ok(egui::SafeAreaInsets(egui::epaint::MarginF32 {
        left,
        right,
        top,
        bottom,
    }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn project_section_and_layout_parse() {
        let args = Args::try_parse_from([
            "isotherm-app",
            "--project",
            "world.gpkg",
            "--section",
            "terrain",
            "--layout",
            "pad",
            "--view",
            "flat",
            "--flat-projection",
            "mercator",
            "--size",
            "390x844",
            "--safe-area",
            "59,0,34,0",
        ])
        .unwrap();
        assert_eq!(args.project, Some(PathBuf::from("world.gpkg")));
        assert_eq!(args.section, Some(Section::Terrain));
        assert_eq!(args.sheet_detent, SheetDetent::Half);
        assert_eq!(args.layout(), Layout::Pad);
        assert_eq!(args.view, WorldView::Flat);
        assert_eq!(args.flat_projection, ProjectionKind::Mercator);
        assert_eq!(args.size, (390.0, 844.0));
        assert_eq!(args.safe_area.unwrap().0.top, 59.0);
    }

    #[test]
    fn layer_and_overlays_parse() {
        let args = Args::try_parse_from([
            "isotherm-app",
            "--layer",
            "wind-speed",
            "--overlay",
            "wind",
            "--overlay",
            "currents",
        ])
        .unwrap();
        assert_eq!(args.layer, Some(Layer::WindSpeed));
        let annual = Args::try_parse_from(["isotherm-app", "--period", "annual"]).unwrap();
        assert_eq!(annual.period, Some(Period::Year));
        let july = Args::try_parse_from(["isotherm-app", "--period", "7"]).unwrap();
        assert_eq!(july.period, Some(Period::Month(6)));
        assert!(Args::try_parse_from(["isotherm-app", "--period", "13"]).is_err());
        assert_eq!(args.overlays, [OverlayName::Wind, OverlayName::Currents]);
        let rivers = Args::try_parse_from(["isotherm-app", "--overlay", "rivers"]).unwrap();
        assert_eq!(rivers.overlays, [OverlayName::Rivers]);
        assert!(Args::none().overlays.is_empty());
    }

    #[test]
    fn run_years_and_grid_parse() {
        let args =
            Args::try_parse_from(["isotherm-app", "--run-years", "30", "--grid", "64"]).unwrap();
        assert_eq!(args.run_years, Some(30));
        assert_eq!(args.grid, 64);
        let args = Args::none();
        assert_eq!(args.run_years, None);
        assert_eq!(args.grid, 32);
        for bad in ["0", "512", "x"] {
            assert!(Args::try_parse_from(["isotherm-app", "--grid", bad]).is_err());
        }
    }

    #[test]
    fn the_point_and_the_climate_class_layer_parse() {
        let args = Args::try_parse_from([
            "isotherm-app",
            "--point",
            "-0.1,51.5",
            "--layer",
            "climate-class",
        ])
        .unwrap();
        assert_eq!(args.point, Some((-0.1, 51.5)));
        assert_eq!(args.layer, Some(Layer::ClimateClass));
        for bad in ["1", "200,0", "0,x"] {
            assert!(Args::try_parse_from(["isotherm-app", "--point", bad]).is_err());
        }
    }

    #[test]
    fn the_engine_parses() {
        assert_eq!(Args::none().engine, EngineArg::Cpu);
        let args =
            Args::try_parse_from(["isotherm-app", "--run-years", "1", "--engine", "gpu"]).unwrap();
        assert_eq!(args.engine, EngineArg::Gpu);
        assert!(Args::try_parse_from(["isotherm-app", "--engine", "tpu"]).is_err());
    }

    #[test]
    fn the_preset_and_the_score_parse() {
        let args = Args::try_parse_from([
            "isotherm-app",
            "--preset",
            "earth",
            "--run-years",
            "30",
            "--score-observations",
            "--score-koppen",
        ])
        .unwrap();
        assert_eq!(args.preset, Some(Preset::Earth));
        assert!(args.score_observations);
        assert!(args.score_koppen);
        assert_eq!(Args::none().preset, None);
        assert!(!Args::none().score_koppen);
        for bad in [
            &["--preset", "mars"][..],
            &["--preset", "earth", "--project", "world.gpkg"],
            &["--score-observations"],
            &["--score-koppen"],
        ] {
            let parse =
                Args::try_parse_from(std::iter::once("isotherm-app").chain(bad.iter().copied()));
            assert!(parse.is_err(), "{bad:?}");
        }
    }

    #[test]
    fn the_score_with_no_run_scores_the_diagnostic_climate() {
        let args =
            Args::try_parse_from(["isotherm-app", "--preset", "earth", "--score-koppen"]).unwrap();
        assert!(args.scores());
        assert_eq!(args.run_years, None);
        let old = Args::try_parse_from(["isotherm-app", "--preset", "earth", "--diagnostic"]);
        assert!(old.is_err());
    }

    #[test]
    fn the_warm_start_parses() {
        let args = Args::try_parse_from([
            "isotherm-app",
            "--preset",
            "earth",
            "--run-years",
            "5",
            "--score-observations",
            "--engine",
            "gpu",
            "--warm-start",
        ])
        .unwrap();
        assert!(args.warm_start);
        assert!(!Args::none().warm_start);
        assert!(Args::try_parse_from(["isotherm-app", "--warm-start"]).is_err());
    }

    #[test]
    fn the_camera_region_and_the_sheet_detent_parse() {
        let args = Args::try_parse_from([
            "isotherm-app",
            "--camera-region",
            "409,9,30,30",
            "--sheet-detent",
            "full",
        ])
        .unwrap();
        let camera = egui::Rect::from_min_size(egui::pos2(409.0, 9.0), egui::vec2(30.0, 30.0));
        assert_eq!(args.camera_region, Some(camera));
        assert_eq!(args.sheet_detent.offset(), f32::NEG_INFINITY);
        assert_eq!(Args::none().camera_region, None);
        for bad in ["1,2,3", "1,2,0,4", "a,b,c,d"] {
            assert!(Args::try_parse_from(["isotherm-app", "--camera-region", bad]).is_err());
        }
    }

    #[test]
    fn each_section_has_a_name_on_the_command_line() {
        for section in Section::ALL {
            let name = section.name().to_lowercase();
            let args = Args::try_parse_from(["isotherm-app", "--section", &name]).unwrap();
            assert_eq!(args.section, Some(section));
        }
        assert!(Args::try_parse_from(["isotherm-app", "--workspace", "planet"]).is_err());
    }

    #[test]
    fn each_panel_has_a_name_on_the_command_line() {
        for panel in Panel::ALL {
            let name = panel.name().to_lowercase();
            let args = Args::try_parse_from(["isotherm-app", "--panel", &name]).unwrap();
            assert_eq!(args.panel, Some(panel));
        }
        assert_eq!(Args::none().panel, None);
        assert!(Args::try_parse_from(["isotherm-app", "--panel", "nope"]).is_err());
    }

    #[test]
    fn the_defaults_and_the_bad_values() {
        let args = Args::none();
        assert_eq!(args.section, None);
        assert_eq!(args.size, (1440.0, 900.0));
        assert_eq!(args.layout(), Layout::of_platform());
        for bad in [
            ["--size", "100"],
            ["--safe-area", "1,2,3"],
            ["--flat-projection", "nope"],
            ["--section", "nope"],
        ] {
            let parse = Args::try_parse_from(["isotherm-app", bad[0], bad[1]]);
            assert!(parse.is_err(), "{bad:?}");
        }
    }
}
