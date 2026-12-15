//! Lays the Desert mode at the scale of the app and saves it next to a real
//! sand sea from GEBCO at the same cell size, for a comparison by eye.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example desert_look -- [PATTERN...]
//! ```
//!
//! PATTERN is `linear`, `transverse`, or `star`, and all three if none is
//! given. The picture is `target/desert-look/PATTERN.png`. The top row
//! shows 445 km at cells of 1.39 km, and the bottom row shows 148 km at
//! cells of 463 m. The columns are the real sand sea, the ground before,
//! and one column for each seed. Each panel has a label, a scale bar, and a
//! color bar with its range of elevation. The scale is a world
//! radius of 6,371 km and a face of 8,192 texels, which are 1.22 km. The
//! settings are the defaults of the app. The variables `HEIGHT`, `SPACING`,
//! `WIND`, `BURY`, `FEATHER`, and `SEEDS` (a count, 2 by default) change
//! them. The GEBCO
//! regions go to `target/gebco/desert`, and `curl` fetches each region that
//! is not there yet.

use std::path::{Path, PathBuf};
use std::process::Command;

use ab_glyph::{Font, FontRef, PxScale, ScaleFont, point};
use image::{Rgb, RgbImage};
use vale_terrain::math::{V3, lonlat_to_dir};
use vale_terrain::{
    DESERT_BURY, DESERT_FEATHER_KM, DESERT_HEIGHT_M, DESERT_SPACING_KM, DESERT_WIND_DEG, Desert,
    DesertArea, DunePattern, Elevation, Heightmap, Limits, face_of, warp,
};

const KM: f64 = 6371.0;
const FACE: usize = 8192;
/// The side of each picture, in cells.
const SIZE: usize = 320;
/// The cells of the two columns, in meters, and the GEBCO stride of each.
const VIEWS: [(f64, usize); 2] = [(1390.0, 3), (463.0, 1)];
/// The center of the area, as a longitude and a latitude.
const CENTER: (f64, f64) = (10.0, 20.0);
/// The radius of the painted area, in kilometers.
const RADIUS_KM: f64 = 170.0;
/// The near view is this far east of the center, in kilometers, so it
/// shows the edge of the area.
const NEAR_EAST_KM: f64 = 100.0;
const EXAGGERATION: f64 = 4.0;

