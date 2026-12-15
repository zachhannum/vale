//! Lays the Compress mode over a mountain range at a coast, and saves the
//! ground from before and after side by side, for a comparison by eye.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example compress_look -- [CURVE...]
//! ```
//!
//! The picture is `target/compress-look/compress.png`, with one row for
//! each curve in percent (0, 50, and 100 if none is given). Each row shows
//! the ground before, the ground after, and a profile across the middle of
//! the area: gray before and red after. The area is a disk of 220 km radius.
//! The variables set the settings: `TARGET` in meters (1500), `FEATHER` in
//! km (50), and `SEED` for the ground (1). `OUT` sets the path.

use std::path::PathBuf;

use image::{Rgb, RgbImage};
use vale_terrain::math::{V3, dir_to_lonlat, lonlat_to_dir};
use vale_terrain::{Compress, CompressArea, Elevation, Heightmap, Limits};

const WORLD_KM: f64 = 6371.0;
const N: usize = 4096;
/// The half-width of the picture, and the radius of the area, in km.
const HALF_KM: f64 = 330.0;
const RADIUS_KM: f64 = 220.0;
const PX: usize = 440;

fn var(key: &str, default: f64) -> f64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

fn deg(km: f64) -> f64 {
    (km / WORLD_KM).to_degrees()
}

fn dir(x: f64, y: f64) -> V3 {
    lonlat_to_dir(deg(x), deg(y))
}

