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

/// Loop tool (R3): the sea-level pressure of January and July with the
/// wind as arrows, from 995 hPa (blue) to 1030 hPa (red), a line at each
/// 4 hPa.
pub fn write_pressure(app: &IsothermApp, face_size: usize, path: &Path) -> Result<(), String> {
    let maps = app.maps().ok_or("The run is shorter than one year.")?;
    let get = |o: Output, m: usize| -> Result<Vec<f32>, String> {
        Ok(maps
            .field(o)
            .and_then(|f| f.get(Period::Month(m)))
            .ok_or("no field")?
            .to_vec())
    };
    let grid = Grid::new(face_size);
    let height = WIDTH / 2;
    let mut image = image::RgbImage::new(WIDTH, 2 * height + GAP);
    for (panel, month) in [0usize, 6].into_iter().enumerate() {
        let p = get(Output::Pressure, month)?;
        let ue = get(Output::WindEast, month)?;
        let vn = get(Output::WindNorth, month)?;
        let top = panel as u32 * (height + GAP);
        let cell = |lat: f64, lon: f64| {
            let (la, lo) = (lat.to_radians(), lon.to_radians());
            grid.cell_of([la.cos() * lo.cos(), la.cos() * lo.sin(), la.sin()])
        };
        let mean = p.iter().map(|&v| f64::from(v)).sum::<f64>() / p.len() as f64;
        let unit = if mean > 5000.0 { 100.0 } else { 1.0 };
        eprintln!("pressure map month {month}: mean {mean}");
        let hpa = |i: usize| f64::from(p[i]) / unit;
        for y in 0..height {
            let lat = 90.0 - (f64::from(y) + 0.5) * 180.0 / f64::from(height);
            for x in 0..WIDTH {
                let lon = -180.0 + (f64::from(x) + 0.5) * 360.0 / f64::from(WIDTH);
                let v = hpa(cell(lat, lon));
                let t = ((v - 1012.5) / 17.5).clamp(-1.0, 1.0);
                let c = if t < 0.0 {
                    let s = -t;
                    [
                        (255.0 * (1.0 - s)) as u8,
                        (255.0 * (1.0 - 0.7 * s)) as u8,
                        255,
                    ]
                } else {
                    [
                        255,
                        (255.0 * (1.0 - 0.7 * t)) as u8,
                        (255.0 * (1.0 - t)) as u8,
                    ]
                };
                let lon2 = lon + 360.0 / f64::from(WIDTH);
                let lat2 = lat - 180.0 / f64::from(height);
                let band = |v: f64| (v / 4.0).floor();
                let line = band(v) != band(hpa(cell(lat, lon2.min(180.0))))
                    || band(v) != band(hpa(cell(lat2.max(-90.0), lon)));
                let c = if line { [60, 60, 60] } else { c };
                image.put_pixel(x, top + y, image::Rgb(c));
            }
        }
        // An arrow each 7.5° from the center of the cell, 1 px per 0.3 m/s.
        let mut lat = -82.5;
        while lat < 90.0 {
            let mut lon = -176.25;
            while lon < 180.0 {
                let i = cell(lat, lon);
                let (u, v) = (f64::from(ue[i]), f64::from(vn[i]));
                let x0 = (lon + 180.0) / 360.0 * f64::from(WIDTH);
                let y0 = (90.0 - lat) / 180.0 * f64::from(height);
                let steps = 40;
                for k in 0..=steps {
                    let s = k as f64 / steps as f64 / 0.3;
                    let (x, y) = (x0 + s * u, y0 - s * v);
                    if x >= 0.0 && y >= 0.0 && (x as u32) < WIDTH && (y as u32) < height {
                        let c = if k > steps * 3 / 4 {
                            [0, 0, 0]
                        } else {
                            [40, 40, 40]
                        };
                        image.put_pixel(x as u32, top + y as u32, image::Rgb(c));
                    }
                }
                image.put_pixel(
                    (x0 as u32).min(WIDTH - 1),
                    top + (y0 as u32).min(height - 1),
                    image::Rgb([0, 120, 0]),
                );
                lon += 7.5;
            }
            lat += 7.5;
        }
    }
    image.save(path).map_err(|e| e.to_string())
}

