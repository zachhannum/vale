//! The preview of the heightmap: stepped tints, a smooth ramp, or greyscale.

use vale_store::{RasterDisplay, RasterId};
use vale_terrain::{Bands, FLAT_SEA, MAX_BANDS, Rgb};

/// The area of the smallest lake of a new session, in square kilometers.
pub const LAKE_KM2: f64 = 2000.0;

/// The range of the area of the smallest lake, in square kilometers.
pub const LAKE_KM2_RANGE: std::ops::RangeInclusive<f64> = 100.0..=1_000_000.0;

/// How the globe shows the rock overlay.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RockLook {
    /// From 0 to 1.
    pub opacity: f32,
    /// Plain rock has a color.
    pub plain: bool,
}

impl RockLook {
    /// The smallest opacity. The overlay has a switch to hide it.
    pub const LEAST: f32 = 0.1;
    pub const OPACITY: f32 = 0.72;
}

impl Default for RockLook {
    fn default() -> RockLook {
        RockLook {
            opacity: RockLook::OPACITY,
            plain: false,
        }
    }
}

/// How the globe shows the rivers.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum RiverStyle {
    /// Lines of one color.
    #[default]
    Lines,
    /// A color that follows the discharge.
    Flow,
}

impl RiverStyle {
    pub const ALL: [RiverStyle; 2] = [RiverStyle::Lines, RiverStyle::Flow];

    pub fn name(self) -> &'static str {
        match self {
            RiverStyle::Lines => "Lines",
            RiverStyle::Flow => "Flow",
        }
    }
}

/// How the globe shows the heightmap.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Preview {
    /// The display of a globe with no list of layers. A raster layer of
    /// the list has its own display.
    pub display: RasterDisplay,
    pub graticule: bool,
    /// Shows the rock at the surface of the layer that the brush paints.
    pub rock: bool,
    pub rock_look: RockLook,
    /// Draws the rivers over the colors of a globe with no list of layers.
    /// A raster layer of the list has its own switch.
    pub rivers: bool,
    /// The style of the rivers of the layer that the brush paints.
    pub river_style: RiverStyle,
    /// The factor of the width of the rivers.
    pub river_width: f32,
    /// The opacity of the rivers and the lakes, from 0 to 1.
    pub river_opacity: f32,
    /// The area of the smallest lake, in square kilometers.
    pub lake_km2: f64,
    /// The elevation panel is open.
    pub panel: bool,
    /// The band limit that a panel edits: the raster layer, and an index
    /// into its limits.
    pub selected: Option<(RasterId, usize)>,
}

impl Default for Preview {
    fn default() -> Preview {
        Preview {
            display: RasterDisplay::Bands,
            graticule: true,
            rock: false,
            rock_look: RockLook::default(),
            rivers: true,
            river_style: RiverStyle::default(),
            river_width: 1.0,
            river_opacity: 0.9,
            lake_km2: LAKE_KM2,
            panel: false,
            selected: None,
        }
    }
}

/// The mode number of `globe.wgsl` for a display.
pub fn mode(display: RasterDisplay) -> f32 {
    match display {
        RasterDisplay::Grey => 0.0,
        RasterDisplay::Bands => 1.0,
        RasterDisplay::Gradient => 2.0,
    }
}

/// One band in the layout of `globe.wgsl`: the color at the lower limit with
/// the limit, the color at the upper limit with the limit, and the color of
/// the band with its middle. A limit is a level divided by the highest level.
pub type BandUniform = [[f32; 4]; 3];

/// The number of bands in the layout of `globe.wgsl`: the bands of the
/// layer, and the flat sea in front of them.
pub const BAND_SLOTS: usize = MAX_BANDS + 1;

/// The number of lines in the layout of `globe.wgsl`. There is one slot more
/// than there are bands.
pub const LINE_SLOTS: usize = BAND_SLOTS + 1;

/// The number of vectors that hold the values of the stops in `globe.wgsl`,
/// 4 in each.
pub const STOP_VECTORS: usize = LINE_SLOTS.div_ceil(4);

/// The values of the stops with an edge for the shader.
pub fn stop_uniforms(stops: &[f64]) -> [[f32; 4]; STOP_VECTORS] {
    let at = |i: usize| stops.get(i).map_or(0.0, |&s| s as f32);
    std::array::from_fn(|v| std::array::from_fn(|k| at(4 * v + k)))
}

/// The bands for the shader, and their count. If the range starts at 0 m,
/// level 0 is a band of flat sea in front of the bands of the layer.
pub fn band_uniforms(bands: &Bands) -> ([BandUniform; BAND_SLOTS], usize) {
    let mut out = [[[0.0; 4]; 3]; BAND_SLOTS];
    let entry = |color: Rgb, level: f64| {
        let [r, g, b] = color.map(|c| f32::from(c) / 255.0);
        [r, g, b, (level / 65535.0) as f32]
    };
    let mut slots = out.iter_mut();
    let mut count = 0;
    let mut low = bands.limit(0);
    if bands.flat_sea() {
        low = 0.5;
        let sea = |level| entry(FLAT_SEA, level);
        if let Some(slot) = slots.next() {
            *slot = [sea(0.0), sea(low), sea(low / 2.0)];
            count += 1;
        }
    }
    for (index, (slot, band)) in slots.zip(bands.bands()).enumerate() {
        let high = bands.limit(index + 1);
        *slot = [
            entry(band.bottom, low),
            entry(band.top, high),
            entry(band.color, (low + high) / 2.0),
        ];
        low = high;
        count += 1;
    }
    (out, count)
}

/// The line of one stop in the layout of `globe.wgsl`: the color with half
/// of the weight in pixels, then the value of the stop as a limit.
pub type LineUniform = [[f32; 4]; 2];

