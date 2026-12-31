//! Pictures of the Smooth brush: the ground before the stroke and after it.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example smooth_look -- [seed=1] [radius=120] [flow=0.5] [strokes=1] [ground=land] [zoom=1] [name=look] [real=<png>]
//! ```
//!
//! The stroke goes from west to east through the middle. `radius` is the
//! radius of the brush in texels, and `flow` is the pen pressure. `ground` is
//! `land` for rough hills, or `peaks` for flat ground with some sharp peaks.
//! With `real`, the ground has the heights of a 16-bit picture of 760 by 640
//! pixels, in meters plus 1000. `zoom` makes a near view of the middle. The
//! pictures go to `target/smooth-look`.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;

use image::{Rgb, RgbImage};
use vale_terrain::{Elevation, Heightmap, Mode, Stamp, TexelRect, face_dir, unwarp};

const N: usize = 8192;
/// The size of the picture in texels.
const WIDE: usize = 760;
const HIGH: usize = 640;
/// The app puts a stamp at each step of this part of the radius, and a stamp
/// gets this part of the flow.
const SPACING: f64 = 0.12;
const RATE: f64 = 0.3;

fn hash(x: i64, y: i64, seed: u64) -> f64 {
    let mut h = seed
        .wrapping_mul(0x9e37_79b9_7f4a_7c15)
        .wrapping_add((x as u64).wrapping_mul(0xbf58_476d_1ce4_e5b9))
        .wrapping_add((y as u64).wrapping_mul(0x94d0_49bb_1331_11eb));
    h = (h ^ (h >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
    h = (h ^ (h >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
    ((h ^ (h >> 31)) >> 11) as f64 / (1u64 << 53) as f64
}

/// Gradient noise, from about -1 to 1.
fn noise(x: f64, y: f64, seed: u64) -> f64 {
    let (i, j) = (x.floor(), y.floor());
    let (u, v) = (x - i, y - j);
    let at = |a: f64, b: f64| {
        let (s, c) = (hash((i + a) as i64, (j + b) as i64, seed) * TAU).sin_cos();
        c * (u - a) + s * (v - b)
    };
    let s = |t: f64| t * t * t * (t * (t * 6.0 - 15.0) + 10.0);
    let top = at(0.0, 0.0) + (at(1.0, 0.0) - at(0.0, 0.0)) * s(u);
    let low = at(0.0, 1.0) + (at(1.0, 1.0) - at(0.0, 1.0)) * s(u);
    (top + (low - top) * s(v)) * 1.5
}

/// Rough hills with sharp crests, in meters.
fn land(x: f64, y: f64, seed: u64) -> f64 {
    let crests: f64 = (0..6u32)
        .map(|o| {
            let (s, c) = (0.6 + 1.3 * f64::from(o)).sin_cos();
            let f = f64::from(1 << o) / 150.0;
            let (x, y) = ((x * c - y * s) * f, (x * s + y * c) * f);
            (1.0 - 2.0 * noise(x, y, seed * 1000 + u64::from(o)).abs()) / f64::from(1 << o)
        })
        .sum();
    900.0 + 600.0 * crests
}

/// Flat ground with a sharp peak in some of the squares of a wide grid.
fn peaks(x: f64, y: f64, seed: u64) -> f64 {
    const CELL: f64 = 130.0;
    let (i, j) = ((x / CELL).floor(), (y / CELL).floor());
    let at = |k: u64| hash(i as i64, j as i64, seed * 1000 + k);
    let (px, py) = (0.2 + 0.6 * at(1), 0.2 + 0.6 * at(2));
    let d = (x - (i + px) * CELL).hypot(y - (j + py) * CELL);
    400.0 + 2400.0 * (1.0 - d / (6.0 + 8.0 * at(3))).max(0.0)
}

const STOPS: [(f64, [f64; 3]); 7] = [
    (0.0, [70.0, 140.0, 100.0]),
    (400.0, [130.0, 180.0, 110.0]),
    (900.0, [215.0, 215.0, 140.0]),
    (1500.0, [215.0, 170.0, 110.0]),
    (2200.0, [170.0, 120.0, 95.0]),
    (3000.0, [190.0, 180.0, 180.0]),
    (4200.0, [250.0, 250.0, 250.0]),
];

fn color(m: f64) -> [f64; 3] {
    let k = STOPS
        .partition_point(|s| s.0 <= m)
        .clamp(1, STOPS.len() - 1);
    let ((a, low), (b, high)) = (STOPS[k - 1], STOPS[k]);
    let t = ((m - a) / (b - a)).clamp(0.0, 1.0);
    std::array::from_fn(|c| low[c] + (high[c] - low[c]) * t)
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = |key: &str| {
        args.iter()
            .find_map(|a| a.strip_prefix(key)?.strip_prefix('='))
    };
    let value = |key: &str, other: f64| text(key).and_then(|v| v.parse().ok()).unwrap_or(other);
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/smooth-look");
    std::fs::create_dir_all(&out).unwrap();
    let name = text("name").unwrap_or("look");
    let zoom = value("zoom", 1.0) as usize;
    let seed = value("seed", 1.0) as u64;
    let radius = value("radius", 120.0);

    let real = text("real").map(|path| image::open(path).unwrap().into_luma16());
    let height = |x: f64, y: f64| match (&real, text("ground")) {
        (Some(real), _) => {
            let x = x.clamp(0.0, f64::from(real.width() - 1)) as u32;
            let y = y.clamp(0.0, f64::from(real.height() - 1)) as u32;
            f64::from(real.get_pixel(x, y).0[0]) - 1000.0
        }
        (None, Some("peaks")) => peaks(x, y, seed),
        _ => land(x, y, seed),
    };

    // The rows of face 0 go north, and those of the pictures go south.
    let first = [(N - WIDE) / 2, (N - HIGH) / 2];
    let e = Elevation::default();
    let mut map = Heightmap::new(N, e.level(0.0));
    const PAD: usize = 300;
    let rect = TexelRect {
        x0: first[0] - PAD,
        y0: first[1] - PAD,
        x1: first[0] + WIDE + PAD,
        y1: first[1] + HIGH + PAD,
    };
    let levels: Vec<u16> = (rect.y0..rect.y1)
        .flat_map(|y| (rect.x0..rect.x1).map(move |x| (x, y)))
        .map(|(x, y)| {
            let x = x as f64 - first[0] as f64;
            let y = (first[1] + HIGH - 1) as f64 - y as f64;
            e.level(height(x, y))
        })
        .collect();
    map.store_rect(0, rect, &levels);

    let save = |map: &Heightmap, part: &str| {
        let at = |x: usize, y: usize| {
            let (x, y) = (x.min(WIDE - 1), y.min(HIGH - 1));
            e.meters(map.get(0, (first[0] + x) as i64, (first[1] + HIGH - 1 - y) as i64))
        };
        let (w, h) = (WIDE / zoom, HIGH / zoom);
        let picture = RgbImage::from_fn(WIDE as u32, HIGH as u32, |x, y| {
            let x = (WIDE - w) / 2 + x as usize / zoom;
            let y = (HIGH - h) / 2 + y as usize / zoom;
            let gx = (at(x + 1, y) - at(x.saturating_sub(1), y)) / 180.0;
            let gy = (at(x, y + 1) - at(x, y.saturating_sub(1))) / 180.0;
            let light = (0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt();
            let shade = 1.0 + 1.1 * (light.clamp(0.0, 1.0) - 0.63);
            Rgb(color(at(x, y)).map(|c| (c * shade).clamp(0.0, 255.0) as u8))
        });
        let path = out.join(format!("{name}-{part}.png"));
        picture.save(&path).unwrap();
        println!("{}", path.display());
    };
    save(&map, "start");

    let flat = |p: f64| unwarp((p + 0.5) / N as f64 * 2.0 - 1.0);
    let steps = (WIDE as f64 / (SPACING * radius)).ceil() as usize;
    for _ in 0..value("strokes", 1.0) as usize {
        for k in 0..=steps {
            let x = first[0] as f64 + (k as f64 * SPACING * radius);
            map.stamp(&Stamp {
                center: face_dir(0, flat(x), flat((first[1] + HIGH / 2) as f64)),
                radius: radius * FRAC_PI_2 / N as f64,
                hardness: 0.5,
                flow: value("flow", 0.5) * RATE,
                mode: Mode::Smooth,
                level: 0,
                strength: 0.0,
                lower: 0.0,
                talus: 0.0,
                scale: 0.0,
                seed: 0,
                motion: [0.0; 3],
                ridged: false,
                invert: false,
                relief: 0.0,
                grain: 0.0,
                channel: Default::default(),
                inlet: Default::default(),
                irregularity: 0.0,
                shape: Default::default(),
                profile: None,
                limits: Default::default(),
            });
        }
    }
    save(&map, "smooth");
}
