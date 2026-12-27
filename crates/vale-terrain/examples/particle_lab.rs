//! Runs the particle erosion on a square of test ground and writes pictures.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example particle_lab -- <folder> <name> [key=value]...
//! ```
//!
//! The keys are `cell` (km), `size` (km), `steps`, `seed`, `ground` (rough or
//! smooth), `frames`, `momentum` (none, local, shared), `water` (own, river),
//! `width`, `turn`, `push`, `cut`, `capacity`, `settle`, `creep`, `time`,
//! `noise` (m),
//! and `scale` (pixels for each km).

use std::time::Instant;

use vale_terrain::{Momentum, ParticleSettings, Particles, Water};

fn hash(x: i64, y: i64, seed: u32) -> f32 {
    let mut h = (x as u32).wrapping_mul(0x9e37_79b1)
        ^ (y as u32).wrapping_mul(0x85eb_ca77)
        ^ seed.wrapping_mul(0xc2b2_ae3d);
    for _ in 0..2 {
        h ^= h >> 15;
        h = h.wrapping_mul(0x2c1b_3c6d);
        h ^= h >> 12;
    }
    h as f32 / u32::MAX as f32 * 2.0 - 1.0
}

fn noise(x: f32, y: f32, seed: u32) -> f32 {
    let (a, b) = (x.floor(), y.floor());
    let ease = |t: f32| t * t * (3.0 - 2.0 * t);
    let (u, v) = (ease(x - a), ease(y - b));
    let at = |i: i64, j: i64| hash(a as i64 + i, b as i64 + j, seed);
    (at(0, 0) * (1.0 - u) + at(1, 0) * u) * (1.0 - v) + (at(0, 1) * (1.0 - u) + at(1, 1) * u) * v
}

fn octaves(x: f32, y: f32, km: f32, count: u32, seed: u32) -> f32 {
    (0..count).fold(0.0, |sum, k| {
        let f = (1 << k) as f32 / km;
        sum + noise(x * f, y * f, seed + k) / (1 << k) as f32
    })
}

/// A range, a plain below it, and a sea, with south at the bottom.
fn ground(x: f32, y: f32, size: f32, seed: u32, rough: bool) -> f32 {
    let v = y / size;
    let bend = 0.03 * octaves(x, 0.0, 0.4 * size, 2, seed + 40);
    let front = ((0.42 + bend - v) / 0.22).clamp(0.0, 1.0);
    let range = 2600.0 * front * front * (3.0 - 2.0 * front);
    let plain = 420.0 * ((0.9 - v) / 0.5).clamp(-0.5, 1.0);
    let mut z = range + plain;
    if rough {
        z += (40.0 + 0.35 * range) * octaves(x, y, 80.0, 6, seed);
    }
    z
}