/// A real sand sea: the name, and the center as a longitude and a latitude.
struct Region(&'static str, f64, f64);

fn var(key: &str, default: f64) -> f64 {
    std::env::var(key).map_or(default, |v| v.parse().unwrap())
}

/// The place at `(x, y)` km east and north of a center.
fn dir(center: (f64, f64), x: f64, y: f64) -> V3 {
    let deg = |km: f64| (km / KM).to_degrees();
    lonlat_to_dir(
        center.0 + deg(x) / center.1.to_radians().cos(),
        center.1 + deg(y),
    )
}

/// A smooth value noise in -1..1, with features of `size` km.
fn noise(x: f64, y: f64, size: f64, seed: u32) -> f64 {
    let hash = |i: i64, j: i64| {
        let mut h = (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (j as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
            ^ u64::from(seed).wrapping_mul(0x1656_67b1_9e37_79f9);
        h ^= h >> 29;
        h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h ^= h >> 32;
        (h & 0xffff) as f64 / 32767.5 - 1.0
    };
    let (u, v) = (x / size, y / size);
    let (i, j) = (u.floor() as i64, v.floor() as i64);
    let s = |t: f64| t * t * (3.0 - 2.0 * t);
    let (a, b) = (s(u - u.floor()), s(v - v.floor()));
    let top = hash(i, j) + (hash(i + 1, j) - hash(i, j)) * a;
    let bottom = hash(i, j + 1) + (hash(i + 1, j + 1) - hash(i, j + 1)) * a;
    top + (bottom - top) * b
}

fn fractal(x: f64, y: f64, size: f64, seed: u32) -> f64 {
    (0..6)
        .map(|k| 0.5f64.powi(k) * noise(x, y, size * 0.5f64.powi(k), seed + k as u32))
        .sum::<f64>()
        / 1.95
}

/// The ground before, in meters: a plain with low swells, a few rocky
/// hills, and shallow basins.
fn ground_m(x: f64, y: f64) -> f64 {
    let plain = 450.0 + 120.0 * fractal(x, y, 200.0, 3);
    let hills = 400.0 * (fractal(x, y, 50.0, 11) - 0.45).max(0.0) / 0.55;
    let basins = 80.0 * (fractal(x, y, 120.0, 23) - 0.3).max(0.0);
    plain + hills - basins
}

fn before() -> Heightmap {
    let mut map = Heightmap::new(FACE, 0);
    let e = map.elevation();
    let reach = 400.0;
    let mut rects = Vec::new();
    for j in 0..=200 {
        for i in 0..=200 {
            let x = -reach + 2.0 * reach * i as f64 / 200.0;
            let y = -reach + 2.0 * reach * j as f64 / 200.0;
            rects.push(map.texel_of(dir(CENTER, x, y)));
        }
    }
    let face = rects[0].0;
    assert!(rects.iter().all(|r| r.0 == face));
    let x0 = rects.iter().map(|r| r.1).min().unwrap();
    let x1 = rects.iter().map(|r| r.1).max().unwrap();
    let y0 = rects.iter().map(|r| r.2).min().unwrap();
    let y1 = rects.iter().map(|r| r.2).max().unwrap();
    let plane = Plane::new();
    for ty in y0..=y1 {
        for tx in x0..=x1 {
            let (x, y) = plane.km(map.texel_dir(face, tx, ty));
            map.set(face, tx, ty, e.level(ground_m(x, y)));
        }
    }
    map
}

/// East and north of the center, in kilometers, on a plane tangent to the
/// center.
struct Plane {
    center: V3,
    east: V3,
    north: V3,
}

impl Plane {
    fn new() -> Plane {
        let center = dir(CENTER, 0.0, 0.0);
        let east = {
            let e = [-center[1], center[0], 0.0];
            let l = (e[0] * e[0] + e[1] * e[1]).sqrt();
            [e[0] / l, e[1] / l, 0.0]
        };
        let north = [
            center[1] * east[2] - center[2] * east[1],
            center[2] * east[0] - center[0] * east[2],
            center[0] * east[1] - center[1] * east[0],
        ];
        Plane {
            center,
            east,
            north,
        }
    }

    fn km(&self, p: V3) -> (f64, f64) {
        let d = |a: V3, b: V3| a[0] * b[0] + a[1] * b[1] + a[2] * b[2];
        let c = d(p, self.center);
        (d(p, self.east) / c * KM, d(p, self.north) / c * KM)
    }
}

/// The height of a place in meters, by bilinear interpolation of the
/// texels.
fn at(map: &Heightmap, e: &Elevation, p: V3) -> f64 {
    let (face, a, b) = face_of(p);
    let n = map.face_size() as f64;
    let fx = (warp(a) + 1.0) / 2.0 * n - 0.5;
    let fy = (warp(b) + 1.0) / 2.0 * n - 0.5;
    let (ix, iy) = (fx.floor(), fy.floor());
    let (sx, sy) = (fx - ix, fy - iy);
    let m = |dx: i64, dy: i64| e.meters(map.get(face, ix as i64 + dx, iy as i64 + dy));
    let top = m(0, 0) + (m(1, 0) - m(0, 0)) * sx;
    let bottom = m(0, 1) + (m(1, 1) - m(0, 1)) * sx;
    top + (bottom - top) * sy
}

/// The heights of a view of the map, with row 0 at the south.
fn view(map: &Heightmap, (cell_m, _): (f64, usize), east_km: f64) -> Vec<f32> {
    let e = map.elevation();
    let half = SIZE as f64 * cell_m / 2000.0;
    let mut out = Vec::with_capacity(SIZE * SIZE);
    for j in 0..SIZE {
        for i in 0..SIZE {
            let x = east_km - half + (i as f64 + 0.5) * cell_m / 1000.0;
            let y = -half + (j as f64 + 0.5) * cell_m / 1000.0;
            out.push(at(map, &e, dir(CENTER, x, y)) as f32);
        }
    }
    out
}

/// The colors of the elevation ramp, from the lowest to the highest ground
/// of a panel.
const RAMP: [[f64; 3]; 6] = [
    [40.0, 92.0, 80.0],
    [118.0, 152.0, 84.0],
    [222.0, 204.0, 128.0],
    [208.0, 146.0, 74.0],
    [142.0, 86.0, 56.0],
    [246.0, 242.0, 236.0],
];

fn ramp(t: f64) -> [f64; 3] {
    let t = t.clamp(0.0, 1.0) * (RAMP.len() - 1) as f64;
    let i = (t.floor() as usize).min(RAMP.len() - 2);
    let f = t - i as f64;
    [0, 1, 2].map(|c| RAMP[i][c] + (RAMP[i + 1][c] - RAMP[i][c]) * f)
}

/// The space around the panels, in pixels.
const MARGIN: u32 = 20;
const TITLE_H: u32 = 64;
const ROW_HEAD_H: u32 = 30;
const LABEL_H: u32 = 24;
const BAR_H: u32 = 40;
const GAP: u32 = 16;
const INK: [u8; 3] = [28, 30, 34];
const MUTED: [u8; 3] = [96, 100, 108];

/// Draws `s` with its top left at `(x, y)` and returns its width.
fn text(
    img: &mut RgbImage,
    font: &FontRef,
    px: f32,
    x: i32,
    y: i32,
    s: &str,
    color: [u8; 3],
) -> f32 {
    let scale = PxScale::from(px);
    let scaled = font.as_scaled(scale);
    let base = y as f32 + scaled.ascent();
    let mut cx = x as f32;
    let mut prev = None;
    for ch in s.chars() {
        let id = font.glyph_id(ch);
        if let Some(p) = prev {
            cx += scaled.kern(p, id);
        }
        let glyph = id.with_scale_and_position(scale, point(cx, base));
        cx += scaled.h_advance(id);
        prev = Some(id);
        let Some(outline) = font.outline_glyph(glyph) else {
            continue;
        };
        let bounds = outline.px_bounds();
        outline.draw(|gx, gy, cover| {
            let (px, py) = (
                bounds.min.x as i32 + gx as i32,
                bounds.min.y as i32 + gy as i32,
            );
            if px < 0 || py < 0 || px >= img.width() as i32 || py >= img.height() as i32 {
                return;
            }
            let old = img.get_pixel(px as u32, py as u32).0;
            let mix = |o: u8, c: u8| (f32::from(o) + (f32::from(c) - f32::from(o)) * cover) as u8;
            img.put_pixel(
                px as u32,
                py as u32,
                Rgb([0, 1, 2].map(|k| mix(old[k], color[k]))),
            );
        });
    }
    cx - x as f32
}

fn text_width(font: &FontRef, px: f32, s: &str) -> f32 {
    let scaled = font.as_scaled(PxScale::from(px));
    s.chars()
        .map(|ch| scaled.h_advance(font.glyph_id(ch)))
        .sum()
}

fn rect(img: &mut RgbImage, x: u32, y: u32, w: u32, h: u32, color: [u8; 3]) {
    for py in y..y + h {
        for px in x..x + w {
            img.put_pixel(px, py, Rgb(color));
        }
    }
}

/// Draws one panel at `(ox, oy)`: its label, the heights with the elevation
/// ramp over the range of the land of the panel and a hillshade from the northwest with
/// the heights `EXAGGERATION` times, a scale bar, and a color bar with the
/// range in meters.
#[allow(clippy::too_many_arguments)]
fn panel(
    img: &mut RgbImage,
    font: &FontRef,
    label: &str,
    h: &[f32],
    cell_m: f64,
    scale_km: f64,
    ox: u32,
    oy: u32,
) {
    text(img, font, 17.0, ox as i32, oy as i32 + 2, label, INK);
    let top = oy + LABEL_H;
    // The ramp runs over the land. The sea is blue.
    let (lo, hi) = (h.iter().filter(|&&v| v >= 0.0))
        .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
    let (lo, hi) = if lo > hi {
        (0.0, 1.0)
    } else {
        (f64::from(lo), f64::from(hi))
    };
    let hi = hi.max(lo + 1.0);
    let get = |i: i64, j: i64| {
        let (i, j) = (i.clamp(0, SIZE as i64 - 1), j.clamp(0, SIZE as i64 - 1));
        f64::from(h[j as usize * SIZE + i as usize])
    };
    let sun = {
        let (az, alt) = (315f64.to_radians(), 40f64.to_radians());
        [az.sin() * alt.cos(), az.cos() * alt.cos(), alt.sin()]
    };
    for j in 0..SIZE as i64 {
        for i in 0..SIZE as i64 {
            let dx = (get(i + 1, j) - get(i - 1, j)) * EXAGGERATION / (2.0 * cell_m);
            let dy = (get(i, j + 1) - get(i, j - 1)) * EXAGGERATION / (2.0 * cell_m);
            let l = (1.0 + dx * dx + dy * dy).sqrt();
            let shade = ((-dx * sun[0] - dy * sun[1] + sun[2]) / l).max(0.0);
            let k = 0.45 + 0.65 * shade;
            let m = get(i, j);
            let color = if m < 0.0 {
                [96.0, 140.0, 186.0]
            } else {
                ramp((m - lo) / (hi - lo))
            };
            let px = color.map(|c| (c * k).clamp(0.0, 255.0) as u8);
            // Row 0 is at the south, so it goes at the bottom.
            img.put_pixel(ox + i as u32, top + (SIZE as i64 - 1 - j) as u32, Rgb(px));
        }
    }
    // The scale bar, at the bottom left of the panel.
    let bar = (scale_km * 1000.0 / cell_m).round() as u32;
    let (bx, by) = (ox + 12, top + SIZE as u32 - 16);
    rect(img, bx - 1, by - 1, bar + 2, 7, INK);
    rect(img, bx, by, bar, 5, [255, 255, 255]);
    let km = format!("{scale_km} km");
    text(img, font, 14.0, bx as i32 + 1, by as i32 - 19, &km, INK);
    text(
        img,
        font,
        14.0,
        bx as i32,
        by as i32 - 20,
        &km,
        [255, 255, 255],
    );
    // The color bar.
    let cy = top + SIZE as u32 + 6;
    for x in 0..SIZE as u32 {
        let c = ramp(f64::from(x) / (SIZE - 1) as f64).map(|c| c as u8);
        rect(img, ox + x, cy, 1, 10, c);
    }
    let (low, high) = (format!("{lo:.0} m"), format!("{hi:.0} m"));
    text(img, font, 14.0, ox as i32, cy as i32 + 13, &low, MUTED);
    let w = text_width(font, 14.0, &high);
    text(
        img,
        font,
        14.0,
        (ox + SIZE as u32) as i32 - w as i32,
        cy as i32 + 13,
        &high,
        MUTED,
    );
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let patterns: Vec<&str> = if args.is_empty() {
        vec!["linear", "transverse", "star"]
    } else {
        args.iter().map(String::as_str).collect()
    };
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let out_dir = root.join("desert-look");
    std::fs::create_dir_all(&out_dir).unwrap();
    let font =
        FontRef::try_from_slice(include_bytes!("../../../assets/fonts/NotoSans-Regular.ttf"))
            .unwrap();
    let seeds = var("SEEDS", 2.0) as u32;
    let ground = before();
    let ring: Vec<V3> = (0..96)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 96.0;
            let r = RADIUS_KM * (1.0 + 0.15 * (3.0 * a).sin() + 0.08 * (5.0 * a + 1.0).cos());
            dir(CENTER, r * a.cos(), 0.8 * r * a.sin())
        })
        .collect();
    let settings = [
        var("HEIGHT", DESERT_HEIGHT_M),
        var("SPACING", DESERT_SPACING_KM),
        var("WIND", DESERT_WIND_DEG),
        var("BURY", DESERT_BURY),
        var("FEATHER", DESERT_FEATHER_KM),
    ];
    for name in patterns {
        let (pattern, title, region, place) = match name {
            "linear" => (
                DunePattern::Linear,
                "Linear",
                Region("namib", 15.3, -24.6),
                "Namib",
            ),
            "transverse" => (
                DunePattern::Transverse,
                "Transverse",
                Region("taklamakan", 83.5, 39.0),
                "Taklamakan",
            ),
            "star" => (
                DunePattern::Star,
                "Star",
                Region("badain-jaran", 102.4, 39.8),
                "Badain Jaran",
            ),
            _ => panic!("unknown pattern {name}"),
        };
        let maps: Vec<Heightmap> = (0..seeds)
            .map(|s| {
                let [height_m, spacing_km, wind_deg, bury, feather_km] = settings;
                let area = DesertArea {
                    rings: vec![ring.clone()],
                    anchor: ring[0],
                    world_km: KM,
                    seed: s + 1,
                    limits: Limits::default(),
                    pattern,
                    height_m,
                    spacing_km,
                    wind_deg,
                    bury,
                    feather_km,
                };
                let mut map = ground.snapshot();
                let start = std::time::Instant::now();
                let desert = Desert::new(area, &map);
                map.begin_stroke();
                map.desert(&desert, None);
                map.end_stroke();
                eprintln!("{name} seed {}: {:.2?}", s + 1, start.elapsed());
                map
            })
            .collect();
        let columns = 2 + seeds;
        let panel_h = LABEL_H + SIZE as u32 + BAR_H;
        let width = 2 * MARGIN + columns * SIZE as u32 + (columns - 1) * GAP;
        let height = TITLE_H + 2 * (ROW_HEAD_H + panel_h) + GAP + MARGIN;
        let mut img = RgbImage::from_pixel(width, height, Rgb([250, 249, 246]));
        let heading = format!("Desert brush, {title} pattern, next to the {place} sand sea");
        text(&mut img, &font, 24.0, MARGIN as i32, 14, &heading, INK);
        let [height_m, spacing_km, wind_deg, bury, feather_km] = settings;
        let line = format!(
            "Height {height_m:.0} m, spacing {spacing_km} km, wind to {wind_deg:.0}°, bury {:.0}%, feather {feather_km:.0} km. \
             Face of 8,192 texels on a world of 6,371 km: 1.22 km per texel. Relief shaded at {EXAGGERATION:.0} times. \
             Each panel has its own elevation range.",
            100.0 * bury
        );
        text(&mut img, &font, 14.0, MARGIN as i32, 44, &line, MUTED);
        for (r, &v) in VIEWS.iter().enumerate() {
            let oy = TITLE_H + r as u32 * (ROW_HEAD_H + panel_h + GAP);
            let (head, east, scale_km) = if r == 0 {
                ("Whole area: 445 km across, cells of 1.39 km", 0.0, 100.0)
            } else {
                (
                    "Near view at the east edge of the area: 148 km across, cells of 463 m",
                    NEAR_EAST_KM,
                    20.0,
                )
            };
            text(
                &mut img,
                &font,
                18.0,
                MARGIN as i32,
                oy as i32 + 4,
                head,
                INK,
            );
            let oy = oy + ROW_HEAD_H;
            let x = |c: u32| MARGIN + c * (SIZE as u32 + GAP);
            match gebco(&root.join("gebco/desert"), &region, v.1) {
                Some(real) => panel(
                    &mut img,
                    &font,
                    &format!("{place}, real (GEBCO 2020)"),
                    &real,
                    v.0,
                    scale_km,
                    x(0),
                    oy,
                ),
                None => {
                    text(
                        &mut img,
                        &font,
                        17.0,
                        x(0) as i32,
                        oy as i32 + 2,
                        "GEBCO fetch failed",
                        INK,
                    );
                }
            }
            panel(
                &mut img,
                &font,
                "Before the brush",
                &view(&ground, v, east),
                v.0,
                scale_km,
                x(1),
                oy,
            );
            for (s, map) in maps.iter().enumerate() {
                let label = format!("Desert brush, seed {}", s + 1);
                panel(
                    &mut img,
                    &font,
                    &label,
                    &view(map, v, east),
                    v.0,
                    scale_km,
                    x(2 + s as u32),
                    oy,
                );
            }
        }
        let path = out_dir.join(format!("{name}.png"));
        img.save(&path).unwrap();
        eprintln!("saved {}", path.display());
    }
}

/// The middle `SIZE` by `SIZE` cells of the GEBCO grid of a region at a
/// stride, with square cells and row 0 at the south. Fetches the grid if it
/// is not in `dir`.
fn gebco(dir: &Path, Region(name, lon, lat): &Region, stride: usize) -> Option<Vec<f32>> {
    let path = dir.join(format!("{name}-{stride}.asc"));
    if !path.exists() && !fetch(&path, *lon, *lat, stride) {
        eprintln!("the fetch of {name} failed");
        return None;
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let mut lines = text.lines();
    let mut head = std::collections::HashMap::new();
    for _ in 0..6 {
        let mut it = lines.next().unwrap().split_whitespace();
        let key = it.next().unwrap().to_string();
        head.insert(key, it.next().unwrap().parse::<f64>().unwrap());
    }
    let (nc, nr) = (head["ncols"] as usize, head["nrows"] as usize);
    let rows: Vec<Vec<f32>> = lines
        .map(|l| l.split_whitespace().map(|v| v.parse().unwrap()).collect())
        .collect();
    let k = lat.to_radians().cos();
    let (j0, i0) = ((nr - SIZE) / 2, (nc as f64 * k - SIZE as f64) as usize / 2);
    let mut heights = Vec::with_capacity(SIZE * SIZE);
    for j in 0..SIZE {
        // The rows of the file run from north to south.
        let row = &rows[nr - 1 - (j0 + j)];
        for i in 0..SIZE {
            heights.push(row[(((i0 + i) as f64 / k) as usize).min(nc - 1)]);
        }
    }
    Some(heights)
}

/// Fetches the GEBCO 2020 grid around a center at a stride, to `path`. A
/// stride of 1 is 15 arc seconds.
fn fetch(path: &Path, lon: f64, lat: f64, stride: usize) -> bool {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let cell_deg = stride as f64 / 240.0;
    let half = 0.55 * SIZE as f64 * cell_deg;
    let half_lon = half / lat.to_radians().cos();
    let url = format!(
        "https://coastwatch.pfeg.noaa.gov/erddap/griddap/GEBCO_2020.esriAscii?\
         elevation%5B({:.3}):{stride}:({:.3})%5D%5B({:.3}):{stride}:({:.3})%5D",
        lat - half,
        lat + half,
        lon - half_lon,
        lon + half_lon
    );
    eprintln!("fetching {url}");
    let status = Command::new("curl")
        .args(["-sSf", "--connect-timeout", "30", "-m", "600", "-o"])
        .arg(path)
        .arg(&url)
        .status()
        .expect("curl");
    if !status.success() {
        let _ = std::fs::remove_file(path);
    }
    status.success()
}
