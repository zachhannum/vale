//! The fit of an imported heightmap: the line from the grey levels of the
//! image to elevations, and from elevations to the levels of a layer.

use std::sync::Arc;

use vale_terrain::{Bands, Elevation};

/// The number of grey levels of an image.
pub const GREYS: usize = 1 << 16;

/// The grey of mid grey.
pub const MID_GREY: u16 = 32768;

/// The fit of the shader: the black, sea, and white greys from 0 to 1, then
/// the values in the range, from 0 to 1, of the black point, of sea level,
/// and of the white point.
pub type FitUniform = [[f32; 4]; 2];

/// The input of a fit, as in a Levels tool: the black point, the sea grey,
/// and the white point of the image, and the elevations of the black point
/// and of the white point. The sea grey is at 0 m.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitInput {
    pub black: u16,
    pub sea: u16,
    pub white: u16,
    pub black_m: f64,
    pub white_m: f64,
}

impl FitInput {
    /// The elevation of a grey: a straight line from the black point to 0 m
    /// at the sea grey, and from there to the white point. A grey below the
    /// black point gets the elevation of the black point, and a grey above
    /// the white point gets the elevation of the white point. A black point
    /// or a white point at the sea grey is at 0 m.
    pub fn elevation(&self, grey: u16) -> f64 {
        let (g, s) = (f64::from(grey), f64::from(self.sea));
        if grey < self.sea {
            match grey <= self.black {
                true if self.black == self.sea => 0.0,
                true => self.black_m,
                false => self.black_m * (s - g) / (s - f64::from(self.black)),
            }
        } else if grey > self.sea {
            match grey >= self.white {
                true if self.white == self.sea => 0.0,
                true => self.white_m,
                false => self.white_m * (g - s) / (f64::from(self.white) - s),
            }
        } else {
            0.0
        }
    }

    /// The input with its greys in order and its elevations in `range`. The
    /// sea grey keeps its place, and a black point above it or a white
    /// point below it moves to it. The black point is at 0 m or lower, and
    /// the white point is at 0 m or higher, unless the range is all above or
    /// all below 0 m. Then the black point or the white point is at the
    /// nearest end of the range.
    pub fn within(self, range: Elevation) -> FitInput {
        let Elevation { min, max } = range;
        let zero = 0.0f64.clamp(min, max);
        FitInput {
            black: self.black.min(self.sea),
            white: self.white.max(self.sea),
            black_m: self.black_m.clamp(min, zero),
            white_m: self.white_m.clamp(zero, max),
            ..self
        }
    }
}

/// The fit of an image into a height layer.
#[derive(Clone, Debug, PartialEq)]
pub struct LevelFit {
    pub input: FitInput,
    /// The elevation range of the layer after the fit.
    pub range: Elevation,
    /// The number of pixels of each grey of the image.
    pub histogram: Arc<[u32]>,
}

impl LevelFit {
    /// The fit of an image with `histogram` into `range`, with the first
    /// guess.
    pub fn new(histogram: Arc<[u32]>, range: Elevation) -> LevelFit {
        LevelFit {
            input: first_guess(&histogram, range),
            range,
            histogram,
        }
    }

    /// The elevation of a grey.
    pub fn elevation(&self, grey: u16) -> f64 {
        self.input.elevation(grey)
    }

    /// The level of a grey in the layer.
    pub fn level(&self, grey: u16) -> u16 {
        self.range.level(self.elevation(grey))
    }

    /// The level of each grey in the layer.
    pub fn table(&self) -> Vec<u16> {
        (0..=u16::MAX).map(|grey| self.level(grey)).collect()
    }

    /// The elevations of the darkest grey and of the brightest grey that
    /// have pixels. `None` for an image with no pixel.
    pub fn extent(&self) -> Option<(f64, f64)> {
        let used = || self.histogram.iter().enumerate().filter(|(_, n)| **n > 0);
        let (dark, _) = used().next()?;
        let (bright, _) = used().next_back()?;
        Some((self.elevation(dark as u16), self.elevation(bright as u16)))
    }

    /// The fit for the globe shader. A point has the value of its stored
    /// level, so 0 m is below the coastline of the bands.
    pub fn uniform(&self) -> FitUniform {
        let value = |m: f64| f32::from(self.range.level(m)) / 65535.0;
        let FitInput {
            black, sea, white, ..
        } = self.input;
        let grey = |g: u16| f32::from(g) / 65535.0;
        [
            [grey(black), grey(sea), grey(white), 0.0],
            [
                value(self.elevation(black)),
                value(0.0),
                value(self.elevation(white)),
                0.0,
            ],
        ]
    }
}

/// The bands of the preview of a fit: the default bands of a height layer,
/// stretched to `range`.
pub fn preview_bands(range: Elevation) -> Bands {
    let bands = Bands::default();
    bands
        .with_range_stretched(range.min, range.max)
        .unwrap_or(bands)
}

