//! The result on the globe: the output layers, their colors and contours,
//! the month, and the readout of one place.

use eframe::egui::{self, Align2, Color32, CornerRadius, Rect, Sense, pos2, vec2};
use isotherm_fields::{Field, Output, Period};
use isotherm_world::Terrain;
use vale_shell::pad::{theme, widgets};
use vale_terrain::math::V3;
use vale_terrain::{Bands, Rgb, Stop, StopLine, face_dir, face_of, unwarp, warp};

/// The range of the colors of the temperature, in °C, and the spacing of
/// the stops and the contours.
pub const MIN_C: f64 = -60.0;
pub const MAX_C: f64 = 50.0;
pub const STEP_C: f64 = 10.0;

/// The color of each band of 10 °C, from the coldest.
const COLORS: [Rgb; 11] = [
    [96, 62, 140],
    [88, 92, 178],
    [68, 124, 198],
    [78, 162, 216],
    [124, 198, 226],
    [184, 228, 236],
    [206, 230, 164],
    [240, 218, 122],
    [244, 170, 84],
    [224, 110, 62],
    [168, 52, 52],
];

/// The color of the contours.
const LINE: Rgb = [24, 28, 36];

/// The spacing of the stops and the contours of the ice cover, in percent.
pub const ICE_STEP: f64 = 20.0;

/// The color of each band of 20 % of ice cover, from open water to full
/// ice.
const ICE_COLORS: [Rgb; 5] = [
    [20, 48, 86],
    [48, 88, 132],
    [98, 138, 176],
    [162, 192, 216],
    [236, 242, 248],
];

/// The range of the colors of the sea-level pressure, in hPa, and the
/// spacing of the stops and the contours.
pub const MIN_HPA: f64 = 980.0;
pub const MAX_HPA: f64 = 1040.0;
pub const STEP_HPA: f64 = 5.0;

/// The color of each band of 5 hPa, from the lowest pressure.
const PRESSURE_COLORS: [Rgb; 12] = [
    [72, 46, 120],
    [70, 72, 160],
    [64, 108, 188],
    [86, 148, 206],
    [136, 186, 220],
    [194, 220, 232],
    [236, 226, 206],
    [242, 198, 150],
    [234, 160, 104],
    [214, 118, 76],
    [178, 76, 62],
    [128, 44, 56],
];

/// The top of the colors of the wind speed, in m/s, and the spacing of
/// the stops.
pub const MAX_WIND: f64 = 16.0;
pub const STEP_WIND: f64 = 2.0;

/// The color of each band of 2 m/s of wind speed, from calm.
const WIND_COLORS: [Rgb; 8] = [
    [236, 240, 214],
    [204, 228, 180],
    [156, 208, 166],
    [104, 184, 166],
    [64, 152, 168],
    [52, 114, 160],
    [58, 76, 142],
    [62, 44, 108],
];

/// The top of the colors of the current speed, in cm/s, and the spacing
/// of the stops.
pub const MAX_CURRENT: f64 = 50.0;
pub const STEP_CURRENT: f64 = 5.0;

/// The color of each band of 5 cm/s of current speed, from still water.
const CURRENT_COLORS: [Rgb; 10] = [
    [18, 34, 70],
    [22, 54, 104],
    [28, 78, 132],
    [36, 106, 152],
    [48, 136, 164],
    [70, 164, 170],
    [108, 190, 172],
    [158, 212, 176],
    [208, 230, 188],
    [246, 246, 214],
];

/// The range of the colors of the sea surface temperature, in °C, and the
/// spacing of the stops and the contours.
pub const MIN_SST: f64 = -5.0;
pub const MAX_SST: f64 = 35.0;
pub const STEP_SST: f64 = 5.0;

/// The color of each band of 5 °C of the sea surface, from the coldest.
const SST_COLORS: [Rgb; 8] = [
    [88, 92, 178],
    [68, 124, 198],
    [78, 162, 216],
    [124, 198, 226],
    [184, 228, 236],
    [240, 218, 122],
    [244, 170, 84],
    [210, 92, 58],
];

/// The stops of the precipitation, in mm/day.
const PRECIPITATION_STOPS: [f64; 9] = [0.0, 0.5, 1.0, 2.0, 3.0, 4.0, 6.0, 8.0, 12.0];

/// The color of each band of the precipitation, from the driest.
const PRECIPITATION_COLORS: [Rgb; 8] = [
    [226, 206, 160],
    [222, 228, 172],
    [178, 214, 150],
    [116, 190, 140],
    [64, 162, 150],
    [46, 124, 170],
    [52, 82, 164],
    [74, 46, 132],
];

/// The stops of the snowfall, as water, in mm/day.
const SNOW_STOPS: [f64; 7] = [0.0, 0.1, 0.2, 0.5, 1.0, 2.0, 4.0];

/// The color of each band of the snowfall, from no snow.
const SNOW_COLORS: [Rgb; 6] = [
    [40, 46, 58],
    [84, 100, 128],
    [126, 150, 184],
    [168, 194, 222],
    [210, 226, 242],
    [248, 250, 255],
];

