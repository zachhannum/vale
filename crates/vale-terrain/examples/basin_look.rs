//! Paints the Basin mode on rough land at a coast, at the scale of a small
//! brush, and saves the ground from before and after the stroke side by
//! side, for a comparison by eye.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example basin_look -- [SEED...]
//! ```
//!
//! The picture is `target/basin-look/basin.png`, with one row for each seed
//! (1, 2, and 3 if none is given). The area is a band of 7 km radius along a
//! line of 40 km from the sea up the slope, with no drawn river. The face
//! has 32,768 texels on a world of 6,371 km, so a texel is about 305 m.
//!
//! The variables set the settings: `HEIGHT` in meters (50), `DENSITY` in km
//! (40), `EROSION`, `AGE`, `LAKES`, and `RIVER_CUT` from 0 to 1 (0.5, 0.5,
//! 0, 0.3). `UPLIFT` set to 0 turns off the uplift. `ZOOM` shows the middle
//! of the band at that many times the scale. `RIVER`
//! set to 1 adds a drawn river along the middle of the band. `FLOW` set to
//! 1 shows the flow of the water on the new ground in place of the change:
//! green streams reach the sea, red streams leave the area at its side, and
//! pink ground holds the water of a pit more than 0.5 m deep. `LIFT` adds
//! that many meters to the ground, so the band is high ground with no sea.
//! `RADIUS` sets the radius of the band in km (7), and the band, its length,
//! and the picture grow with it. The ground keeps its hills.
//! `N` sets the face size, and `OUT` sets the path.

use std::path::PathBuf;

use image::{Rgb, RgbImage};
use vale_terrain::math::{V3, add, dir_to_lonlat, dot, lonlat_to_dir, scale};
use vale_terrain::{
    BasinLine, BasinSpec, CHANNEL_WIDTH_KM, ChannelShape, Elevation, FLOODPLAIN_KM, Heightmap,
    Limits, Rain, basin,
};

const WORLD_KM: f64 = 6371.0;

fn var(key: &str, default: f64) -> f64 {
    std::env::var(key)
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(default)
}

/// The degrees of a distance on the ground.
fn deg(km: f64) -> f64 {
    (km / WORLD_KM).to_degrees()
}

/// A smooth value noise in -1..1, with features of `size` km.
fn noise(x_km: f64, y_km: f64, size: f64, seed: u32) -> f64 {
    let hash = |i: i64, j: i64| {
        let mut h = (i as u64).wrapping_mul(0x9e37_79b9_7f4a_7c15)
            ^ (j as u64).wrapping_mul(0xc2b2_ae3d_27d4_eb4f)
            ^ u64::from(seed).wrapping_mul(0x1656_67b1_9e37_79f9);
        h ^= h >> 29;
        h = h.wrapping_mul(0xbf58_476d_1ce4_e5b9);
        h ^= h >> 32;
        (h & 0xffff) as f64 / 32767.5 - 1.0
    };
    let (u, v) = (x_km / size, y_km / size);
    let (i, j) = (u.floor() as i64, v.floor() as i64);
    let (fu, fv) = (u - u.floor(), v - v.floor());
    let s = |t: f64| t * t * (3.0 - 2.0 * t);
    let (a, b) = (s(fu), s(fv));
    let top = hash(i, j) + (hash(i + 1, j) - hash(i, j)) * a;
    let bottom = hash(i, j + 1) + (hash(i + 1, j + 1) - hash(i, j + 1)) * a;
    top + (bottom - top) * b
}

fn fractal(x: f64, y: f64, size: f64, seed: u32) -> f64 {
    (0..5)
        .map(|k| {
            let f = 0.5f64.powi(k);
            f * noise(x, y, size * f, seed + k as u32)
        })
        .sum::<f64>()
        / 1.9
}

/// The ground before the stroke, in meters, at a place in km east and north
/// of the middle of the coast. The land rises from a ragged coast, with
/// hills and valleys.
fn ground_m(x: f64, y: f64) -> f64 {
    var("LIFT", 0.0) + coast_ground_m(x, y)
}