/// The input that a fit starts with, inside `range`. An image with a flat
/// ocean has a spike at its darkest grey. That grey becomes the black point
/// and the sea grey, and the brightest grey of the image becomes the white
/// point. Each other image has mid grey at sea level, black at the black
/// point, and white at the white point.
pub fn first_guess(histogram: &[u32], range: Elevation) -> FitInput {
    let plain = FitInput {
        black: 0,
        sea: MID_GREY,
        white: u16::MAX,
        black_m: range.min,
        white_m: range.max,
    };
    let used = || histogram.iter().enumerate().filter(|(_, n)| **n > 0);
    let (Some((dark, _)), Some((bright, _))) = (used().next(), used().next_back()) else {
        return plain.within(range);
    };
    let total: u64 = histogram.iter().map(|&n| u64::from(n)).sum();
    let spike = u64::from(histogram[dark]);
    let near = dark + 1..=dark + ((bright - dark) / 64).max(1);
    let next = near
        .filter_map(|g| histogram.get(g))
        .copied()
        .max()
        .unwrap_or(0);
    if spike * 20 >= total && spike >= 8 * u64::from(next) {
        let input = FitInput {
            black: dark as u16,
            sea: dark as u16,
            white: bright as u16,
            black_m: 0.0,
            white_m: range.max,
        };
        return input.within(range);
    }
    plain.within(range)
}