/// The stops of the aridity index: the limits of the classes of UNEP
/// (1992), then wetter steps.
const ARIDITY_STOPS: [f64; 8] = [0.0, 0.05, 0.2, 0.5, 0.65, 1.0, 1.5, 2.0];

/// The ticks of the legend of the aridity index.
const ARIDITY_TICKS: [f64; 5] = [0.0, 0.5, 1.0, 1.5, 2.0];

/// The ticks of the legends of the precipitation and the snowfall.
const PRECIPITATION_TICKS: [f64; 6] = [0.0, 2.0, 4.0, 6.0, 8.0, 12.0];
const SNOW_TICKS: [f64; 4] = [0.0, 1.0, 2.0, 4.0];

/// The color of each class of the aridity index, from hyper-arid.
const ARIDITY_COLORS: [Rgb; 7] = [
    [178, 82, 52],
    [218, 140, 76],
    [236, 198, 120],
    [222, 228, 156],
    [150, 204, 132],
    [76, 166, 128],
    [38, 116, 120],
];

/// The color of each band of 10 % of relative humidity, from dry air.
const HUMIDITY_COLORS: [Rgb; 10] = [
    [140, 92, 52],
    [184, 136, 82],
    [218, 184, 124],
    [236, 222, 176],
    [214, 232, 204],
    [160, 214, 200],
    [100, 184, 194],
    [60, 146, 186],
    [48, 104, 168],
    [44, 64, 138],
];

/// The range of the colors of the dew point and the wet-bulb temperature,
/// in °C, and the spacing of the stops.
pub const MIN_MOIST_C: f64 = -30.0;
pub const STEP_MOIST_C: f64 = 5.0;

/// The color of each band of 5 °C of the dew point and the wet-bulb
/// temperature, from the coldest.
const MOIST_COLORS: [Rgb; 13] = [
    [92, 70, 140],
    [82, 98, 176],
    [70, 130, 196],
    [84, 166, 210],
    [130, 200, 214],
    [176, 224, 206],
    [206, 232, 170],
    [174, 214, 110],
    [110, 184, 82],
    [56, 150, 76],
    [234, 186, 70],
    [216, 110, 52],
    [160, 40, 48],
];

/// The color of each band of 10 % of cloud cover, from a clear sky.
const CLOUD_COLORS: [Rgb; 10] = [
    [22, 40, 78],
    [40, 62, 100],
    [62, 86, 122],
    [88, 110, 142],
    [114, 134, 162],
    [142, 158, 182],
    [168, 182, 200],
    [194, 204, 218],
    [220, 226, 234],
    [244, 246, 250],
];

/// The color of each band of 10 % of vegetation cover, from bare ground.
const VEGETATION_COLORS: [Rgb; 10] = [
    [214, 196, 160],
    [204, 196, 138],
    [186, 196, 114],
    [160, 190, 96],
    [128, 178, 84],
    [96, 162, 74],
    [70, 142, 66],
    [50, 120, 58],
    [36, 98, 50],
    [26, 76, 42],
];

/// The top of the colors of the soil water, in mm: the field capacity of
/// the bucket, and the spacing of the stops.
pub const MAX_SOIL_MM: f64 = 150.0;
pub const STEP_SOIL_MM: f64 = 15.0;

/// The color of each band of 15 mm of soil water, from dry soil.
const SOIL_COLORS: [Rgb; 10] = [
    [150, 100, 62],
    [176, 128, 80],
    [200, 160, 104],
    [218, 194, 138],
    [214, 214, 168],
    [170, 206, 168],
    [118, 186, 166],
    [72, 156, 162],
    [46, 118, 150],
    [38, 80, 130],
];

/// The color of the part of the surface that a layer has no values for:
/// the land under a layer of the sea, and the sea under a layer of the
/// land.
pub const LAND: Rgb = [96, 98, 104];

/// The value of a cell that a layer has no value for, below the bands of
/// the layer.
pub const LAND_VALUE: f32 = -1.0e6;

/// A layer of the globe: an output of the result, or the terrain.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, clap::ValueEnum)]
pub enum Layer {
    #[default]
    Temperature,
    Terrain,
    IceAndSnow,
    Pressure,
    WindSpeed,
    CurrentSpeed,
    SeaSurfaceTemperature,
    Precipitation,
    Snow,
    Aridity,
    ClimateClass,
    Humidity,
    DewPoint,
    WetBulb,
    CloudCover,
    Vegetation,
    SoilWater,
}

/// A group of layers in the Layers panel. One layer of all groups shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LayerGroup {
    pub name: &'static str,
    pub layers: &'static [Layer],
}

/// The groups of the layers, in the order of the Layers panel.
pub const GROUPS: [LayerGroup; 5] = [
    LayerGroup {
        name: "Climate",
        layers: &[
            Layer::Temperature,
            Layer::Precipitation,
            Layer::Snow,
            Layer::Aridity,
            Layer::ClimateClass,
        ],
    },
    LayerGroup {
        name: "Atmosphere",
        layers: &[
            Layer::Pressure,
            Layer::WindSpeed,
            Layer::Humidity,
            Layer::DewPoint,
            Layer::WetBulb,
            Layer::CloudCover,
        ],
    },
    LayerGroup {
        name: "Oceans",
        layers: &[Layer::CurrentSpeed, Layer::SeaSurfaceTemperature],
    },
    LayerGroup {
        name: "Life",
        layers: &[Layer::Vegetation, Layer::SoilWater],
    },
    LayerGroup {
        name: "Surface",
        layers: &[Layer::Terrain, Layer::IceAndSnow],
    },
];

