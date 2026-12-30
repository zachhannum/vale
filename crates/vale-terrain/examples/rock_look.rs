//! Pictures of eroded land with rock layers, for the review of the look.
//!
//! `strokes.png` has land from 1, 5, and 25 strokes of the Range mode, with
//! the rock layers off and on. `seeds.png` has the land of one stroke with
//! four seeds of the rock. In both sheets, the Erode mode then goes over the
//! land in equal strokes. `particles.png` has the land of one stroke after
//! Erode with particles, with the rock layers off and on, for two seeds of the
//! rock. The pictures are in `target/rock-look`.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example rock_look
//! ```

use std::path::Path;

use image::{Rgb, RgbImage};
use vale_terrain::math::V3;
use vale_terrain::{
    Elevation, ErodeBrush, Erosion, Heightmap, Limits, Mode, ParticleBrush, ParticleSettings,
    RangeLine, RangeSpec, RockMap, RockRule, Window, WindowHeights, erode_range, face_dir,
};

/// A texel is about 1.2 km on a world of the size of the Earth.
const N: usize = 8192;
const KM: f64 = 1.0 / 6371.0;

/// The size of one picture, in pixels. A pixel is one texel.
const WIDE: usize = 780;
const HIGH: usize = 330;
/// The space around a picture, and the space for its label.
const GAP: usize = 8;
const LABEL: usize = 24;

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

/// Land from the sea after strokes of Range and of Erode. `None`: the rock
/// layers are off. With `particles`, Erode has cells of one texel, as in the
/// app.
fn land(strokes: u32, height_m: f64, rock_seed: Option<u64>, particles: bool) -> Heightmap {
    let elevation = Elevation::default();
    let mut map = Heightmap::new(N, elevation.level(-50.0));
    map.set_rock(rock_seed.map(|_| RockMap::new(N, 2)));
    let seed = rock_seed.unwrap_or(0);
    for k in 0..strokes {
        let spec = RangeSpec {
            radius: 80.0 * KM,
            height: height_m / elevation.meters_per_level(),
            spacing: 20.0 * KM,
            uniformity: 0.0,
            seed: k + 1,
            limits: Limits::default(),
        };
        let mut line = RangeLine::new(spec, N);
        for i in 0..=100 {
            let t = f64::from(i) / 100.0;
            let off = |part| 12.0 * random(k, part);
            let y = 20.0 * (7.0 * t).sin() + off(1) + off(2) * (t - 0.5);
            line.push(place(-330.0 + 660.0 * t + off(3), y), 1.0);
        }
        let all = 0.0..line.length();
        map.begin_stroke_with(RockRule::New, seed * 1000 + u64::from(k), 0.003);
        let mut erosion = erosion(&map, 2);
        map.range(&line.plan_between(all.clone()));
        let step = erode_range(&mut erosion, &line, all, 0.5);
        map.erode(&step);
        map.end_stroke();
    }
    for k in 0..3 {
        map.begin_stroke_with(Mode::Erode.rock_rule(), k, 0.003);
        let mut erosion = erosion(&map, if particles { 1 } else { 2 });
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
            let step = if particles {
                let settings = ParticleSettings::default();
                let world_km = 1.0 / KM;
                let runs = 4;
                erosion.particle_step(
                    &brushes,
                    &ParticleBrush {
                        settings,
                        world_km,
                        runs,
                    },
                )
            } else {
                erosion.steps(&brushes, 2.0, 2)
            };
            map.erode(&step);
        }
        map.end_stroke();
    }
    map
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

