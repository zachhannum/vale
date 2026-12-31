//! Draws and cuts land with the Land mode, and saves the ground from before
//! and after for a comparison by eye.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example land_look -- [SEED...]
//! ```
//!
//! The picture of each seed (1, 2, and 3 if none is given) is
//! `target/land-look/land-SEED.png`. The top row has the ground before, the
//! ground after, and a real coast at the same scale. The bottom row has a
//! near view of the ground after at the coast of the added land, a near view
//! at the bay that Subtract cuts, and a near view of the real coast. Three
//! overlapping strokes with Add draw the land, and one stroke with Subtract
//! cuts into the old land in the north. The variable `ROUGHNESS` sets the
//! roughness in percent (0), and `SHELF` the noise of the shelf in percent
//! (40). `REAL` sets the longitude and the latitude of
//! the real coast (`-77,33`). The real heights are the Terrain Tiles of the
//! AWS Open Data program, and `curl` fetches the tiles that are not in
//! `target/land-look/tiles`.

use std::collections::HashMap;
use std::f64::consts::{PI, TAU};
use std::path::{Path, PathBuf};
use std::process::Command;

use image::{Rgb, RgbImage};
use vale_terrain::math::{V3, dir_to_lonlat, lonlat_to_dir};
use vale_terrain::{Elevation, Heightmap, LAND_SHELF_NOISE, Land, LandStroke, Limits, PenPlace};

const WORLD_KM: f64 = 6371.0;
const N: usize = 8192;
/// The half-widths of the whole view and of the near view, in km.
const WHOLE_KM: f64 = 1300.0;
const NEAR_KM: f64 = 220.0;
const PX: usize = 620;
/// The zoom of the real tiles.
const ZOOM: u32 = 6;

fn deg(km: f64) -> f64 {
    (km / WORLD_KM).to_degrees()
}

fn dir(x: f64, y: f64) -> V3 {
    lonlat_to_dir(deg(x), deg(y))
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
    (0..8)
        .map(|k| 0.5f64.powi(k) * noise(x, y, size * 0.5f64.powi(k), seed + k as u32))
        .sum::<f64>()
        / 1.95
}

/// The old ground in meters: a deep floor, and high land in the north.
fn ground_m(x: f64, y: f64, seed: u32) -> f64 {
    let floor = -4300.0 + 900.0 * fractal(x, y, 500.0, seed + 70);
    let d = y - 650.0 - 260.0 * fractal(x, y, 700.0, seed);
    if d < 0.0 {
        return floor.max(-2.0 + 45.0 * d);
    }
    let hills = (1.0 - fractal(x, y, 260.0, seed + 30).abs()).powi(2);
    2.0 + 2.5 * d.min(60.0) + 1900.0 * hills * (d / 300.0).min(1.0)
}

fn ground(e: &Elevation, seed: u32) -> Heightmap {
    let mut map = Heightmap::new(N, e.level(-4300.0));
    let half = (deg(WHOLE_KM * 1.15).to_radians() * N as f64 * 0.65) as usize;
    let s = WORLD_KM * PI / 180.0;
    for y in N / 2 - half..N / 2 + half {
        for x in N / 2 - half..N / 2 + half {
            let (lon, lat) = dir_to_lonlat(map.texel_dir(0, x, y));
            map.set(0, x, y, e.level(ground_m(lon * s, lat * s, seed)));
        }
    }
    map
}

/// The places of the pen on a bent stroke with a brush of `radius` km.
fn stroke(from: (f64, f64), to: (f64, f64), bend: f64, radius: f64) -> Vec<V3> {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let length = dx.hypot(dy);
    let steps = (1.1 * length / (0.12 * radius)).ceil();
    (0..=steps as u32)
        .map(|k| {
            let t = f64::from(k) / steps;
            let off = bend * (PI * t).sin() / length;
            dir(from.0 + dx * t - dy * off, from.1 + dy * t + dx * off)
        })
        .collect()
}

