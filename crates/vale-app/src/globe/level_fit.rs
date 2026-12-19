//! The fit of an imported heightmap: the line from the grey levels of the
//! image to elevations, and from elevations to the levels of a layer.

use std::sync::Arc;

use vale_terrain::Elevation;

/// The number of grey levels of an image.
pub const GREYS: usize = 1 << 16;

/// The grey of mid grey.
pub const MID_GREY: u16 = 32768;

/// The elevation of black and of white in the first guess for an image with
/// no flat ocean.
pub const GUESS_DEPTH_M: f64 = -6000.0;
pub const GUESS_HEIGHT_M: f64 = 6000.0;

/// The elevations of an image: the grey of sea level, and the elevations
/// of black (grey 0) and of white (grey 65,535).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FitInput {
    pub sea: u16,
    pub black_m: f64,
    pub white_m: f64,
}

impl FitInput {
    /// The elevation of a grey: a straight line from black to 0 m at the
    /// sea grey, and from there to white.
    pub fn elevation(&self, grey: u16) -> f64 {
        let (g, s) = (f64::from(grey), f64::from(self.sea));
        if grey < self.sea {
            self.black_m * (1.0 - g / s)
        } else if grey > self.sea {
            self.white_m * (g - s) / (65535.0 - s)
        } else {
            0.0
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
    /// The elevation of a grey, before the range clips it.
    pub fn elevation(&self, grey: u16) -> f64 {
        self.input.elevation(grey)
    }

    /// The level of a grey in the layer. An elevation out of the range gets
    /// the nearest end.
    pub fn level(&self, grey: u16) -> u16 {
        self.range.level(self.elevation(grey))
    }

    /// The level of each grey in the layer.
    pub fn table(&self) -> Vec<u16> {
        (0..=u16::MAX).map(|grey| self.level(grey)).collect()
    }

    /// Where the range clips: the darkest greys up to `.0` are below the
    /// range, and the brightest greys from `.1` are above it. `None`: no
    /// such grey.
    pub fn clip(&self) -> (Option<u16>, Option<u16>) {
        let below = |g: &u16| self.elevation(*g) < self.range.min;
        let above = |g: &u16| self.elevation(*g) > self.range.max;
        let low = (0..=u16::MAX).take_while(below).last();
        let high = (0..=u16::MAX).rev().take_while(above).last();
        (low, high)
    }

    /// The fit for the globe shader: the sea grey from 0 to 1, then the
    /// values in the range, from 0 to 1, of black, of sea level, and of
    /// white. The values of black and white can be outside 0 to 1.
    pub fn uniform(&self) -> [f32; 4] {
        let Elevation { min, max } = self.range;
        let value = |m: f64| ((m - min) / (max - min)) as f32;
        [
            f32::from(self.input.sea) / 65535.0,
            value(self.elevation(0)),
            value(0.0),
            value(self.elevation(u16::MAX)),
        ]
    }
}

/// The input that a fit starts with. An image with a flat ocean has a spike
/// at its darkest grey, and that grey becomes sea level. Each other image
/// has mid grey at sea level.
pub fn first_guess(histogram: &[u32]) -> FitInput {
    let plain = FitInput {
        sea: MID_GREY,
        black_m: GUESS_DEPTH_M,
        white_m: GUESS_HEIGHT_M,
    };
    let used = || histogram.iter().enumerate().filter(|(_, n)| **n > 0);
    let (Some((dark, _)), Some((bright, _))) = (used().next(), used().next_back()) else {
        return plain;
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
        return FitInput {
            sea: dark as u16,
            black_m: 0.0,
            white_m: GUESS_HEIGHT_M,
        };
    }
    plain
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

    #[test]
    fn a_spike_at_the_darkest_grey_becomes_sea_level() {
        // A flat ocean at grey 1,000 with land above it, 8-bit levels.
        let mut levels = vec![1000u16; 400];
        levels.extend((0..600).map(|i| 1000 + 257 * (1 + i % 200) as u16));
        let guess = first_guess(&histogram(&levels));
        assert_eq!(guess.sea, 1000);
        assert_eq!((guess.black_m, guess.white_m), (0.0, GUESS_HEIGHT_M));
    }

    #[test]
    fn an_image_with_no_spike_has_mid_grey_at_sea_level() {
        let levels: Vec<u16> = (0..1000).map(|i| (i * 65) as u16).collect();
        let guess = first_guess(&histogram(&levels));
        assert_eq!(guess.sea, MID_GREY);
        assert_eq!((guess.black_m, guess.white_m), (-6000.0, 6000.0));
        // A dark grey with a few more pixels than its neighbors is no spike.
        let mut levels = levels;
        levels.extend([0u16; 3]);
        assert_eq!(first_guess(&histogram(&levels)).sea, MID_GREY);
        assert_eq!(first_guess(&histogram(&[])).sea, MID_GREY);
    }

    #[test]
    fn the_elevation_is_a_line_on_each_side_of_sea_level() {
        let f = fit(FitInput {
            sea: 1000,
            black_m: -500.0,
            white_m: 4000.0,
        });
        assert_eq!(f.elevation(0), -500.0);
        assert_eq!(f.elevation(500), -250.0);
        assert_eq!(f.elevation(1000), 0.0);
        assert_eq!(f.elevation(65535), 4000.0);
        let mid = 1000 + (65535 - 1000) / 2;
        assert!((f.elevation(mid) - 2000.0).abs() < 0.1);
        assert_eq!(f.level(1000), range().level(0.0));
        assert_eq!(f.level(65535), range().level(4000.0));
        let table = f.table();
        assert_eq!(table.len(), GREYS);
        assert!((0..GREYS).all(|g| table[g] == f.level(g as u16)));
        // With sea at black, black is at 0 m.
        let f = fit(FitInput {
            sea: 0,
            black_m: -500.0,
            white_m: 6000.0,
        });
        assert_eq!(f.elevation(0), 0.0);
        assert_eq!(f.level(65535), 65535);
    }

    #[test]
    fn the_identity_fit_keeps_each_level() {
        let f = fit(FitInput {
            sea: MID_GREY,
            black_m: -6000.0,
            white_m: 6000.0,
        });
        let table = f.table();
        assert!(table.iter().enumerate().all(|(g, &l)| usize::from(l) == g));
    }

    #[test]
    fn an_elevation_out_of_the_range_clips() {
        let f = fit(FitInput {
            sea: 30000,
            black_m: -9000.0,
            white_m: 12000.0,
        });
        let (low, high) = f.clip();
        let (low, high) = (low.unwrap(), high.unwrap());
        assert!(f.elevation(low) < -6000.0 && f.elevation(low + 1) >= -6000.0);
        assert!(f.elevation(high) > 6000.0 && f.elevation(high - 1) <= 6000.0);
        assert_eq!(f.level(0), 0);
        assert_eq!(f.level(low), 0);
        assert_eq!(f.level(65535), 65535);
        let u = f.uniform();
        assert!(u[1] < 0.0 && u[3] > 1.0, "{u:?}");
        // Inside the range, nothing clips.
        let f = fit(first_guess(&histogram(&[])));
        assert_eq!(f.clip(), (None, None));
    }

    #[test]
    fn the_uniform_gives_the_values_of_black_sea_and_white() {
        let f = fit(FitInput {
            sea: 0,
            black_m: 0.0,
            white_m: 3000.0,
        });
        assert_eq!(f.uniform(), [0.0, 0.5, 0.5, 0.75]);
    }
}
