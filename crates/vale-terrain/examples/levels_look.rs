//! Lays the presets of the Levels mode over a mountain range at a coast, and
//! saves the ground from before and after side by side, for a comparison by
//! eye.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example levels_look -- [PRESET...]
//! ```
//!
//! A preset is `compress`, `expand`, or `plateau`, and all three are drawn if
//! none is given. The picture is `target/levels-look/levels.png`, with one
//! row for each preset. Each row shows the ground before, the ground after,
//! and a profile across the middle of the area: gray before and red after.
//! The area is a disk of 220 km radius. The variables set the settings: `LOW`
//! and `HIGH` in meters, `FEATHER` in km (50), and `SEED` for the ground (1).
//! `OUT` sets the path.
//!
//! With the variable `SEA` set, the ground is the real sea floor of three
//! GEBCO regions: the Mid-Atlantic Ridge, the seamounts near the East Pacific
//! Rise, and the Manihiki Plateau. The picture is
//! `target/levels-look/sea.png`, with one row for each region and preset. The
//! GEBCO regions go to `target/gebco/look`, and `curl` fetches each region
//! that is not there yet.

use std::path::{Path, PathBuf};
use std::process::Command;

use image::{Rgb, RgbImage};
use vale_terrain::math::{V3, dir_to_lonlat, lonlat_to_dir};
use vale_terrain::{
    Elevation, Heightmap, Levels, LevelsArea, LevelsPreset, LevelsSettings, LevelsTop, Limits,
};

const WORLD_KM: f64 = 6371.0;
const N: usize = 4096;
/// The half-width of the picture, and the radius of the area, in km.
const HALF_KM: f64 = 330.0;
const RADIUS_KM: f64 = 220.0;
const PX: usize = 440;
/// The GEBCO regions: the name, and the center as a longitude and a latitude.
const REGIONS: [(&str, f64, f64); 3] = [
    ("mar", -45.0, 26.5),
    ("epr", -105.35, 11.6),
    ("manihiki", -161.0, -11.0),
];
const PRESETS: [(&str, LevelsPreset); 3] = [
    ("compress", LevelsPreset::Compress),
    ("expand", LevelsPreset::Expand),
    ("plateau", LevelsPreset::Plateau),
];

/// The ground of a picture, and the heights at the top and the bottom of its
/// profile, in meters.
struct Scene {
    map: Heightmap,
    top: f64,
    floor: f64,
}

fn var(key: &str) -> Option<f64> {
    std::env::var(key).ok().and_then(|v| v.parse().ok())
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

fn tint(m: f64, sea: bool) -> [f64; 3] {
    if m < 0.0 && sea {
        let t = ((m + 6000.0) / 6000.0).clamp(0.0, 1.0);
        return [30.0 + 140.0 * t, 60.0 + 140.0 * t, 130.0 + 100.0 * t];
    }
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
fn draw(img: &mut RgbImage, map: &Heightmap, e: &Elevation, (ox, oy): (u32, u32), sea: bool) {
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
            let mut c = tint(m, sea).map(|v| (v * shade).min(255.0));
            let (x, y) = (-HALF_KM + i as f64 * px_km, HALF_KM - j as f64 * px_km);
            if (x.hypot(y) - RADIUS_KM).abs() < px_km * 0.7 {
                c = [0.0; 3];
            }
            img.put_pixel(ox + i as u32, oy + j as u32, Rgb(c.map(|v| v as u8)));
        }
    }
}

/// Draws the profile across the middle, from west to east.
fn profile(img: &mut RgbImage, scene: &Scene, after: &Heightmap, e: &Elevation, o: (u32, u32)) {
    let (top, floor) = (scene.top, scene.floor);
    let y_of = |m: f64| ((top - m) / (top - floor) * (PX - 1) as f64).clamp(0.0, (PX - 1) as f64);
    for j in 0..PX {
        for i in 0..PX {
            img.put_pixel(o.0 + i as u32, o.1 + j as u32, Rgb([255, 255, 255]));
        }
    }
    for k in (floor / 1000.0).ceil() as i32..=(top / 1000.0).floor() as i32 {
        let j = y_of(1000.0 * f64::from(k)) as u32;
        for i in 0..PX as u32 {
            img.put_pixel(o.0 + i, o.1 + j, Rgb([220, 220, 220]));
        }
    }
    let px_km = 2.0 * HALF_KM / PX as f64;
    for (map, c) in [(&scene.map, [120, 120, 120]), (after, [220, 30, 30])] {
        for i in 0..PX {
            let x = -HALF_KM + (i as f64 + 0.5) * px_km;
            let j = y_of(at(map, e, x, 30.0)) as u32;
            for k in 0..2 {
                img.put_pixel(o.0 + i as u32, o.1 + (j + k).min(PX as u32 - 1), Rgb(c));
            }
        }
    }
}

/// The heightmap of the ground of `ground_m`, a function of a place in km.
fn ground(e: &Elevation, ground_m: impl Fn(f64, f64) -> f64) -> Heightmap {
    let mut map = Heightmap::new(N, e.level(0.0));
    let half = (deg(HALF_KM * 1.2).to_radians() * N as f64 * 0.75) as usize;
    for y in N / 2 - half..N / 2 + half {
        for x in N / 2 - half..N / 2 + half {
            let (kx, ky) = km(map.texel_dir(0, x, y));
            map.set(0, x, y, e.level(ground_m(kx, ky)));
        }
    }
    map
}

