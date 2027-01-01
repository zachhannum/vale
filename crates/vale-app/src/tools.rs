//! The settings of each tool, and the switch to the last tool. The app keeps
//! the settings in a text file in the folder of the state of the last run,
//! with one key and its values on each line. The project file does not hold
//! them.

use std::path::Path;

use vale_terrain::{FarSide, InletKind, Mode, TaperCurve, TrenchMargin, TrenchSide};

use crate::globe::Tool;
use crate::globe::brush::{
    AreaPaint, BrushSettings, CoastSides, FLOW, SAVED_STRENGTH_M, SIZE_POINTS,
};
use crate::globe::combine::PolygonMode;
use crate::globe::line::LineSettings;
use crate::globe::snap::SnapSettings;
use crate::globe::sweep;
use crate::pen::PenSwitch;
use crate::rock_sets::{RockChoice, RockSetRef};
use crate::strip::{self, Pins};

/// The file in the state folder that holds the settings.
const TOOLS_FILE: &str = "tools.txt";

/// The brush modes, with their names in the file.
const MODES: [(Mode, &str); 34] = [
    (Mode::Raise, "raise"),
    (Mode::Lower, "lower"),
    (Mode::Smooth, "smooth"),
    (Mode::Flatten, "flatten"),
    (Mode::Carve, "carve"),
    (Mode::Ridge, "ridge"),
    (Mode::Deposit, "deposit"),
    (Mode::Erode, "erode"),
    (Mode::Weather, "weather"),
    (Mode::Uplift, "uplift"),
    (Mode::Warp, "warp"),
    (Mode::OceanRidge, "ocean_ridge"),
    (Mode::Range, "range"),
    (Mode::Folds, "folds"),
    (Mode::Push, "push"),
    (Mode::Noise, "noise"),
    (Mode::Basin, "basin"),
    (Mode::Paint, "paint"),
    (Mode::Terrace, "terrace"),
    (Mode::Shape, "shape"),
    (Mode::Seamounts, "seamounts"),
    (Mode::AbyssalHills, "abyssal_hills"),
    (Mode::Margin, "margin"),
    (Mode::Hotspot, "hotspot_track"),
    (Mode::IslandChain, "island_chain"),
    (Mode::Plateau, "plateau"),
    (Mode::Trench, "trench"),
    (Mode::Scarp, "scarp"),
    (Mode::Mountains, "mountains"),
    (Mode::Island, "island"),
    (Mode::Compress, "compress"),
    (Mode::Tilt, "tilt"),
    (Mode::Land, "land"),
    (Mode::Coastline, "coastline"),
];

/// The kinds of the inlets of the coastline mode, with their names in the
/// file.
const INLET_KINDS: [(InletKind, &str); 3] = [
    (InletKind::None, "none"),
    (InletKind::Ria, "ria"),
    (InletKind::Fjord, "fjord"),
];

/// The sides of the profile of the coastline mode, with their names in the
/// file.
const COAST_SIDES: [(CoastSides, &str); 3] = [
    (CoastSides::Both, "both"),
    (CoastSides::Land, "land"),
    (CoastSides::Sea, "sea"),
];

/// The sides of the trench mode, with their names in the file.
const TRENCH_SIDES: [(TrenchSide, &str); 2] =
    [(TrenchSide::Left, "left"), (TrenchSide::Right, "right")];

/// The choices of a mode that paints an area, with their names in the file.
const AREA_PAINTS: [(AreaPaint, &str); 3] = [
    (AreaPaint::Add, "add"),
    (AreaPaint::Subtract, "subtract"),
    (AreaPaint::River, "river"),
];

/// The margins of the trench mode, with their names in the file.
const TRENCH_MARGINS: [(TrenchMargin, &str); 2] = [
    (TrenchMargin::Accretionary, "accretionary"),
    (TrenchMargin::Eroding, "eroding"),
];

/// The far sides of the back-arc basin of the trench mode, with their names
/// in the file.
const TRENCH_FAR_SIDES: [(FarSide, &str); 2] = [
    (FarSide::RemnantArc, "remnant_arc"),
    (FarSide::Continent, "continent"),
];

/// The tools, with their names in the file.
const TOOLS: [(Tool, &str); 11] = [
    (Tool::Pan, "navigate"),
    (Tool::Brush, "brush"),
    (Tool::Line, "line"),
    (Tool::Polygon, "polygon"),
    (Tool::PolygonBrush, "polygon_brush"),
    (Tool::Point, "point"),
    (Tool::Measure, "measure"),
    (Tool::Section, "section"),
    (Tool::Select, "select"),
    (Tool::Split, "split"),
    (Tool::Vertex, "vertex"),
];

/// The polygon modes, with their names in the file.
const POLYGON_MODES: [(PolygonMode, &str); 3] = [
    (PolygonMode::New, "new"),
    (PolygonMode::Add, "add"),
    (PolygonMode::Subtract, "subtract"),
];

