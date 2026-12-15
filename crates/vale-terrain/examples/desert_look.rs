//! Lays the Desert mode at the scale of the app and saves it next to a real
//! sand sea from GEBCO at the same cell size, for a comparison by eye.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example desert_look -- [PATTERN...]
//! ```
//!
//! PATTERN is `linear`, `transverse`, or `star`, and all three if none is
//! given. The picture is `target/desert-look/PATTERN.png`. The left column
//! shows 445 km at cells of 1.39 km, and the right column shows 148 km at
//! cells of 463 m. The top row is the real sand sea, the next row is the
//! ground before, and each further row is one seed. The scale is a world
//! radius of 6,371 km and a face of 8,192 texels, which are 1.22 km. The
//! settings are the defaults of the app. The variables `HEIGHT`, `SPACING`,
//! `WIND`, `BURY`, `FEATHER`, and `SEEDS` (a count) change them. The GEBCO
//! regions go to `target/gebco/desert`, and `curl` fetches each region that
//! is not there yet.

use std::path::{Path, PathBuf};
use std::process::Command;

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

/// Draws heights with a sand tint over the range of the picture and a
/// hillshade from the northwest, with the heights `EXAGGERATION` times.
fn draw(img: &mut RgbImage, h: &[f32], cell_m: f64, ox: u32, oy: u32) {
    let (lo, hi) = h
        .iter()
        .fold((f32::MAX, f32::MIN), |(a, b), &v| (a.min(v), b.max(v)));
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
            let t = ((get(i, j) - f64::from(lo)) / f64::from((hi - lo).max(1.0))).clamp(0.0, 1.0);
            let base = [205.0 + 40.0 * t, 160.0 + 50.0 * t, 110.0 + 50.0 * t];
            let k = 0.35 + 0.75 * shade;
            let px = base.map(|c| (c * k).clamp(0.0, 255.0) as u8);
            // Row 0 is at the south, so it goes at the bottom.
            img.put_pixel(ox + i as u32, oy + (SIZE as i64 - 1 - j) as u32, Rgb(px));
        }
    }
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
    let seeds = var("SEEDS", 3.0) as u32;
    let ground = before();
    let ring: Vec<V3> = (0..96)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 96.0;
            let r = RADIUS_KM * (1.0 + 0.15 * (3.0 * a).sin() + 0.08 * (5.0 * a + 1.0).cos());
            dir(CENTER, r * a.cos(), 0.8 * r * a.sin())
        })
        .collect();
    for name in patterns {
        let (pattern, region) = match name {
            "linear" => (DunePattern::Linear, Region("namib", 15.3, -24.6)),
            "transverse" => (DunePattern::Transverse, Region("taklamakan", 83.5, 39.0)),
            "star" => (DunePattern::Star, Region("badain-jaran", 102.4, 39.8)),
            _ => panic!("unknown pattern {name}"),
        };
        let gap = 8;
        let rows = 2 + seeds;
        let mut img = RgbImage::from_pixel(
            2 * SIZE as u32 + gap,
            rows * SIZE as u32 + (rows - 1) * gap,
            Rgb([255, 255, 255]),
        );
        let row_y = |r: u32| r * (SIZE as u32 + gap);
        for (c, &v) in VIEWS.iter().enumerate() {
            let ox = c as u32 * (SIZE as u32 + gap);
            if let Some(real) = gebco(&root.join("gebco/desert"), &region, v.1) {
                draw(&mut img, &real, v.0, ox, row_y(0));
            }
            let east = if c == 0 { 0.0 } else { NEAR_EAST_KM };
            draw(&mut img, &view(&ground, v, east), v.0, ox, row_y(1));
        }
        for s in 0..seeds {
            let area = DesertArea {
                rings: vec![ring.clone()],
                anchor: ring[0],
                world_km: KM,
                seed: s + 1,
                limits: Limits::default(),
                pattern,
                height_m: var("HEIGHT", DESERT_HEIGHT_M),
                spacing_km: var("SPACING", DESERT_SPACING_KM),
                wind_deg: var("WIND", DESERT_WIND_DEG),
                bury: var("BURY", DESERT_BURY),
                feather_km: var("FEATHER", DESERT_FEATHER_KM),
            };
            let mut map = ground.snapshot();
            let start = std::time::Instant::now();
            let desert = Desert::new(area, &map);
            map.begin_stroke();
            map.desert(&desert, None);
            map.end_stroke();
            eprintln!("{name} seed {}: {:.2?}", s + 1, start.elapsed());
            for (c, &v) in VIEWS.iter().enumerate() {
                let ox = c as u32 * (SIZE as u32 + gap);
                let east = if c == 0 { 0.0 } else { NEAR_EAST_KM };
                draw(&mut img, &view(&map, v, east), v.0, ox, row_y(2 + s));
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
