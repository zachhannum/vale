//! Runs the particle erosion on a square of test ground and writes pictures.
//!
//! ```sh
//! cargo run --release -p vale-terrain --example particle_lab -- <folder> <name> [key=value]...
//! ```
//!
//! The keys are `cell` (km), `size` (km), `steps`, `seed`, `ground` (rough,
//! smooth, or scarp), `frames`, `momentum` (none, local, shared), `water` (own, river),
//! `width`, `turn`, `push`, `cut`, `capacity`, `settle`, `tree`, `core`, `grade`, `ease`, `confine`, `creep`, `time`,
//! `noise` (m),
//! and `scale` (pixels for each km).
//!
//! With `brush` (the radius in km), a brush paints the ground on a heightmap of
//! the Earth, as the app does. `path` is `hold`, or `sweep` for a stroke that
//! covers the square of `area` km around the middle. `myr` is the time that
//! each place gets in a stroke, and `strokes` is the number of equal strokes.
//! `method=stream` paints with the stream power of Erode, and
//! `rate` is its strength. `coarse` is the size of a cell of the particles in
//! texels, `fine=no` leaves out the fine pass, and `near` is the size of the part in the picture, in km.
//!
//! `look=gradient` colors only the elevation, with a gradient of high contrast.
//! It has no hillshade, no rivers, and no lakes.
//!
//! `real` is the path of an Esri ASCII grid of real ground in degrees. The lab
//! then draws the square around its middle, and no erosion changes it.

use std::time::Instant;

use vale_terrain::{
    CoarseHeights, Elevation, ErodeBrush, Erosion, FineErosion, Heightmap, Momentum, OuterFlow,
    ParticleBrush, ParticleSettings, Particles, Water, Window, WindowHeights, face_dir, unwarp,
};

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

/// A plateau with a steep side above a plain that goes down to the east.
fn scarp(x: f32, y: f32, size: f32, seed: u32) -> f32 {
    let foot = 0.5 * size + 30.0 * octaves(0.0, y, 90.0, 3, seed);
    let up = ((foot - x) / 12.0).clamp(0.0, 1.0);
    let plateau = 2200.0 + 400.0 * octaves(x, y, 60.0, 4, seed + 9);
    700.0 - 0.8 * x + up * plateau
}

/// The elevations and the colors of `look=gradient`, in meters. The low land
/// has the most colors, because the rivers cut it the least.
const GRADIENT: [(f32, [f32; 3]); 10] = [
    (0.0, [48.0, 18.0, 59.0]),
    (40.0, [65.0, 69.0, 171.0]),
    (90.0, [57.0, 135.0, 245.0]),
    (160.0, [27.0, 207.0, 212.0]),
    (250.0, [73.0, 240.0, 126.0]),
    (400.0, [195.0, 241.0, 52.0]),
    (700.0, [253.0, 179.0, 47.0]),
    (1200.0, [238.0, 91.0, 18.0]),
    (2000.0, [165.0, 12.0, 1.0]),
    (3000.0, [255.0, 255.0, 255.0]),
];