type Field<T> = (&'static str, fn(&mut BrushSettings) -> &mut T);

/// The brush settings that one mode uses and all modes share.
const FLOATS: [Field<f64>; 100] = [
    ("noise_raise_m", |b| &mut b.noise_raise_m),
    ("noise_lower_m", |b| &mut b.noise_lower_m),
    ("talus_deg", |b| &mut b.talus_deg),
    ("erosion", |b| &mut b.erosion),
    ("branching", |b| &mut b.branching),
    ("uplift_irregularity", |b| &mut b.uplift_irregularity),
    ("deposition", |b| &mut b.deposition),
    ("river_size", |b| &mut b.river_size),
    ("river_bends", |b| &mut b.river_bends),
    ("warp_km", |b| &mut b.warp_km),
    ("scale_km", |b| &mut b.scale_km),
    ("noise_relief", |b| &mut b.noise_relief),
    ("noise_grain", |b| &mut b.noise_grain),
    ("coast_land_km", |b| &mut b.coast_land_km),
    ("coast_sea_km", |b| &mut b.coast_sea_km),
    ("coast_scale_km", |b| &mut b.coast_scale_km),
    ("coast_grain", |b| &mut b.coast_grain),
    ("coast_detail", |b| &mut b.coast_detail),
    ("coast_land_width_km", |b| &mut b.coast_land.width_km),
    ("coast_land_height_m", |b| &mut b.coast_land.height_m),
    ("coast_sea_width_km", |b| &mut b.coast_sea.width_km),
    ("coast_sea_depth_m", |b| &mut b.coast_sea.height_m),
    ("inlet_width_km", |b| &mut b.inlet_width_km),
    ("inlet_depth_m", |b| &mut b.inlet_depth_m),
    ("inlet_reach_m", |b| &mut b.inlet_reach_m),
    ("ridge_crest_m", |b| &mut b.ridge_crest_m),
    ("ridge_segment_km", |b| &mut b.ridge_segment_km),
    ("ridge_offset_km", |b| &mut b.ridge_offset_km),
    ("ridge_spread_mm", |b| &mut b.ridge_spread_mm),
    ("ridge_magma", |b| &mut b.ridge_magma),
    ("ridge_hills", |b| &mut b.ridge_hills),
    ("ridge_scale", |b| &mut b.ridge_scale),
    ("ridge_length", |b| &mut b.ridge_length),
    ("ridge_bend", |b| &mut b.ridge_bend),
    ("range_spacing_km", |b| &mut b.range_spacing_km),
    ("range_uniformity", |b| &mut b.range_uniformity),
    ("folds_height_m", |b| &mut b.folds_height_m),
    ("folds_fold_m", |b| &mut b.folds_fold_m),
    ("folds_intensity", |b| &mut b.folds_intensity),
    ("folds_length", |b| &mut b.folds_length),
    ("folds_skew", |b| &mut b.folds_skew),
    ("folds_asymmetry", |b| &mut b.folds_asymmetry),
    ("folds_taper_length", |b| &mut b.folds_taper_length),
    ("folds_erosion", |b| &mut b.folds_erosion),
    ("mountains_height_m", |b| &mut b.mountains_height_m),
    ("mountains_plateau", |b| &mut b.mountains_plateau),
    ("mountains_basins", |b| &mut b.mountains_basins),
    ("mountains_valleys", |b| &mut b.mountains_valleys),
    ("mountains_variance", |b| &mut b.mountains_variance),
    ("mountains_divide", |b| &mut b.mountains_divide),
    ("mountains_rock", |b| &mut b.mountains_rock),
    ("basin_density_km", |b| &mut b.basin_density_km),
    ("basin_age", |b| &mut b.basin_age),
    ("basin_lakes", |b| &mut b.basin_lakes),
    ("basin_river_cut", |b| &mut b.basin_river_cut),
    ("basin_deposition", |b| &mut b.basin_deposition),
    ("basin_branching", |b| &mut b.basin_branching),
    ("seamount_density", |b| &mut b.seamount_density),
    ("seamount_height_m", |b| &mut b.seamount_height_m),
    ("seamount_age_myr", |b| &mut b.seamount_age_myr),
    ("abyssal_rate_mm", |b| &mut b.abyssal_rate_mm),
    ("abyssal_hills", |b| &mut b.abyssal_hills),
    ("abyssal_scale", |b| &mut b.abyssal_scale),
    ("abyssal_length", |b| &mut b.abyssal_length),
    ("abyssal_bend", |b| &mut b.abyssal_bend),
    ("margin_shelf_m", |b| &mut b.margin_shelf_m),
    ("hotspot_speed_mm", |b| &mut b.hotspot_speed_mm),
    ("hotspot_summit_m", |b| &mut b.hotspot_height_m),
    ("hotspot_spacing", |b| &mut b.hotspot_spacing),
    ("hotspot_chain_age_myr", |b| &mut b.hotspot_chain_age_myr),
    ("islands_height_m", |b| &mut b.islands_height_m),
    ("islands_land", |b| &mut b.islands_land),
    ("island_height_m", |b| &mut b.island_height_m),
    ("island_follow", |b| &mut b.island_follow),
    ("compress_target_m", |b| &mut b.compress_target_m),
    ("compress_curve", |b| &mut b.compress_curve),
    ("compress_feather_km", |b| &mut b.compress_feather_km),
    ("land_roughness", |b| &mut b.land_roughness),
    ("land_shelf_noise", |b| &mut b.land_shelf_noise),
    ("tilt_angle", |b| &mut b.tilt_angle),
    ("tilt_direction", |b| &mut b.tilt_direction),
    ("tilt_height_m", |b| &mut b.tilt_height_m),
    ("tilt_erosion", |b| &mut b.tilt_erosion),
    ("plateau_height_m", |b| &mut b.plateau_height_m),
    ("plateau_age_myr", |b| &mut b.plateau_age_myr),
    ("trench_depth_m", |b| &mut b.trench_depth_m),
    ("trench_age_myr", |b| &mut b.trench_age_myr),
    ("trench_dip_deg", |b| &mut b.trench_dip_deg),
    ("trench_bend", |b| &mut b.trench_bend),
    ("trench_gap_km", |b| &mut b.trench_gap_km),
    ("scarp_drop_m", |b| &mut b.scarp_drop_m),
    ("scarp_width_km", |b| &mut b.scarp_width_km),
    ("channel_km", |b| &mut b.channel_km),
    ("floodplain_km", |b| &mut b.floodplain_km),
    ("floor_m", |b| &mut b.floor_m),
    ("ceiling_m", |b| &mut b.ceiling_m),
    ("shape", |b| &mut b.shape),
    ("terrace_step_m", |b| &mut b.terrace_step_m),
    ("flatten_rate", |b| &mut b.flatten_rate),
    ("paint_opacity", |b| &mut b.opacity),
];

const CURVES: [Field<TaperCurve>; 4] = [
    ("coast_land_curve", |b| &mut b.coast_land.curve),
    ("coast_sea_curve", |b| &mut b.coast_sea.curve),
    ("folds_taper_width", |b| &mut b.folds_taper_width),
    ("folds_taper_height", |b| &mut b.folds_taper_height),
];

const BOOLS: [Field<bool>; 21] = [
    ("coast_profile", |b| &mut b.coast_profile),
    ("coast_scale_lock", |b| &mut b.coast_scale_lock),
    ("folds_taper", |b| &mut b.folds_taper),
    ("erode_particles", |b| &mut b.erode_particles),
    ("tilt_particles", |b| &mut b.tilt_particles),
    ("basin_particles", |b| &mut b.basin_particles),
    ("uplift_particles", |b| &mut b.uplift_particles),
    ("range_particles", |b| &mut b.range_particles),
    ("mountains_particles", |b| &mut b.mountains_particles),
    ("noise_ridged", |b| &mut b.noise_ridged),
    ("noise_inverted", |b| &mut b.noise_inverted),
    ("floor_on", |b| &mut b.floor_on),
    ("ceiling_on", |b| &mut b.ceiling_on),
    ("ridge_fit", |b| &mut b.ridge_fit),
    ("abyssal_fit", |b| &mut b.abyssal_fit),
    ("hotspot_reefs", |b| &mut b.hotspot_reefs),
    ("hotspot_age_progression", |b| {
        &mut b.hotspot_age_progression
    }),
    ("scarp_scars", |b| &mut b.scarp_scars),
    ("trench_arc", |b| &mut b.trench_arc),
    ("trench_back_arc", |b| &mut b.trench_back_arc),
    ("basin_uplift", |b| &mut b.basin_uplift),
];

/// A tool of the tool strip. Each brush mode is a tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    Tool(Tool),
    Brush(Mode),
}

impl Choice {
    pub fn of(tool: Tool, mode: Mode) -> Choice {
        match tool {
            Tool::Brush => Choice::Brush(mode),
            tool => Choice::Tool(tool),
        }
    }
}

/// The settings that each brush mode keeps.
#[derive(Clone, Copy, Debug, PartialEq)]
struct ModeSettings {
    size_points: f32,
    lock: Option<f64>,
    hardness: f64,
    flow: f64,
    strength_m: f64,
}

impl ModeSettings {
    fn of(brush: &BrushSettings) -> ModeSettings {
        ModeSettings {
            size_points: brush.size_points,
            lock: brush.lock,
            hardness: brush.hardness,
            flow: brush.flow,
            strength_m: brush.strength_m,
        }
    }

    fn apply(self, brush: &mut BrushSettings) {
        brush.size_points = self.size_points;
        brush.lock = self.lock;
        brush.hardness = self.hardness;
        brush.flow = self.flow;
        let limits = brush.strength_limits();
        brush.strength_m = self.strength_m.clamp(*limits.start(), *limits.end());
    }
}

/// The index of the smoothing of the line tool, the polygon tool, or the
/// Polygon brush.
fn smoothing_index(tool: Tool) -> usize {
    match tool {
        Tool::Polygon => 1,
        Tool::PolygonBrush => 2,
        _ => 0,
    }
}

/// The name of a polygon mode in the file.
fn mode_name(mode: PolygonMode) -> &'static str {
    POLYGON_MODES
        .iter()
        .find(|(m, _)| *m == mode)
        .map_or("new", |m| m.1)
}

/// The settings of each tool, and the tool before the current tool. The
/// brush and the line settings of the globe hold the settings of the
/// current tool, and this holds the settings of the other tools.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Tools {
    /// The settings of each brush mode that the brush had.
    modes: Vec<(Mode, ModeSettings)>,
    /// The mode whose settings the brush holds. `None`: no frame saw the
    /// brush.
    held: Option<Mode>,
    /// The smoothing of the line tool, the polygon tool, and the Polygon
    /// brush. `None`: the tool has the smoothing of the tool before it.
    smoothing: [Option<f64>; 3],
    /// The tool whose smoothing the line settings hold.
    smoothing_of: Option<Tool>,
    /// The mode of the polygon tool while the Polygon brush holds the
    /// line settings.
    polygon_mode: Option<PolygonMode>,
    /// The tool whose mode the line settings hold, the polygon tool or the
    /// Polygon brush.
    polygon_mode_of: Option<Tool>,
    current: Option<Choice>,
    last: Option<Choice>,
    /// A new feature of the point tool, the line tool, or the polygon tool
    /// takes the focus in the inspector.
    pub focus_new: bool,
    /// One finger paints and draws. `None`: the default of the device.
    pub finger_paints: Option<bool>,
    /// The strip sliders of each brush mode.
    pub pins: Pins,
}