fn coast_ground_m(x: f64, y: f64) -> f64 {
    let coast = 2.0 * fractal(x, 0.0, 12.0, 91);
    let d = y - coast;
    let hills = 45.0 * fractal(x, y, 9.0, 17) + 15.0 * fractal(x, y, 2.5, 33);
    if d < 0.0 {
        -20.0 + 6.0 * d + 0.2 * hills
    } else {
        (8.0 + 4.5 * d + hills * (d / 4.0).min(1.0)).max(2.0)
    }
}

/// The level at a direction, blended between the 4 nearest texels, so the
/// shading shows no steps at the texel edges.
fn smooth_sample(map: &Heightmap, p: V3) -> f64 {
    let (face, x, y) = map.texel_of(p);
    let n = map.face_size();
    let (x1, y1) = ((x + 1).min(n - 1), (y + 1).min(n - 1));
    let c = map.texel_dir(face, x, y);
    let ex = add(map.texel_dir(face, x1, y), scale(c, -1.0));
    let ey = add(map.texel_dir(face, x, y1), scale(c, -1.0));
    let d = add(p, scale(c, -1.0));
    let fx = dot(d, ex) / dot(ex, ex).max(1e-30);
    let fy = dot(d, ey) / dot(ey, ey).max(1e-30);
    let (bx, by) = (x as i64 + fx.floor() as i64, y as i64 + fy.floor() as i64);
    let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
    let get = |i: i64, j: i64| f64::from(map.get(face, bx + i, by + j));
    let top = get(0, 0) * (1.0 - tx) + get(1, 0) * tx;
    let bottom = get(0, 1) * (1.0 - tx) + get(1, 1) * tx;
    top * (1.0 - ty) + bottom * ty
}

/// The place in km of a direction.
fn km(p: V3) -> (f64, f64) {
    let (lon, lat) = dir_to_lonlat(p);
    let s = WORLD_KM * std::f64::consts::PI / 180.0;
    (lon * s, lat * s)
}

