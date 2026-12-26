use std::f64::consts::{FRAC_PI_2, TAU};
use std::path::PathBuf;

use image::{Rgb, RgbImage};
use vale_terrain::{
    CELL, CoarseHeights, Elevation, FOLDS_EROSION, FOLDS_FOLD_M, FOLDS_HEIGHT_M, FOLDS_INTENSITY,
    FOLDS_LENGTH, FoldsSpec, FoldsStroke, Heightmap, RockMap, RockState, set_layers, Window, ErodeBrush, Erosion, WindowHeights, face_dir, unwarp,
};

const N: usize = 8192;
/// The brush radius at which the picture has its base size.
const BASE_RADIUS: f64 = 130.0;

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

fn fractal(x: f64, y: f64, size: f64, octaves: u32, seed: u64) -> f64 {
    (0..octaves)
        .map(|o| {
            let (s, c) = (0.6 + 1.3 * f64::from(o)).sin_cos();
            let f = f64::from(1 << o) / size;
            let (x, y) = ((x * c - y * s) * f, (x * s + y * c) * f);
            noise(x, y, seed + u64::from(o)) / f64::from(1 << o)
        })
        .sum()
}

/// The ground before the stroke, in meters.
fn ground_m(x: f64, y: f64, seed: u64) -> f64 {
    let s = seed * 1000;
    let wx = x + 70.0 * fractal(x, y, 260.0, 3, s + 1);
    let wy = y + 70.0 * fractal(x, y, 260.0, 3, s + 11);
    330.0 + 420.0 * fractal(wx, wy, 420.0, 6, s + 21)
}

/// The path of the pen, with the small shakes of a hand.
fn pen(seed: u64) -> Vec<(f64, f64)> {
    let s = seed * 77 + 5;
    (0..=800)
        .map(|k| {
            let t = f64::from(k) / 800.0;
            let x = PAD + (0.07 + 0.86 * t) * WIDE;
            let y = PAD + (0.5 + 0.42 * noise(t * 2.2 + 3.0, 0.5, s)) * HIGH;
            let shake = |c: f64| 7.0 * noise(x / 45.0, c, s + 3);
            (x + shake(0.3), y + shake(9.3))
        })
        .collect()
}

/// The size of the picture and of the ground around it, in texels at
/// `BASE_RADIUS`.
const WIDE: f64 = 760.0;
const HIGH: f64 = 560.0;
const PAD: f64 = 420.0;

/// The picture is a rectangle on the grid of face 0, which goes on past the
/// edges of the face.
struct Frame {
    /// The first texel of the ground around the picture.
    x0: i64,
    y0: i64,
    /// The number of texels for one texel at `BASE_RADIUS`.
    scale: f64,
}

impl Frame {
    fn dir(&self, x: f64, y: f64) -> [f64; 3] {
        let flat = |p: f64| unwarp((p * self.scale + 0.5) / N as f64 * 2.0 - 1.0);
        let at = |p: f64, first: i64| p + first as f64 / self.scale;
        face_dir(0, flat(at(x, self.x0)), flat(at(y, self.y0)))
    }

    /// The place of a direction. The inverse of `dir`.
    fn place(&self, d: [f64; 3]) -> Option<(f64, f64)> {
        let grid = Window {
            face: 0,
            x0: self.x0,
            y0: self.y0,
            cell: 1,
            cells: 1,
            face_size: N,
        };
        let (u, v) = grid.place(d)?;
        Some(((u - 0.5) / self.scale, (v - 0.5) / self.scale))
    }
}

/// The heights of the 9 even steps of the ramp, in meters.
const STOPS: [f64; 9] = [
    0.0, 150.0, 350.0, 600.0, 900.0, 1300.0, 1800.0, 2400.0, 3200.0,
];

fn topo(m: f64) -> [f64; 3] {
    const RAMP: [[f64; 3]; 9] = [
        [10.0, 60.0, 70.0],
        [0.0, 115.0, 90.0],
        [70.0, 170.0, 70.0],
        [190.0, 215.0, 80.0],
        [255.0, 225.0, 90.0],
        [245.0, 150.0, 45.0],
        [205.0, 60.0, 40.0],
        [125.0, 25.0, 70.0],
        [250.0, 240.0, 250.0],
    ];
    if m <= 0.0 {
        return SEA;
    }
    let k = STOPS.partition_point(|&s| s <= m).clamp(1, 8);
    let t = ((m - STOPS[k - 1]) / (STOPS[k] - STOPS[k - 1])).clamp(0.0, 1.0);
    std::array::from_fn(|c| RAMP[k - 1][c] + (RAMP[k][c] - RAMP[k - 1][c]) * t)
}

const SEA: [f64; 3] = [25.0, 40.0, 95.0];