/// An overlay of arrows over the layer.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
pub enum Flow {
    Wind,
    Currents,
}

impl Flow {
    pub const ALL: [Flow; 2] = [Flow::Wind, Flow::Currents];

    pub fn name(self) -> &'static str {
        match self {
            Flow::Wind => "Wind",
            Flow::Currents => "Currents",
        }
    }

    /// The eastward and the northward output of the flow.
    pub fn outputs(self) -> [Output; 2] {
        match self {
            Flow::Wind => [Output::WindEast, Output::WindNorth],
            Flow::Currents => [Output::CurrentEast, Output::CurrentNorth],
        }
    }
}

impl Layer {
    pub const ALL: [Layer; 17] = [
        Layer::Temperature,
        Layer::Terrain,
        Layer::IceAndSnow,
        Layer::Pressure,
        Layer::WindSpeed,
        Layer::CurrentSpeed,
        Layer::SeaSurfaceTemperature,
        Layer::Precipitation,
        Layer::Snow,
        Layer::Aridity,
        Layer::ClimateClass,
        Layer::Humidity,
        Layer::DewPoint,
        Layer::WetBulb,
        Layer::CloudCover,
        Layer::Vegetation,
        Layer::SoilWater,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Layer::Temperature => "Temperature",
            Layer::Terrain => "Terrain",
            Layer::IceAndSnow => "Ice and snow",
            Layer::Pressure => "Pressure",
            Layer::WindSpeed => "Wind speed",
            Layer::CurrentSpeed => "Current speed",
            Layer::SeaSurfaceTemperature => "Sea surface temperature",
            Layer::Precipitation => "Precipitation",
            Layer::Snow => "Snow",
            Layer::Aridity => "Aridity",
            Layer::ClimateClass => "Climate class",
            Layer::Humidity => "Humidity",
            Layer::DewPoint => "Dew point",
            Layer::WetBulb => "Wet-bulb temperature",
            Layer::CloudCover => "Cloud cover",
            Layer::Vegetation => "Vegetation",
            Layer::SoilWater => "Soil water",
        }
    }

    /// The output of the model that the layer shows, or the first of the
    /// outputs that it derives its values from. The terrain is not an
    /// output.
    pub fn output(self) -> Option<Output> {
        self.outputs().first().copied()
    }

    /// The flow whose speed the layer shows.
    pub fn flow(self) -> Option<Flow> {
        match self {
            Layer::WindSpeed => Some(Flow::Wind),
            Layer::CurrentSpeed => Some(Flow::Currents),
            _ => None,
        }
    }

    /// The outputs that the layer needs.
    pub fn outputs(self) -> Vec<Output> {
        if let Some(flow) = self.flow() {
            return flow.outputs().to_vec();
        }
        match self {
            Layer::Temperature => vec![Output::Temperature],
            Layer::IceAndSnow => vec![Output::IceCover],
            Layer::Pressure => vec![Output::Pressure],
            Layer::SeaSurfaceTemperature => vec![Output::SeaSurfaceTemperature],
            Layer::Precipitation => vec![Output::Precipitation],
            Layer::Snow => vec![Output::Snowfall],
            Layer::Aridity => vec![Output::Precipitation, Output::Temperature],
            Layer::ClimateClass => vec![Output::Temperature, Output::Precipitation],
            Layer::Humidity | Layer::WetBulb => vec![Output::Humidity, Output::Temperature],
            Layer::DewPoint => vec![Output::Humidity],
            Layer::CloudCover => vec![Output::CloudCover],
            Layer::Vegetation => vec![Output::Vegetation],
            Layer::SoilWater => vec![Output::SoilWater],
            Layer::Terrain | Layer::WindSpeed | Layer::CurrentSpeed => Vec::new(),
        }
    }

    /// True for a layer whose values change with the month.
    pub fn monthly(self) -> bool {
        !matches!(self, Layer::Terrain | Layer::ClimateClass)
    }

    /// True for a layer that shows a class at each place of the land, with
    /// a color for each class.
    pub fn classes(self) -> bool {
        self == Layer::ClimateClass
    }

    /// True for a layer that has values only over the sea.
    pub fn sea(self) -> bool {
        matches!(self, Layer::CurrentSpeed | Layer::SeaSurfaceTemperature)
    }

    /// True for a layer that has values only on land.
    pub fn land(self) -> bool {
        matches!(self, Layer::Vegetation | Layer::SoilWater)
    }

    /// True for a layer that shows the land or the sea in gray.
    pub fn masked(self) -> bool {
        self.sea() || self.land()
    }

    /// True if the layer has no value at a place of the land, or of the
    /// sea.
    pub fn hides(self, land: bool) -> bool {
        (self.sea() && land) || (self.land() && !land)
    }

    /// The bands of an output layer on the globe. A layer of the sea has a
    /// band of the land below the bands of the sea. The terrain uses the
    /// bands of its world.
    pub fn bands(self) -> Bands {
        match self {
            Layer::Temperature => temperature_bands(),
            Layer::IceAndSnow => ice_bands(),
            Layer::Terrain => Bands::default(),
            _ => self.value_bands(self.masked()),
        }
    }

    /// The bands of the legend: the bands of the globe with no gray band.
    pub fn legend_bands(self) -> Bands {
        match self {
            Layer::Temperature | Layer::IceAndSnow | Layer::Terrain => self.bands(),
            _ => self.value_bands(false),
        }
    }

    /// The bands of a layer of the tiers after tier 1, with a gray band
    /// below them with `hidden`.
    fn value_bands(self, hidden: bool) -> Bands {
        match self {
            Layer::Pressure => even_bands(MIN_HPA, STEP_HPA, &PRESSURE_COLORS, hidden),
            Layer::WindSpeed => even_bands(0.0, STEP_WIND, &WIND_COLORS, hidden),
            Layer::CurrentSpeed => even_bands(0.0, STEP_CURRENT, &CURRENT_COLORS, hidden),
            Layer::SeaSurfaceTemperature => even_bands(MIN_SST, STEP_SST, &SST_COLORS, hidden),
            Layer::Precipitation => stop_bands(
                &hundredths(&PRECIPITATION_STOPS),
                &PRECIPITATION_COLORS,
                hidden,
            ),
            Layer::Snow => stop_bands(&hundredths(&SNOW_STOPS), &SNOW_COLORS, hidden),
            Layer::Aridity => stop_bands(&hundredths(&ARIDITY_STOPS), &ARIDITY_COLORS, hidden),
            Layer::Humidity => even_bands(0.0, 10.0, &HUMIDITY_COLORS, hidden),
            Layer::DewPoint | Layer::WetBulb => {
                even_bands(MIN_MOIST_C, STEP_MOIST_C, &MOIST_COLORS, hidden)
            }
            Layer::CloudCover => even_bands(0.0, 10.0, &CLOUD_COLORS, hidden),
            Layer::Vegetation => even_bands(0.0, 10.0, &VEGETATION_COLORS, hidden),
            Layer::SoilWater => even_bands(0.0, STEP_SOIL_MM, &SOIL_COLORS, hidden),
            Layer::Temperature => temperature_bands(),
            Layer::IceAndSnow => ice_bands(),
            Layer::Terrain | Layer::ClimateClass => Bands::default(),
        }
    }

    /// The values of the labels of the legend, where they are not the
    /// stops.
    pub fn ticks(self) -> Option<Vec<f64>> {
        match self {
            Layer::Aridity => Some(hundredths(&ARIDITY_TICKS)),
            Layer::Precipitation => Some(hundredths(&PRECIPITATION_TICKS)),
            Layer::Snow => Some(hundredths(&SNOW_TICKS)),
            _ => None,
        }
    }

    /// The factor from a value of the bands to a label of the legend. The
    /// bands of a layer with small values are in hundredths, because a
    /// band is at least 1 high.
    pub fn legend_factor(self) -> f64 {
        match self {
            Layer::Precipitation | Layer::Snow | Layer::Aridity => 100.0,
            _ => 1.0,
        }
    }

    /// The unit of the legend.
    pub fn unit(self) -> &'static str {
        match self {
            Layer::Temperature
            | Layer::SeaSurfaceTemperature
            | Layer::DewPoint
            | Layer::WetBulb => "°C",
            Layer::Terrain => "m",
            Layer::IceAndSnow | Layer::Humidity | Layer::CloudCover | Layer::Vegetation => "%",
            Layer::Pressure => "hPa",
            Layer::WindSpeed => "m/s",
            Layer::CurrentSpeed => "cm/s",
            Layer::Precipitation | Layer::Snow => "mm/day",
            Layer::Aridity => "P/PET",
            Layer::ClimateClass => "",
            Layer::SoilWater => "mm",
        }
    }

    /// The factor from a value of the output to a value of the bands.
    pub fn scale(self) -> f64 {
        match self {
            Layer::IceAndSnow
            | Layer::CurrentSpeed
            | Layer::Humidity
            | Layer::CloudCover
            | Layer::Vegetation
            | Layer::Precipitation
            | Layer::Snow
            | Layer::Aridity => 100.0,
            _ => 1.0,
        }
    }

    /// The levels of the values of a grid of the output in the bands of the
    /// layer.
    pub fn levels(self, bands: &Bands, values: &[f32]) -> Vec<u16> {
        let scale = self.scale();
        values
            .iter()
            .map(|&v| bands.level(f64::from(v) * scale))
            .collect()
    }

    /// A value as the app shows it, for example "−3.5 °C", "65 % ice", or
    /// "1,200 m".
    pub fn value_text(self, value: f32) -> String {
        match self {
            Layer::Temperature | Layer::SeaSurfaceTemperature => celsius_text(value),
            Layer::Terrain => crate::app::meters_text(f64::from(value)),
            Layer::IceAndSnow => format!("{:.0} % ice", (value * 100.0).clamp(0.0, 100.0)),
            Layer::Pressure => format!("{value:.0} hPa"),
            Layer::WindSpeed => format!("{value:.1} m/s"),
            Layer::CurrentSpeed => format!("{:.0} cm/s", value * 100.0),
            Layer::Precipitation | Layer::Snow => format!("{value:.1} mm/day"),
            Layer::Aridity => aridity_text(value),
            Layer::ClimateClass => class_value_text(value),
            Layer::Humidity => percent_text(value, "humidity"),
            Layer::DewPoint | Layer::WetBulb => celsius_text(value),
            Layer::CloudCover => percent_text(value, "cloud"),
            Layer::Vegetation => percent_text(value, "plants"),
            Layer::SoilWater => format!("{value:.0} mm"),
        }
    }
}

