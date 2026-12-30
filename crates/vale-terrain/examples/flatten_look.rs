//! Pictures of the flatten brush: hilly ground, the ground after a flat
//! stroke, and the ground after a rough stroke.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example flatten_look -- [seeds=3] [level=200] [roughness=100] [scale=100] [radius=170] [passes=1] [zoom=1] [relief=1] [name=look]
//! ```
//!
//! Each row is one seed. `level` and `roughness` are in meters, and `scale`
//! and `radius` are in kilometers. `zoom` makes a near view of the middle.
//! `relief` makes the slopes of the shade steeper. The picture goes to
//! `target/flatten-look`.

use std::path::PathBuf;

use image::{Rgb, RgbImage};
use vale_terrain::{
    ChannelShape, Elevation, Heightmap, Inlet, Limits, Mode, Stamp, face_dir, unwarp,
};

const N: usize = 8192;
const WORLD_KM: f64 = 6371.0;
/// The size of one picture of the row in texels, and the gap between two.
const WIDE: usize = 560;
const HIGH: usize = 420;
const GAP: usize = 8;

/// The colors of the heights in meters.
const RAMP: [(f64, [f64; 3]); 9] = [
    (-6000.0, [12.0, 30.0, 80.0]),
    (-200.0, [70.0, 130.0, 185.0]),
    (-0.2, [150.0, 200.0, 225.0]),
    (0.0, [60.0, 125.0, 85.0]),
    (200.0, [120.0, 165.0, 95.0]),
    (500.0, [205.0, 200.0, 125.0]),
    (1000.0, [190.0, 145.0, 95.0]),
    (1800.0, [140.0, 100.0, 80.0]),
    (3500.0, [245.0, 245.0, 245.0]),
];

fn color(m: f64) -> [f64; 3] {
    let k = RAMP.partition_point(|s| s.0 <= m).clamp(1, RAMP.len() - 1);
    let ((a, from), (b, to)) = (RAMP[k - 1], RAMP[k]);
    let t = ((m - a) / (b - a)).clamp(0.0, 1.0);
    std::array::from_fn(|c| from[c] + (to[c] - from[c]) * t)
}

/// The place of a texel of the picture on the sphere.
fn dir(x: f64, y: f64) -> [f64; 3] {
    let flat =
        |p: f64, side: usize| unwarp((p + (N - side) as f64 / 2.0 + 0.5) / N as f64 * 2.0 - 1.0);
    face_dir(0, flat(x, WIDE), flat(y, HIGH))
}

fn stamp(mode: Mode, center: [f64; 3], radius_km: f64, seed: u32) -> Stamp {
    Stamp {
        center,
        radius: radius_km / WORLD_KM,
        hardness: 0.3,
        flow: 1.0,
        mode,
        level: 0,
        strength: 0.0,
        lower: 0.0,
        talus: 0.0,
        scale: 0.0,
        seed,
        motion: [0.0; 3],
        ridged: false,
        invert: false,
        relief: 0.0,
        grain: 0.0,
        channel: ChannelShape::default(),
        inlet: Inlet::default(),
        limits: Limits::default(),
    }
}

/// Hills around `mean` meters.
fn hills(mean: f64, seed: u32) -> Heightmap {
    let e = Elevation::default();
    let mut map = Heightmap::new(N, e.level(mean));
    let size = 900.0 / e.meters_per_level();
    map.stamp(&Stamp {
        hardness: 1.0,
        strength: size,
        lower: size,
        scale: 260.0 / WORLD_KM,
        ..stamp(Mode::Noise, dir(280.0, 210.0), 900.0, seed + 1000)
    });
    map
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = |key: &str| {
        args.iter()
            .find_map(|a| a.strip_prefix(key)?.strip_prefix('='))
    };
    let value = |key: &str, other: f64| text(key).and_then(|v| v.parse().ok()).unwrap_or(other);
    let seeds = value("seeds", 3.0) as usize;
    let zoom = value("zoom", 1.0) as usize;
    let level_m = value("level", 200.0);
    let relief = value("relief", 1.0) * 0.012;
    let e = Elevation::default();
    let level = e.level(level_m);
    let size = value("roughness", 100.0) / e.meters_per_level();
    // The target stays on its side of sea level, as in the app.
    let above = f64::from(level) - f64::from(e.sea_level());
    let (rise, drop) = if above >= 0.0 {
        (size, size.min(above))
    } else {
        (size.min(-above - 1.0), size)
    };

    let (wide, high) = (3 * (WIDE + GAP) - GAP, seeds * (HIGH + GAP) - GAP);
    let mut picture = RgbImage::from_pixel(wide as u32, high as u32, Rgb([255; 3]));
    for row in 0..seeds {
        let seed = row as u32 + 1;
        for (column, noise) in [None, Some((0.0, 0.0)), Some((rise, drop))]
            .into_iter()
            .enumerate()
        {
            let mut map = hills(level_m + 500.0, seed);
            if let Some((strength, lower)) = noise {
                let radius = value("radius", 170.0);
                let bend = f64::from(seed) * 1.7;
                for _ in 0..value("passes", 1.0) as usize {
                    for i in 0..=36 {
                        let t = f64::from(i) / 36.0;
                        let x = WIDE as f64 * (0.22 + 0.56 * t);
                        let y = HIGH as f64 * (0.5 + 0.14 * (5.0 * t + bend).sin());
                        map.stamp(&Stamp {
                            // The flow of a mouse at the default rate.
                            flow: 0.15,
                            level,
                            strength,
                            lower,
                            scale: value("scale", 100.0) / WORLD_KM,
                            ..stamp(Mode::Flatten, dir(x, y), radius, seed)
                        });
                    }
                }
            }
            let (x0, y0) = ((N - WIDE) / 2, (N - HIGH) / 2);
            let at = |x: usize, y: usize| {
                let (x, y) = (x.min(WIDE - 1) + x0, y.min(HIGH - 1) + y0);
                e.meters(map.get(0, x as i64, y as i64))
            };
            for y in 0..HIGH {
                for x in 0..WIDE {
                    // The rows of the face go north.
                    let px = (WIDE - WIDE / zoom) / 2 + x / zoom;
                    let py = HIGH - 1 - ((HIGH - HIGH / zoom) / 2 + y / zoom);
                    let gx = (at(px + 1, py) - at(px.saturating_sub(1), py)) * relief;
                    let gy = (at(px, py + 1) - at(px, py.saturating_sub(1))) * relief;
                    // The light comes from the northwest.
                    let light = (0.55 * gx - 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt();
                    let shade = 1.0 + 0.9 * (light.clamp(0.0, 1.0) - 0.63);
                    let rgb = color(at(px, py)).map(|c| (c * shade).clamp(0.0, 255.0) as u8);
                    let left = column * (WIDE + GAP) + x;
                    let top = row * (HIGH + GAP) + y;
                    picture.put_pixel(left as u32, top as u32, Rgb(rgb));
                }
            }
        }
    }
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/flatten-look");
    std::fs::create_dir_all(&out).unwrap();
    let path = out.join(format!("{}.png", text("name").unwrap_or("look")));
    picture.save(&path).unwrap();
    println!("{}", path.display());
}