impl Tools {
    /// The tool before the current tool.
    pub fn last(&self) -> Option<Choice> {
        self.last
    }

    fn mode(&self, mode: Mode) -> Option<ModeSettings> {
        let found = self.modes.iter().find(|(m, _)| *m == mode);
        found.map(|&(_, settings)| settings)
    }

    fn keep(&mut self, mode: Mode, settings: ModeSettings) {
        match self.modes.iter_mut().find(|(m, _)| *m == mode) {
            Some(slot) => slot.1 = settings,
            None => self.modes.push((mode, settings)),
        }
    }

    /// Call this after each change of the tool. It keeps the settings of the
    /// tool that the change left, and it brings back the settings of the
    /// new tool. A brush mode with no settings gets the settings of a new
    /// brush. Returns true if a setting changed.
    pub fn observe(
        &mut self,
        tool: Tool,
        brush: &mut BrushSettings,
        line: &mut LineSettings,
    ) -> bool {
        let mut changed = false;
        match self.held {
            Some(held) if held != brush.mode => {
                self.keep(held, ModeSettings::of(brush));
                let new = self.mode(brush.mode);
                let new = new.unwrap_or_else(|| ModeSettings::of(&BrushSettings::default()));
                changed |= new != ModeSettings::of(brush);
                new.apply(brush);
            }
            _ => {}
        }
        self.held = Some(brush.mode);

        if matches!(tool, Tool::Line | Tool::Polygon | Tool::PolygonBrush) {
            match self.smoothing_of {
                Some(of) if of != tool => {
                    self.smoothing[smoothing_index(of)] = Some(line.smoothing);
                    if let Some(smoothing) = self.smoothing[smoothing_index(tool)] {
                        changed |= smoothing != line.smoothing;
                        line.smoothing = smoothing;
                    }
                }
                _ => {}
            }
            self.smoothing_of = Some(tool);
        }
        // Each switch to the Polygon brush chooses Add. The polygon tool
        // keeps its mode.
        let mode = match tool {
            Tool::PolygonBrush if self.current != Some(Choice::Tool(tool)) => {
                if self.polygon_mode_of == Some(Tool::Polygon) {
                    self.polygon_mode = Some(line.polygon_mode);
                }
                Some(PolygonMode::Add)
            }
            Tool::Polygon if self.polygon_mode_of != Some(tool) => self
                .polygon_mode
                .or(self.polygon_mode_of.is_some().then_some(PolygonMode::New)),
            _ => None,
        };
        if let Some(mode) = mode {
            changed |= mode != line.polygon_mode;
            line.polygon_mode = mode;
        }
        if matches!(tool, Tool::Polygon | Tool::PolygonBrush) {
            self.polygon_mode_of = Some(tool);
        }

        let choice = Choice::of(tool, brush.mode);
        if self.current != Some(choice) {
            if self.current.is_some() {
                self.last = self.current;
            }
            self.current = Some(choice);
        }
        changed
    }

    /// Switches the tool, for a double tap or a squeeze of the pen. The
    /// switch goes to the last tool. With `PenSwitch::Eraser`, it goes to
    /// the opposite mode where one exists: Raise and Lower switch with each
    /// other, and the Noise mode swaps its rise and its drop, and the Coastline
    /// mode its land and its sea. A tool that
    /// `available` refuses does not change. Returns true if a setting
    /// changed.
    pub fn switch(
        &mut self,
        switch: PenSwitch,
        tool: &mut Tool,
        brush: &mut BrushSettings,
        line: &mut LineSettings,
        available: impl Fn(Choice) -> bool,
    ) -> bool {
        self.observe(*tool, brush, line);
        let target = match (switch, Choice::of(*tool, brush.mode)) {
            (PenSwitch::Eraser, Choice::Brush(Mode::Raise)) => Some(Choice::Brush(Mode::Lower)),
            (PenSwitch::Eraser, Choice::Brush(Mode::Lower)) => Some(Choice::Brush(Mode::Raise)),
            (PenSwitch::Eraser, Choice::Brush(Mode::Noise)) => {
                std::mem::swap(&mut brush.noise_raise_m, &mut brush.noise_lower_m);
                return true;
            }
            (PenSwitch::Eraser, Choice::Brush(Mode::Coastline)) => {
                std::mem::swap(&mut brush.coast_land_km, &mut brush.coast_sea_km);
                return true;
            }
            (
                PenSwitch::Eraser,
                Choice::Brush(
                    Mode::Mountains
                    | Mode::Basin
                    | Mode::Island
                    | Mode::Compress
                    | Mode::Tilt
                    | Mode::Land,
                ),
            ) => {
                brush.area_paint = match brush.area_paint {
                    AreaPaint::Subtract => AreaPaint::Add,
                    AreaPaint::Add | AreaPaint::River => AreaPaint::Subtract,
                };
                return true;
            }
            _ => self.last,
        };
        let Some(target) = target.filter(|&choice| available(choice)) else {
            return false;
        };
        match target {
            Choice::Tool(t) => *tool = t,
            Choice::Brush(mode) => {
                *tool = Tool::Brush;
                brush.mode = mode;
            }
        }
        self.observe(*tool, brush, line);
        true
    }

    /// The text of the file, with the settings of each tool.
    pub fn text(&self, brush: &BrushSettings, line: &LineSettings, snap: &SnapSettings) -> String {
        let mut tools = self.clone();
        tools.keep(brush.mode, ModeSettings::of(brush));
        if let Some(of) = tools.smoothing_of {
            tools.smoothing[smoothing_index(of)] = Some(line.smoothing);
        }
        let polygon_mode = match tools.polygon_mode_of {
            Some(Tool::PolygonBrush) => tools.polygon_mode.unwrap_or_default(),
            _ => line.polygon_mode,
        };
        let mut lines = Vec::new();
        let tool = match tools.current {
            Some(Choice::Brush(_)) => Some(Tool::Brush),
            Some(Choice::Tool(tool)) => Some(tool),
            None => None,
        };
        if let Some(tool) = tool.and_then(|tool| name(&TOOLS, tool)) {
            lines.push(format!("tool {tool}"));
        }
        if let Some(mode) = name(&MODES, brush.mode) {
            lines.push(format!("brush_mode {mode}"));
        }
        for (mode, name) in MODES {
            let Some(s) = tools.mode(mode) else {
                continue;
            };
            let lock = s.lock.map_or("none".to_string(), |lock| lock.to_string());
            lines.push(format!(
                "mode {name} {} {lock} {} {} {}",
                s.size_points, s.hardness, s.flow, s.strength_m
            ));
        }
        let mut brush = *brush;
        for (key, field) in FLOATS {
            lines.push(format!("{key} {}", field(&mut brush)));
        }
        for (key, field) in BOOLS {
            lines.push(format!("{key} {}", field(&mut brush)));
        }
        for (key, field) in CURVES {
            let points = field(&mut brush).points().iter();
            let points: Vec<String> = points.map(|[x, y]| format!("{x},{y}")).collect();
            lines.push(format!("{key} {}", points.join(" ")));
        }
        let flatten_level = brush
            .flatten_level
            .map_or("none".to_string(), |l| l.to_string());
        lines.push(format!("flatten_level {flatten_level}"));
        lines.push(format!("paint_level {}", brush.paint_level));
        if let Some(side) = name(&TRENCH_SIDES, brush.trench_side) {
            lines.push(format!("trench_side {side}"));
        }
        if let Some(paint) = name(&AREA_PAINTS, brush.area_paint) {
            lines.push(format!("area_paint {paint}"));
        }
        if let Some(margin) = name(&TRENCH_MARGINS, brush.trench_margin) {
            lines.push(format!("trench_margin {margin}"));
        }
        if let Some(far_side) = name(&TRENCH_FAR_SIDES, brush.trench_far_side) {
            lines.push(format!("trench_far_side {far_side}"));
        }
        lines.push(format!("scarp_steps {}", brush.scarp_steps));
        if let Some(kind) = name(&INLET_KINDS, brush.inlet_kind) {
            lines.push(format!("inlet_kind {kind}"));
        }
        lines.push(format!("folds_rock {}", brush.folds_rock.text()));
        lines.push(format!("strata_rock {}", brush.strata_rock.text()));
        if let Some(sides) = name(&COAST_SIDES, brush.coast_sides) {
            lines.push(format!("coast_sides {sides}"));
        }
        let smoothing = tools.smoothing.map(|s| s.unwrap_or(line.smoothing));
        lines.push(format!(
            "smoothing {} {} {}",
            smoothing[0], smoothing[1], smoothing[2]
        ));
        lines.push(format!("terrain_fit {}", line.fit));
        lines.push(format!("terrain {}", line.terrain));
        lines.push(format!("reshape {}", line.reshape));
        lines.push(format!("reshape_shared {}", line.reshape_shared));
        lines.push(format!("polygon_mode {}", mode_name(polygon_mode)));
        lines.push(format!("polygon_brush_size {}", line.brush_size));
        lines.push(format!("snap {}", snap.on));
        lines.push(format!("snap_distance {}", snap.distance));
        lines.push(format!("focus_new_features {}", self.focus_new));
        if let Some(on) = self.finger_paints {
            lines.push(format!("finger_paints {on}"));
        }
        for (mode, pins) in self.pins.changed() {
            let Some(mode) = name(&MODES, mode) else {
                continue;
            };
            let mut line = format!("strip {mode}");
            for name in pins.iter().filter_map(|&pin| name(&strip::NAMES, pin)) {
                line.push(' ');
                line.push_str(name);
            }
            lines.push(line);
        }
        lines.join("\n")
    }