/// The value of a place of the layer Climate class: the index of its
/// class, as `Class as u8`.
pub fn class_value(class: isotherm_classify::Class) -> f32 {
    f32::from(class as u8)
}

/// The class of a value of [`class_value`] as its code and its name, for
/// example "Cfb Temperate oceanic".
fn class_value_text(value: f32) -> String {
    let index = (value.round() as usize).wrapping_sub(1);
    isotherm_classify::Class::ALL
        .get(index)
        .map_or_else(String::new, |&class| crate::classes::class_text(class))
}

/// A share from 0 to 1 as a percent with a noun, for example "65 % cloud".
fn percent_text(value: f32, noun: &str) -> String {
    format!("{:.0} % {noun}", (value * 100.0).clamp(0.0, 100.0))
}

/// The class of an aridity index, after UNEP (1992).
pub fn aridity_class(index: f32) -> &'static str {
    match index {
        i if i < 0.05 => "Hyper-arid",
        i if i < 0.2 => "Arid",
        i if i < 0.5 => "Semi-arid",
        i if i < 0.65 => "Dry sub-humid",
        _ => "Humid",
    }
}

/// An aridity index and its class, for example "0.32 · Semi-arid". A
/// place with no evapotranspiration is humid.
fn aridity_text(index: f32) -> String {
    match index.is_finite() {
        true => format!("{index:.2} · {}", aridity_class(index)),
        false => aridity_class(index).to_owned(),
    }
}