fn picture(path: &str, sim: &Particles, side: usize, cell: f32, scale: f32, crop: [f32; 4]) {
    let [x0, y0, x1, y1] = crop;
    let (w, h) = (((x1 - x0) * scale) as u32, ((y1 - y0) * scale) as u32);
    let (level, area, fill) = (sim.level(), sim.area(), sim.surface());
    let smooth = |data: &[f32], x: f32, y: f32| {
        let last = side as f32 - 1.001;
        let (u, v) = (
            (x / cell - 0.5).clamp(0.0, last),
            (y / cell - 0.5).clamp(0.0, last),
        );
        let (a, b) = (u as usize, v as usize);
        let (u, v) = (u - a as f32, v - b as f32);
        let at = |a: usize, b: usize| data[b * side + a];
        (at(a, b) * (1.0 - u) + at(a + 1, b) * u) * (1.0 - v)
            + (at(a, b + 1) * (1.0 - u) + at(a + 1, b + 1) * u) * v
    };
    let step = cell.max(1.0 / scale);
    let image = image::RgbImage::from_fn(w, h, |i, j| {
        let (x, y) = (x0 + i as f32 / scale, y0 + j as f32 / scale);
        let z = smooth(level, x, y);
        let dx = (smooth(level, x + step, y) - smooth(level, x - step, y)) / (2.0 * step);
        let dy = (smooth(level, x, y + step) - smooth(level, x, y - step)) / (2.0 * step);
        // The heights show 12 times too high.
        let (nx, ny) = (-dx * 0.012, -dy * 0.012);
        let light = (0.7 - 0.5 * nx - 0.5 * ny) / (1.0 + nx * nx + ny * ny).sqrt() / 0.7;
        let light = light.clamp(0.25, 1.35);
        let ramp = [
            (0.0, [150.0, 175.0, 130.0]),
            (300.0, [200.0, 205.0, 160.0]),
            (1200.0, [190.0, 165.0, 130.0]),
            (2800.0, [240.0, 238.0, 235.0]),
        ];
        let mut c = ramp[3].1;
        for pair in ramp.windows(2) {
            if z < pair[1].0 {
                let t = ((z - pair[0].0) / (pair[1].0 - pair[0].0)).clamp(0.0, 1.0);
                c = std::array::from_fn(|k| pair[0].1[k] + t * (pair[1].1[k] - pair[0].1[k]));
                break;
            }
        }
        if z <= 0.0 {
            let t = (z / -200.0).clamp(0.0, 1.0);
            c = [120.0 - 50.0 * t, 165.0 - 45.0 * t, 200.0 - 30.0 * t];
        }
        let mut c = c.map(|c: f32| c * light);
        let lake = smooth(fill, x, y) - z;
        let river = smooth(area, x, y);
        let blue = if lake > 3.0 && z > 0.0 {
            0.8
        } else if z > 0.0 {
            ((river / 1000.0).ln() / 3.0).clamp(0.0, 1.0)
        } else {
            0.0
        };
        for (c, b) in c.iter_mut().zip([25.0, 80.0, 190.0]) {
            *c += blue * (b - *c);
        }
        image::Rgb(c.map(|c| c.clamp(0.0, 255.0) as u8))
    });
    image.save(path).expect("the picture can be written");
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let (folder, name) = (&args[0], &args[1]);
    let find = |key: &str| {
        args[2..]
            .iter()
            .find_map(|a| a.strip_prefix(&format!("{key}=")).map(str::to_string))
    };
    let number = |key: &str, or: f32| find(key).map_or(or, |v| v.parse().expect("a number"));
    let base = ParticleSettings::default();
    let settings = ParticleSettings {
        momentum: match find("momentum").as_deref() {
            Some("none") => Momentum::None,
            Some("local") => Momentum::Local,
            _ => Momentum::Shared,
        },
        water: match find("water").as_deref() {
            Some("own") => Water::Own,
            _ => Water::River,
        },
        width_km: number("width", base.width_km),
        turn_km: number("turn", base.turn_km),
        push: number("push", base.push),
        capacity: number("capacity", base.capacity),
        cut: number("cut", base.cut),
        settle_km: number("settle", base.settle_km),
        creep: number("creep", base.creep),
        time: number("time", base.time),
    };
    let (cell, size) = (number("cell", 1.2), number("size", 614.4));
    let (steps, frames) = (
        number("steps", 60.0) as usize,
        number("frames", 1.0) as usize,
    );
    let (seed, scale) = (number("seed", 1.0) as u32, number("scale", 1.6));
    let rough = find("ground").as_deref() != Some("smooth");
    let side = (size / cell).round() as usize;
    let level: Vec<f32> = (0..side * side)
        .map(|i| {
            let (x, y) = ((i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
            ground(x * cell, y * cell, size, seed, rough)
        })
        .collect();
    let sum = |level: &[f32]| level.iter().map(|&z| f64::from(z)).sum::<f64>();
    let before = sum(&level);
    let mut sim = Particles::new(level, side, cell, seed);
    sim.set_settings(settings);
    let relief = number("noise", 0.0);
    sim.set_noise(
        (0..side * side)
            .map(|i| {
                let (x, y) = ((i % side) as f32 * cell, (i / side) as f32 * cell);
                relief * octaves(x, y, 60.0, 4, seed + 70)
            })
            .collect(),
    );
    let start = Instant::now();
    sim.settle(10);
    println!(
        "{name}: {side} cells, water {:.0} ms",
        start.elapsed().as_secs_f64() * 1e3
    );
    let mut spent = 0.0;
    for k in 1..=steps {
        let start = Instant::now();
        sim.step();
        spent += start.elapsed().as_secs_f64();
        if k * frames % steps < frames {
            let tag = if frames > 1 {
                format!("-{k:04}")
            } else {
                String::new()
            };
            let path = format!("{folder}/{name}{tag}.png");
            sim.flood();
            picture(&path, &sim, side, cell, scale, [0.0, 0.0, size, size]);
        }
    }
    println!(
        "{name}: {:.1} ms for each step, mean change {:.2} m",
        spent / steps as f64 * 1e3,
        (sum(sim.level()) - before) / (side * side) as f64
    );
}
