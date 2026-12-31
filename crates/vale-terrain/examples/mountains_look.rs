//! Pictures of the rock of the Mountains mode: the shaded ground, the rock at
//! the surface, and a section across the range.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example mountains_look -- [seed=1] [parts=all] [over=plain] [shape=arc] [height=3000] [detail=1] [zoom=1] [at=0.5] [name=look] [real=<png>]
//! ```
//!
//! `parts` is `none` for the land with no Mountains stroke, `today` for the
//! brush of the app, `all`, `rock` for the rock with
//! no change of the ground, or a list with commas of `flood`, `climb`, `hill`,
//! and `erosion`. The name of a part with a number sets its strength, for
//! example `flood=0.4`, and `lift=1` sets the lift of the older layers. With
//! `keep`, plain rock gets no layers. With `over=folds`, a Folds belt is there
//! before the stroke.
//!
//! With `particles`, particles of water cut the valleys. `size` and `bends`
//! are factors on the width and the turns of their rivers, and `draft` makes
//! the quick version that shows while the user paints. `plateau`, `basins`,
//! `variance`, and `divide` are the settings of the brush.
//!
//! `shape` is `arc`, `round`, or `narrow`. `zoom` makes a near view, and `at`
//! is its place along the range, from 0 to 1. The section goes across the
//! range there. With `real`, the command draws the heights of a 16-bit
//! picture (meters plus 1000) with the same shade, and it does nothing else.
//! A second picture has the heights in strong colors with no shade. The
//! pictures go to `target/mountains-look`.

use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;
use std::time::Instant;

use image::{Rgb, RgbImage};
use vale_terrain::{
    CoarseHeights, Elevation, Erosion, FOLDS_ASYMMETRY, FOLDS_EROSION, FOLDS_FOLD_M,
    FOLDS_HEIGHT_M, FOLDS_INTENSITY, FOLDS_LENGTH, FoldsSpec, FoldsStroke, Heightmap, Mode,
    MountainArea, MountainRock, MountainWater, Mountains, ParticleSettings, ROCK_LIFT_KM,
    RockReader, Taper, TexelRect, WindowHeights, erode_mountains, face_dir, mountains_window,
    unwarp,
};

const N: usize = 8192;
const WORLD_KM: f64 = 6371.0;
/// The size of a picture, in pixels. At a zoom of 1, a pixel is one texel.
const WIDE: usize = 900;
const HIGH: usize = 480;
const SECTION: usize = 240;
const GAP: usize = 8;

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

/// The land before the stroke, in meters.
fn ground_m(x: f64, y: f64, seed: u64) -> f64 {
    let fractal: f64 = (0..6)
        .map(|o| {
            let (s, c) = (0.6 + 1.3 * f64::from(o)).sin_cos();
            let f = f64::from(1 << o) / 340.0;
            let (x, y) = ((x * c - y * s) * f, (x * s + y * c) * f);
            noise(x, y, seed * 1000 + o as u64) / f64::from(1 << o)
        })
        .sum();
    (320.0 + 190.0 * fractal).max(20.0)
}

const HARDNESS: [[f64; 3]; 6] = [
    [250.0, 228.0, 140.0],
    [240.0, 170.0, 80.0],
    [205.0, 150.0, 125.0],
    [150.0, 175.0, 190.0],
    [85.0, 160.0, 215.0],
    [70.0, 75.0, 165.0],
];
const PLAIN: [f64; 3] = [165.0, 165.0, 160.0];

fn rock_color(hardness: Option<f64>) -> [f64; 3] {
    hardness.map_or(PLAIN, |h| {
        let t = (h * 5.0).clamp(0.0, 4.999);
        let (k, t) = (t as usize, t.fract());
        std::array::from_fn(|c| HARDNESS[k][c] + (HARDNESS[k + 1][c] - HARDNESS[k][c]) * t)
    })
}