/// The number of pixels of each grey.
pub fn histogram(levels: &[u16]) -> Arc<[u32]> {
    let mut counts = vec![0u32; GREYS];
    for &level in levels {
        let n = &mut counts[usize::from(level)];
        *n = n.saturating_add(1);
    }
    counts.into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn range() -> Elevation {
        Elevation::new(-6000.0, 6000.0).unwrap()
    }

    fn fit(input: FitInput) -> LevelFit {
        LevelFit {
            input,
            range: range(),
            histogram: histogram(&[]),
        }
    }

    fn input(black: u16, sea: u16, white: u16, black_m: f64, white_m: f64) -> FitInput {
        FitInput {
            black,
            sea,
            white,
            black_m,
            white_m,
        }
    }

    #[test]
    fn a_spike_at_the_darkest_grey_becomes_black_and_sea_level() {
        // A flat ocean at grey 1,000 with land above it, 8-bit levels.
        let mut levels = vec![1000u16; 400];
        levels.extend((0..600).map(|i| 1000 + 257 * (1 + i % 200) as u16));
        let guess = first_guess(&histogram(&levels), range());
        let white = 1000 + 257 * 200;
        assert_eq!(guess, input(1000, 1000, white, 0.0, 6000.0));
        // A range lower than the guess limits the white point.
        let low = Elevation::new(-500.0, 2000.0).unwrap();
        let guess = first_guess(&histogram(&levels), low);
        assert_eq!(guess, input(1000, 1000, white, 0.0, 2000.0));
    }

    #[test]
    fn an_image_with_no_spike_has_mid_grey_at_sea_level() {
        let levels: Vec<u16> = (0..1000).map(|i| (i * 65) as u16).collect();
        let plain = input(0, MID_GREY, u16::MAX, -6000.0, 6000.0);
        assert_eq!(first_guess(&histogram(&levels), range()), plain);
        // A dark grey with a few more pixels than its neighbors is no spike.
        let mut more = levels.clone();
        more.extend([0u16; 3]);
        assert_eq!(first_guess(&histogram(&more), range()), plain);
        assert_eq!(first_guess(&histogram(&[]), range()), plain);
        // The guess stays in the range of the layer.
        let small = Elevation::new(-1000.0, 3000.0).unwrap();
        let guess = first_guess(&histogram(&levels), small);
        assert_eq!(guess, input(0, MID_GREY, u16::MAX, -1000.0, 3000.0));
    }

    #[test]
    fn the_elevation_is_a_line_between_the_black_and_white_points() {
        let f = fit(input(1000, 3000, 41000, -500.0, 4000.0));
        // The greys outside the points are flat.
        assert_eq!(f.elevation(0), -500.0);
        assert_eq!(f.elevation(1000), -500.0);
        assert_eq!(f.elevation(2000), -250.0);
        assert_eq!(f.elevation(3000), 0.0);
        assert_eq!(f.elevation(22000), 2000.0);
        assert_eq!(f.elevation(41000), 4000.0);
        assert_eq!(f.elevation(u16::MAX), 4000.0);
        assert_eq!(f.level(3000), range().level(0.0));
        assert_eq!(f.level(u16::MAX), range().level(4000.0));
        let table = f.table();
        assert_eq!(table.len(), GREYS);
        assert!((0..GREYS).all(|g| table[g] == f.level(g as u16)));
    }

    #[test]
    fn a_point_at_the_sea_grey_is_at_0_m() {
        // With the black point at the sea grey, each darker grey is at 0 m.
        let f = fit(input(5000, 5000, u16::MAX, -500.0, 6000.0));
        assert_eq!(f.elevation(0), 0.0);
        assert_eq!(f.elevation(5000), 0.0);
        assert_eq!(f.level(u16::MAX), u16::MAX);
        // With the white point at the sea grey, each brighter grey is at 0 m.
        let f = fit(input(0, 5000, 5000, -500.0, 6000.0));
        assert_eq!(f.elevation(u16::MAX), 0.0);
        assert_eq!(f.elevation(0), -500.0);
        // All three at one grey make a step.
        let f = fit(input(5000, 5000, 5000, -500.0, 6000.0));
        assert_eq!(f.elevation(4999), 0.0);
        assert_eq!(f.elevation(5001), 0.0);
        let u = f.uniform();
        assert!(u.iter().flatten().all(|v| v.is_finite()));
        assert_eq!(u[1][0], u[1][1]);
    }

    #[test]
    fn the_identity_fit_keeps_each_level() {
        let f = fit(input(0, MID_GREY, u16::MAX, -6000.0, 6000.0));
        let table = f.table();
        assert!(table.iter().enumerate().all(|(g, &l)| usize::from(l) == g));
    }

    #[test]
    fn within_orders_the_greys_and_limits_the_elevations() {
        let wide = input(9000, 5000, 4000, -9000.0, 12000.0);
        assert_eq!(
            wide.within(range()),
            input(5000, 5000, 5000, -6000.0, 6000.0)
        );
        // The black point is not above 0 m, and the white point is not
        // below it.
        let wrong = input(0, 10, 20, 300.0, -300.0);
        assert_eq!(wrong.within(range()), input(0, 10, 20, 0.0, 0.0));
        // A range with no sea puts both points at its nearest ends.
        let land = Elevation::new(500.0, 3000.0).unwrap();
        let typed = input(0, 10, 20, -2000.0, 4000.0);
        assert_eq!(typed.within(land), input(0, 10, 20, 500.0, 3000.0));
        let sea = Elevation::new(-3000.0, -500.0).unwrap();
        assert_eq!(typed.within(sea), input(0, 10, 20, -2000.0, -500.0));
    }

    #[test]
    fn the_extent_is_the_elevation_of_the_darkest_and_the_brightest_pixel() {
        let mut f = fit(input(1000, 3000, 41000, -500.0, 4000.0));
        f.histogram = histogram(&[2000, 22000, 30000, 2000]);
        assert_eq!(f.extent(), Some((-250.0, 4000.0 * 27000.0 / 38000.0)));
        // A grey outside the black and white points is flat.
        f.histogram = histogram(&[0, 500, 60000]);
        assert_eq!(f.extent(), Some((-500.0, 4000.0)));
        // The extent follows the input and the range.
        f.input = input(1000, 3000, 41000, -200.0, 1000.0);
        assert_eq!(f.extent(), Some((-200.0, 1000.0)));
        f.histogram = histogram(&[]);
        assert_eq!(f.extent(), None);
    }

    #[test]
    fn the_preview_bands_are_the_default_bands_in_the_range() {
        let wide = Elevation::new(-6000.0, 6000.0).unwrap();
        let low = Elevation::new(-3000.0, 2000.0).unwrap();
        let stretched = Bands::default().with_range_stretched(-3000.0, 2000.0);
        assert_eq!(Some(preview_bands(low)), stretched);
        let bands = preview_bands(low);
        assert_eq!((bands.min(), bands.max()), (-3000.0, 2000.0));
        assert_eq!(bands.colors(), Bands::default().colors());
        assert_eq!(preview_bands(wide), Bands::default());
    }

    #[test]
    fn the_uniform_gives_the_greys_and_values_of_the_points() {
        let f = fit(input(0, 0, 32768, 0.0, 3000.0));
        let half = 32768.0 / 65535.0;
        let high = 49151.0 / 65535.0;
        assert_eq!(
            f.uniform(),
            [[0.0, 0.0, half, 0.0], [half, half, high, 0.0]]
        );
    }

    #[test]
    fn the_value_of_0_m_is_below_the_coastline() {
        // In this range, the plain value of 0 m in f32 is the coastline.
        let range = Elevation::new(-9500.0, 7825.0).unwrap();
        let f = LevelFit {
            input: input(0, 0, u16::MAX, 0.0, 7825.0),
            range,
            histogram: histogram(&[]),
        };
        let coast = (range.coast() / 65535.0) as f32;
        assert!(f.uniform()[1][1] < coast);
        assert!(f.uniform()[1][0] < coast);
    }
}
