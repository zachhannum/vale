//! Pictures of the rock layers after many strokes, for the review of the look.
//!
//! Each picture has three islands with their own seeds, from strokes of one
//! brush that overlap and then Erode. The map has the rock at the surface, and
//! below it is a section through its middle. The argument is the brush:
//! `range`, `uplift`, or `mountains`. Mountains takes some minutes. The
//! pictures are in `target/rock-look`.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example rock_strokes -- range
//! ```

use std::path::Path;

use image::{Rgb, RgbImage};
use vale_terrain::math::V3;
use vale_terrain::{
    ChannelShape, Elevation, ErodeBrush, Erosion, Heightmap, Inlet, Limits, Mode, MountainArea,
    Mountains, ROCK_LIFT_KM, RangeLine, RangeSpec, RockMap, Stamp, Window, WindowHeights,
    erode_mountains, erode_range, face_dir, mountains_window,
};

/// A texel is about 1.2 km on a world of the size of the Earth.
const N: usize = 8192;
const KM: f64 = 1.0 / 6371.0;

/// The size of one picture, in pixels. A pixel is one texel.
const WIDE: usize = 780;
const HIGH: usize = 330;
/// The space around a picture.
const GAP: usize = 8;

/// A place in km from the middle of the picture.
fn place(x: f64, y: f64) -> V3 {
    face_dir(0, (x * KM).tan(), (y * KM).tan())
}

/// Numbers from -1 to 1.
fn random(k: u32, part: u32) -> f64 {
    let h = (k * 5 + part + 1).wrapping_mul(0x9e37_79b9);
    f64::from((h ^ (h >> 15)).wrapping_mul(0x85eb_ca6b) >> 8) / f64::from(1 << 23) - 1.0
}

fn erosion(map: &Heightmap, cell: usize) -> Erosion {
    let window = Window::centered(place(0.0, 0.0), N, cell, 1024 / cell);
    Erosion::window_alone(&WindowHeights::new(map, window))
}