/// The values in hundredths.
fn hundredths(values: &[f64]) -> Vec<f64> {
    values.iter().map(|v| (v * 100.0).round()).collect()
}

/// Bands of `colors.len()` steps of `step` from `min`, with a contour at
/// each inner stop. With `hidden`, a gray band of one step below `min`
/// holds the part of the surface with no values, with no contour at the
/// coast.
fn even_bands(min: f64, step: f64, colors: &[Rgb], hidden: bool) -> Bands {
    let stops: Vec<f64> = (0..=colors.len()).map(|i| min + step * i as f64).collect();
    stop_bands(&stops, colors, hidden)
}

/// Bands between `stops`, one for each of `colors`, with a contour at each
/// inner stop. With `hidden`, a gray band below the first stop holds the
/// part of the surface with no values, with no contour at the coast.
fn stop_bands(stops: &[f64], colors: &[Rgb], hidden: bool) -> Bands {
    let mut colors = colors.to_vec();
    let mut values = stops.to_vec();
    if hidden {
        colors.insert(0, LAND);
        values.insert(0, stops[0] - (stops[1] - stops[0]));
    }
    let stops: Vec<Stop> = (values.iter())
        .map(|&value| Stop {
            value,
            line: StopLine::default(),
        })
        .collect();
    let (low, high) = (values[0], values[values.len() - 1]);
    let mut bands = Bands::from_range_parts(low, high, false, &stops, &colors)
        .expect("the stops of the layer are valid");
    add_contours(&mut bands);
    if hidden {
        bands.set_line(1, StopLine::default());
    }
    bands
}

/// Contour lines at the inner stops of `bands`.
fn add_contours(bands: &mut Bands) {
    let count = bands.stops().len();
    for i in 1..count.saturating_sub(1) {
        let line = StopLine {
            on: true,
            weight: 1.0,
            color: LINE,
            ..StopLine::default()
        };
        bands.set_line(i, line);
    }
}

/// The bands of the ice cover, from 0 % to 100 %, with a stop and a contour
/// every 20 %.
pub fn ice_bands() -> Bands {
    let count = ICE_COLORS.len();
    let stops: Vec<Stop> = (0..=count)
        .map(|i| Stop {
            value: ICE_STEP * i as f64,
            line: StopLine::default(),
        })
        .collect();
    let mut bands = Bands::from_range_parts(0.0, 100.0, false, &stops, &ICE_COLORS)
        .expect("the stops of the ice cover are valid");
    add_contours(&mut bands);
    bands
}

/// The short names of the months on the month bar.
pub const MONTHS: [&str; 12] = [
    "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
];