/// The layer list of a style.
fn layers(style: &str, seed: u64) -> Vec<(f64, f64)> {
    let rnd = |k: i64, c: i64| hash(k, c, seed * 31 + 7);
    let between = |a: f64, b: f64, t: f64| a + (b - a) * t;
    let first = i64::from(rnd(-1, 0) > 0.5);
    let mut out = Vec::new();
    let mut depth = 0.0;
    while depth < 30_000.0 {
        let k = out.len() as i64;
        let hard = (k + first) % 2 == 0;
        let (t, h) = (rnd(k, 1), rnd(k, 2));
        let layer = match (style, hard) {
            ("thin", true) => (between(90.0, 200.0, t), between(0.8, 1.0, h)),
            ("thin", false) => (between(120.0, 280.0, t), between(0.0, 0.2, h)),
            ("cap", true) => (between(250.0, 400.0, t), between(0.9, 1.0, h)),
            ("cap", false) => (between(800.0, 1500.0, t), between(0.0, 0.15, h)),
            ("even", _) => (between(300.0, 800.0, t), between(0.2, 0.42, h)),
            (_, true) => (between(200.0, 550.0, t), between(0.75, 1.0, h)),
            (_, false) => (between(250.0, 850.0, t), between(0.0, 0.25, h)),
        };
        depth += layer.0;
        out.push(layer);
    }
    out
}