/// The shaded relief of the land.
fn relief(map: &Heightmap, x: usize, y: usize) -> Rgb<u8> {
    let at = |x: usize, y: usize| {
        let texel = |p: usize, size: usize| (N / 2 - size / 2 + p - 1) as i64;
        let level = map.get(0, texel(x, WIDE), texel(y, HIGH));
        map.elevation().meters(level)
    };
    let (x, y) = (x + 1, y + 1);
    if at(x, y) <= 0.0 {
        return Rgb([120, 150, 185]);
    }
    let slope = |a: f64, b: f64| (a.max(0.0) - b.max(0.0)) * 9.0 / 2440.0;
    let gx = slope(at(x + 1, y), at(x - 1, y));
    let gy = slope(at(x, y + 1), at(x, y - 1));
    let light = (0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt();
    Rgb([(40.0 + 205.0 * light.clamp(0.0, 1.0)) as u8; 3])
}

fn range(map: &mut Heightmap, seed: u32, k: u32) {
    let r = |part| random(seed * 100 + k, part);
    let spec = RangeSpec {
        radius: (75.0 + 25.0 * r(0)) * KM,
        height: 700.0 / map.elevation().meters_per_level(),
        spacing: 20.0 * KM,
        uniformity: 0.0,
        seed: seed * 100 + k + 1,
        limits: Limits::default(),
    };
    let mut line = RangeLine::new(spec, N);
    let (cx, cy, turn) = (170.0 * r(1), 45.0 * r(2), 0.5 * r(3));
    for i in 0..=60 {
        let t = f64::from(i) / 30.0 - 1.0;
        line.push(place(cx + 190.0 * t, cy + 190.0 * t * turn), 1.0);
    }
    let all = 0.0..line.length();
    let mut erosion = erosion(map, 2);
    map.range(&line.plan_between(all.clone()));
    map.erode(&erode_range(&mut erosion, &line, all, 0.5));
}

fn uplift(map: &mut Heightmap, seed: u32, k: u32) {
    let r = |part| random(seed * 100 + k, part);
    let radius = (110.0 + 30.0 * r(0)) * KM;
    let (cx, cy, turn) = (150.0 * r(1), 30.0 * r(2), 0.4 * r(3));
    let mut erosion = erosion(map, 2);
    erosion.set_rock(map.rock().cloned());
    for i in 0..=16 {
        let t = f64::from(i) / 8.0 - 1.0;
        let stamp = Stamp {
            center: place(cx + 150.0 * t, cy + 150.0 * t * turn),
            radius,
            hardness: 0.3,
            flow: 1.0,
            mode: Mode::Uplift,
            level: 0,
            strength: 130.0 / map.elevation().meters_per_level(),
            lower: 0.0,
            talus: 0.0,
            scale: 0.7 * radius,
            seed: seed * 100 + k,
            motion: [0.0; 3],
            ridged: false,
            invert: false,
            relief: 1.0,
            grain: 0.0,
            channel: ChannelShape::default(),
            inlet: Inlet::default(),
            irregularity: 0.0,
            shape: Default::default(),
            profile: None,
            limits: Limits::default(),
        };
        map.stamp(&stamp);
        let brushes = [ErodeBrush {
            center: stamp.center,
            radius,
            hardness: 0.3,
            flow: 1.0,
        }];
        erosion.uplift(&brushes, &stamp);
        map.erode(&erosion.steps(&brushes, 3.0, 4));
    }
}

fn mountains(map: &mut Heightmap, seed: u32, k: u32) {
    let r = |part| random(seed * 100 + k, part);
    let (cx, cy, turn) = (130.0 * r(1), 40.0 * r(2), 0.6 * r(3));
    let (long, wide) = (210.0 + 50.0 * r(0), 85.0 + 20.0 * r(4));
    let ring = (0..72)
        .map(|i| {
            let (s, c) = (f64::from(i) * 5f64.to_radians()).sin_cos();
            let (x, y) = (long * c, wide * s);
            let (ts, tc) = turn.sin_cos();
            place(cx + x * tc - y * ts, cy + x * ts + y * tc)
        })
        .collect();
    let area = MountainArea {
        rings: vec![ring],
        anchor: place(cx, cy),
        height_m: 1500.0,
        world_km: 1.0 / KM,
        seed: seed * 100 + k,
        limits: Limits::default(),
        plateau: 0.0,
        basins: 0.0,
        valleys: 0.3,
        variance: 0.5,
        divide: 0.5,
        rock: None,
        water: None,
    };
    let mountains = Mountains::new(area, map);
    let window = mountains_window(&mountains, N);
    let mut erosion = Erosion::window_alone(&WindowHeights::new(map, window));
    map.mountains(&mountains);
    map.erode(&erode_mountains(&mut erosion, &mountains, 0.5));
}

/// Overlapping strokes of one brush on one island, and then Erode.
fn island(brush: &str, seed: u32) -> Heightmap {
    let mut map = Heightmap::new(N, Elevation::default().level(-50.0));
    map.set_rock(Some(RockMap::new(N, 2)));
    let (count, mode, stroke): (u32, Mode, fn(&mut Heightmap, u32, u32)) = match brush {
        "range" => (8, Mode::Range, range),
        "uplift" => (5, Mode::Uplift, uplift),
        "mountains" => (4, Mode::Mountains, mountains),
        _ => panic!("{brush} is not range, uplift, or mountains"),
    };
    let mut slowest = 0.0f64;
    for k in 0..count {
        map.begin_stroke_with(
            mode.rock_rule(),
            u64::from(seed * 1000 + k),
            ROCK_LIFT_KM * KM,
        );
        stroke(&mut map, seed, k);
        let start = std::time::Instant::now();
        map.end_stroke();
        slowest = slowest.max(start.elapsed().as_secs_f64() * 1000.0);
    }
    map.begin_stroke_with(Mode::Erode.rock_rule(), 0, 0.0);
    let mut erosion = erosion(&map, 2);
    erosion.set_branching(1, 0.5);
    erosion.set_rock(map.rock().cloned());
    let brushes: Vec<ErodeBrush> = (-9..=9)
        .map(|i| ErodeBrush {
            center: place(40.0 * f64::from(i), 0.0),
            radius: 170.0 * KM,
            hardness: 0.4,
            flow: 1.0,
        })
        .collect();
    for _ in 0..3 {
        map.erode(&erosion.steps(&brushes, 2.0, 2));
    }
    map.end_stroke();
    println!("{brush} seed {seed}: the slowest end of a stroke took {slowest:.0} ms");
    map
}
fn color(map: &Heightmap, kind: u8) -> [f64; 3] {
    match map.rock().and_then(|r| r.types().get(&kind).copied()) {
        None => [150.0, 150.0, 145.0],
        Some(h) if h < 0.5 => {
            let t = h / 0.2;
            [250.0 - 30.0 * t, 225.0 - 95.0 * t, 130.0 - 60.0 * t]
        }
        Some(h) => {
            let t = (h - 0.75) / 0.25;
            [90.0 - 15.0 * t, 170.0 - 130.0 * t, 190.0 - 60.0 * t]
        }
    }
}

/// The side of a texel at the middle of a face, in km.
const TEXEL_KM: f64 = 6371.0 * std::f64::consts::FRAC_PI_2 / N as f64;
const SECTION: usize = 220;

fn main() {
    let brush = std::env::args().nth(1).expect("the name of a brush");
    let seeds = [1, 2, 3];
    let high = HIGH + GAP + SECTION + GAP;
    let mut image = RgbImage::from_pixel(WIDE as u32, (seeds.len() * high) as u32, Rgb([255; 3]));
    for (row, seed) in seeds.into_iter().enumerate() {
        let map = island(&brush, seed);
        let y0 = row * high;
        let at = |x: usize, y: usize| {
            place(
                (x as f64 - WIDE as f64 / 2.0) * TEXEL_KM,
                (y as f64 - HIGH as f64 / 2.0) * TEXEL_KM,
            )
        };
        let rock = map.rock().expect("rock");
        for x in 0..WIDE {
            for y in 0..HIGH {
                let gray = relief(&map, x, y);
                let kind = rock.pieces_at(at(x, y)).first().map_or(0, |p| p.0);
                let c = color(&map, kind);
                let sea = gray.0[2] > gray.0[0];
                let light = 0.35 + 0.9 * f64::from(gray.0[0]) / 255.0;
                let out = if sea {
                    gray.0
                } else {
                    c.map(|c| (c * light).min(255.0) as u8)
                };
                image.put_pixel(x as u32, (y0 + y) as u32, Rgb(out));
            }
            let mut pieces = rock.pieces_at(at(x, HIGH / 2));
            if pieces.is_empty() {
                let level = map.get(0, (N / 2 - WIDE / 2 + x) as i64, (N / 2) as i64);
                pieces.push((0, map.elevation().meters(level).max(0.0) as u16));
            }
            // The section stands on the sea level.
            let mut top: f64 = pieces.iter().map(|p| f64::from(p.1)).sum();
            let scale = SECTION as f64 / 3600.0;
            for (kind, thick) in pieces {
                let bottom = top - f64::from(thick);
                let c = color(&map, kind).map(|c| c as u8);
                for y in (bottom * scale).round() as usize..(top * scale).round() as usize {
                    if y < SECTION {
                        let py = y0 + HIGH + GAP + SECTION - 1 - y;
                        image.put_pixel(x as u32, py as u32, Rgb(c));
                    }
                }
                top = bottom;
            }
        }
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/rock-look");
    std::fs::create_dir_all(&folder).expect("the folder of the pictures");
    image
        .save(folder.join(format!("strokes-{brush}.png")))
        .expect("a picture");
}