/// The lines of the stops for the shader. A line that is off and a stop at
/// an end of the range have a weight of 0. `pixels_per_point` turns a weight
/// in points into pixels.
pub fn line_uniforms(bands: &Bands, pixels_per_point: f32) -> [LineUniform; LINE_SLOTS] {
    let mut out = [[[0.0; 4]; 2]; LINE_SLOTS];
    for (index, (slot, stop)) in out.iter_mut().zip(bands.stops()).enumerate() {
        let line = stop.line;
        let color = bands.line_color(index);
        let [r, g, b] = color.unwrap_or(line.color).map(|c| f32::from(c) / 255.0);
        let half = if line.on && color.is_some() {
            0.5 * line.weight * pixels_per_point
        } else {
            0.0
        };
        let at = (bands.limit(index) / 65535.0) as f32;
        *slot = [[r, g, b, half], [at, 0.0, 0.0, 0.0]];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use vale_terrain::StopLine;

    #[test]
    fn each_band_starts_where_the_band_below_ends() {
        let bands = Bands::default();
        let (uniforms, count) = band_uniforms(&bands);
        assert_eq!(count, bands.stops().len() - 1);
        assert_eq!(uniforms[0][0][3], 0.0);
        assert_eq!(uniforms[count - 1][1][3], 1.0);
        for pair in uniforms[..count].windows(2) {
            assert_eq!(pair[0][1][3], pair[1][0][3]);
        }
    }

    #[test]
    fn the_sea_band_ends_at_the_coast() {
        let bands = Bands::default();
        let sea = bands.sea().unwrap();
        let (uniforms, _) = band_uniforms(&bands);
        let coast = (f64::from(bands.level(0.0)) + 0.5) / 65535.0;
        assert_eq!(uniforms[sea - 1][1][3], coast as f32);
        assert_eq!(uniforms[sea][0][3], coast as f32);
        assert_eq!(line_uniforms(&bands, 1.0)[sea][1][0], coast as f32);
    }

    #[test]
    fn a_range_from_0_m_has_a_flat_sea_first() {
        let bands = Bands::with_range(0.0, 3000.0, true).unwrap();
        let (uniforms, count) = band_uniforms(&bands);
        assert_eq!(count, bands.bands().len() + 1);
        let [r, g, b] = FLAT_SEA.map(|c| f32::from(c) / 255.0);
        let top = 0.5 / 65535.0;
        let sea = uniforms[0];
        assert_eq!(sea, [[r, g, b, 0.0], [r, g, b, top], [r, g, b, top / 2.0]]);
        assert_eq!(uniforms[1][0][3], top);
        assert_eq!(uniforms[count - 1][1][3], 1.0);
        for pair in uniforms[..count].windows(2) {
            assert_eq!(pair[0][1][3], pair[1][0][3]);
        }
        let high = Bands::with_range(200.0, 3000.0, true).unwrap();
        let (uniforms, count) = band_uniforms(&high);
        assert_eq!(count, high.bands().len());
        assert_eq!(uniforms[0][0][3], 0.0);
        assert_ne!(uniforms[0][2][..3], [r, g, b]);
    }

    #[test]
    fn a_line_has_the_value_of_its_stop_and_a_weight_in_pixels() {
        let mut bands = Bands::default();
        let sea = bands.sea().unwrap();
        let line = StopLine {
            on: true,
            weight: 1.5,
            color: [255, 0, 0],
            ..StopLine::default()
        };
        bands.set_line(sea, line);
        bands.set_line(0, StopLine { on: false, ..line });
        let lines = line_uniforms(&bands, 2.0);
        let (uniforms, count) = band_uniforms(&bands);
        assert_eq!(
            lines[sea],
            [[1.0, 0.0, 0.0, 1.5], [uniforms[sea][0][3], 0.0, 0.0, 0.0]]
        );
        assert_eq!(lines[0][0][3], 0.0);
        assert_eq!(lines[count][1][0], 1.0);
        assert!(lines[count + 1..].iter().all(|l| l[0][3] == 0.0));
        // The middle of a band is halfway between its limits.
        let mid = (uniforms[sea][0][3] + uniforms[sea][1][3]) / 2.0;
        assert!((uniforms[sea][2][3] - mid).abs() < 1e-4);
        // A darker line has the darker color of its stop.
        let darker = StopLine {
            darker: true,
            darken: 1.0,
            ..line
        };
        bands.set_line(sea, darker);
        assert_eq!(line_uniforms(&bands, 2.0)[sea][0], [0.0, 0.0, 0.0, 1.5]);
    }

    #[test]
    fn the_ends_of_the_range_have_no_line() {
        let bands = Bands::default();
        let last = bands.stops().len() - 1;
        let line = StopLine {
            on: true,
            ..StopLine::default()
        };
        let mut stops = bands.stops().to_vec();
        stops[0].line = line;
        stops[last].line = line;
        let mut copy = bands.clone();
        // The ends refuse a line, and a copy with lines at the ends drops them.
        assert!(!copy.set_line(0, line) && !copy.set_line(last, line));
        let parts = Bands::from_range_parts(bands.min(), bands.max(), true, &stops, bands.colors())
            .unwrap();
        for b in [&copy, &parts] {
            let lines = line_uniforms(b, 2.0);
            assert_eq!(lines[0][0][3], 0.0);
            assert_eq!(lines[last][0][3], 0.0);
        }
    }

    #[test]
    fn each_display_has_its_mode() {
        assert_eq!(mode(RasterDisplay::Grey), 0.0);
        assert_eq!(mode(RasterDisplay::Bands), 1.0);
        assert_eq!(mode(RasterDisplay::Gradient), 2.0);
    }
}