    /// Puts back the settings of the text of a file. A line that this
    /// version does not know, or a bad line, has no effect.
    pub fn load(
        &mut self,
        text: &str,
        tool: &mut Tool,
        brush: &mut BrushSettings,
        line: &mut LineSettings,
        snap: &mut SnapSettings,
    ) {
        let pairs = || text.lines().filter_map(|line| line.split_once(' '));
        let value = |key: &str| pairs().find_map(|(k, value)| (k == key).then_some(value));
        let float = |key: &str| value(key)?.parse::<f64>().ok().filter(|v| v.is_finite());
        let boolean = |key: &str| value(key)?.parse::<bool>().ok();

        let tool_name = value("tool").and_then(|name| TOOLS.iter().find(|(_, n)| *n == name));
        if let Some(&(t, _)) = tool_name {
            *tool = t;
        }
        let mode = value("brush_mode").and_then(|name| MODES.iter().find(|(_, n)| *n == name));
        if let Some(&(mode, _)) = mode {
            brush.mode = mode;
        }
        for (_, text) in pairs().filter(|(key, _)| *key == "mode") {
            if let Some((mode, settings)) = parse_mode(text) {
                self.keep(mode, settings);
            }
        }
        for (key, field) in FLOATS {
            if let Some(v) = float(key) {
                *field(brush) = v;
            }
        }
        for (key, field) in BOOLS {
            if let Some(v) = boolean(key) {
                *field(brush) = v;
            }
        }
        for (key, field) in CURVES {
            if let Some(curve) = value(key).and_then(parse_curve) {
                *field(brush) = curve;
            }
        }
        let side = value("trench_side").and_then(|n| TRENCH_SIDES.iter().find(|s| s.1 == n));
        if let Some(&(side, _)) = side {
            brush.trench_side = side;
        }
        let paint = value("area_paint").and_then(|n| AREA_PAINTS.iter().find(|p| p.1 == n));
        if let Some(&(paint, _)) = paint {
            brush.area_paint = paint;
        }
        let margin = value("trench_margin").and_then(|n| TRENCH_MARGINS.iter().find(|m| m.1 == n));
        if let Some(&(margin, _)) = margin {
            brush.trench_margin = margin;
        }
        let far_side =
            value("trench_far_side").and_then(|n| TRENCH_FAR_SIDES.iter().find(|f| f.1 == n));
        if let Some(&(far_side, _)) = far_side {
            brush.trench_far_side = far_side;
        }
        match value("flatten_level") {
            Some("none") => brush.flatten_level = None,
            Some(text) => {
                if let Ok(level) = text.parse::<u16>() {
                    brush.flatten_level = Some(level);
                }
            }
            None => {}
        }
        if let Some(level) = value("paint_level").and_then(|v| v.parse::<u16>().ok()) {
            brush.paint_level = level;
        }
        if let Some(steps) = value("scarp_steps").and_then(|v| v.parse::<u32>().ok()) {
            brush.scarp_steps = steps;
        }
        // The file keeps the width, the depth, and the reach of the kind.
        let kind = value("inlet_kind").and_then(|n| INLET_KINDS.iter().find(|k| k.1 == n));
        if let Some(&(kind, _)) = kind {
            brush.inlet_kind = kind;
        }
        if let Some(set) = value("folds_rock").and_then(RockSetRef::parse) {
            brush.folds_rock = set;
        }
        // An older file has the key `lay_layers`.
        if let Some(choice) = value("strata_rock").and_then(RockChoice::parse) {
            brush.strata_rock = choice;
        } else if value("lay_layers").is_some_and(|v| v == "false") {
            brush.strata_rock = RockChoice::Keep;
        }
        let sides = value("coast_sides").and_then(|n| COAST_SIDES.iter().find(|s| s.1 == n));
        if let Some(&(sides, _)) = sides {
            brush.coast_sides = sides;
        }
        if let Some(settings) = self.mode(brush.mode) {
            settings.apply(brush);
        }
        self.held = Some(brush.mode);

        let smoothing = value("smoothing").map(|text| {
            let values = text.split(' ').map(|v| v.parse::<f64>().ok());
            values.map(|v| v.filter(|v| v.is_finite()).map(|v| v.clamp(0.0, 1.0)))
        });
        // A file of an older version has no smoothing of the Polygon brush.
        if let Some(mut values) = smoothing
            && let (Some(Some(l)), Some(Some(p)), b, None) =
                (values.next(), values.next(), values.next(), values.next())
            && b.is_none_or(|b| b.is_some())
        {
            let b = b.flatten().unwrap_or(p);
            self.smoothing = [Some(l), Some(p), Some(b)];
            let of = self.smoothing_of.unwrap_or(Tool::Line);
            line.smoothing = [l, p, b][smoothing_index(of)];
            self.smoothing_of = Some(of);
        }
        if let Some(v) = boolean("terrain_fit") {
            line.fit = v;
        }
        if let Some(v) = float("terrain") {
            line.terrain = v.clamp(0.0, 1.0);
        }
        if let Some(v) = boolean("reshape") {
            line.reshape = v;
        }
        if let Some(v) = boolean("reshape_shared") {
            line.reshape_shared = v;
        }
        let polygon_mode =
            value("polygon_mode").and_then(|name| POLYGON_MODES.iter().find(|(_, n)| *n == name));
        if let Some(&(mode, _)) = polygon_mode {
            self.polygon_mode = Some(mode);
            if self.polygon_mode_of != Some(Tool::PolygonBrush) {
                line.polygon_mode = mode;
            }
        }
        if let Some(v) = float("polygon_brush_size") {
            let (lo, hi) = (*sweep::SIZE.start(), *sweep::SIZE.end());
            line.brush_size = (v as f32).clamp(lo, hi);
        }
        if let Some(v) = boolean("snap") {
            snap.on = v;
        }
        if let Some(v) = boolean("focus_new_features") {
            self.focus_new = v;
        }
        if let Some(v) = boolean("finger_paints") {
            self.finger_paints = Some(v);
        }
        if let Some(v) = float("snap_distance").filter(|&v| v > 0.0) {
            snap.distance = v;
        }
        // A mode with no strip line keeps its default pins. A slider that
        // this version does not know has no effect.
        for line in text.lines() {
            let mut words = line.split(' ');
            if words.next() != Some("strip") {
                continue;
            }
            let Some(&(mode, _)) = words
                .next()
                .and_then(|name| MODES.iter().find(|(_, n)| *n == name))
            else {
                continue;
            };
            let find = |word: &str| strip::NAMES.iter().find(|(_, n)| *n == word);
            let pins: Vec<_> = words.filter_map(find).map(|&(pin, _)| pin).collect();
            self.pins.set(mode, &pins);
        }
    }
}