fn tint(m: f64) -> [f64; 3] {
    let stops = [
        (-6000.0, [32.0, 52.0, 104.0]),
        (-3000.0, [52.0, 88.0, 150.0]),
        (-300.0, [98.0, 148.0, 196.0]),
        (0.0, [176.0, 214.0, 232.0]),
        (0.0, [116.0, 158.0, 104.0]),
        (200.0, [168.0, 188.0, 122.0]),
        (900.0, [214.0, 190.0, 134.0]),
        (2200.0, [160.0, 124.0, 98.0]),
        (4000.0, [250.0, 250.0, 250.0]),
    ];
    if m <= stops[0].0 {
        return stops[0].1;
    }
    for w in stops.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if m < b {
            let t = (m - a) / (b - a);
            return [0, 1, 2].map(|k| ca[k] + (cb[k] - ca[k]) * t);
        }
    }
    stops[stops.len() - 1].1
}

/// Draws a square of `2 * half` km around `center` with a tint and a
/// hillshade from the northwest.
fn draw(
    img: &mut RgbImage,
    (ox, oy): (u32, u32),
    center: (f64, f64),
    half: f64,
    height: &dyn Fn(f64, f64) -> f64,
) {
    let px = 2.0 * half / PX as f64;
    let heights: Vec<f64> = (0..PX * PX)
        .map(|k| {
            let (i, j) = (k % PX, k / PX);
            height(
                center.0 - half + (i as f64 + 0.5) * px,
                center.1 + half - (j as f64 + 0.5) * px,
            )
        })
        .collect();
    let at = |i: usize, j: usize| heights[j.min(PX - 1) * PX + i.min(PX - 1)];
    for j in 0..PX {
        for i in 0..PX {
            let dx = (at(i + 1, j) - at(i.saturating_sub(1), j)) / (2.0 * px * 1000.0);
            let dy = (at(i, j + 1) - at(i, j.saturating_sub(1))) / (2.0 * px * 1000.0);
            let shade = (1.0 - 5.0 * (dx - dy)).clamp(0.45, 1.35);
            let c = tint(at(i, j)).map(|v| (v * shade).min(255.0) as u8);
            img.put_pixel(ox + i as u32, oy + j as u32, Rgb(c));
        }
    }
}

/// The real heights, from tiles of 256 by 256 pixels in web Mercator.
struct Real {
    dir: PathBuf,
    tiles: std::cell::RefCell<HashMap<(u32, u32), Option<RgbImage>>>,
    center: (f64, f64),
}

impl Real {
    /// The height `x` km east and `y` km north of the center.
    fn height(&self, x: f64, y: f64) -> f64 {
        let lat = self.center.1 + deg(y);
        let lon = self.center.0 + deg(x) / self.center.1.to_radians().cos();
        let n = f64::from(1 << ZOOM) * 256.0;
        let u = (lon + 180.0) / 360.0 * n;
        let v = (1.0 - lat.to_radians().tan().asinh() / PI) / 2.0 * n;
        let (u, v) = (u as u32, v as u32);
        let mut tiles = self.tiles.borrow_mut();
        let key = (u / 256, v / 256);
        let tile = tiles.entry(key).or_insert_with(|| self.fetch(key));
        tile.as_ref().map_or(0.0, |tile| {
            let [r, g, b] = tile.get_pixel(u % 256, v % 256).0.map(f64::from);
            r * 256.0 + g + b / 256.0 - 32768.0
        })
    }

    fn fetch(&self, (x, y): (u32, u32)) -> Option<RgbImage> {
        let path = self.dir.join(format!("{ZOOM}-{x}-{y}.png"));
        if !path.exists() {
            std::fs::create_dir_all(&self.dir).unwrap();
            let host = "https://elevation-tiles-prod.s3.amazonaws.com/terrarium";
            let done = Command::new("curl")
                .args(["-sSf", "-m", "60", "-o"])
                .arg(&path)
                .arg(format!("{host}/{ZOOM}/{x}/{y}.png"))
                .status();
            if !done.is_ok_and(|s| s.success()) {
                eprintln!("the fetch of {} failed", path.display());
                return None;
            }
        }
        Some(image::open(&path).ok()?.to_rgb8())
    }
}