/// Hard rock is dark and blue, and soft rock is light and warm.
fn color(k: usize, hard: f64) -> [f64; 3] {
    const HARD: [[f64; 3]; 5] = [
        [58.0, 92.0, 140.0], [84.0, 70.0, 128.0], [40.0, 116.0, 120.0], [110.0, 64.0, 96.0], [70.0, 78.0, 92.0],
    ];
    const SOFT: [[f64; 3]; 5] = [
        [246.0, 224.0, 160.0], [240.0, 180.0, 110.0], [222.0, 214.0, 190.0], [232.0, 150.0, 120.0], [212.0, 200.0, 110.0],
    ];
    let set = if hard > 0.31 { HARD } else { SOFT };
    set[k / 2 % 5]
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let text = |key: &str| args.iter().find_map(|a| a.strip_prefix(key)?.strip_prefix('='));
    let value = |key: &str, other: f64| text(key).and_then(|v| v.parse().ok()).unwrap_or(other);
    let seed = value("seed", 1.0) as u64;
    let scale = value("scale", 1.0);
    let radius = BASE_RADIUS * scale;
    let style = text("style").unwrap_or("mixed").to_string();
    // none: today's plain rock.
    let plain = style == "none";
    // follow or smooth: an old range gets its rock after it is made.
    let old = text("old").map(str::to_string);
    let cell = value("cell", 2.0) as usize;
    CELL.store(cell, std::sync::atomic::Ordering::Relaxed);
    let list = layers(&style, seed);
    if !plain {
        set_layers(list.clone(), value("vary", 0.0));
    }
    let side = |base: f64| ((base * scale) as usize, ((base + 2.0 * PAD) * scale) as usize);
    let ((w, all_w), (h, all_h)) = (side(WIDE), side(HIGH));
    let frame = Frame {
        x0: (N / 2) as i64 - (all_w / 2) as i64,
        y0: (N / 2) as i64 - (all_h / 2) as i64,
        scale,
    };
    let (fx, fy) = (frame.x0 as usize, frame.y0 as usize);
    let e = Elevation::default();
    let mut map = Heightmap::new(N, e.level(300.0));
    for y in 0..all_h {
        for x in 0..all_w {
            let m = ground_m(x as f64 / scale, y as f64 / scale, seed);
            map.set(0, fx + x, fy + y, e.level(m));
        }
    }
    let out = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/rock-state");
    std::fs::create_dir_all(&out).unwrap();
    let name = text("name").unwrap_or(&style).to_string();
    let first = [frame.x0, frame.y0].map(|p| (p + (PAD * scale) as i64) as usize);
    let line = pen(seed);
    let near = |x: f64, y: f64, wide: f64| {
        let d = line.iter().step_by(8).map(|p| (p.0 - x).hypot(p.1 - y)).fold(f64::MAX, f64::min);
        let t = (1.0 - d / BASE_RADIUS / wide).clamp(0.0, 1.0);
        t * t * (3.0 - 2.0 * t)
    };
    // The blocks around the scene.
    let blocks: Vec<(usize, usize, usize)> = (fy / 64..=(fy + all_h) / 64)
        .flat_map(|y| (fx / 64..=(fx + all_w) / 64).map(move |x| (0, x, y)))
        .collect();
    let mut state = RockState::default();
    let open = |map: &Heightmap, state: &RockState| -> RockMap {
        if plain {
            return RockMap::default();
        }
        RockMap::open(N, state, &blocks, |f, x, y| e.meters(map.get(f, x as i64, y as i64)))
    };
    let settle = |map: &Heightmap| -> RockState {
        if plain {
            return RockState::default();
        }
        map.rock().settle(|f, x, y| e.meters(map.get(f, x as i64, y as i64)))
    };
    let raise = |map: &mut Heightmap, up: f64, wide: f64| {
        for y in 0..all_h {
            for x in 0..all_w {
                let r = up * near(x as f64 / scale, y as f64 / scale, wide);
                if r > 0.0 {
                    let m = e.meters(map.get(0, (fx + x) as i64, (fy + y) as i64)) + r;
                    map.set(0, fx + x, fy + y, e.level(m));
                }
            }
        }
    };
    let erode = |map: &mut Heightmap, rock: Option<RockMap>, count: usize| {
        let cell = if radius > 64.0 { 2 } else { 1 };
        let cells = (1024.min(all_w.min(all_h) / 2 * 2) / cell).max(512);
        let middle = frame.dir(PAD + WIDE / 2.0, PAD + HIGH / 2.0);
        let window = Window::centered(middle, N, cell, cells);
        let mut erosion = Erosion::window_alone(&WindowHeights::new(map, window));
        erosion.set_branching(seed as u32, 0.5);
        erosion.set_rock(rock);
        let brushes: Vec<ErodeBrush> = line.iter().step_by(20).map(|&(x, y)| ErodeBrush {
            center: frame.dir(x, y),
            radius: 1.25 * radius * FRAC_PI_2 / N as f64,
            hardness: 0.4,
            flow: 1.0,
        }).collect();
        for _ in 0..count {
            let step = erosion.steps(&brushes, value("rate", 6.0), 2);
            map.erode(&step);
        }
    };
    let folds = |map: &mut Heightmap| {
        let spec = FoldsSpec {
            radius: radius * FRAC_PI_2 / N as f64,
            intensity: FOLDS_INTENSITY,
            length: FOLDS_LENGTH,
            skew: 0.0,
            height_m: FOLDS_HEIGHT_M,
            fold_m: FOLDS_FOLD_M,
            erosion: FOLDS_EROSION,
            seed: seed as u32,
            limits: Default::default(),
            rain: Default::default(),
            channel: Default::default(),
        };
        let mut stroke = FoldsStroke::new(spec, map.snapshot(), CoarseHeights::new(map));
        let run = |stroke: &mut FoldsStroke, map: &mut Heightmap| {
            while let Some(parts) = stroke.step() {
                for (face, rect, levels) in parts {
                    map.store_rect(face, rect, &levels);
                }
            }
        };
        for &(x, y) in &line {
            stroke.push(frame.dir(x, y));
            run(&mut stroke, map);
        }
        stroke.end();
        run(&mut stroke, map);
        map.set_rock(stroke.rock());
    };
    let save = |map: &Heightmap, state: &RockState, part: &str| {
        let at = |x: usize, y: usize| e.meters(map.get(0, (first[0] + x.min(w - 1)) as i64, (first[1] + y.min(h - 1)) as i64));
        let rock = open(map, state);
        let texel = |i: usize| unwarp((i as f64 + 0.5) / N as f64 * 2.0 - 1.0);
        let dir = |x: usize, y: usize| face_dir(0, texel(first[0] + x), texel(first[1] + y));
        let layer = |x: usize, y: usize, m: f64| match rock.list_layer(dir(x, y), m) {
            Some(k) if !plain => color(k, list[k].1),
            _ => [176.0, 176.0, 170.0],
        };
        let relief = 9.0 / 2440.0;
        let cut = w / 2;
        let picture = |rocky: bool| RgbImage::from_fn(w as u32, h as u32, |x, y| {
            let (x, y) = (x as usize, y as usize);
            let sea = |x: usize, y: usize| at(x, y).max(0.0);
            let gx = (sea(x + 1, y) - sea(x.saturating_sub(1), y)) * relief;
            let gy = (sea(x, y + 1) - sea(x, y.saturating_sub(1))) * relief;
            let light = ((0.55 * gx + 0.55 * gy + 0.63) / (1.0 + gx * gx + gy * gy).sqrt()).clamp(0.0, 1.0);
            let m = at(x, y);
            let c = if !rocky {
                topo(m).map(|c| c * (1.0 + 0.8 * (light - 0.63)))
            } else if m <= 0.0 {
                SEA
            } else {
                layer(x, y, m).map(|c| c * (1.0 + 0.45 * (light * 1.05 - 0.66)))
            };
            let mark = rocky && x == cut && y % 12 < 6;
            Rgb(if mark { [200, 0, 0] } else { c.map(|c| c.clamp(0.0, 255.0) as u8) })
        });
        picture(false).save(out.join(format!("{name}-{seed}-{part}-shade.png"))).unwrap();
        picture(true).save(out.join(format!("{name}-{seed}-{part}-rock.png"))).unwrap();
        // The slice along the red line, from 0 to 5,000 m.
        let slice = RgbImage::from_fn(w as u32, h as u32, |px, py| {
            let y = px as usize * h / w;
            let m = 5000.0 * (1.0 - f64::from(py) / h as f64);
            let ground = at(cut, y);
            let c = if m > ground { [250.0, 249.0, 245.0] } else { layer(cut, y, m) };
            Rgb(c.map(|c| c as u8))
        });
        slice.save(out.join(format!("{name}-{seed}-{part}-slice.png"))).unwrap();
        let cells: usize = state.blocks.values().map(Vec::len).sum();
        let mut planes = Vec::new();
        for b in state.blocks.values() {
            planes.extend(b.iter().map(|_| 1u8));
            planes.extend(b.iter().map(|c| c.0 as u8));
            planes.extend(b.iter().map(|c| (c.0 >> 8) as u8));
            planes.extend(b.iter().map(|_| 255u8));
            planes.extend(b.iter().map(|c| c.1));
        }
        std::fs::write(out.join(format!("{name}-{seed}-{part}.bin")), &planes).unwrap();
        let all = state.blocks.values().flatten();
        let (low, high) = all.fold((0, 0), |(a, b), c| (a.min(c.0), b.max(c.0)));
        let mean = (0..w * h).map(|i| at(i % w, i / w)).sum::<f64>() / (w * h) as f64;
        let peak = (0..w * h).map(|i| at(i % w, i / w)).fold(0.0, f64::max);
        println!("{name}-{seed}-{part}: ground mean {mean:.0} peak {peak:.0} m; {} of {} blocks, {} KB; gone {low} to {high} m",
            state.blocks.len(), blocks.len(), cells * 5 / 1024);
    };
    if let Some(old) = old {
        // A range from before the rock layers.
        raise(&mut map, 3000.0, 1.6);
        erode(&mut map, None, 14);
        if old == "smooth" {
            let mut top = vec![0.0f64; all_w * all_h];
            for (i, t) in top.iter_mut().enumerate() {
                *t = e.meters(map.get(0, (fx + i % all_w) as i64, (fy + i / all_w) as i64));
            }
            let r = (value("wide", 16.0) * scale) as usize;
            // The highest ground near a place, and then its mean.
            for pass in 0..8 {
                let step = if pass % 2 == 0 { 1 } else { all_w };
                let src = top.clone();
                for (i, t) in top.iter_mut().enumerate() {
                    let (p, len) = if step == 1 { (i % all_w, all_w) } else { (i / all_w, all_h) };
                    let (a, b) = (p.saturating_sub(r), (p + r).min(len - 1));
                    let from = i - (p - a) * step;
                    let near = (0..=b - a).map(|k| src[from + k * step]);
                    *t = if pass < 2 { near.fold(f64::MIN, f64::max) } else { near.sum::<f64>() / (b - a + 1) as f64 };
                }
            }
            let rock = RockMap::open(N, &state, &blocks, |f, x, y| {
                let (i, j) = (x.wrapping_sub(fx), y.wrapping_sub(fy));
                if i < all_w && j < all_h { top[j * all_w + i] } else { e.meters(map.get(f, x as i64, y as i64)) }
            });
            map.set_rock(rock);
            state = settle(&map);
        }
        save(&map, &state, "1on");
        let rock = open(&map, &state);
        map.set_rock(rock.clone());
        erode(&mut map, Some(rock), 6);
        state = settle(&map);
        save(&map, &state, "2erode");
        return;
    }
    raise(&mut map, 1800.0, 1.7);
    save(&map, &state, "1raise");
    let rock = open(&map, &state);
    map.set_rock(rock.clone());
    erode(&mut map, Some(rock), 6);
    state = settle(&map);
    save(&map, &state, "2erode");
    map.set_rock(open(&map, &state));
    folds(&mut map);
    if !plain {
        state = settle(&map);
    } else {
        map.set_rock(RockMap::default());
    }
    save(&map, &state, "3folds");
    let rock = open(&map, &state);
    map.set_rock(rock.clone());
    erode(&mut map, Some(rock), 4);
    state = settle(&map);
    save(&map, &state, "4erode");
    // Uplift erodes while it lifts.
    for _ in 0..6 {
        raise(&mut map, 300.0, 1.4);
        let rock = open(&map, &state);
        map.set_rock(rock.clone());
        erode(&mut map, Some(rock), 1);
        state = settle(&map);
    }
    save(&map, &state, "5uplift");
    let rock = open(&map, &state);
    map.set_rock(rock.clone());
    erode(&mut map, Some(rock), 4);
    state = settle(&map);
    save(&map, &state, "6erode");
}
