//! Lays the Meander mode over a wide plain and over a narrow valley, and
//! saves the ground from before and after side by side, for a comparison by
//! eye.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example meander_look -- [SEED...]
//! ```
//!
//! The picture is `target/meander-look/meander.png`. It has one row for each
//! ground and seed (1, 2, and 3 if none is given): first the plain, then the
//! valley. Each row shows the ground before, the ground after, and the
//! change: blue where the ground went down and brown where it went up. The
//! first two show the rivers of the flow map in dark blue, unless `RIVERS`
//! is 0. The
//! area is a disk of 150 km radius. The variables set the settings:
//! `STRENGTH` in percent (50), `ZOOM` for a near view of the middle (1), `WIDTH` for the channel width in km (0.6),
//! and `SIZE` for the face size (4096). `OUT` sets the path.

use std::path::PathBuf;

use image::{Rgb, RgbImage};
use vale_terrain::math::{V3, dir_to_lonlat, lonlat_to_dir};
use vale_terrain::{
    ChannelShape, CoarseHeights, Elevation, FlowMap, Heightmap, Limits, Meander, MeanderArea,
    Window, WindowHeights, window_channels,
};

const WORLD_KM: f64 = 6371.0;
/// The radius of the area, in km.
const RADIUS_KM: f64 = 150.0;
const PX: usize = 400;

/// The half-width of the picture, in km. `ZOOM` makes it smaller.
fn half_km() -> f64 {
    200.0 / var("ZOOM", 1.0)
}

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

#[derive(Clone, Copy)]
enum Ground {
    Plain,
    Valley,
}

/// The ground in meters. The water flows to the east.
fn ground_m(kind: Ground, x: f64, y: f64) -> f64 {
    let x = x.clamp(-260.0, 260.0);
    match kind {
        // A plain 300 km wide that falls 0.15 m for each km, with low hills
        // at its sides.
        Ground::Plain => {
            let side = (y.abs() - 150.0).max(0.0);
            60.0 - 0.15 * x + 0.05 * y.abs() + 8.0 * side + 2.0 * noise(x, y, 25.0, 7)
        }
        // A V-shaped valley with sides of 3 percent.
        Ground::Valley => {
            (400.0 - 0.3 * x + 30.0 * y.abs() + 15.0 * noise(x, y, 30.0, 7)).min(3000.0)
        }
    }
}

/// The height of a place in meters, from the nearest texel.
fn at(map: &Heightmap, e: &Elevation, x: f64, y: f64) -> f64 {
    let (face, tx, ty) = map.texel_of(dir(x, y));
    e.meters(map.get(face, tx as i64, ty as i64))
}

/// Draws the ground with a gray tint from `low` to `high` and a strong
/// hillshade from the northwest.
fn draw(img: &mut RgbImage, map: &Heightmap, e: &Elevation, o: (u32, u32), range: (f64, f64)) {
    let px_km = 2.0 * half_km() / PX as f64;
    let h = |i: usize, j: usize| {
        at(
            map,
            e,
            -half_km() + (i as f64 + 0.5) * px_km,
            half_km() - (j as f64 + 0.5) * px_km,
        )
    };
    let z = var("SHADE", 200.0);
    for j in 0..PX {
        for i in 0..PX {
            let m = h(i, j);
            let dx =
                (h((i + 1).min(PX - 1), j) - h(i.saturating_sub(1), j)) / (2.0 * px_km * 1000.0);
            let dy =
                (h(i, (j + 1).min(PX - 1)) - h(i, j.saturating_sub(1))) / (2.0 * px_km * 1000.0);
            let shade = (1.0 - z * (dx - dy)).clamp(0.3, 1.6);
            let t = ((m - range.0) / (range.1 - range.0)).clamp(0.0, 1.0);
            let base = [110.0 + 120.0 * t, 140.0 + 80.0 * t, 100.0 + 90.0 * t];
            let mut c = base.map(|v| (v * shade).min(255.0));
            let (x, y) = (-half_km() + i as f64 * px_km, half_km() - j as f64 * px_km);
            if (x.hypot(y) - RADIUS_KM).abs() < px_km * 0.7 {
                c = [0.0; 3];
            }
            img.put_pixel(o.0 + i as u32, o.1 + j as u32, Rgb(c.map(|v| v as u8)));
        }
    }
}