fn km(p: V3) -> (f64, f64) {
    let (lon, lat) = dir_to_lonlat(p);
    let s = WORLD_KM * std::f64::consts::PI / 180.0;
    (lon * s, lat * s)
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

/// The ground in meters: sea in the south, plains, and a ridged range
/// across the middle.
fn ground_m(x: f64, y: f64, seed: u32) -> f64 {
    let coast = -200.0 + 40.0 * fractal(x, 0.0, 120.0, seed);
    let d = y - coast;
    if d < 0.0 {
        return -50.0 + 15.0 * d;
    }
    let plain = 40.0 + 1.2 * d + 80.0 * fractal(x, y, 60.0, seed + 10);
    let axis = 30.0 + 50.0 * fractal(x, 0.0, 250.0, seed + 20);
    let range = (-((y - axis) / 110.0).powi(2)).exp();
    let ridged = 1.0 - fractal(x, y, 70.0, seed + 30).abs();
    let peaks = 4200.0 * range * ridged.powi(2) * (0.6 + 0.4 * fractal(x, y, 200.0, seed + 40));
    plain + peaks.max(0.0)
}

/// The height of a place in meters, from the nearest texel.
fn at(map: &Heightmap, e: &Elevation, x: f64, y: f64) -> f64 {
    let (face, tx, ty) = map.texel_of(dir(x, y));
    e.meters(map.get(face, tx as i64, ty as i64))
}

fn tint(m: f64) -> [f64; 3] {
    if m < 0.0 {
        return [170.0, 200.0, 230.0];
    }
    let stops = [
        (0.0, [80.0, 130.0, 90.0]),
        (500.0, [170.0, 190.0, 120.0]),
        (1500.0, [200.0, 160.0, 100.0]),
        (3000.0, [140.0, 110.0, 90.0]),
        (4500.0, [250.0, 250.0, 250.0]),
    ];
    for w in stops.windows(2) {
        let ((a, ca), (b, cb)) = (w[0], w[1]);
        if m <= b {
            let t = (m - a) / (b - a);
            return [0, 1, 2].map(|k| ca[k] + (cb[k] - ca[k]) * t);
        }
    }
    stops[stops.len() - 1].1
}

/// Draws the ground with a tint and a hillshade from the northwest.
fn draw(img: &mut RgbImage, map: &Heightmap, e: &Elevation, ox: u32, oy: u32) {
    let px_km = 2.0 * HALF_KM / PX as f64;
    let h = |i: usize, j: usize| {
        at(
            map,
            e,
            -HALF_KM + (i as f64 + 0.5) * px_km,
            HALF_KM - (j as f64 + 0.5) * px_km,
        )
    };
    for j in 0..PX {
        for i in 0..PX {
            let m = h(i, j);
            let dx =
                (h((i + 1).min(PX - 1), j) - h(i.saturating_sub(1), j)) / (2.0 * px_km * 1000.0);
            let dy =
                (h(i, (j + 1).min(PX - 1)) - h(i, j.saturating_sub(1))) / (2.0 * px_km * 1000.0);
            let shade = (1.0 - 6.0 * (dx - dy)).clamp(0.3, 1.5);
            let mut c = tint(m).map(|v| (v * shade).min(255.0));
            let (x, y) = (-HALF_KM + i as f64 * px_km, HALF_KM - j as f64 * px_km);
            if (x.hypot(y) - RADIUS_KM).abs() < px_km * 0.7 {
                c = [0.0; 3];
            }
            img.put_pixel(ox + i as u32, oy + j as u32, Rgb(c.map(|v| v as u8)));
        }
    }
}

/// Draws the profile across the middle, from west to east.
fn profile(
    img: &mut RgbImage,
    before: &Heightmap,
    after: &Heightmap,
    e: &Elevation,
    o: (u32, u32),
) {
    let top = 4500.0;
    let floor = -500.0;
    let y_of = |m: f64| ((top - m) / (top - floor) * (PX - 1) as f64).clamp(0.0, (PX - 1) as f64);
    for j in 0..PX {
        for i in 0..PX {
            img.put_pixel(o.0 + i as u32, o.1 + j as u32, Rgb([255, 255, 255]));
        }
    }
    for m in [0.0, 1000.0, 2000.0, 3000.0, 4000.0] {
        let j = y_of(m) as u32;
        for i in 0..PX as u32 {
            img.put_pixel(o.0 + i, o.1 + j, Rgb([220, 220, 220]));
        }
    }
    let target = var("TARGET", 1500.0);
    let j = y_of(target) as u32;
    for i in (0..PX as u32).step_by(4) {
        img.put_pixel(o.0 + i, o.1 + j, Rgb([40, 120, 220]));
    }
    let px_km = 2.0 * HALF_KM / PX as f64;
    for (map, c) in [(before, [120, 120, 120]), (after, [220, 30, 30])] {
        for i in 0..PX {
            let x = -HALF_KM + (i as f64 + 0.5) * px_km;
            let j = y_of(at(map, e, x, 30.0)) as u32;
            for k in 0..2 {
                img.put_pixel(o.0 + i as u32, o.1 + (j + k).min(PX as u32 - 1), Rgb(c));
            }
        }
    }
}

/// The heightmap of the ground of `ground_m`.
fn ground(e: &Elevation, seed: u32) -> Heightmap {
    let mut map = Heightmap::new(N, e.level(0.0));
    let half = (deg(HALF_KM * 1.2).to_radians() * N as f64 * 0.75) as usize;
    for y in N / 2 - half..N / 2 + half {
        for x in N / 2 - half..N / 2 + half {
            let (kx, ky) = km(map.texel_dir(0, x, y));
            map.set(0, x, y, e.level(ground_m(kx, ky, seed)));
        }
    }
    map
}

fn main() {
    let curves: Vec<f64> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let curves = if curves.is_empty() {
        vec![0.0, 50.0, 100.0]
    } else {
        curves
    };
    let seed = var("SEED", 1.0) as u32;
    let e = Elevation::default();
    let map = ground(&e, seed);
    let ring: Vec<V3> = (0..96)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 96.0;
            dir(RADIUS_KM * a.cos(), RADIUS_KM * a.sin())
        })
        .collect();
    let gap = 8u32;
    let mut img = RgbImage::from_pixel(
        4 * gap + 3 * PX as u32,
        gap + curves.len() as u32 * (PX as u32 + gap),
        Rgb([60, 60, 60]),
    );
    for (row, &curve) in curves.iter().enumerate() {
        let c = Compress::new(
            CompressArea {
                rings: vec![ring.clone()],
                anchor: dir(0.0, 0.0),
                target_m: var("TARGET", 1500.0),
                world_km: WORLD_KM,
                limits: Limits::default(),
                curve: curve / 100.0,
                feather_km: var("FEATHER", 50.0),
            },
            &map,
        );
        let mut after = ground(&e, seed);
        after.begin_stroke();
        after.compress(&c, None);
        after.end_stroke();
        let oy = gap + row as u32 * (PX as u32 + gap);
        draw(&mut img, &map, &e, gap, oy);
        draw(&mut img, &after, &e, 2 * gap + PX as u32, oy);
        profile(&mut img, &map, &after, &e, (3 * gap + 2 * PX as u32, oy));
    }
    let out = std::env::var("OUT").map_or_else(
        |_| {
            PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/compress-look/compress.png")
        },
        PathBuf::from,
    );
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    img.save(&out).unwrap();
    eprintln!("{}", out.display());
}