/// The gray shade of a place, or the sea.
fn shade(at: &dyn Fn(usize, usize) -> f64, x: usize, y: usize) -> f64 {
    let slope = |a: f64, b: f64| (a.max(0.0) - b.max(0.0)) * 9.0 / 2440.0;
    let gx = slope(at(x + 1, y), at(x.saturating_sub(1), y));
    let gy = slope(at(x, y + 1), at(x, y.saturating_sub(1)));
    let light = (0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt();
    40.0 + 205.0 * light.clamp(0.0, 1.0)
}

fn gray(at: &dyn Fn(usize, usize) -> f64, x: usize, y: usize) -> [f64; 3] {
    if at(x, y) <= 0.0 {
        [120.0, 150.0, 185.0]
    } else {
        [shade(at, x, y); 3]
    }
}

/// The colors of the heights, from 0 m up in equal steps of `RAMP_M` meters.
const RAMP: [[f64; 3]; 9] = [
    [20.0, 10.0, 60.0],
    [40.0, 70.0, 200.0],
    [0.0, 165.0, 215.0],
    [20.0, 190.0, 90.0],
    [215.0, 225.0, 40.0],
    [255.0, 150.0, 0.0],
    [220.0, 30.0, 30.0],
    [150.0, 0.0, 110.0],
    [255.0, 255.0, 255.0],
];
const RAMP_M: f64 = 450.0;

/// The color of a height, with no shade.
fn height_color(m: f64) -> Rgb<u8> {
    if m <= 0.0 {
        return Rgb([0; 3]);
    }
    let t = (m / RAMP_M).min(RAMP.len() as f64 - 1.001);
    let (k, t) = (t as usize, t.fract());
    Rgb(std::array::from_fn(|c| {
        (RAMP[k][c] + (RAMP[k + 1][c] - RAMP[k][c]) * t) as u8
    }))
}

/// The middle line of the range at a part of its length, in texels of the
/// picture, and the half-width of the range there.
fn axis(shape: &str, seed: u64, t: f64) -> (f64, f64, f64) {
    let (long, wide, bend) = match shape {
        "arc" => (330.0, 88.0, 150.0),
        "narrow" => (330.0, 42.0, 60.0),
        "round" => (190.0, 175.0, 0.0),
        _ => panic!("the shape is arc, round, or narrow"),
    };
    let u = 2.0 * t - 1.0;
    let r = |k: i64| 2.0 * hash(k, 3, seed * 77) - 1.0;
    let wave = 22.0 * r(1) * (4.0 * u + 3.0 * r(2)).sin();
    let turn = 40.0 * r(3) * u;
    let half = wide * (1.0 + 0.25 * noise(3.0 * t, 0.5, seed * 31)) * (1.0 - u.powi(4)).sqrt();
    (
        WIDE as f64 / 2.0 + long * u,
        HIGH as f64 / 2.0 + bend * (u * u - 0.35) + wave + turn,
        half,
    )
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = |key: &str| {
        args.iter()
            .find_map(|a| a.strip_prefix(key)?.strip_prefix('='))
    };
    let value = |key: &str, other: f64| text(key).and_then(|v| v.parse().ok()).unwrap_or(other);
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/mountains-look");
    std::fs::create_dir_all(&out).unwrap();
    let name = text("name").unwrap_or("look");
    if let Some(real) = text("real") {
        let real = image::open(real).unwrap().into_luma16();
        let (w, h) = real.dimensions();
        let at = |x: usize, y: usize| {
            let (x, y) = ((x as u32).min(w - 1), (y as u32).min(h - 1));
            f64::from(real.get_pixel(x, y).0[0]) - 1000.0
        };
        let picture = RgbImage::from_fn(w, h, |x, y| {
            Rgb(gray(&at, x as usize, y as usize).map(|c| c as u8))
        });
        picture.save(out.join(format!("{name}.png"))).unwrap();
        let heights = RgbImage::from_fn(w, h, |x, y| height_color(at(x as usize, y as usize)));
        heights
            .save(out.join(format!("{name}-heights.png")))
            .unwrap();
        return;
    }
    let seed = value("seed", 1.0) as u64;
    let shape = text("shape").unwrap_or("arc");
    let parts = text("parts").unwrap_or("all");
    let zoom = value("zoom", 1.0);
    let part = |name: &str| parts == "all" || parts.split(',').any(|p| p == name);
    let full = MountainRock::default();
    let on = |name: &str, amount: f64| {
        if part(name) { value(name, amount) } else { 0.0 }
    };
    let trial = (parts != "today" && parts != "none").then(|| MountainRock {
        lay: !args.iter().any(|a| a == "keep"),
        flood: on("flood", full.flood),
        climb: on("climb", full.climb),
        hill: on("hill", full.hill),
        lift: value("lift", full.lift),
    });

    let first = [(N - WIDE) / 2, (N - HIGH) / 2];
    let dir = |x: f64, y: f64| {
        let flat = |p: f64| unwarp((p + 0.5) / N as f64 * 2.0 - 1.0);
        face_dir(0, flat(first[0] as f64 + x), flat(first[1] as f64 + y))
    };
    let e = Elevation::default();
    let mut map = Heightmap::new(N, e.level(300.0));
    const PAD: usize = 200;
    let rect = TexelRect {
        x0: first[0] - PAD,
        y0: first[1] - PAD,
        x1: first[0] + WIDE + PAD,
        y1: first[1] + HIGH + PAD,
    };
    let levels: Vec<u16> = (rect.y0..rect.y1)
        .flat_map(|y| (rect.x0..rect.x1).map(move |x| (x, y)))
        .map(|(x, y)| {
            let (x, y) = (x as f64 - first[0] as f64, y as f64 - first[1] as f64);
            e.level(ground_m(x, y, seed))
        })
        .collect();
    map.store_rect(0, rect, &levels);
    map.set_rock_detail(Some(value("detail", 1.0) as usize));
    if text("over") == Some("folds") {
        folds(&mut map, seed, dir, shape);
    }

    let side = |sign: f64| {
        (0..=60).map(move |k| {
            let t = f64::from(k) / 60.0;
            let (x, y, half) = axis(shape, seed, t);
            (x, y + sign * half)
        })
    };
    let ring: Vec<[f64; 3]> = (side(-1.0))
        .chain(side(1.0).collect::<Vec<_>>().into_iter().rev())
        .map(|(x, y)| dir(x, y))
        .collect();
    let (ax, ay, _) = axis(shape, seed, 0.1);
    let area = MountainArea {
        rings: vec![ring],
        anchor: dir(ax, ay),
        height_m: value("height", 3000.0),
        world_km: WORLD_KM,
        seed: seed as u32,
        limits: Default::default(),
        plateau: value("plateau", 0.0),
        basins: value("basins", 0.0),
        valleys: 0.3,
        variance: value("variance", 0.5),
        divide: value("divide", 0.5),
        rock: None,
        water: (args.iter().any(|a| a == "particles")).then(|| {
            let d = ParticleSettings::default();
            MountainWater {
                settings: ParticleSettings {
                    width_km: d.width_km * value("size", 1.0) as f32,
                    turn_km: d.turn_km * value("bends", 1.0) as f32,
                    ..d
                },
                draft: args.iter().any(|a| a == "draft"),
            }
        }),
    };
    let mut times = Vec::new();
    let begin = Instant::now();
    let mountains = match trial {
        Some(trial) => Mountains::with_rock(area, &map, None, trial),
        None => Mountains::new(area, &map),
    };
    times.push(("the network", begin.elapsed()));
    map.begin_stroke_with(Mode::Mountains.rock_rule(), seed, ROCK_LIFT_KM / WORLD_KM);
    let begin = Instant::now();
    let before = map.snapshot();
    if parts != "none" {
        map.mountains(&mountains);
    }
    times.push(("the ground", begin.elapsed()));
    if trial.is_some() {
        let begin = Instant::now();
        let rock = mountains.rock(&before, &map);
        times.push(("the rock", begin.elapsed()));
        map.set_rock(rock);
    }
    if trial.is_some() && part("erosion") {
        let begin = Instant::now();
        let window = mountains_window(&mountains, N);
        let mut erosion = Erosion::window_alone(&WindowHeights::new(&before, window));
        erosion.set_rock(map.rock().cloned());
        let step = erode_mountains(&mut erosion, &mountains, value("erosion", 0.5));
        map.erode(&step);
        times.push(("the erosion", begin.elapsed()));
        map.set_rock(mountains.rock(&before, &map));
    }
    let begin = Instant::now();
    map.end_stroke();
    times.push(("the end of the stroke", begin.elapsed()));
    for (what, time) in times {
        println!("{what}: {:.0} ms", 1e3 * time.as_secs_f64());
    }

    // The place of a pixel. The rows of the picture go south.
    let near = value("at", 0.5);
    let (mx, my, half) = axis(shape, seed, near);
    let (mx, my) = if zoom > 1.0 {
        (mx, my)
    } else {
        (WIDE as f64 / 2.0, HIGH as f64 / 2.0)
    };
    let at_pixel = |x: usize, y: usize| {
        (
            mx + (x as f64 - WIDE as f64 / 2.0) / zoom,
            my + (y as f64 - HIGH as f64 / 2.0) / zoom,
        )
    };
    let meters_at = |x: f64, y: f64| {
        let (fx, fy) = (first[0] as f64 + x, first[1] as f64 + y);
        let (i, j) = (fx.floor(), fy.floor());
        let at = |a: i64, b: i64| e.meters(map.get(0, i as i64 + a, j as i64 + b));
        let (tx, ty) = (fx - i, fy - j);
        (at(0, 0) * (1.0 - tx) + at(1, 0) * tx) * (1.0 - ty)
            + (at(0, 1) * (1.0 - tx) + at(1, 1) * tx) * ty
    };
    // The slopes of a near view are those of the whole view.
    let at = |x: usize, y: usize| {
        let (x, y) = at_pixel(x, y);
        meters_at(x, y) * zoom
    };
    let heights = RgbImage::from_fn(WIDE as u32, HIGH as u32, |x, y| {
        let (x, y) = at_pixel(x as usize, y as usize);
        height_color(meters_at(x, y))
    });
    heights
        .save(out.join(format!("{name}-{seed}-heights.png")))
        .unwrap();
    let rock = map.rock().unwrap();
    let hardness = |kind: u8| rock.types().get(&kind).copied();
    let mut reader = RockReader::default();
    let dirs: Vec<[f64; 3]> = (0..WIDE * HIGH)
        .map(|k| {
            let (x, y) = at_pixel(k % WIDE, k / WIDE);
            dir(x, y)
        })
        .collect();
    let tops: Vec<Option<f64>> = (reader.pieces(rock, &dirs).iter())
        .map(|pieces| hardness(pieces.first()?.0))
        .collect();
    let high = 2 * (HIGH + GAP) + SECTION;
    let mut picture = RgbImage::from_pixel(WIDE as u32, high as u32, Rgb([255; 3]));
    for (k, top) in tops.iter().enumerate() {
        let (x, y) = (k % WIDE, k / WIDE);
        let put = |c: [f64; 3]| Rgb(c.map(|c| c.clamp(0.0, 255.0) as u8));
        picture.put_pixel(x as u32, y as u32, put(gray(&at, x, y)));
        let light = 0.35 + 0.9 * shade(&at, x, y) / 255.0;
        let color = rock_color(*top).map(|c| c * light);
        picture.put_pixel(x as u32, (y + HIGH + GAP) as u32, put(color));
    }
    // The section goes across the range, from the north to the south.
    let (sx, sy, _) = axis(shape, seed, near);
    let dirs: Vec<([f64; 3], f64)> = (0..WIDE)
        .map(|k| {
            let y = sy + (k as f64 / WIDE as f64 - 0.5) * 2.0 * (half + 25.0);
            (dir(sx, y), meters_at(sx, y))
        })
        .collect();
    let only: Vec<[f64; 3]> = dirs.iter().map(|d| d.0).collect();
    const TOP_M: f64 = 4500.0;
    for (x, (pieces, (_, ground))) in reader.pieces(rock, &only).iter().zip(&dirs).enumerate() {
        // The rock of a cell is as high as its own ground.
        let mut bottom = match pieces.iter().map(|p| f64::from(p.1)).sum::<f64>() {
            0.0 => *ground,
            sum => sum,
        };
        let ground = &bottom.clone();
        let mut kinds: Vec<(f64, Option<f64>)> = Vec::new();
        for &(kind, thick) in pieces {
            bottom -= f64::from(thick);
            kinds.push((bottom, hardness(kind)));
        }
        for y in 0..SECTION {
            let z = TOP_M * (1.0 - (y as f64 + 0.5) / SECTION as f64);
            let color = if z > *ground {
                [235.0, 240.0, 246.0]
            } else {
                let kind = kinds.iter().find(|k| k.0 <= z).or(kinds.last());
                rock_color(kind.and_then(|k| k.1))
            };
            let y = 2 * (HIGH + GAP) + y;
            picture.put_pixel(x as u32, y as u32, Rgb(color.map(|c| c as u8)));
        }
    }
    let path = out.join(format!("{name}-{seed}.png"));
    picture.save(&path).unwrap();
    println!("{}", path.display());
}

/// A stroke of the Folds mode along the range.
fn folds(map: &mut Heightmap, seed: u64, dir: impl Fn(f64, f64) -> [f64; 3], shape: &str) {
    let spec = FoldsSpec {
        radius: 110.0 * FRAC_PI_2 / N as f64,
        intensity: FOLDS_INTENSITY,
        length: FOLDS_LENGTH,
        skew: 0.0,
        asymmetry: FOLDS_ASYMMETRY,
        height_m: FOLDS_HEIGHT_M,
        fold_m: FOLDS_FOLD_M,
        erosion: FOLDS_EROSION,
        seed: seed as u32,
        taper: Taper::ROUND,
        rock: vale_terrain::RockSet::default(),
        limits: Default::default(),
        rain: Default::default(),
        channel: Default::default(),
    };
    let mut stroke = FoldsStroke::new(spec, map.snapshot(), CoarseHeights::new(map));
    for k in 0..=60 {
        let (x, y, _) = axis(shape, seed, 0.06 + 0.88 * f64::from(k) / 60.0);
        stroke.push(dir(x, y));
    }
    stroke.end();
    while let Some(parts) = stroke.step() {
        for (face, rect, levels) in parts {
            map.store_rect(face, rect, &levels);
        }
    }
    map.set_rock(stroke.rock());
}
