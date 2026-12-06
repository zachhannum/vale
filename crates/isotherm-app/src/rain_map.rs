//! The picture of the yearly rain of a run of the Earth beside the observed
//! rain: two equirectangular maps on one color scale, from 0 to 8 mm/day.

use std::path::Path;

use isotherm_fields::{Output, Period};
use isotherm_sim::Grid;
use isotherm_sim::observations::Reference;

use crate::app::IsothermApp;

/// The top of the color scale, in mm/day.
const TOP_MM: f32 = 8.0;
/// The width of a map, in pixels.
const WIDTH: u32 = 720;
const GAP: u32 = 8;
const BAR: u32 = 16;

/// The colors of the scale at each whole mm/day from 0 to [`TOP_MM`].
const STOPS: [[u8; 3]; 9] = [
    [255, 252, 235],
    [235, 205, 110],
    [170, 200, 90],
    [90, 175, 120],
    [40, 150, 160],
    [35, 110, 180],
    [40, 70, 160],
    [50, 35, 130],
    [55, 10, 80],
];

fn color(mm: f32) -> [u8; 3] {
    if !mm.is_finite() {
        return [128, 128, 128];
    }
    let x = (mm / TOP_MM).clamp(0.0, 1.0) * (STOPS.len() - 1) as f32;
    let k = (x.floor() as usize).min(STOPS.len() - 2);
    let t = x - k as f32;
    std::array::from_fn(|c| {
        let (a, b) = (f32::from(STOPS[k][c]), f32::from(STOPS[k + 1][c]));
        (a + (b - a) * t).round() as u8
    })
}

/// The yearly rain of the model and of the observations at each cell, in
/// mm/day.
fn fields(app: &IsothermApp, face_size: usize) -> Result<(Vec<f32>, Vec<f32>), String> {
    let maps = app.maps().ok_or("The run is shorter than one year.")?;
    let model = maps
        .field(Output::Precipitation)
        .and_then(|f| f.get(Period::Year))
        .ok_or("The run has no yearly rain.")?
        .to_vec();
    let reference = Reference::earth(face_size)?;
    let observed = reference
        .field("precipitation")
        .ok_or("The reference has no rain.")?
        .year();
    Ok((model, observed))
}

/// The ratio of the spread of the yearly rain along each latitude to its
/// mean, over 15° to 35° in each hemisphere: the east-west contrast of the
/// subtropical rain. Cells with no observation do not count.
fn zonal_contrast(grid: &Grid, rain: &[f32], observed: &[f32]) -> f64 {
    let bands = 8;
    let mut sums = vec![[0.0f64; 3]; 2 * bands];
    for i in 0..grid.len() {
        let lat = grid.lat_lon(i).0.to_degrees();
        if !(15.0..35.0).contains(&lat.abs()) || !observed[i].is_finite() {
            continue;
        }
        let k =
            ((lat.abs() - 15.0) / 20.0 * bands as f64) as usize + bands * usize::from(lat < 0.0);
        let (a, r) = (grid.area(i), f64::from(rain[i]));
        sums[k][0] += a;
        sums[k][1] += a * r;
        sums[k][2] += a * r * r;
    }
    let ratios: Vec<f64> = sums
        .iter()
        .filter(|s| s[0] > 0.0 && s[1] > 0.0)
        .map(|s| {
            let mean = s[1] / s[0];
            (s[2] / s[0] - mean * mean).max(0.0).sqrt() / mean
        })
        .collect();
    ratios.iter().sum::<f64>() / ratios.len() as f64
}

/// Writes the picture to `path` and gives a line of numbers: the global
/// mean rain of the model and of the observed cells, and the east-west
/// contrast of each.
pub fn write(app: &IsothermApp, face_size: usize, path: &Path) -> Result<String, String> {
    let (model, observed) = fields(app, face_size)?;
    let grid = Grid::new(face_size);
    let height = WIDTH / 2;
    let total = 2 * height + 2 * GAP + BAR;
    let mut image = image::RgbImage::new(WIDTH, total);
    for y in 0..height {
        let lat = 90.0 - (f64::from(y) + 0.5) * 180.0 / f64::from(height);
        for x in 0..WIDTH {
            let lon = -180.0 + (f64::from(x) + 0.5) * 360.0 / f64::from(WIDTH);
            let (la, lo) = (lat.to_radians(), lon.to_radians());
            let d = [la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()];
            let i = grid.cell_of(d);
            image.put_pixel(x, y, image::Rgb(color(model[i])));
            image.put_pixel(x, y + height + GAP, image::Rgb(color(observed[i])));
        }
    }
    for x in 0..WIDTH {
        let mm = (x as f32 + 0.5) / WIDTH as f32 * TOP_MM;
        // A dark tick at each whole mm/day.
        let tick = (mm.fract() < TOP_MM / WIDTH as f32) && x > 0;
        for y in 0..BAR {
            let c = if tick && y < BAR / 2 {
                [0, 0, 0]
            } else {
                color(mm)
            };
            image.put_pixel(x, 2 * height + 2 * GAP + y, image::Rgb(c));
        }
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| e.to_string())?;
    }
    image.save(path).map_err(|e| e.to_string())?;
    let mean = |v: &[f32]| {
        let (mut s, mut a) = (0.0, 0.0);
        for i in 0..grid.len() {
            if observed[i].is_finite() {
                s += grid.area(i) * f64::from(v[i]);
                a += grid.area(i);
            }
        }
        s / a
    };
    Ok(format!(
        "rain map {}: mean of the observed cells {:.2} mm/day (observed {:.2}), east-west contrast at 15-35° {:.2} (observed {:.2})",
        path.display(),
        mean(&model),
        mean(&observed),
        zonal_contrast(&grid, &model, &observed),
        zonal_contrast(&grid, &observed, &observed),
    ))
}