fn dir(x: f64, y: f64) -> V3 {
    lonlat_to_dir(deg(x), deg(y))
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
    let n = var("N", 32768.0) as usize;
    let elevation = Elevation::default();
    let level = |m: f64| elevation.level(m);
    let mpl = elevation.meters_per_level();

    // The ground of the region, on face 0 around longitude 0 and latitude 0.
    let size = var("RADIUS", 7.0) / 7.0;
    let reach_km = 45.0 * size;
    let mut map = Heightmap::new(n, level(0.0));
    let half = (deg(reach_km).to_radians() * n as f64 * 0.75) as usize + 4;
    for y in n / 2 - half..n / 2 + half {
        for x in n / 2 - half..n / 2 + half {
            let p = map.texel_dir(0, x, y);
            let (kx, ky) = km(p);
            map.set(0, x, y, level(ground_m(kx, ky)));
        }
    }

    // A band of 7 km radius along the line from (0, -6) to (0, 34) km, at
    // the scale of `RADIUS`.
    let radius = 7.0 * size;
    let (y0, y1) = (-6.0 * size, 34.0 * size);
    let mut ring = Vec::new();
    for k in 0..=40 {
        let a = std::f64::consts::PI * k as f64 / 40.0;
        ring.push(dir(radius * a.cos(), y1 + radius * a.sin()));
    }
    for k in 0..=40 {
        let a = std::f64::consts::PI + std::f64::consts::PI * k as f64 / 40.0;
        ring.push(dir(radius * a.cos(), y0 + radius * a.sin()));
    }

    let (w, h) = (360usize, 520usize);
    let px_km = var("PX", 0.11) * size / var("ZOOM", 1.0);
    let (west, north) = (
        -0.5 * w as f64 * px_km,
        11.4 * size + 0.5 * h as f64 * px_km,
    );
    let at = |map: &Heightmap, x: usize, y: usize| {
        let p = dir(west + x as f64 * px_km, north - y as f64 * px_km);
        smooth_sample(map, p) * mpl + elevation.min
    };
    let inside = |x: usize, y: usize| {
        let (kx, ky) = (west + x as f64 * px_km, north - y as f64 * px_km);
        let t = ky.clamp(y0, y1);
        kx.hypot(ky - t) < radius
    };
    let draw = |img: &mut RgbImage, map: &Heightmap, ox: u32, oy: u32| {
        let heights: Vec<f64> = (0..w * h).map(|i| at(map, i % w, i / w)).collect();
        for y in 0..h {
            for x in 0..w {
                let m = heights[y * w + x];
                let get = |x: usize, y: usize| heights[y.min(h - 1) * w + x.min(w - 1)];
                let dx = (get(x + 1, y) - get(x.saturating_sub(1), y)) / (2000.0 * px_km);
                let dy = (get(x, y + 1) - get(x, y.saturating_sub(1))) / (2000.0 * px_km);
                let (nx, ny) = (-dx * 8.0, dy * 8.0);
                let len = (nx * nx + ny * ny + 1.0).sqrt();
                let light = ((-nx + ny + 1.0) / (len * 3f64.sqrt())).clamp(0.0, 1.0);
                let tint = color(m);
                let shade = 0.55 + 0.6 * light;
                let mut c = tint.map(|v| (v * shade).clamp(0.0, 255.0) as u8);
                // The outline of the area.
                let edge = inside(x, y) != inside(x + 1, y) || inside(x, y) != inside(x, y + 1);
                if edge {
                    c = [250, 250, 250];
                }
                img.put_pixel(ox + x as u32, oy + y as u32, Rgb(c));
            }
        }
    };

    let gap = 8u32;
    let mut img = RgbImage::from_pixel(
        3 * w as u32 + 4 * gap,
        seeds.len() as u32 * (h as u32 + gap) + gap,
        Rgb([255, 255, 255]),
    );
    for (row, &seed) in seeds.iter().enumerate() {
        let spec = BasinSpec {
            height: var("HEIGHT", 50.0) / mpl,
            density: var("DENSITY", 40.0) / WORLD_KM,
            seed,
            erosion: var("EROSION", 0.5),
            age: var("AGE", 0.5),
            lakes: var("LAKES", 0.0),
            river_cut: var("RIVER_CUT", 0.3),
            uplift: var("UPLIFT", 1.0) > 0.0,
            rain: Rain::default(),
            channel: ChannelShape::new(CHANNEL_WIDTH_KM, FLOODPLAIN_KM, WORLD_KM),
            world_km: WORLD_KM,
            limits: Limits::default(),
        };
        let mut line = BasinLine::new(spec, &[ring.clone()], n);
        if var("RIVER", 0.0) > 0.0 {
            for k in 0..=200 {
                let y = y1 - (y1 - y0 - 4.0 * size) * k as f64 / 200.0;
                line.push(dir(1.5 * (y / 6.0).sin(), y));
            }
        }
        let time = std::time::Instant::now();
        let mut after = map.snapshot();
        after.basin(&basin(&map, &line));
        eprintln!("seed {seed}: {:.2} s", time.elapsed().as_secs_f64());
        let oy = gap + row as u32 * (h as u32 + gap);
        draw(&mut img, &map, gap, oy);
        draw(&mut img, &after, 2 * gap + w as u32, oy);
        if var("FLOW", 0.0) > 0.0 {
            flow(
                &mut img,
                &|x, y| at(&after, x, y),
                &inside,
                (w, h),
                3 * gap + 2 * w as u32,
                oy,
            );
            continue;
        }
        // The change: red where the ground goes down, blue where it goes
        // up, full at `CHANGE` meters (20).
        let full = var("CHANGE", 20.0);
        for y in 0..h {
            for x in 0..w {
                let d = ((at(&after, x, y) - at(&map, x, y)) / full).clamp(-1.0, 1.0);
                let c = if d < 0.0 {
                    [255.0, 255.0 * (1.0 + d), 255.0 * (1.0 + d)]
                } else {
                    [255.0 * (1.0 - d), 255.0 * (1.0 - d), 255.0]
                };
                let c = if inside(x, y) != inside(x + 1, y) {
                    [0.0; 3]
                } else {
                    c
                };
                img.put_pixel(
                    3 * gap + 2 * w as u32 + x as u32,
                    oy + y as u32,
                    Rgb(c.map(|v| v as u8)),
                );
            }
        }
    }
    let out = std::env::var("OUT").map_or_else(
        |_| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/basin-look/basin.png"),
        PathBuf::from,
    );
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    img.save(&out).unwrap();
    eprintln!("{}", out.display());
}