/// Loop tool (R3): a region box, south, north, west, east in degrees, and
/// whether it takes land (`L`), sea (`S`), or all cells (`A`).
type Region = (&'static str, f64, f64, f64, f64, char);

const EARTH_REGIONS: [Region; 16] = [
    ("eastern US", 30.0, 45.0, -95.0, -75.0, 'L'),
    ("Europe", 45.0, 60.0, -5.0, 30.0, 'L'),
    ("eastern China", 22.0, 40.0, 105.0, 122.0, 'L'),
    ("India", 8.0, 28.0, 70.0, 88.0, 'L'),
    ("Sahel", 10.0, 18.0, -15.0, 30.0, 'L'),
    ("Sahara", 18.0, 30.0, -15.0, 30.0, 'L'),
    ("Amazon", -10.0, 5.0, -75.0, -50.0, 'L'),
    ("NE Brazil", -15.0, -3.0, -45.0, -35.0, 'L'),
    ("W Argentina", -40.0, -25.0, -70.0, -63.0, 'L'),
    ("Australia int.", -30.0, -20.0, 120.0, 145.0, 'L'),
    ("S Ocean 40-60S", -60.0, -40.0, -180.0, 180.0, 'S'),
    ("N Atlantic st.", 40.0, 60.0, -60.0, -10.0, 'S'),
    ("N Pacific st.", 35.0, 55.0, 150.0, -130.0, 'S'),
    ("off California", 20.0, 35.0, -135.0, -115.0, 'S'),
    ("off Peru", -25.0, -5.0, -95.0, -75.0, 'S'),
    ("off Namibia", -30.0, -10.0, -5.0, 12.0, 'S'),
];

const NAOS_REGIONS: [Region; 5] = [
    ("S cont. interior", -40.0, -22.0, -30.0, 30.0, 'L'),
    ("S cont. W coast", -35.0, -20.0, -75.0, -50.0, 'L'),
    ("S cont. E coast", -35.0, -20.0, 45.0, 70.0, 'L'),
    ("NE interior", 36.0, 60.0, 38.0, 78.0, 'L'),
    ("W rainforest", -10.0, 10.0, -100.0, -75.0, 'L'),
];

fn in_region(r: &Region, lat: f64, lon: f64, land: bool) -> bool {
    let (_, s, n, w, e, m) = *r;
    let lon_in = if w <= e {
        (w..=e).contains(&lon)
    } else {
        lon >= w || lon <= e
    };
    (s..=n).contains(&lat) && lon_in && (m == 'A' || (m == 'L') == land)
}

/// The latitude span, in degrees, where the zonal mean of `rain` is above
/// 4 mm/day within 30° of the equator.
fn itcz_width(grid: &Grid, rain: &[f32]) -> f64 {
    let mut sums = [[0.0f64; 2]; 60];
    for i in 0..grid.len() {
        let lat = grid.lat_lon(i).0.to_degrees();
        if lat.abs() >= 30.0 || !rain[i].is_finite() {
            continue;
        }
        let k = (lat + 30.0) as usize;
        sums[k][0] += grid.area(i);
        sums[k][1] += grid.area(i) * f64::from(rain[i]);
    }
    sums.iter()
        .filter(|s| s[0] > 0.0 && s[1] / s[0] > 4.0)
        .count() as f64
}

/// Loop tool (R3): the table of the rain of fixed regions, model against
/// the observations on the Earth, for the year, June to August, and
/// December to February.
pub fn regions(app: &IsothermApp, earth: bool) -> Result<String, String> {
    let maps = app.maps().ok_or("The run is shorter than one year.")?;
    let field = maps.field(Output::Precipitation).ok_or("no rain")?;
    let face = field.face_size;
    let grid = Grid::new(face);
    let land = isotherm_sim::land_cells(&app.doc.world, &grid);
    let season = |months: [&[f32]; 12], list: &[usize]| -> Vec<f32> {
        (0..grid.len())
            .map(|i| list.iter().map(|&m| months[m][i]).sum::<f32>() / list.len() as f32)
            .collect()
    };
    let model_months: [&[f32]; 12] = std::array::from_fn(|m| field.months[m].as_slice());
    let model = [
        field.year.clone(),
        season(model_months, &[5, 6, 7]),
        season(model_months, &[11, 0, 1]),
    ];
    let reference = earth.then(|| Reference::earth(face)).transpose()?;
    let observed = match &reference {
        Some(r) => {
            let f = r.field("precipitation").ok_or("no observed rain")?;
            let months = f.months().ok_or("no observed months")?;
            Some([
                f.year(),
                season(months, &[5, 6, 7]),
                season(months, &[11, 0, 1]),
            ])
        }
        None => None,
    };
    let list: &[Region] = if earth { &EARTH_REGIONS } else { &NAOS_REGIONS };
    let mut out =
        String::from("region            year       JJA        DJF   (model/obs mm/day)\n");
    for r in list {
        let mut sums = [[0.0f64; 2]; 6];
        for i in 0..grid.len() {
            let (lat, lon) = grid.lat_lon(i);
            if !in_region(r, lat.to_degrees(), lon.to_degrees(), land[i]) {
                continue;
            }
            let a = grid.area(i);
            for k in 0..3 {
                let v = f64::from(model[k][i]);
                if v.is_finite() {
                    sums[k][0] += a;
                    sums[k][1] += a * v;
                }
                if let Some(o) = &observed {
                    let v = f64::from(o[k][i]);
                    if v.is_finite() {
                        sums[3 + k][0] += a;
                        sums[3 + k][1] += a * v;
                    }
                }
            }
        }
        let m = |k: usize| sums[k][1] / sums[k][0].max(1e-30);
        out += &format!("{:<16}", r.0);
        for k in 0..3 {
            if observed.is_some() {
                out += &format!(" {:4.1}/{:<4.1}", m(k), m(3 + k));
            } else {
                out += &format!(" {:4.2}     ", m(k));
            }
        }
        out += &format!(" cells {}\n", (sums[0][0] / grid.area(0)).round());
    }
    out += &format!(
        "ITCZ width (zonal mean >4 mm/day): model {:.0}°",
        itcz_width(&grid, &model[0])
    );
    if let Some(o) = &observed {
        out += &format!(", observed {:.0}°", itcz_width(&grid, &o[0]));
    }
    Ok(out)
}