/// The rows of each letter of the labels, with 5 pixels in a row.
const LETTERS: [(char, [u8; 7]); 21] = [
    ('0', [14, 17, 19, 21, 25, 17, 14]),
    ('1', [4, 12, 4, 4, 4, 4, 14]),
    ('2', [14, 17, 1, 2, 4, 8, 31]),
    ('3', [31, 2, 4, 2, 1, 17, 14]),
    ('4', [2, 6, 10, 18, 31, 2, 2]),
    ('5', [31, 16, 30, 1, 1, 17, 14]),
    ('C', [14, 17, 16, 16, 16, 17, 14]),
    ('D', [30, 17, 17, 17, 17, 17, 30]),
    ('E', [31, 16, 16, 30, 16, 16, 31]),
    ('F', [31, 16, 16, 30, 16, 16, 16]),
    ('K', [17, 18, 20, 24, 20, 18, 17]),
    ('M', [17, 27, 21, 21, 17, 17, 17]),
    ('N', [17, 25, 21, 19, 17, 17, 17]),
    ('O', [14, 17, 17, 17, 17, 17, 14]),
    ('R', [30, 17, 17, 30, 20, 18, 17]),
    ('S', [15, 16, 16, 14, 1, 1, 30]),
    ('T', [31, 4, 4, 4, 4, 4, 4]),
    ('8', [14, 17, 17, 14, 17, 17, 14]),
    ('X', [17, 17, 10, 4, 10, 17, 17]),
    (',', [0, 0, 0, 0, 4, 4, 8]),
    (' ', [0; 7]),
];

fn write(image: &mut RgbImage, x0: usize, y0: usize, text: &str) {
    for (k, letter) in text.chars().enumerate() {
        let rows = LETTERS.iter().find(|(c, _)| *c == letter);
        let rows = rows.expect("the label has only known letters").1;
        for i in 0..14 * 10 {
            let (x, y) = (i % 10, i / 10);
            if rows[y / 2] >> (4 - x / 2) & 1 == 1 {
                image.put_pixel((x0 + 12 * k + x) as u32, (y0 + y) as u32, Rgb([30; 3]));
            }
        }
    }
}

/// Saves the pictures in two columns, each with its label.
fn save(name: &str, pictures: &[(String, Heightmap)]) {
    let rows = pictures.len().div_ceil(2);
    let (width, height) = (2 * WIDE + 3 * GAP, rows * (LABEL + HIGH + GAP));
    let mut image = RgbImage::from_pixel(width as u32, height as u32, Rgb([255; 3]));
    for (k, (label, map)) in pictures.iter().enumerate() {
        let x0 = GAP + k % 2 * (WIDE + GAP);
        let y0 = k / 2 * (LABEL + HIGH + GAP);
        write(&mut image, x0, y0 + 6, label);
        for i in 0..WIDE * HIGH {
            let (x, y) = (i % WIDE, i / WIDE);
            let (left, top) = ((x0 + x) as u32, (y0 + LABEL + y) as u32);
            image.put_pixel(left, top, relief(map, x, y));
        }
    }
    let folder = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/rock-look");
    std::fs::create_dir_all(&folder).expect("the folder of the pictures");
    image.save(folder.join(name)).expect("a picture");
}

fn main() {
    let mut strokes = Vec::new();
    for (count, height_m) in [(1, 3000.0), (5, 800.0), (25, 180.0)] {
        for (rock, seed) in [("ROCK OFF", None), ("ROCK ON", Some(1))] {
            let label = format!("{count} X {height_m} M, {rock}");
            strokes.push((label, land(count, height_m, seed, false)));
        }
    }
    save("strokes.png", &strokes);
    let seeds: Vec<_> = (1..=4)
        .map(|seed| {
            (
                format!("ROCK SEED {seed}"),
                land(1, 3000.0, Some(seed), false),
            )
        })
        .collect();
    save("seeds.png", &seeds);
    let mut particles = Vec::new();
    let off = land(1, 3000.0, None, true);
    for seed in 1..=2 {
        particles.push(("ROCK OFF".to_string(), off.snapshot()));
        let on = land(1, 3000.0, Some(seed), true);
        particles.push((format!("ROCK SEED {seed}"), on));
    }
    save("particles.png", &particles);
}