/// Draws the rivers of the flow map of the ground, as the river preview
/// finds them.
fn rivers(img: &mut RgbImage, map: &Heightmap, o: (u32, u32)) {
    let px_km = 2.0 * half_km() / PX as f64;
    let window = Window::centered(dir(0.0, 0.0), map.face_size(), 1, 512);
    let heights = WindowHeights::new(map, window).with_elevation(map.elevation());
    let global = FlowMap::new(&CoarseHeights::new(map));
    let channels = window_channels(&heights, &global, WORLD_KM);
    let mut put = |p: V3| {
        let (x, y) = km(p);
        let (i, j) = ((x + half_km()) / px_km, (half_km() - y) / px_km);
        if (0.0..PX as f64).contains(&i) && (0.0..PX as f64).contains(&j) {
            img.put_pixel(o.0 + i as u32, o.1 + j as u32, Rgb([20, 60, 200]));
        }
    };
    for curve in channels.lines().curves() {
        for k in 0..2 {
            let (a, b) = (curve.points[k], curve.points[k + 1]);
            for s in 0..=8 {
                let f = s as f64 / 8.0;
                put([0, 1, 2].map(|i| a[i] + (b[i] - a[i]) * f));
            }
        }
    }
}

/// Draws the change: blue where the ground went down, brown where it went
/// up.
fn change(img: &mut RgbImage, before: &Heightmap, after: &Heightmap, e: &Elevation, o: (u32, u32)) {
    let px_km = 2.0 * half_km() / PX as f64;
    for j in 0..PX {
        for i in 0..PX {
            let (x, y) = (
                -half_km() + (i as f64 + 0.5) * px_km,
                half_km() - (j as f64 + 0.5) * px_km,
            );
            let d = at(after, e, x, y) - at(before, e, x, y);
            let t = (d.abs() / 4.0).min(1.0);
            let c = if d < 0.0 {
                [240.0 - 200.0 * t, 240.0 - 120.0 * t, 240.0]
            } else {
                [240.0, 240.0 - 100.0 * t, 240.0 - 180.0 * t]
            };
            let mut c = c;
            if (x.hypot(y) - RADIUS_KM).abs() < px_km * 0.7 {
                c = [0.0; 3];
            }
            img.put_pixel(o.0 + i as u32, o.1 + j as u32, Rgb(c.map(|v| v as u8)));
        }
    }
}

fn ground(kind: Ground, e: &Elevation, n: usize) -> Heightmap {
    let mut map = Heightmap::new(n, e.level(0.0));
    let half = (deg(200.0 * 1.6).to_radians() * n as f64 * 0.75) as usize;
    for y in n / 2 - half..n / 2 + half {
        for x in n / 2 - half..n / 2 + half {
            let (kx, ky) = km(map.texel_dir(0, x, y));
            map.set(0, x, y, e.level(ground_m(kind, kx, ky)));
        }
    }
    map
}

fn main() {
    let seeds: Vec<u32> = std::env::args()
        .skip(1)
        .filter_map(|a| a.parse().ok())
        .collect();
    let seeds = if seeds.is_empty() {
        vec![1, 2, 3]
    } else {
        seeds
    };
    let n = var("SIZE", 4096.0) as usize;
    let e = Elevation::default();
    let ring: Vec<V3> = (0..96)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 96.0;
            dir(RADIUS_KM * a.cos(), RADIUS_KM * a.sin())
        })
        .collect();
    let rows: Vec<(Ground, u32)> = [Ground::Plain, Ground::Valley]
        .into_iter()
        .flat_map(|g| seeds.iter().map(move |&s| (g, s)))
        .collect();
    let gap = 8u32;
    let mut img = RgbImage::from_pixel(
        4 * gap + 3 * PX as u32,
        gap + rows.len() as u32 * (PX as u32 + gap),
        Rgb([60, 60, 60]),
    );
    for (row, &(kind, seed)) in rows.iter().enumerate() {
        let map = ground(kind, &e, n);
        let time = std::time::Instant::now();
        let m = Meander::new(
            MeanderArea {
                rings: vec![ring.clone()],
                anchor: dir(0.0, 0.0),
                strength: var("STRENGTH", 50.0) / 100.0,
                channel: ChannelShape::new(var("WIDTH", 0.6), 0.0, WORLD_KM),
                world_km: WORLD_KM,
                limits: Limits::default(),
                seed,
            },
            &map,
        );
        let mut after = map.snapshot();
        after.begin_stroke();
        after.meander(&m, None);
        after.end_stroke();
        eprintln!("row {row}: {:.2} s", time.elapsed().as_secs_f64());
        let range = match kind {
            Ground::Plain => (0.0, 120.0),
            Ground::Valley => (0.0, 2000.0),
        };
        let oy = gap + row as u32 * (PX as u32 + gap);
        draw(&mut img, &map, &e, (gap, oy), range);
        draw(&mut img, &after, &e, (2 * gap + PX as u32, oy), range);
        if var("RIVERS", 1.0) > 0.0 {
            rivers(&mut img, &map, (gap, oy));
            rivers(&mut img, &after, (2 * gap + PX as u32, oy));
        }
        change(&mut img, &map, &after, &e, (3 * gap + 2 * PX as u32, oy));
    }
    let out = std::env::var("OUT").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/meander-look/meander.png"),
        PathBuf::from,
    );
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    img.save(&out).unwrap();
    eprintln!("{}", out.display());
}