/// The bands of the temperature, with a stop and a contour every 10 °C.
pub fn temperature_bands() -> Bands {
    let count = ((MAX_C - MIN_C) / STEP_C).round() as usize;
    let stops: Vec<Stop> = (0..=count)
        .map(|i| Stop {
            value: MIN_C + STEP_C * i as f64,
            line: StopLine::default(),
        })
        .collect();
    let mut bands = Bands::from_range_parts(MIN_C, MAX_C, false, &stops, &COLORS)
        .expect("the stops of the temperature are valid");
    add_contours(&mut bands);
    bands
}

/// The index of the cell of a cube map of `face_size` that holds a
/// direction: `face * n * n + y * n + x`, as the cube map of `vale-terrain`.
pub fn cell_of(face_size: usize, d: V3) -> usize {
    let (face, a, b) = face_of(d);
    let n = face_size;
    let index = |f: f64| {
        let s = warp(f);
        (((s + 1.0) / 2.0 * n as f64).floor() as isize).clamp(0, n as isize - 1) as usize
    };
    face * n * n + index(b) * n + index(a)
}

/// The center of a cell of a cube map of `face_size`.
pub fn cell_center(face_size: usize, cell: usize) -> V3 {
    let n = face_size;
    let (face, y, x) = (cell / (n * n), cell / n % n, cell % n);
    let s = |k: usize| unwarp((k as f64 + 0.5) / n as f64 * 2.0 - 1.0);
    face_dir(face, s(x), s(y))
}

/// The passes of `fill_land`.
const FILL_PASSES: usize = 2;

/// The values of the sea cells, and for a land cell next to the sea, the
/// mean of the sea cells around it, out to two cells. `None` for the other
/// land cells.
pub fn fill_land(face_size: usize, land: &[bool], values: &[f32]) -> Vec<Option<f32>> {
    let n = face_size;
    let step = 2.0 / n as f64;
    let mut out: Vec<Option<f32>> = (values.iter().zip(land))
        .map(|(&v, &land)| (!land).then_some(v))
        .collect();
    for _ in 0..FILL_PASSES {
        let last = out.clone();
        for (cell, slot) in out.iter_mut().enumerate() {
            if slot.is_some() {
                continue;
            }
            let (face, y, x) = (cell / (n * n), cell / n % n, cell % n);
            let flat = |k: usize| (k as f64 + 0.5) * step - 1.0;
            let (s, t) = (flat(x), flat(y));
            let (mut sum, mut count) = (0.0, 0);
            for (ds, dt) in [(-step, 0.0), (step, 0.0), (0.0, -step), (0.0, step)] {
                let d = face_dir(face, unwarp(s + ds), unwarp(t + dt));
                if let Some(v) = last[cell_of(n, d)] {
                    sum += v;
                    count += 1;
                }
            }
            if count > 0 {
                *slot = Some(sum / count as f32);
            }
        }
    }
    out
}

/// The name of the mean of the year.
pub const ANNUAL: &str = "Annual";

/// The short name of a period on the month bar, for example "Jul".
pub fn period_name(period: Period) -> &'static str {
    match period {
        Period::Month(m) => MONTHS[m],
        Period::Year => ANNUAL,
    }
}

/// The full name of a period, for example "July".
pub fn period_title(period: Period) -> &'static str {
    match period {
        Period::Month(m) => crate::app::MONTH_NAMES[m],
        Period::Year => ANNUAL,
    }
}

/// The period of a cell of the month bar: the months from 0 to 11, then
/// the year.
pub fn period_at(index: usize) -> Period {
    if index < 12 {
        Period::Month(index)
    } else {
        Period::Year
    }
}

pub fn period_index(period: Period) -> usize {
    match period {
        Period::Month(m) => m,
        Period::Year => 12,
    }
}

/// A place as the readout shows it, for example "45.2° N 7.1° E".
pub fn place_text(d: V3) -> String {
    let lat = d[2].clamp(-1.0, 1.0).asin().to_degrees();
    let lon = d[1].atan2(d[0]).to_degrees();
    let ns = if lat < 0.0 { "S" } else { "N" };
    let ew = if lon < 0.0 { "W" } else { "E" };
    format!("{:.1}° {ns} {:.1}° {ew}", lat.abs(), lon.abs())
}

/// A temperature as the app shows it, for example "−3.5 °C".
pub fn celsius_text(c: f32) -> String {
    let text = format!("{:.1}", c.abs());
    let sign = if c < 0.0 && text != "0.0" { "−" } else { "" };
    format!("{sign}{text} °C")
}

/// The height of a place above the sea level, in meters.
pub fn height_at(terrain: &Terrain, d: V3) -> f64 {
    terrain.meters(terrain.heights.sample(d)) - terrain.sea_level_m
}

/// The value of a place in a period, or `None` before the model fills the
/// period.
pub fn value_at(field: &Field, period: Period, d: V3) -> Option<f32> {
    let grid = field.get(period)?;
    grid.get(cell_of(field.face_size, d)).copied()
}

/// The period that shows first.
pub const JULY: Period = Period::Month(6);

