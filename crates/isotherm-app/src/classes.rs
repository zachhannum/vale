//! The layer Climate class: the Köppen-Geiger class of each land texel or
//! cell, its share of the land, and its picture for the globe.

use isotherm_classify::{Class, classify_daily};
use isotherm_fields::{Field, Output};
use isotherm_sim::{Fine, Months};
use vale_terrain::{Rgb, unwarp};

use crate::explore;
use crate::run::Maps;

/// The value of a texel with no class: the sea.
pub const NONE: u8 = 0;

/// The color of the sea, which has no class.
pub const SEA: Rgb = explore::LAND;

/// The classes of a cube map.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassMap {
    pub face_size: usize,
    /// The class of each texel as `Class as u8`, or [`NONE`], in the order
    /// of the cube map.
    pub texels: Vec<u8>,
    /// Each class of the map with its share of the land, from 0 to 1,
    /// largest first.
    pub shares: Vec<(Class, f64)>,
}

/// The monthly temperature and precipitation of each cell, one slice for
/// each month.
pub struct Monthly<'a> {
    pub temperature: [&'a [f32]; 12],
    pub precipitation: [&'a [f32]; 12],
}

impl<'a> Monthly<'a> {
    /// The months of the maps, or `None` before the run fills the twelve
    /// months of the temperature and the precipitation.
    pub fn of(maps: &'a Maps) -> Option<Monthly<'a>> {
        let full = |output| -> Option<&'a Field> {
            let field = maps.field(output)?;
            field.filled.iter().all(|&f| f).then_some(field)
        };
        let (t, p) = (full(Output::Temperature)?, full(Output::Precipitation)?);
        Some(Monthly {
            temperature: std::array::from_fn(|m| &t.months[m][..]),
            precipitation: std::array::from_fn(|m| &p.months[m][..]),
        })
    }

    /// The class of one cell.
    pub fn cell_class(&self, cell: usize) -> Class {
        let t = self.temperature.map(|month| month[cell]);
        let p = self.precipitation.map(|month| month[cell]);
        classify_daily(&t, &p)
    }
}

/// The class of the months of a texel, with the precipitation in mm/day.
pub fn class_of(months: &Months) -> Class {
    classify_daily(&months.temperature, &months.precipitation)
}

/// The value of a texel of `months`.
fn texel(months: Option<&Months>) -> u8 {
    months.map_or(NONE, |m| class_of(m) as u8)
}

impl ClassMap {
    /// The classes at the resolution of the terrain.
    pub fn fine(fine: &Fine, monthly: &Monthly) -> ClassMap {
        let texels = fine.land_months(&monthly.temperature, &monthly.precipitation, texel);
        ClassMap::new(fine.face_size(), texels)
    }

    /// The classes of the cells of a grid of `face_size`, with the land of
    /// each cell.
    pub fn cells(face_size: usize, land: &[bool], monthly: &Monthly) -> ClassMap {
        let texels = (land.iter().enumerate())
            .map(|(cell, &land)| match land {
                true => monthly.cell_class(cell) as u8,
                false => NONE,
            })
            .collect();
        ClassMap::new(face_size, texels)
    }

    fn new(face_size: usize, texels: Vec<u8>) -> ClassMap {
        let shares = shares(face_size, &texels);
        ClassMap {
            face_size,
            texels,
            shares,
        }
    }

    /// The class of a texel, or `None` for the sea.
    pub fn class(&self, index: usize) -> Option<Class> {
        Class::ALL
            .get(usize::from(self.texels[index]).checked_sub(1)?)
            .copied()
    }

    /// The picture of the classes for the globe: an equirectangular image
    /// whose width is four times the face size, within `max_width`.
    pub fn image(&self, max_width: u32) -> ClassImage {
        let width = (4 * self.face_size as u32).clamp(MIN_WIDTH.min(max_width), max_width);
        let height = (width / 2).max(1);
        let mut rgba = Vec::with_capacity((width * height * 4) as usize);
        for y in 0..height {
            let lat = std::f64::consts::FRAC_PI_2
                - (y as f64 + 0.5) / height as f64 * std::f64::consts::PI;
            for x in 0..width {
                let lon =
                    (x as f64 + 0.5) / width as f64 * std::f64::consts::TAU - std::f64::consts::PI;
                let d = [lat.cos() * lon.cos(), lat.cos() * lon.sin(), lat.sin()];
                let color = self
                    .class(explore::cell_of(self.face_size, d))
                    .map_or(SEA, Class::color);
                rgba.extend(color);
                rgba.push(255);
            }
        }
        ClassImage::new(width, height, rgba)
    }
}

/// The smallest width of the picture of the classes, so that the cells
/// of a coarse grid keep their edges.
const MIN_WIDTH: u32 = 1024;

/// The share of the land of each class of `texels`, by the solid angle of
/// each texel, largest first.
pub fn shares(face_size: usize, texels: &[u8]) -> Vec<(Class, f64)> {
    let m = face_size;
    let weights = texel_weights(m);
    let mut sums = [0.0; Class::ALL.len() + 1];
    for (i, &t) in texels.iter().enumerate() {
        let (y, x) = (i / m % m, i % m);
        let r2 = weights[x] + weights[y] - 1.0;
        sums[usize::from(t)] += weights[x] * weights[y] / (r2 * r2.sqrt());
    }
    let land: f64 = sums[1..].iter().sum();
    let mut out: Vec<(Class, f64)> = (Class::ALL.iter().zip(&sums[1..]))
        .filter(|(_, sum)| **sum > 0.0)
        .map(|(&class, &sum)| (class, sum / land))
        .collect();
    out.sort_by(|a, b| b.1.total_cmp(&a.1).then(a.0.cmp(&b.0)));
    out
}

/// The factor `1 + a²` of each column or row of a face of size `m`, with
/// `a` its flat face coordinate. The solid angle of a texel is
/// `(1 + a²)(1 + b²) / (1 + a² + b²)^1.5` times a constant.
fn texel_weights(m: usize) -> Vec<f64> {
    (0..m)
        .map(|k| {
            let a = unwarp((k as f64 + 0.5) / m as f64 * 2.0 - 1.0);
            1.0 + a * a
        })
        .collect()
}

/// An equirectangular picture in RGBA8 with alpha 1, with its mips, each
/// half the size of the one before, down to 1 pixel.
#[derive(Clone, Debug, PartialEq)]
pub struct ClassImage {
    pub width: u32,
    pub height: u32,
    pub mips: Vec<Vec<u8>>,
}

impl ClassImage {
    fn new(width: u32, height: u32, rgba: Vec<u8>) -> ClassImage {
        let mut mips = vec![rgba];
        let (mut w, mut h) = (width, height);
        while w > 1 || h > 1 {
            let (nw, nh) = ((w / 2).max(1), (h / 2).max(1));
            let last = mips.last().expect("the first mip");
            let mut next = Vec::with_capacity((nw * nh * 4) as usize);
            for y in 0..nh {
                for x in 0..nw {
                    for c in 0..4 {
                        let mut sum = 0u32;
                        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
                            let (sx, sy) = ((2 * x + dx).min(w - 1), (2 * y + dy).min(h - 1));
                            sum += u32::from(last[((sy * w + sx) * 4 + c) as usize]);
                        }
                        next.push(((sum + 2) / 4) as u8);
                    }
                }
            }
            mips.push(next);
            (w, h) = (nw, nh);
        }
        ClassImage {
            width,
            height,
            mips,
        }
    }

    /// The size of a mip, in pixels.
    pub fn mip_size(&self, mip: usize) -> (u32, u32) {
        ((self.width >> mip).max(1), (self.height >> mip).max(1))
    }
}

