//! The small picture of the globe for the start screen. The CPU makes it
//! from the heightmap, in the colors of the globe.

use eframe::egui::{Pos2, Rect, Vec2};
use isotherm_store::Thumbnail;
use isotherm_world::Terrain;
use vale_globe::view::GlobeView;
use vale_terrain::Rgb;
use vale_terrain::math::V3;

/// The color of the land at a direction, or `None` for the color of the
/// terrain.
pub type LandColor<'a> = &'a dyn Fn(V3) -> Option<Rgb>;

/// The width and the height of the picture, in pixels.
pub const SIZE: u32 = 256;

/// The globe of the view at zoom 1, with the step colors of the bands of
/// the terrain, and the land in the colors of `land` where it gives one.
/// The pixels off the globe are transparent.
pub fn render(
    terrain: &Terrain,
    view: &GlobeView,
    size: u32,
    land: Option<LandColor>,
) -> Thumbnail {
    let view = GlobeView { zoom: 1.0, ..*view };
    let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(size as f32));
    let radius = view.radius(rect) as f32;
    let bands = terrain.bands();
    let steps = bands.bands();
    let mut rgba = Vec::with_capacity((size * size * 4) as usize);
    for y in 0..size {
        for x in 0..size {
            let pos = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
            let from_center = (pos - rect.center()).length();
            let Some(dir) = view.unproject(rect, pos) else {
                rgba.extend([0; 4]);
                continue;
            };
            let level = terrain.heights.sample(dir);
            let value = bands.value(level);
            let band = steps.iter().find(|b| value < b.max).or(steps.last());
            let mut color = band.map_or([128; 3], |b| b.color);
            if let Some(land) = land.filter(|_| value >= isotherm_world::COAST)
                && let Some(c) = land(dir)
            {
                color = c;
            }
            let color = color.map(f32::from);
            // The globe is darker at its edge, as a lit ball is.
            let height = (1.0 - (from_center / radius).powi(2)).max(0.0).sqrt();
            let light = 0.6 + 0.4 * height;
            let alpha = (radius - from_center).clamp(0.0, 1.0);
            rgba.extend(color.map(|c| (c * light) as u8));
            rgba.push((alpha * 255.0) as u8);
        }
    }
    Thumbnail {
        width: size,
        height: size,
        rgba,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::document::Document;

    #[test]
    fn the_picture_is_a_disc_and_the_sea_is_bluer_than_the_land() {
        let world = Document::sample().unwrap().world;
        // Africa and the Atlantic at the middle of the globe.
        let view = GlobeView::centered(0.0, 0.0);
        let picture = render(&world.terrain, &view, 64, None);
        assert_eq!(picture.rgba.len(), 64 * 64 * 4);
        let pixel = |x: u32, y: u32| {
            let i = ((y * 64 + x) * 4) as usize;
            [0, 1, 2, 3].map(|c| i32::from(picture.rgba[i + c]))
        };
        assert_eq!(pixel(0, 0)[3], 0);
        assert_eq!(pixel(32, 32)[3], 255);
        assert_eq!(pixel(63, 63)[3], 0);
        let blue = |p: [i32; 4]| p[2] - p[0];
        // A point in the Sahara, and a point in the Gulf of Guinea.
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(64.0));
        let at = |lon: f64, lat: f64| {
            let d = vale_terrain::math::lonlat_to_dir(lon, lat);
            let p = view.project(rect, d).unwrap();
            pixel(p.x as u32, p.y as u32)
        };
        assert!(blue(at(-5.0, 0.0)) > blue(at(15.0, 22.0)) + 20);
    }

    #[test]
    fn the_land_takes_the_color_of_its_class() {
        let world = Document::sample().unwrap().world;
        let view = GlobeView::centered(0.0, 0.0);
        let red = |_| Some([255, 0, 0]);
        let picture = render(&world.terrain, &view, 64, Some(&red));
        let plain = render(&world.terrain, &view, 64, None);
        let rect = Rect::from_min_size(Pos2::ZERO, Vec2::splat(64.0));
        let at = |picture: &Thumbnail, lon: f64, lat: f64| {
            let d = vale_terrain::math::lonlat_to_dir(lon, lat);
            let p = view.project(rect, d).unwrap();
            let i = ((p.y as u32 * 64 + p.x as u32) * 4) as usize;
            [0, 1, 2].map(|c| picture.rgba[i + c])
        };
        // The Sahara is red, and the Gulf of Guinea keeps its color.
        let sahara = at(&picture, 15.0, 22.0);
        assert!(
            sahara[0] > 150 && sahara[1] == 0 && sahara[2] == 0,
            "{sahara:?}"
        );
        assert_eq!(at(&picture, -5.0, 0.0), at(&plain, -5.0, 0.0));
    }
}