/// The state of the view of the result.
#[derive(Clone, Debug, PartialEq)]
pub struct Explore {
    pub layer: Layer,
    pub period: Period,
    pub contours: bool,
    /// The overlay of the arrows of the wind.
    pub wind: bool,
    /// The overlay of the arrows of the currents.
    pub currents: bool,
    /// The overlay of the rivers.
    pub rivers: bool,
    /// True to show the outputs at the resolution of the terrain, false
    /// to show the values of the cells of the model.
    pub detail: bool,
    /// The class legend shows all the classes, not only the first few.
    pub all_classes: bool,
    /// The place of the last tap.
    pub pin: Option<V3>,
    /// The place under the pointer.
    pub hover: Option<V3>,
}

impl Default for Explore {
    fn default() -> Explore {
        Explore {
            layer: Layer::default(),
            period: JULY,
            contours: true,
            wind: false,
            currents: false,
            rivers: false,
            detail: true,
            all_classes: false,
            pin: None,
            hover: None,
        }
    }
}

impl Explore {
    /// The place of the readout: the place under the pointer, else the
    /// place of the last tap.
    pub fn place(&self) -> Option<V3> {
        self.hover.or(self.pin)
    }

    /// The switch of the overlay of `flow`.
    pub fn flow_mut(&mut self, flow: Flow) -> &mut bool {
        match flow {
            Flow::Wind => &mut self.wind,
            Flow::Currents => &mut self.currents,
        }
    }

    /// True if the overlay of `flow` is on.
    pub fn flow_on(&self, flow: Flow) -> bool {
        match flow {
            Flow::Wind => self.wind,
            Flow::Currents => self.currents,
        }
    }
}

/// The height of the legend row: the color bar and its labels.
pub const LEGEND_HEIGHT: f32 = 44.0;
const BAR_HEIGHT: f32 = 12.0;

/// The legend of `bands`: a bar with the colors of the gradient, and the
/// value of each stop below it, or of each of `ticks`, over `factor`. The
/// bar of a result that is out of date has stripes. Returns the rect of
/// the bar.
pub fn legend(
    ui: &mut egui::Ui,
    bands: &Bands,
    (unit, factor): (&str, f64),
    ticks: Option<&[f64]>,
    striped: bool,
) -> Rect {
    let (row, _) =
        ui.allocate_exact_size(vec2(ui.available_width(), LEGEND_HEIGHT), Sense::hover());
    let font = theme::hint();
    let unit_width = widgets::text_width(ui, unit, font.clone()) + 8.0;
    let values: Vec<f64> = match ticks {
        Some(ticks) => ticks.to_vec(),
        None => bands.stops().iter().map(|s| s.value).collect(),
    };
    // The labels at the ends stay in the row, centered on their stops.
    let label = |value: f64| number_text(value / factor);
    let half = |value: f64| widgets::text_width(ui, &label(value), font.clone()) / 2.0;
    let left = half(bands.min()).max(4.0);
    let right = half(bands.max()).max(4.0);
    let bar = Rect::from_min_max(
        pos2(row.left() + left, row.top() + 6.0),
        pos2(
            row.right() - unit_width - right,
            row.top() + 6.0 + BAR_HEIGHT,
        ),
    );
    let x = |value: f64| {
        let t = (value - bands.min()) / (bands.max() - bands.min());
        bar.left() + bar.width() * t as f32
    };
    let color = |c: Rgb| Color32::from_rgb(c[0], c[1], c[2]);
    let mut mesh = egui::Mesh::default();
    let mut quad = |x0: f32, x1: f32, c0: Color32, c1: Color32| {
        let i = mesh.vertices.len() as u32;
        for (px, py, c) in [
            (x0, bar.top(), c0),
            (x1, bar.top(), c1),
            (x1, bar.bottom(), c1),
            (x0, bar.bottom(), c0),
        ] {
            mesh.colored_vertex(pos2(px, py), c);
        }
        mesh.add_triangle(i, i + 1, i + 2);
        mesh.add_triangle(i, i + 2, i + 3);
    };
    for band in bands.bands() {
        let mid = (band.min + band.max) / 2.0;
        quad(x(band.min), x(mid), color(band.bottom), color(band.color));
        quad(x(mid), x(band.max), color(band.color), color(band.top));
    }
    let painter = ui.painter();
    painter.add(mesh);
    if striped {
        paint_stripes(painter, bar);
    }
    let label_y = bar.bottom() + 4.0;
    // A narrow legend labels every second stop.
    let widest = values.iter().map(|&v| 2.0 * half(v)).fold(0.0, f32::max);
    let spacing = bar.width() / (values.len().max(2) - 1) as f32;
    let every = if spacing < widest + 6.0 { 2 } else { 1 };
    for (i, &value) in values.iter().enumerate() {
        let at = x(value);
        painter.vline(at, bar.bottom()..=bar.bottom() + 3.0, (1.0, theme::MUTE));
        if i % every != 0 {
            continue;
        }
        let text = label(value);
        let pos = pos2(at, label_y);
        painter.text(pos, Align2::CENTER_TOP, text, font.clone(), theme::MUTE);
    }
    let at = pos2(row.right() - 4.0, bar.center().y);
    painter.text(at, Align2::RIGHT_CENTER, unit, font, theme::MUTE);
    bar
}