/// The sea floor of a GEBCO region around a center, with its center at the
/// middle of face 0.
fn sea_floor(e: &Elevation, name: &str, lon: f64, lat: f64) -> Heightmap {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/gebco/look")
        .join(format!("{name}.asc"));
    let stretch = lat.to_radians().cos();
    if !path.exists() {
        fetch(&path, lon, lat, stretch);
    }
    let text = std::fs::read_to_string(&path).unwrap();
    let mut lines = text.lines();
    let head: std::collections::HashMap<String, f64> = (lines.by_ref().take(6))
        .map(|line| {
            let (key, value) = line.split_once(char::is_whitespace).unwrap();
            (key.to_lowercase(), value.trim().parse().unwrap())
        })
        .collect();
    let rows: Vec<Vec<f64>> = lines
        .map(|l| l.split_whitespace().map(|v| v.parse().unwrap()).collect())
        .collect();
    let (nc, nr) = (rows[0].len(), rows.len());
    // The rows of the file run from north to south, with square cells.
    let cell = head["cellsize"];
    ground(e, |x, y| {
        let i = nc as f64 / 2.0 + deg(x) / stretch / cell;
        let j = nr as f64 / 2.0 - deg(y) / cell;
        let (i, j) = (i.clamp(0.0, nc as f64 - 1.0), j.clamp(0.0, nr as f64 - 1.0));
        let (i0, j0) = (i as usize, j as usize);
        let (i1, j1) = ((i0 + 1).min(nc - 1), (j0 + 1).min(nr - 1));
        let (u, v) = (i.fract(), j.fract());
        let north = rows[j0][i0] * (1.0 - u) + rows[j0][i1] * u;
        let south = rows[j1][i0] * (1.0 - u) + rows[j1][i1] * u;
        north * (1.0 - v) + south * v
    })
}

/// Fetches the GEBCO 2020 grid around a center to `path`, with the cells
/// and the size that the example `sea_look` uses.
fn fetch(path: &Path, lon: f64, lat: f64, stretch: f64) {
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let half = 4.25;
    let half_lon = 0.51 * 512.0 * 0.0125 / stretch;
    let url = format!(
        "https://coastwatch.pfeg.noaa.gov/erddap/griddap/GEBCO_2020.esriAscii?\
         elevation%5B({:.3}):3:({:.3})%5D%5B({:.3}):3:({:.3})%5D",
        lat - half,
        lat + half,
        lon - half_lon,
        lon + half_lon
    );
    eprintln!("fetching {url}");
    let part = path.with_extension("part");
    let status = Command::new("curl")
        .args(["-sSf", "--connect-timeout", "30", "-m", "600", "-o"])
        .arg(&part)
        .arg(&url)
        .status()
        .expect("curl");
    assert!(status.success(), "the fetch failed");
    std::fs::rename(&part, path).unwrap();
}

fn main() {
    let sea = std::env::var("SEA").is_ok();
    let names: Vec<String> = std::env::args().skip(1).collect();
    let presets: Vec<LevelsPreset> = (PRESETS.iter())
        .filter(|(name, _)| names.is_empty() || names.iter().any(|n| n == name))
        .map(|&(_, preset)| preset)
        .collect();
    let e = Elevation::default();
    let scenes: Vec<Scene> = if sea {
        REGIONS
            .iter()
            .map(|&(name, lon, lat)| Scene {
                map: sea_floor(&e, name, lon, lat),
                top: 0.0,
                floor: -6000.0,
            })
            .collect()
    } else {
        let seed = var("SEED").unwrap_or(1.0) as u32;
        vec![Scene {
            map: ground(&e, |x, y| ground_m(x, y, seed)),
            top: 7000.0,
            floor: -500.0,
        }]
    };
    let ring: Vec<V3> = (0..96)
        .map(|k| {
            let a = std::f64::consts::TAU * k as f64 / 96.0;
            dir(RADIUS_KM * a.cos(), RADIUS_KM * a.sin())
        })
        .collect();
    let gap = 8u32;
    let px = PX as u32;
    let mut img = RgbImage::from_pixel(
        4 * gap + 3 * px,
        gap + (scenes.len() * presets.len()) as u32 * (px + gap),
        Rgb([60, 60, 60]),
    );
    let rows = scenes
        .iter()
        .flat_map(|s| presets.iter().map(move |p| (s, p)));
    for (row, (scene, &preset)) in rows.enumerate() {
        let (curve, top) = preset.shape();
        let c = Levels::new(
            LevelsArea {
                rings: vec![ring.clone()],
                anchor: dir(0.0, 0.0),
                settings: LevelsSettings {
                    low_m: var("LOW"),
                    top: var("HIGH").map_or(top, LevelsTop::Meters),
                    feather_km: var("FEATHER").unwrap_or(50.0),
                    curve,
                    ..LevelsSettings::default()
                },
                world_km: WORLD_KM,
                limits: Limits::default(),
            },
            &scene.map,
        );
        let mut after = scene.map.snapshot();
        after.begin_stroke();
        after.lay_levels(&c, None);
        after.end_stroke();
        let oy = gap + row as u32 * (px + gap);
        draw(&mut img, &scene.map, &e, (gap, oy), sea);
        draw(&mut img, &after, &e, (2 * gap + px, oy), sea);
        profile(&mut img, scene, &after, &e, (3 * gap + 2 * px, oy));
    }
    let out = std::env::var("OUT").map_or_else(
        |_| {
            Path::new(env!("CARGO_MANIFEST_DIR"))
                .join("../../target/levels-look")
                .join(if sea { "sea.png" } else { "levels.png" })
        },
        PathBuf::from,
    );
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    img.save(&out).unwrap();
    eprintln!("{}", out.display());
}