fn gradient(z: f32) -> image::Rgb<u8> {
    if z <= 0.0 {
        return image::Rgb([0, 0, 0]);
    }
    let mut c = GRADIENT[GRADIENT.len() - 1].1;
    for pair in GRADIENT.windows(2) {
        if z < pair[1].0 {
            let t = (z - pair[0].0) / (pair[1].0 - pair[0].0);
            c = std::array::from_fn(|k| pair[0].1[k] + t * (pair[1].1[k] - pair[0].1[k]));
            break;
        }
    }
    image::Rgb(c.map(|c| c as u8))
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
        if std::env::args().any(|a| a == "look=gradient") {
            return gradient(z);
        }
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

/// Reads a square of `side` cells around the middle of an Esri ASCII grid.
fn real_ground(path: &str, side: usize, cell: f32) -> Vec<f32> {
    let text = std::fs::read_to_string(path).expect("the grid of `real`");
    let mut words = text.split_whitespace();
    let mut head = || {
        words.next();
        words.next().unwrap().parse::<f64>().unwrap()
    };
    let (columns, rows) = (head() as usize, head() as usize);
    let (_, south, step, _) = (head(), head(), head(), head());
    let heights: Vec<f32> = words.map(|w| w.parse().unwrap()).collect();
    let lat = south + 0.5 * rows as f64 * step;
    let per_km = 1.0 / (WORLD_KM.to_radians() * step);
    let half = side as f64 / 2.0;
    (0..side * side)
        .map(|i| {
            let east = ((i % side) as f64 + 0.5 - half) * f64::from(cell);
            let south = ((i / side) as f64 + 0.5 - half) * f64::from(cell);
            let u = 0.5 * columns as f64 + east * per_km / lat.to_radians().cos();
            let v = 0.5 * rows as f64 + south * per_km;
            let u = u.clamp(0.0, (columns - 2) as f64);
            let v = v.clamp(0.0, (rows - 2) as f64);
            let (a, b) = (u.fract() as f32, v.fract() as f32);
            let at = |x: usize, y: usize| heights[(v as usize + y) * columns + u as usize + x];
            (at(0, 0) * (1.0 - a) + at(1, 0) * a) * (1.0 - b)
                + (at(0, 1) * (1.0 - a) + at(1, 1) * a) * b
        })
        .collect()
}

const N: usize = 8192;
const WORLD_KM: f64 = 6371.0;
const TEXEL_KM: f64 = WORLD_KM * std::f64::consts::FRAC_PI_2 / N as f64;

/// The direction of a place on the picture, in km from the middle of face 0.
fn dir_at(x: f64, y: f64) -> [f64; 3] {
    let flat = |km: f64| unwarp(km / TEXEL_KM / (N as f64 / 2.0));
    face_dir(0, flat(x), flat(y))
}

/// Paints one stroke the way the app does. `cells` is the width of a cell of
/// the particles in texels, and whether the fine pass runs.
fn paint(
    map: &mut Heightmap,
    path: &[[f64; 2]],
    radius_km: f64,
    steps: usize,
    stream: Option<f64>,
    particles: &ParticleBrush,
    (coarse, refine): (usize, bool),
) {
    let radius = radius_km / WORLD_KM;
    let outer = OuterFlow::global(&CoarseHeights::new(map), N);
    let texels = radius_km / TEXEL_KM;
    let mut cell = 1;
    let mut cells = ((2.7 * texels).ceil() as usize)
        .next_multiple_of(8)
        .max(128);
    if stream.is_some() {
        while texels / (2 * cell) as f64 >= 64.0 {
            cell *= 2;
        }
        cells = 1024;
    } else if coarse > 1 {
        cell = coarse;
        cells = (cells / coarse).next_multiple_of(8).max(128);
    }
    let mut erosion: Option<(Window, Erosion)> = None;
    let mut fine = FineErosion::default();
    let before = map.snapshot();
    for place in path {
        let center = dir_at(place[0], place[1]);
        let near = |window: &Window| {
            let (u, v) = window.place(center).unwrap_or_default();
            let cells = window.cells as f64;
            let reach = 1.05 * texels / cell as f64;
            u.min(v).min(cells - u).min(cells - v) < reach
        };
        if erosion.as_ref().is_none_or(|(window, _)| near(window)) {
            let window = Window::centered(center, N, cell, cells);
            let heights = WindowHeights::new(map, window);
            let next = match &erosion {
                Some((_, old)) => old.moved(&heights, Some(&outer)),
                None => Erosion::window_in(&heights, &outer),
            };
            erosion = Some((window, next));
        }
        let (_, work) = erosion.as_mut().expect("a window");
        work.set_branching(1, 0.5);
        let brush = [ErodeBrush {
            center,
            radius,
            hardness: 0.5,
            flow: 1.0,
        }];
        for _ in 0..steps {
            let step = match stream {
                Some(rate) => {
                    fine.push(&brush, rate);
                    work.brush_step(&brush, rate)
                }
                None => {
                    fine.push(&brush, f64::from(particles.settings.time));
                    work.particle_step(&brush, particles)
                }
            };
            map.erode(&step);
        }
    }
    if stream.is_none() && refine {
        for tile in fine.tiles(cell, N, WORLD_KM) {
            let heights = WindowHeights::new(map, tile.window());
            let mut work = Erosion::window_in(&heights, &outer);
            work.set_branching(1, 0.5);
            map.erode(&work.fine_tile(
                &tile,
                &WindowHeights::new(&before, tile.window()),
                particles,
            ));
        }
    }
    if stream.is_some() {
        for part in fine.parts(cell, N) {
            let heights = WindowHeights::new(map, part.window());
            let mut work = Erosion::window_in(&heights, &outer);
            work.set_branching(1, 0.5);
            map.erode(&work.fine(&part));
        }
    }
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
        tree_km2: number("tree", base.tree_km2),
        core: number("core", base.core),
        grade: number("grade", base.grade),
        ease: number("ease", base.ease),
        confine: number("confine", base.confine),
        creep: number("creep", base.creep),
        time: number("time", base.time),
        ..ParticleSettings::default()
    };
    let (cell, size) = (number("cell", 1.2), number("size", 614.4));
    let (steps, frames) = (
        number("steps", 60.0) as usize,
        number("frames", 1.0) as usize,
    );
    let (seed, scale) = (number("seed", 1.0) as u32, number("scale", 1.6));
    let kind = find("ground");
    let ground = |x: f32, y: f32| match kind.as_deref() {
        Some("scarp") => scarp(x, y, size, seed),
        kind => ground(x, y, size, seed, kind != Some("smooth")),
    };
    let side = (size / cell).round() as usize;
    let level: Vec<f32> = (0..side * side)
        .map(|i| {
            let (x, y) = ((i % side) as f32 + 0.5, (i / side) as f32 + 0.5);
            ground(x * cell, y * cell)
        })
        .collect();
    if let Some(path) = find("real") {
        let mut sim = Particles::new(real_ground(&path, side, cell), side, cell, seed);
        sim.set_settings(settings);
        sim.settle(10);
        sim.flood();
        let path = format!("{folder}/{name}.png");
        picture(&path, &sim, side, cell, scale, [0.0, 0.0, size, size]);
        return;
    }
    if let Some(radius) = find("brush") {
        let radius: f64 = radius.parse().expect("a radius in km");
        let elevation = Elevation::default();
        let mut map = Heightmap::new(N, elevation.level(0.0));
        let half = f64::from(size) / 2.0;
        let reach = (half / TEXEL_KM) as usize + 200;
        let middle = N / 2;
        for y in middle - reach..middle + reach {
            for x in middle - reach..middle + reach {
                let at = |i: usize| ((i as f64 + 0.5 - middle as f64) * TEXEL_KM + half) as f32;
                let z = ground(at(x), at(y));
                map.set(0, x, y, elevation.level(f64::from(z)));
            }
        }
        let area = f64::from(number("area", size));
        let myr = number("myr", 6.0);
        let mut path = vec![[0.0, 0.0]];
        // Each place of a sweep is under the full part of the brush for the
        // time of `myr`, about.
        let mut steps = (myr / settings.time) as usize;
        if find("path").as_deref() == Some("sweep") {
            let gap = 0.5 * radius;
            let count = (area / gap).ceil() as i64;
            path.clear();
            for j in 0..=count {
                for i in 0..=count {
                    let i = if j % 2 == 0 { i } else { count - i };
                    let at = |k: i64| (k as f64 / count as f64 - 0.5) * area;
                    path.push([at(i), at(j)]);
                }
            }
            steps = steps.div_ceil(4);
        }
        let stream =
            (find("method").as_deref() == Some("stream")).then(|| f64::from(number("rate", 0.5)));
        let start = Instant::now();
        let brush = ParticleBrush {
            settings,
            world_km: WORLD_KM,
            runs: 1,
        };
        let strokes = number("strokes", 1.0) as usize;
        for _ in 0..strokes {
            paint(
                &mut map,
                &path,
                radius,
                steps,
                stream,
                &brush,
                (
                    number("coarse", 1.0) as usize,
                    find("fine").as_deref() != Some("no"),
                ),
            );
        }
        let spent = start.elapsed().as_secs_f64();
        let total = strokes * steps * path.len();
        println!(
            "{name}: {total} steps, {spent:.1} s, {:.0} ms for each step",
            spent / total as f64 * 1e3
        );
        // The rivers of the picture are those of the new ground.
        let side = (f64::from(size) / TEXEL_KM) as usize;
        let first = middle - side / 2;
        let level = (0..side * side).map(|i| {
            let level = map.get(0, (first + i % side) as i64, (first + i / side) as i64);
            elevation.meters(level) as f32
        });
        let cell = TEXEL_KM as f32;
        let mut sim = Particles::new(level.collect(), side, cell, seed);
        sim.set_settings(settings);
        sim.settle(10);
        sim.flood();
        let near = number("near", size - 2.0);
        let (a, b) = (0.5 * (size - near), 0.5 * (size + near));
        let edge = [a, a, b, b];
        picture(
            &format!("{folder}/{name}.png"),
            &sim,
            side,
            cell,
            scale,
            edge,
        );
        return;
    }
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