/// The space between two stripes of a legend that is out of date.
const STRIPE_GAP: f32 = 6.0;

/// Dark diagonal stripes over `bar`.
fn paint_stripes(painter: &egui::Painter, bar: Rect) {
    let painter = painter.with_clip_rect(bar.intersect(painter.clip_rect()));
    let stroke = egui::Stroke::new(2.0, Color32::from_black_alpha(110));
    let mut x = bar.left() - bar.height();
    while x < bar.right() {
        let from = pos2(x, bar.bottom());
        let to = pos2(x + bar.height(), bar.top());
        painter.line_segment([from, to], stroke);
        x += STRIPE_GAP;
    }
}

/// A number with a true minus sign: whole from 10, and below 10 with the
/// decimals that it needs, up to two.
fn number_text(value: f64) -> String {
    let digits = if value.abs() < 10.0 { 2 } else { 0 };
    let text = format!("{:.*}", digits, value.abs());
    let text = match digits {
        0 => &text,
        _ => text.trim_end_matches('0').trim_end_matches('.'),
    };
    let sign = if value < 0.0 && text != "0" {
        "−"
    } else {
        ""
    };
    format!("{sign}{text}")
}

/// The readout card: the value and the place, at the bottom middle of
/// `area`. Returns the rect of the card.
pub fn readout_card(ctx: &egui::Context, area: Rect, text: &str) -> Rect {
    let font = theme::body();
    let width = text_size(ctx, text, font.clone()) + 2.0 * widgets::BODY_PAD;
    let height = 44.0;
    let rect = Rect::from_min_size(
        pos2(area.center().x - width / 2.0, area.bottom() - height),
        vec2(width.min(area.width()), height),
    );
    let radius = CornerRadius::same(255);
    widgets::card(
        ctx,
        widgets::backdrop(ctx),
        READOUT,
        rect,
        egui::Order::Middle,
        radius,
        |ui| {
            let painter = ui.painter();
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                text,
                font,
                theme::TEXT,
            );
        },
    );
    rect
}

fn text_size(ctx: &egui::Context, text: &str, font: egui::FontId) -> f32 {
    ctx.fonts_mut(|f| {
        f.layout_no_wrap(text.to_owned(), font, Color32::WHITE)
            .size()
            .x
    })
}

/// The id of the readout card.
pub const READOUT: &str = "readout";

#[cfg(test)]
mod tests {
    use super::*;
    use vale_terrain::math::lonlat_to_dir;

    #[test]
    fn the_bands_have_a_contour_every_ten_degrees() {
        let bands = temperature_bands();
        let values: Vec<f64> = bands.stops().iter().map(|s| s.value).collect();
        assert_eq!(values.first(), Some(&-60.0));
        assert_eq!(values.last(), Some(&50.0));
        assert_eq!(values.len(), 12);
        let lines = (0..values.len())
            .filter(|&i| bands.stops()[i].line.on)
            .count();
        assert_eq!(lines, 10);
        assert!(bands.level(20.0) > bands.level(-20.0));
    }

    #[test]
    fn the_ice_bands_run_from_open_water_to_full_ice() {
        let bands = ice_bands();
        let values: Vec<f64> = bands.stops().iter().map(|s| s.value).collect();
        assert_eq!(values, [0.0, 20.0, 40.0, 60.0, 80.0, 100.0]);
        let lines = bands.stops().iter().filter(|s| s.line.on).count();
        assert_eq!(lines, 4);
        let levels = Layer::IceAndSnow.levels(&bands, &[0.0, 0.5, 1.0]);
        assert!(levels[0] < levels[1] && levels[1] < levels[2]);
        assert_eq!(Layer::IceAndSnow.value_text(0.654), "65 % ice");
    }

    #[test]
    fn a_direction_finds_the_cell_of_its_face() {
        // +X is face 0, at the middle of the face.
        let n = 4;
        let i = cell_of(n, [1.0, 0.0, 0.0]);
        assert_eq!(i / (n * n), 0);
        // The north pole is on +Z, face 4.
        assert_eq!(cell_of(n, [0.0, 0.0, 1.0]) / (n * n), 4);
        assert!(cell_of(n, [-0.1, -0.2, -1.0]) < 6 * n * n);
    }

    #[test]
    fn texts_have_a_sign_and_a_hemisphere() {
        assert_eq!(celsius_text(-3.46), "−3.5 °C");
        assert_eq!(celsius_text(-0.01), "0.0 °C");
        assert_eq!(celsius_text(12.3), "12.3 °C");
        let d = lonlat_to_dir(-7.1, 45.2);
        assert_eq!(place_text(d), "45.2° N 7.1° W");
    }

    #[test]
    fn the_month_bar_has_twelve_months_then_the_year() {
        assert_eq!(period_at(0), Period::Month(0));
        assert_eq!(period_at(12), Period::Year);
        for i in 0..13 {
            assert_eq!(period_index(period_at(i)), i);
        }
        assert_eq!(period_name(Period::Month(2)), "Mar");
        assert_eq!(period_name(Period::Year), "Annual");
        assert_eq!(period_title(JULY), "July");
    }
}