/// The name in the file of `key`.
fn name<K: PartialEq>(list: &[(K, &'static str)], key: K) -> Option<&'static str> {
    list.iter().find(|(k, _)| *k == key).map(|e| e.1)
}

/// The curve with the points of a line, each as `x,y`.
fn parse_curve(text: &str) -> Option<TaperCurve> {
    let point = |text: &str| {
        let (x, y) = text.split_once(',')?;
        let number = |text: &str| text.parse::<f64>().ok().filter(|v| v.is_finite());
        Some([number(x)?, number(y)?])
    };
    let points: Option<Vec<[f64; 2]>> = text.split(' ').map(point).collect();
    points.map(|points| TaperCurve::new(&points))
}

/// The values of a line of a brush mode: the name of the mode, the size,
/// the lock, the hardness, the flow, and the strength.
fn parse_mode(text: &str) -> Option<(Mode, ModeSettings)> {
    let parts: Vec<&str> = text.split(' ').collect();
    let [name, size, lock, hardness, flow, strength] = parts[..] else {
        return None;
    };
    let mode = MODES.iter().find(|(_, n)| *n == name)?.0;
    let float = |text: &str| text.parse::<f64>().ok().filter(|v| v.is_finite());
    let lock = match lock {
        "none" => None,
        lock => Some(float(lock).filter(|&v| v > 0.0)?),
    };
    let settings = ModeSettings {
        size_points: (float(size)? as f32).clamp(*SIZE_POINTS.start(), *SIZE_POINTS.end()),
        lock,
        hardness: float(hardness)?.clamp(0.0, 1.0),
        flow: float(flow)?.clamp(*FLOW.start(), *FLOW.end()),
        strength_m: float(strength)?.clamp(*SAVED_STRENGTH_M.start(), *SAVED_STRENGTH_M.end()),
    };
    Some((mode, settings))
}

/// The text of the file in the state folder `dir`. `None`: the folder
/// has no file.
pub fn read(dir: &Path) -> Option<String> {
    std::fs::read_to_string(dir.join(TOOLS_FILE)).ok()
}

/// Writes the file to the state folder `dir`. A stop of the app during the
/// write leaves the old file.
pub fn write(dir: &Path, text: &str) -> std::io::Result<()> {
    std::fs::create_dir_all(dir)?;
    let partial = dir.join(format!("{TOOLS_FILE}.partial"));
    std::fs::write(&partial, text)?;
    std::fs::rename(partial, dir.join(TOOLS_FILE))
}

#[cfg(test)]
mod tests {
    use vale_terrain::CoastPreset;

    use super::*;
    use crate::ui::pad::{SCULPT_MODES, TERRAIN_MODES};

    struct Globe {
        tools: Tools,
        tool: Tool,
        brush: BrushSettings,
        line: LineSettings,
    }

    impl Globe {
        fn new() -> Globe {
            let mut globe = Globe {
                tools: Tools::default(),
                tool: Tool::Brush,
                brush: BrushSettings::default(),
                line: LineSettings::default(),
            };
            globe.observe();
            globe
        }

        fn observe(&mut self) {
            self.tools
                .observe(self.tool, &mut self.brush, &mut self.line);
        }

        fn choose(&mut self, choice: Choice) {
            match choice {
                Choice::Tool(tool) => self.tool = tool,
                Choice::Brush(mode) => {
                    self.tool = Tool::Brush;
                    self.brush.mode = mode;
                }
            }
            self.observe();
        }

        fn switch(&mut self, switch: PenSwitch) -> bool {
            let (brush, line) = (&mut self.brush, &mut self.line);
            self.tools
                .switch(switch, &mut self.tool, brush, line, |_| true)
        }

        fn choice(&self) -> Choice {
            Choice::of(self.tool, self.brush.mode)
        }
    }

    #[test]
    fn a_switch_goes_between_the_current_tool_and_the_last_tool() {
        let mut globe = Globe::new();
        // With no last tool, the switch does nothing.
        assert!(!globe.switch(PenSwitch::Last));
        assert_eq!(globe.choice(), Choice::Brush(Mode::Raise));

        globe.choose(Choice::Brush(Mode::Smooth));
        globe.switch(PenSwitch::Last);
        assert_eq!(globe.choice(), Choice::Brush(Mode::Raise));
        globe.switch(PenSwitch::Last);
        assert_eq!(globe.choice(), Choice::Brush(Mode::Smooth));

        // Each tool of the strip is a tool of the switch.
        for tool in [
            Tool::Pan,
            Tool::Line,
            Tool::Polygon,
            Tool::PolygonBrush,
            Tool::Point,
            Tool::Measure,
            Tool::Section,
            Tool::Select,
            Tool::Split,
            Tool::Vertex,
        ] {
            globe.choose(Choice::Brush(Mode::Erode));
            globe.choose(Choice::Tool(tool));
            globe.switch(PenSwitch::Last);
            assert_eq!(globe.choice(), Choice::Brush(Mode::Erode), "{tool:?}");
            globe.switch(PenSwitch::Last);
            assert_eq!(globe.choice(), Choice::Tool(tool));
        }

        // A tool that is not available does not change.
        globe.choose(Choice::Brush(Mode::Carve));
        let (brush, line) = (&mut globe.brush, &mut globe.line);
        let refuses = |choice| choice != Choice::Tool(Tool::Vertex);
        assert!(
            !globe
                .tools
                .switch(PenSwitch::Last, &mut globe.tool, brush, line, refuses)
        );
        assert_eq!(globe.choice(), Choice::Brush(Mode::Carve));
    }

    #[test]
    fn the_eraser_switch_goes_to_the_opposite_mode() {
        let mut globe = Globe::new();
        globe.choose(Choice::Tool(Tool::Line));
        globe.choose(Choice::Brush(Mode::Raise));
        globe.switch(PenSwitch::Eraser);
        assert_eq!(globe.choice(), Choice::Brush(Mode::Lower));
        globe.switch(PenSwitch::Eraser);
        assert_eq!(globe.choice(), Choice::Brush(Mode::Raise));

        globe.choose(Choice::Brush(Mode::Noise));
        globe.brush.noise_raise_m = 1000.0;
        globe.brush.noise_lower_m = 200.0;
        globe.switch(PenSwitch::Eraser);
        assert_eq!(globe.choice(), Choice::Brush(Mode::Noise));
        assert_eq!(globe.brush.noise_raise_m, 200.0);
        assert_eq!(globe.brush.noise_lower_m, 1000.0);

        globe.choose(Choice::Brush(Mode::Coastline));
        globe.brush.coast_land_km = 40.0;
        globe.brush.coast_sea_km = 10.0;
        globe.switch(PenSwitch::Eraser);
        assert_eq!(globe.choice(), Choice::Brush(Mode::Coastline));
        assert_eq!(globe.brush.coast_land_km, 10.0);
        assert_eq!(globe.brush.coast_sea_km, 40.0);

        // The modes that paint an area go between Add and Subtract, and
        // River goes to Subtract.
        for mode in [
            Mode::Mountains,
            Mode::Basin,
            Mode::Island,
            Mode::Compress,
            Mode::Tilt,
            Mode::Land,
        ] {
            globe.choose(Choice::Brush(mode));
            globe.brush.area_paint = AreaPaint::Add;
            assert!(globe.switch(PenSwitch::Eraser));
            assert_eq!(globe.choice(), Choice::Brush(mode));
            assert_eq!(globe.brush.area_paint, AreaPaint::Subtract);
            assert!(globe.switch(PenSwitch::Eraser));
            assert_eq!(globe.brush.area_paint, AreaPaint::Add);
            globe.brush.area_paint = AreaPaint::River;
            assert!(globe.switch(PenSwitch::Eraser));
            assert_eq!(globe.brush.area_paint, AreaPaint::Subtract);
        }
        globe.choose(Choice::Brush(Mode::Noise));

        // A mode with no opposite goes to the last tool.
        globe.choose(Choice::Brush(Mode::Smooth));
        globe.switch(PenSwitch::Eraser);
        assert_eq!(globe.choice(), Choice::Brush(Mode::Noise));
        globe.choose(Choice::Brush(Mode::Raise));
        globe.choose(Choice::Tool(Tool::Line));
        globe.switch(PenSwitch::Eraser);
        assert_eq!(globe.choice(), Choice::Brush(Mode::Raise));
    }

    #[test]
    fn each_brush_mode_keeps_its_settings() {
        let mut globe = Globe::new();
        globe.brush.size_points = 150.0;
        globe.brush.lock = Some(0.1);
        globe.brush.hardness = 0.9;
        globe.brush.flow = 0.4;
        globe.brush.strength_m = 3000.0;
        let raise = ModeSettings::of(&globe.brush);

        // A new mode has the settings of a new brush.
        globe.choose(Choice::Brush(Mode::Erode));
        assert_eq!(
            ModeSettings::of(&globe.brush),
            ModeSettings::of(&BrushSettings::default())
        );
        globe.brush.size_points = 8.0;
        let erode = ModeSettings::of(&globe.brush);

        globe.switch(PenSwitch::Last);
        assert_eq!(ModeSettings::of(&globe.brush), raise);
        globe.switch(PenSwitch::Last);
        assert_eq!(ModeSettings::of(&globe.brush), erode);

        // A mode keeps its settings while another tool is the tool.
        globe.choose(Choice::Tool(Tool::Line));
        globe.choose(Choice::Brush(Mode::Raise));
        assert_eq!(ModeSettings::of(&globe.brush), raise);
    }

    #[test]
    fn the_line_tool_and_the_polygon_tool_each_keep_their_smoothing() {
        let mut globe = Globe::new();
        globe.choose(Choice::Tool(Tool::Line));
        globe.line.smoothing = 0.1;
        globe.choose(Choice::Tool(Tool::Polygon));
        globe.line.smoothing = 0.9;
        globe.choose(Choice::Brush(Mode::Raise));
        globe.choose(Choice::Tool(Tool::Line));
        assert_eq!(globe.line.smoothing, 0.1);
        globe.choose(Choice::Tool(Tool::Polygon));
        assert_eq!(globe.line.smoothing, 0.9);
    }

    #[test]
    fn the_settings_are_the_same_after_a_write_and_a_read() {
        let mut globe = Globe::new();
        globe.brush.size_points = 150.0;
        globe.brush.lock = Some(0.25);
        globe.choose(Choice::Brush(Mode::Erode));
        globe.brush.size_points = 8.0;
        globe.brush.hardness = 0.75;
        globe.brush.noise_ridged = true;
        globe.brush.channel_km = 2.5;
        globe.brush.seamount_age_myr = 120.0;
        globe.brush.hotspot_age_progression = false;
        globe.brush.hotspot_spacing = 2.5;
        globe.brush.hotspot_chain_age_myr = 12.0;
        globe.brush.islands_height_m = 1800.0;
        globe.brush.islands_land = 0.3;
        globe.brush.folds_height_m = 1500.0;
        globe.brush.folds_fold_m = 800.0;
        globe.brush.folds_erosion = 0.9;
        globe.brush.folds_intensity = 0.25;
        globe.brush.folds_length = 0.4;
        globe.brush.folds_skew = -0.5;
        globe.brush.folds_asymmetry = -0.3;
        globe.brush.folds_taper = true;
        globe.brush.folds_taper_length = 2.5;
        globe.brush.folds_taper_width = TaperCurve::new(&[[0.0, 0.3], [0.4, 0.7]]);
        globe.brush.folds_taper_height = TaperCurve::new(&[[0.0, 0.1]]);
        globe.brush.island_height_m = 3200.0;
        globe.brush.island_follow = 0.8;
        globe.brush.compress_target_m = 1500.0;
        globe.brush.compress_curve = 0.2;
        globe.brush.compress_feather_km = 80.0;
        globe.brush.land_roughness = 0.35;
        globe.brush.land_shelf_noise = 0.65;
        globe.brush.tilt_angle = 1.5;
        globe.brush.tilt_direction = 45.0;
        globe.brush.tilt_height_m = 300.0;
        globe.brush.tilt_erosion = 0.8;
        globe.brush.tilt_particles = true;
        globe.brush.basin_particles = true;
        globe.brush.uplift_irregularity = 0.85;
        globe.brush.uplift_particles = true;
        globe.brush.range_particles = true;
        globe.brush.mountains_particles = true;
        globe.brush.strata_rock = RockChoice::Set(RockSetRef::Ready("soft-rock"));
        globe.brush.folds_rock = RockSetRef::Ready("hard-cap");
        globe.brush.range_uniformity = 0.3;
        globe.brush.mountains_height_m = 4500.0;
        globe.brush.mountains_plateau = 0.4;
        globe.brush.mountains_basins = 0.6;
        globe.brush.mountains_valleys = 0.7;
        globe.brush.mountains_variance = 0.2;
        globe.brush.mountains_divide = 0.8;
        globe.brush.basin_deposition = 0.35;
        globe.brush.basin_branching = 0.45;
        globe.brush.deposition = 0.15;
        globe.brush.area_paint = AreaPaint::River;
        globe.brush.plateau_height_m = 2500.0;
        globe.brush.plateau_age_myr = 40.0;
        globe.brush.scarp_drop_m = 800.0;
        globe.brush.scarp_width_km = 45.0;
        globe.brush.scarp_steps = 3;
        globe.brush.scarp_scars = true;
        globe.brush.branching = 0.8;
        globe.brush.trench_depth_m = 3200.0;
        globe.brush.trench_side = TrenchSide::Right;
        globe.brush.trench_margin = TrenchMargin::Eroding;
        globe.brush.trench_arc = true;
        globe.brush.trench_dip_deg = 45.0;
        globe.brush.trench_back_arc = true;
        globe.brush.trench_far_side = FarSide::Continent;
        globe.choose(Choice::Tool(Tool::Line));
        globe.line.smoothing = 0.1;
        globe.line.fit = true;
        globe.choose(Choice::Tool(Tool::Polygon));
        globe.line.smoothing = 0.9;
        globe.line.polygon_mode = PolygonMode::Subtract;
        globe.choose(Choice::Tool(Tool::PolygonBrush));
        globe.line.smoothing = 0.6;
        globe.line.polygon_mode = PolygonMode::New;
        globe.line.brush_size = 24.0;
        assert!(globe.line.reshape_shared);
        globe.line.reshape_shared = false;
        let mut snap = SnapSettings {
            distance: 20.0,
            ..SnapSettings::default()
        };
        snap.on = false;
        assert!(!globe.tools.focus_new);
        globe.tools.focus_new = true;
        // With no choice, the file has no line for the finger.
        let text = globe.tools.text(&globe.brush, &globe.line, &snap);
        assert!(!text.contains("finger_paints"));
        globe.tools.finger_paints = Some(false);

        let dir = tempfile::tempdir().unwrap();
        assert_eq!(read(dir.path()), None);
        let text = globe.tools.text(&globe.brush, &globe.line, &snap);
        // The snap targets are in the project file.
        assert!(!text.contains("snap_vertices") && !text.contains("snap_edges"));
        write(dir.path(), &text).unwrap();

        let mut next = Globe::new();
        let mut next_snap = SnapSettings::default();
        let text = read(dir.path()).unwrap();
        let (brush, line) = (&mut next.brush, &mut next.line);
        let mut tool = Tool::Pan;
        next.tools
            .load(&text, &mut tool, brush, line, &mut next_snap);
        assert_eq!(tool, Tool::PolygonBrush);
        assert_eq!(next.brush.mode, Mode::Erode);
        assert_eq!(next.brush.size_points, 8.0);
        next.choose(Choice::Brush(Mode::Raise));
        assert_eq!(next.brush.size_points, 150.0);
        assert_eq!(next.brush.lock, Some(0.25));
        assert!(next.brush.noise_ridged);
        assert_eq!(next.brush.channel_km, 2.5);
        assert_eq!(next.brush.seamount_age_myr, 120.0);
        assert!(!next.brush.hotspot_age_progression);
        assert_eq!(next.brush.hotspot_spacing, 2.5);
        assert_eq!(next.brush.hotspot_chain_age_myr, 12.0);
        assert_eq!(next.brush.islands_height_m, 1800.0);
        assert_eq!(next.brush.islands_land, 0.3);
        assert_eq!(next.brush.folds_height_m, 1500.0);
        assert_eq!(next.brush.folds_fold_m, 800.0);
        assert_eq!(next.brush.folds_erosion, 0.9);
        assert_eq!(next.brush.folds_intensity, 0.25);
        assert_eq!(next.brush.folds_length, 0.4);
        assert_eq!(next.brush.folds_skew, -0.5);
        assert_eq!(next.brush.folds_asymmetry, -0.3);
        assert!(next.brush.folds_taper);
        assert_eq!(next.brush.folds_taper_length, 2.5);
        assert_eq!(next.brush.folds_taper_width, globe.brush.folds_taper_width);
        assert_eq!(
            next.brush.folds_taper_height,
            globe.brush.folds_taper_height
        );
        assert_eq!(next.brush.island_height_m, 3200.0);
        assert_eq!(next.brush.island_follow, 0.8);
        assert_eq!(next.brush.compress_target_m, 1500.0);
        assert_eq!(next.brush.compress_curve, 0.2);
        assert_eq!(next.brush.compress_feather_km, 80.0);
        assert_eq!(next.brush.land_roughness, 0.35);
        assert_eq!(next.brush.land_shelf_noise, 0.65);
        assert_eq!(next.brush.tilt_angle, 1.5);
        assert_eq!(next.brush.tilt_direction, 45.0);
        assert_eq!(next.brush.tilt_height_m, 300.0);
        assert_eq!(next.brush.tilt_erosion, 0.8);
        assert!(next.brush.uplift_particles && next.brush.range_particles);
        assert!(next.brush.basin_particles && next.brush.mountains_particles);
        assert!(next.brush.tilt_particles);
        assert_eq!(next.brush.folds_rock, RockSetRef::Ready("hard-cap"));
        assert_eq!(next.brush.strata_rock, globe.brush.strata_rock);
        assert_eq!(next.brush.range_uniformity, 0.3);
        assert_eq!(next.brush.mountains_height_m, 4500.0);
        assert_eq!(next.brush.mountains_plateau, 0.4);
        assert_eq!(next.brush.mountains_basins, 0.6);
        assert_eq!(next.brush.mountains_valleys, 0.7);
        assert_eq!(next.brush.mountains_variance, 0.2);
        assert_eq!(next.brush.mountains_divide, 0.8);
        assert_eq!(next.brush.basin_deposition, 0.35);
        assert_eq!(next.brush.basin_branching, 0.45);
        assert_eq!(next.brush.deposition, 0.15);
        assert_eq!(next.brush.area_paint, AreaPaint::River);
        assert_eq!(next.brush.plateau_height_m, 2500.0);
        assert_eq!(next.brush.plateau_age_myr, 40.0);
        assert_eq!(next.brush.trench_depth_m, 3200.0);
        assert_eq!(next.brush.trench_side, TrenchSide::Right);
        assert_eq!(next.brush.trench_margin, TrenchMargin::Eroding);
        assert!(next.brush.trench_arc);
        assert_eq!(next.brush.trench_dip_deg, 45.0);
        assert!(next.brush.trench_back_arc);
        assert_eq!(next.brush.trench_far_side, FarSide::Continent);
        assert_eq!(next.brush.scarp_drop_m, 800.0);
        assert_eq!(next.brush.scarp_width_km, 45.0);
        assert_eq!(next.brush.scarp_steps, 3);
        assert!(next.brush.scarp_scars);
        assert_eq!(next_snap, snap);
        assert!(next.line.fit);
        assert_eq!(next.line.brush_size, 24.0);
        assert!(!next.line.reshape_shared);
        assert!(next.tools.focus_new);
        assert_eq!(next.tools.finger_paints, Some(false));

        next.choose(Choice::Brush(Mode::Erode));
        assert_eq!((next.brush.size_points, next.brush.hardness), (8.0, 0.75));
        next.choose(Choice::Tool(Tool::Line));
        assert_eq!(next.line.smoothing, 0.1);
        next.choose(Choice::Tool(Tool::Polygon));
        assert_eq!(next.line.smoothing, 0.9);
        assert_eq!(next.line.polygon_mode, PolygonMode::Subtract);
        next.choose(Choice::Tool(Tool::PolygonBrush));
        assert_eq!(next.line.smoothing, 0.6);
        assert_eq!(next.line.polygon_mode, PolygonMode::Add);
    }

    #[test]
    fn the_coastline_mode_and_its_settings_stay_after_a_write_and_a_read() {
        let mut globe = Globe::new();
        globe.choose(Choice::Brush(Mode::Coastline));
        globe.brush.size_points = 60.0;
        globe.brush.coast_land_km = 45.0;
        globe.brush.coast_sea_km = 12.0;
        globe.brush.coast_scale_km = 140.0;
        globe.brush.coast_scale_lock = true;
        globe.brush.coast_grain = 2.5;
        globe.brush.coast_detail = 0.8;
        globe.brush.set_coast_preset(CoastPreset::Cliffs);
        globe.brush.coast_profile = true;
        globe.brush.coast_sides = CoastSides::Sea;
        globe.brush.coast_land.width_km = 22.0;
        globe.brush.coast_land.height_m = 420.0;
        globe.brush.coast_sea.curve.move_to(1, [0.5, 0.25]);
        globe.brush.set_inlet_kind(InletKind::Fjord);
        globe.brush.inlet_width_km = 7.0;
        globe.brush.inlet_depth_m = 650.0;
        globe.brush.inlet_reach_m = 1800.0;
        let brush = globe.brush;
        let text = globe
            .tools
            .text(&globe.brush, &globe.line, &SnapSettings::default());

        let mut next = Globe::new();
        let mut tool = Tool::Pan;
        let (line, mut snap) = (&mut next.line, SnapSettings::default());
        next.tools
            .load(&text, &mut tool, &mut next.brush, line, &mut snap);
        assert_eq!(next.brush, brush);
    }

    #[test]
    fn the_paint_mode_its_opacity_and_the_flatten_rate_stay_after_a_write_and_a_read() {
        let mut globe = Globe::new();
        globe.choose(Choice::Brush(Mode::Paint));
        globe.brush.flatten_rate = 0.65;
        globe.brush.opacity = 0.4;
        globe.brush.flatten_level = Some(1234);
        globe.brush.paint_level = 50_000;
        let snap = SnapSettings::default();
        let text = globe.tools.text(&globe.brush, &globe.line, &snap);

        let mut next = Globe::new();
        let (brush, line) = (&mut next.brush, &mut next.line);
        let mut tool = Tool::Pan;
        let mut next_snap = SnapSettings::default();
        next.tools
            .load(&text, &mut tool, brush, line, &mut next_snap);
        assert_eq!(tool, Tool::Brush);
        assert_eq!(next.brush.mode, Mode::Paint);
        assert_eq!(next.brush.flatten_rate, 0.65);
        assert_eq!(next.brush.opacity, 0.4);
        assert_eq!(next.brush.flatten_level, Some(1234));
        assert_eq!(next.brush.paint_level, 50_000);

        // A flatten level at the stroke start also stays.
        globe.brush.flatten_level = None;
        let text = globe.tools.text(&globe.brush, &globe.line, &snap);
        let (brush, line) = (&mut next.brush, &mut next.line);
        next.tools
            .load(&text, &mut tool, brush, line, &mut next_snap);
        assert_eq!(next.brush.flatten_level, None);
    }

    #[test]
    fn a_file_with_the_old_hotspot_settings_loads_with_the_default_height() {
        let text = "brush_mode hotspot_track\nhotspot_age_myr 30\nhotspot_height_m 9000\nhotspot_reefs true\n";
        let mut next = Globe::new();
        let (brush, line) = (&mut next.brush, &mut next.line);
        let mut tool = Tool::Pan;
        let mut snap = SnapSettings::default();
        next.tools.load(text, &mut tool, brush, line, &mut snap);
        assert_eq!(next.brush.mode, Mode::Hotspot);
        assert!(next.brush.hotspot_reefs);
        assert!(next.brush.hotspot_age_progression);
        assert_eq!(next.brush.hotspot_height_m, vale_terrain::HOTSPOT_HEIGHT_M);
    }

    #[test]
    fn a_file_with_the_old_switch_of_the_rock_keeps_the_rock() {
        for (lays, choice) in [("false", RockChoice::Keep), ("true", RockChoice::Automatic)] {
            let mut next = Globe::new();
            let (brush, line) = (&mut next.brush, &mut next.line);
            let mut tool = Tool::Pan;
            let mut snap = SnapSettings::default();
            let text = format!("brush_mode uplift\nlay_layers {lays}\n");
            next.tools.load(&text, &mut tool, brush, line, &mut snap);
            assert_eq!(next.brush.strata_rock, choice);
        }
    }

    #[test]
    fn the_strip_pins_stay_after_a_write_and_a_read() {
        use crate::strip::Slider;
        let mut globe = Globe::new();
        globe.tools.pins.toggle(Mode::Raise, Slider::Hardness);
        globe.tools.pins.toggle(Mode::Warp, Slider::Scale);
        let snap = SnapSettings::default();
        let text = globe.tools.text(&globe.brush, &globe.line, &snap);

        let mut next = Globe::new();
        let (brush, line) = (&mut next.brush, &mut next.line);
        let mut tool = Tool::Pan;
        let mut next_snap = SnapSettings::default();
        let text = format!("{text}\nstrip lower size spin\nstrip nothing size");
        next.tools
            .load(&text, &mut tool, brush, line, &mut next_snap);
        assert_eq!(
            next.tools.pins.of(Mode::Raise),
            [Slider::Size, Slider::Hardness]
        );
        // An unpin of each slider also stays.
        assert_eq!(next.tools.pins.of(Mode::Warp), [Slider::Size]);
        assert_eq!(next.tools.pins.of(Mode::Lower), [Slider::Size]);
        assert_eq!(
            next.tools.pins.of(Mode::Carve),
            [Slider::Size, Slider::Strength]
        );
    }

    #[test]
    fn each_slider_has_a_name_in_the_file() {
        let names: std::collections::HashSet<_> = strip::NAMES.iter().map(|n| n.1).collect();
        assert_eq!(names.len(), strip::NAMES.len());
        let modes = SCULPT_MODES.iter().chain(&TERRAIN_MODES).map(|m| m.2);
        for mode in modes {
            for slider in strip::sliders(mode, true) {
                assert!(name(&strip::NAMES, slider).is_some(), "{slider:?}");
            }
        }
    }

    #[test]
    fn each_brush_mode_has_a_name_in_the_file() {
        let modes = SCULPT_MODES.iter().chain(&TERRAIN_MODES).map(|m| m.2);
        for mode in modes {
            assert!(name(&MODES, mode).is_some(), "{mode:?}");
        }
    }

    #[test]
    fn a_new_polygon_brush_paints_in_add() {
        let mut globe = Globe::new();
        globe.choose(Choice::Tool(Tool::PolygonBrush));
        assert_eq!(globe.line.polygon_mode, PolygonMode::Add);
        globe.choose(Choice::Tool(Tool::Polygon));
        assert_eq!(globe.line.polygon_mode, PolygonMode::New);
    }

    #[test]
    fn each_switch_to_the_polygon_brush_chooses_add_and_the_polygon_tool_keeps_its_mode() {
        let mut globe = Globe::new();
        globe.choose(Choice::Tool(Tool::Polygon));
        globe.line.polygon_mode = PolygonMode::Subtract;
        globe.choose(Choice::Tool(Tool::PolygonBrush));
        assert_eq!(globe.line.polygon_mode, PolygonMode::Add);
        globe.line.polygon_mode = PolygonMode::New;
        globe.choose(Choice::Tool(Tool::Line));
        globe.choose(Choice::Tool(Tool::PolygonBrush));
        assert_eq!(globe.line.polygon_mode, PolygonMode::Add);
        globe.line.polygon_mode = PolygonMode::Subtract;
        globe.choose(Choice::Tool(Tool::Polygon));
        assert_eq!(globe.line.polygon_mode, PolygonMode::Subtract);
        globe.line.polygon_mode = PolygonMode::New;
        globe.choose(Choice::Tool(Tool::PolygonBrush));
        assert_eq!(globe.line.polygon_mode, PolygonMode::Add);
        globe.choose(Choice::Tool(Tool::Polygon));
        assert_eq!(globe.line.polygon_mode, PolygonMode::New);
    }

    #[test]
    fn a_file_with_two_smoothing_values_still_loads() {
        let mut globe = Globe::new();
        let mut snap = SnapSettings::default();
        let text = "smoothing 0.2 0.7\npolygon_brush_size 500";
        let (brush, line) = (&mut globe.brush, &mut globe.line);
        globe
            .tools
            .load(text, &mut Tool::Pan, brush, line, &mut snap);
        assert_eq!(globe.line.brush_size, *sweep::SIZE.end());
        globe.choose(Choice::Tool(Tool::Polygon));
        assert_eq!(globe.line.smoothing, 0.7);
        globe.choose(Choice::Tool(Tool::PolygonBrush));
        assert_eq!(globe.line.smoothing, 0.7);
        globe.choose(Choice::Tool(Tool::Line));
        assert_eq!(globe.line.smoothing, 0.2);
    }

    #[test]
    fn a_bad_line_has_no_effect() {
        let mut globe = Globe::new();
        let mut snap = SnapSettings::default();
        let text = "mode raise 99 none 0.5\n\
                    mode erode NaN none 0.5 1 1500\n\
                    mode lower 999 none 2 0 1\n\
                    flood 3\n\
                    talus_deg inf\n\
                    snap_distance -4\n\
                    smoothing 0.5";
        let (brush, line) = (&mut globe.brush, &mut globe.line);
        globe
            .tools
            .load(text, &mut Tool::Pan, brush, line, &mut snap);
        assert_eq!(globe.brush, BrushSettings::default());
        assert_eq!(globe.line, LineSettings::default());
        assert_eq!(snap, SnapSettings::default());
        // A file of an older version with the lines of the snap types loads.
        let old = "snap false\nsnap_vertices false\nsnap_edges false\nsnap_distance 20";
        let (brush, line) = (&mut globe.brush, &mut globe.line);
        globe
            .tools
            .load(old, &mut Tool::Pan, brush, line, &mut snap);
        assert!(!snap.on);
        assert_eq!(snap.distance, 20.0);
        assert_eq!(snap.targets, SnapSettings::default().targets);
        // A value out of its limits goes to the limit.
        globe.choose(Choice::Brush(Mode::Lower));
        assert_eq!(globe.brush.size_points, *SIZE_POINTS.end());
        assert_eq!(globe.brush.hardness, 1.0);
        assert_eq!(globe.brush.flow, *FLOW.start());
        assert_eq!(globe.brush.strength_m, *SAVED_STRENGTH_M.start());
    }
}