fn save(out: &Path, seed: u32, [roughness, shelf_noise]: [f64; 2], real: &Real) {
    let e = Elevation::default();
    let before = ground(&e, seed);
    let mut after = before.snapshot();
    let turn = f64::from(seed) * 1.7;
    let swing = |k: f64, by: f64| by * (turn + k * TAU / 5.0).sin();
    let strokes = [
        // Land from the old coast to the south, and two more parts of it.
        (
            (-250.0, 560.0),
            (swing(0.0, 200.0), -350.0),
            swing(1.0, 220.0),
            260.0,
            false,
        ),
        (
            (swing(0.0, 200.0), -300.0),
            (620.0, -480.0 + swing(2.0, 200.0)),
            swing(3.0, 160.0),
            190.0,
            false,
        ),
        (
            (-650.0, -80.0 + swing(4.0, 200.0)),
            (-200.0, 0.0),
            swing(2.0, 90.0),
            130.0,
            false,
        ),
        // The end of the second part goes away again, with its shelf.
        (
            (480.0, -470.0 + swing(2.0, 170.0)),
            (900.0, -480.0 + swing(2.0, 200.0)),
            0.0,
            330.0,
            true,
        ),
        // A gulf in the old land.
        (
            (760.0, 420.0),
            (640.0 + swing(1.0, 80.0), 1080.0),
            swing(3.0, 70.0),
            90.0,
            true,
        ),
    ];
    for (from, to, bend, radius, subtract) in strokes {
        after.begin_stroke();
        let land = Land {
            subtract,
            radius: radius / WORLD_KM,
            roughness,
            shelf_noise,
            seed,
            world_km: WORLD_KM,
            limits: Limits::default(),
        };
        let ground = after.snapshot();
        let mut paint = LandStroke::new(land, N, e);
        for (k, center) in stroke(from, to, bend, radius).into_iter().enumerate() {
            let place = PenPlace {
                center,
                radius: land.radius,
                hardness: 1.0,
                flow: 1.0,
                joined: k > 0,
            };
            for plan in paint.step(&ground, &[place]) {
                after.land(&plan);
            }
        }
        after.end_stroke();
    }
    let gap = 8u32;
    let step = PX as u32 + gap;
    let size = (gap + 3 * step, gap + 2 * step);
    let mut img = RgbImage::from_pixel(size.0, size.1, Rgb([60, 60, 60]));
    let height = |map: &Heightmap, x: f64, y: f64| map.meters_between(dir(x, y));
    let whole = (0.0, 100.0);
    draw(&mut img, (gap, gap), whole, WHOLE_KM, &|x, y| {
        height(&before, x, y)
    });
    draw(&mut img, (gap + step, gap), whole, WHOLE_KM, &|x, y| {
        height(&after, x, y)
    });
    draw(
        &mut img,
        (gap + 2 * step, gap),
        (0.0, 0.0),
        WHOLE_KM,
        &|x, y| real.height(x, y),
    );
    let low = gap + step;
    draw(
        &mut img,
        (gap, low),
        (620.0, -480.0 + swing(2.0, 200.0)),
        NEAR_KM,
        &|x, y| height(&after, x, y),
    );
    draw(
        &mut img,
        (gap + step, low),
        (700.0, 850.0),
        NEAR_KM,
        &|x, y| height(&after, x, y),
    );
    draw(
        &mut img,
        (gap + 2 * step, low),
        (0.0, 200.0),
        NEAR_KM,
        &|x, y| real.height(x, y),
    );
    let path = out.join(format!("land-{seed}.png"));
    img.save(&path).unwrap();
    eprintln!("{}", path.display());
}

fn main() {
    let mut seeds: Vec<u32> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    if seeds.is_empty() {
        seeds = vec![1, 2, 3];
    }
    let var = |key: &str| std::env::var(key).ok();
    let part = |key: &str, default: f64| {
        let percent = var(key).and_then(|v| v.parse::<f64>().ok());
        percent.map_or(default, |v| v / 100.0)
    };
    let noise = [part("ROUGHNESS", 0.0), part("SHELF", LAND_SHELF_NOISE)];
    let center = var("REAL").and_then(|v| {
        let (lon, lat) = v.split_once(',')?;
        Some((lon.parse().ok()?, lat.parse().ok()?))
    });
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/land-look");
    std::fs::create_dir_all(&out).unwrap();
    let real = Real {
        dir: out.join("tiles"),
        tiles: Default::default(),
        center: center.unwrap_or((-77.0, 33.0)),
    };
    for seed in seeds {
        save(&out, seed, noise, &real);
    }
}