/// The tint of a height: blue sea, then green and tan land, in steps of
/// 10 m as in the app.
fn color(m: f64) -> [f64; 3] {
    if m < 0.0 {
        return [214.0, 228.0, 242.0];
    }
    let stops = [
        (0.0, [70.0, 110.0, 100.0]),
        (40.0, [120.0, 160.0, 140.0]),
        (100.0, [190.0, 212.0, 196.0]),
        (180.0, [236.0, 232.0, 210.0]),
        (300.0, [226.0, 208.0, 160.0]),
    ];
    let m = (m / 10.0).floor() * 10.0;
    for pair in stops.windows(2) {
        let ((a, ca), (b, cb)) = (pair[0], pair[1]);
        if m <= b {
            let t = (m - a) / (b - a);
            return [0, 1, 2].map(|k| ca[k] + (cb[k] - ca[k]) * t);
        }
    }
    stops[stops.len() - 1].1
}

/// Draws the streams on a grid of heights. A flood from the sea and from
/// the ground outside the area gives the path of the water, so the water
/// crosses flats, and a pit fills to its rim. Magenta marks the water of a
/// pit more than 0.5 m deep.
fn flow(
    img: &mut RgbImage,
    height: &dyn Fn(usize, usize) -> f64,
    inside: &dyn Fn(usize, usize) -> bool,
    (w, h): (usize, usize),
    ox: u32,
    oy: u32,
) {
    use std::cmp::Reverse;
    use std::collections::BinaryHeap;
    let z: Vec<f64> = (0..w * h).map(|i| height(i % w, i / w)).collect();
    const NONE: usize = usize::MAX;
    let key = |v: f64| (v * 1000.0) as i64;
    let mut receiver = vec![NONE; w * h];
    let mut full = z.clone();
    let mut done = vec![false; w * h];
    // 0: the sea, 1: the side of the area.
    let mut end = vec![0u8; w * h];
    let mut heap = BinaryHeap::new();
    let mut count = 0u64;
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        let border = x == 0 || y == 0 || x == w - 1 || y == h - 1;
        if z[i] < 0.0 || !inside(x, y) || border {
            done[i] = true;
            end[i] = if z[i] < 0.0 { 0 } else { 1 };
            heap.push(Reverse((key(full[i]), count, i)));
            count += 1;
        }
    }
    let mut order = Vec::new();
    while let Some(Reverse((_, _, i))) = heap.pop() {
        order.push(i);
        let (x, y) = ((i % w) as i64, (i / w) as i64);
        for (dx, dy) in [
            (1, 0),
            (-1, 0),
            (0, 1),
            (0, -1),
            (1, 1),
            (1, -1),
            (-1, 1),
            (-1, -1),
        ] {
            let (u, v) = (x + dx, y + dy);
            if u < 0 || v < 0 || u >= w as i64 || v >= h as i64 {
                continue;
            }
            let j = v as usize * w + u as usize;
            if done[j] {
                continue;
            }
            done[j] = true;
            full[j] = z[j].max(full[i]);
            receiver[j] = i;
            end[j] = end[i];
            heap.push(Reverse((key(full[j]), count, j)));
            count += 1;
        }
    }
    let mut water = vec![1.0f64; w * h];
    for &i in order.iter().rev() {
        if receiver[i] != NONE {
            water[receiver[i]] += water[i];
        }
    }
    for i in 0..w * h {
        let (x, y) = (i % w, i / w);
        let mut c = if z[i] < 0.0 {
            [225, 235, 248]
        } else {
            [255, 255, 255]
        };
        if inside(x, y) && z[i] >= 0.0 {
            if full[i] - z[i] > 0.5 {
                c = [240, 190, 240];
            }
            let t = ((water[i].log2() - 5.0) / 6.0).clamp(0.0, 1.0);
            if t > 0.0 {
                let color = if end[i] == 0 {
                    [0.0, 140.0, 60.0]
                } else {
                    [220.0, 30.0, 30.0]
                };
                c = color.map(|v| (255.0 + (v - 255.0) * (0.3 + 0.7 * t)) as u8);
            }
        }
        if inside(x, y) != inside(x + 1, y) {
            c = [0, 0, 0];
        }
        img.put_pixel(ox + x as u32, oy + y as u32, Rgb(c));
    }
}