/// A share of the land as the legend shows it, for example "12 %", or
/// "<1 %" for a class that has some land.
pub fn share_text(share: f64) -> String {
    let percent = share * 100.0;
    match percent.round() {
        p if p < 1.0 => "<1 %".to_owned(),
        p => format!("{p:.0} %"),
    }
}

/// The code and the name of a class, for example "Cfb Temperate oceanic".
pub fn class_text(class: Class) -> String {
    format!("{} {}", class.code(), class.name())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_shares_weigh_each_texel_by_its_solid_angle() {
        let m = 16;
        // Each texel of the sphere has the same class: one share of 1.
        let all = vec![Class::Cfb as u8; 6 * m * m];
        assert_eq!(shares(m, &all), vec![(Class::Cfb, 1.0)]);
        // The sea has no share.
        let mut texels = vec![NONE; 6 * m * m];
        // Face 0 is Af, and face 1 is half BWh and half ET by texels.
        texels[..m * m].fill(Class::Af as u8);
        for (i, t) in texels[m * m..2 * m * m].iter_mut().enumerate() {
            *t = if i % m < m / 2 { Class::BWh } else { Class::ET } as u8;
        }
        let out = shares(m, &texels);
        assert_eq!(out.len(), 3);
        assert_eq!(out[0].0, Class::Af);
        assert!((out[0].1 - 0.5).abs() < 1e-9);
        let half = |class| out.iter().find(|(c, _)| *c == class).unwrap().1;
        assert!((half(Class::BWh) - 0.25).abs() < 1e-9);
        assert!((half(Class::ET) - 0.25).abs() < 1e-9);
        // The texels at the middle of a face cover more of the sphere than
        // the texels at its corner, so a class at the middle has more than
        // its count of texels.
        let mut texels = vec![Class::EF as u8; 6 * m * m];
        for y in m / 4..3 * m / 4 {
            for x in m / 4..3 * m / 4 {
                texels[y * m + x] = Class::Aw as u8;
            }
        }
        let out = shares(m, &texels);
        let count = (m / 2 * m / 2) as f64 / (6 * m * m) as f64;
        let aw = out.iter().find(|(c, _)| *c == Class::Aw).unwrap().1;
        assert!(aw > 1.1 * count, "{aw} {count}");
        // The solid angle of the middle quarter of a face is known exactly.
        let exact = quarter_solid_angle();
        assert!(
            (aw - exact / (4.0 * std::f64::consts::PI)).abs() < 2e-3,
            "{aw} {exact}"
        );
    }

    /// The solid angle of the square of the flat face from −t to t, with
    /// t = tan(π/8), by the formula of a rectangle on the gnomonic plane.
    fn quarter_solid_angle() -> f64 {
        let t = (std::f64::consts::PI / 8.0).tan();
        4.0 * (t * t / (1.0 + 2.0 * t * t).sqrt()).atan()
    }

    #[test]
    fn a_share_below_half_a_percent_shows_as_less_than_one() {
        assert_eq!(share_text(0.1258), "13 %");
        assert_eq!(share_text(0.004), "<1 %");
        assert_eq!(share_text(0.006), "1 %");
        assert_eq!(class_text(Class::Cfb), "Cfb Temperate oceanic");
    }

    #[test]
    fn the_picture_has_the_class_colors_and_its_mips() {
        let m = 8;
        let mut texels = vec![NONE; 6 * m * m];
        // Face 0, around +X, is BWh.
        texels[..m * m].fill(Class::BWh as u8);
        let map = ClassMap::new(m, texels);
        let image = map.image(4096);
        assert_eq!((image.width, image.height), (1024, 512));
        assert_eq!(image.mips.len(), 11);
        assert_eq!(image.mips.last().unwrap().len(), 4);
        let pixel = |x: u32, y: u32| {
            let i = ((y * image.width + x) * 4) as usize;
            [image.mips[0][i], image.mips[0][i + 1], image.mips[0][i + 2]]
        };
        // Longitude 0 and latitude 0 are at the middle.
        assert_eq!(pixel(512, 256), Class::BWh.color());
        assert_eq!(pixel(0, 256), SEA);
        let small = map.image(256);
        assert_eq!((small.width, small.height), (256, 128));
    }
}
